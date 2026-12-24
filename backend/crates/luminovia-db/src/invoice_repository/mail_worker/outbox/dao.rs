//! All work is scoped by relay installation, operation and where applicable
//! delivery ID and token on the caller's transaction.
use super::{INVALID, PgConnection, Result};
use crate::invoice_repository::builder::{statement, text};
use sea_query::{Expr, ExprTrait, Func, IntoIden, LockBehavior, LockType, Order, Query, TableRef};

fn relay(push: bool) -> (&'static str, &'static str) {
    ("private", if push { "relay_push" } else { "relay_email" })
}
fn instant(at: &str) -> Expr {
    Expr::val(at.to_owned())
        .cast_as("text")
        .cast_as("timestamptz")
}

pub(super) async fn expired(
    db: &mut PgConnection,
    push: bool,
    at: &str,
) -> Result<Vec<(String, String, i32)>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .expr(text("state"))
            .expr(Expr::col("attempts").cast_as("int"))
            .from(relay(push))
            .and_where(Expr::col("state").is_in([
                Expr::Constant("leased".into()),
                Expr::Constant("sending".into()),
            ]))
            .and_where(Expr::col("lease_until").lte(instant(at)))
            .order_by("lease_until", Order::Asc)
            .order_by("id", Order::Asc)
            .limit(100)
            .lock_with_behavior(LockType::Update, LockBehavior::SkipLocked),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn candidates(
    db: &mut PgConnection,
    push: bool,
    limit: i32,
    at: &str,
) -> Result<Vec<(String, i32)>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .expr(Expr::col("attempts").cast_as("int"))
            .from(relay(push))
            .and_where(Expr::col("state").eq(Expr::Constant("pending".into())))
            .and_where(Expr::col("available_at").lte(instant(at)))
            .and_where(Expr::col("attempts").lt(5))
            .order_by("available_at", Order::Asc)
            .order_by("id", Order::Asc)
            .limit(u64::try_from(limit).map_err(|_| INVALID)?)
            .lock_with_behavior(LockType::Update, LockBehavior::SkipLocked),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

fn uuids(values: Vec<String>) -> Expr {
    Expr::from(Func::cust("unnest").arg(Expr::val(values).cast_as("text[]"))).cast_as("uuid")
}
fn batch(ids: Vec<String>, attempts: Vec<i32>, leases: Option<Vec<String>>) -> Result<TableRef> {
    if ids.len() != attempts.len() || leases.as_ref().is_some_and(|v| v.len() != ids.len()) {
        return Err(INVALID);
    }
    let mut q = Query::select();
    q.expr_as(uuids(ids), "target").expr_as(
        Func::cust("unnest").arg(Expr::val(attempts).cast_as("int[]")),
        "n",
    );
    if let Some(tokens) = leases {
        q.expr_as(uuids(tokens), "token");
    }
    Ok(TableRef::SubQuery(Box::new(q), "v".into_iden()))
}

pub(super) async fn restore(
    db: &mut PgConnection,
    push: bool,
    ids: Vec<String>,
    restored: Vec<i32>,
    at: &str,
) -> Result<()> {
    let mut q = Query::update();
    q.table(relay(push))
        .value("state", Expr::Constant("pending".into()))
        .value("attempts", Expr::col(("v", "n")))
        .value("lease_until", Expr::Constant(Option::<String>::None.into()))
        .value("error_code", Expr::Constant("lease_expired".into()))
        .value("finished_at", Expr::Constant(Option::<String>::None.into()))
        .from(batch(ids, restored, None)?)
        .and_where(Expr::col("id").equals(("v", "target")));
    if !push {
        q.value("available_at", instant(at));
    }
    let (sql, args) = statement(&q);
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn claim(
    db: &mut PgConnection,
    push: bool,
    ids: Vec<String>,
    attempts: Vec<i32>,
    deadline: String,
    leases: Vec<String>,
) -> Result<Vec<(String, String)>> {
    let mut q = Query::update();
    q.table(relay(push))
        .value("state", Expr::Constant("leased".into()))
        .value("attempts", Expr::col(("v", "n")))
        .value("lease_token", Expr::col(("v", "token")))
        .value("lease_until", instant(&deadline))
        .value(
            "last_outcome",
            Expr::Constant(Option::<String>::None.into()),
        )
        .from(batch(ids, attempts, Some(leases))?)
        .and_where(Expr::col("id").equals(("v", "target")))
        .and_where(Expr::col("state").eq(Expr::Constant("pending".into())));
    if !push {
        q.value(
            "academy_authorized_at",
            Expr::Constant(Option::<String>::None.into()),
        );
    }
    let (sql, args) =
        statement(q.returning(Query::returning().exprs([text("id"), text("lease_token")])));
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn active_subscription(db: &mut PgConnection) -> Result<Option<(String, i64)>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .column("consent_generation")
            .from(("private", "relay_subscriptions"))
            .and_where(Expr::col("active"))
            .lock_exclusive(),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}

pub(in crate::invoice_repository::mail_worker) async fn defer(
    db: &mut PgConnection,
    push: bool,
    until: String,
    attempts: i32,
) -> Result<()> {
    let mut q = Query::update();
    q.table(relay(push))
        .value("state", Expr::Constant("pending".into()))
        .value("available_at", instant(&until))
        .value("lease_until", Expr::Constant(Option::<String>::None.into()))
        .value("attempts", attempts);
    if !push {
        q.value("error_code", Expr::Constant("quiet_hours".into()));
    }
    let (sql, args) = statement(&q);
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
pub(in crate::invoice_repository::mail_worker) async fn send(
    db: &mut PgConnection,
    push: bool,
    until: String,
) -> Result<()> {
    let mut q = Query::update();
    q.table(relay(push))
        .value("state", Expr::Constant("sending".into()))
        .value("lease_until", instant(&until))
        .and_where(Expr::col("state").eq(Expr::Constant("leased".into())));
    if !push {
        q.value("error_code", Expr::Constant(Option::<String>::None.into()));
    }
    let (sql, args) = statement(&q);
    if sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        != 1
    {
        return Err(INVALID);
    }
    Ok(())
}
