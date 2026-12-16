//! Scope and stream only records visible to the active import session.
use super::{BAD, LIMIT, PgConnection, Result};
use crate::invoice_repository::builder::{statement, text, uuid, uuid_set};
use futures_core::stream::BoxStream;
use sea_query::{Expr, ExprTrait, Func, Order, Query, extension::postgres::PgFunc};
type Rows<'a, T> = BoxStream<'a, std::result::Result<T, sqlx::Error>>;
type Candidate = (String, String, Option<String>);

pub(super) async fn teachers(db: &mut PgConnection) -> Result<Vec<(String, String)>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .column("display_name")
            .from(("private", "exchange_teachers"))
            .and_where(Expr::col("display_name").is_not_null())
            .limit(LIMIT as u64),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

pub(super) fn candidates<'a>(
    db: &'a mut PgConnection,
    kind: &str,
    ids: Vec<String>,
    unowned: bool,
    starts: Vec<String>,
) -> Result<Rows<'a, Candidate>> {
    let (view, slots) = match kind {
        "course_template" => ("exchange_templates", None),
        "course_run" => ("exchange_runs", Some("exchange_run_slots")),
        "job" => ("exchange_jobs", Some("exchange_job_slots")),
        "client_request" => ("exchange_requests", None),
        _ => return Err(BAD),
    };
    let mut org = uuid_set("organisation_id", &ids);
    if unowned {
        org = org.or(Expr::col("organisation_id").is_null());
    }
    let mut q = Query::select();
    q.expr(text("id"))
        .column("title")
        .expr(text("organisation_id"))
        .from_as(("private", view), "m")
        .and_where(org)
        .and_where(Expr::col("title").is_not_null())
        .order_by(("m", "id"), Order::Asc);
    if let Some(slots) = slots {
        let mut first = Query::select();
        first
            .column(("s", "id"))
            .from_as(("private", slots), "s")
            .and_where(Expr::col(("s", "id")).equals(("m", "id")))
            .and_where(Expr::col(("s", "starts_at")).eq(PgFunc::any(
                Expr::val(starts).cast_as("text[]").cast_as("timestamptz[]"),
            )));
        q.and_where(Expr::exists(first));
    }
    let (sql, args) = statement(&q);
    Ok(sqlx::query_as_with(sql, args).fetch(db))
}
pub(super) fn pending<'a>(
    db: &'a mut PgConnection,
    ids: &[String],
) -> Rows<'a, (String, Option<String>)> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .expr(text("sessions"))
            .from(("private", "exchange_requests"))
            .and_where(uuid_set("id", ids))
            .order_by("id", Order::Asc),
    );
    sqlx::query_as_with(sql, args).fetch(db)
}
pub(super) async fn slots(
    db: &mut PgConnection,
    ids: &[String],
    job: bool,
) -> Result<Vec<(String, String, String)>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .expr(text("starts_at"))
            .expr(text("ends_at"))
            .from((
                "private",
                if job {
                    "exchange_job_slots"
                } else {
                    "exchange_run_slots"
                },
            ))
            .and_where(uuid_set("id", ids))
            .order_by("id", Order::Asc)
            .order_by("starts_at", Order::Asc)
            .order_by("ends_at", Order::Asc)
            .limit(LIMIT as u64),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

// Use the same hash as every other advisory-lock client, independent of server encoding.
pub(super) async fn lock_keys(db: &mut PgConnection, keys: Vec<String>) -> Result<Vec<i64>> {
    let mut unpack = Query::select();
    unpack.expr_as(
        Func::cust("unnest").arg(Expr::val(keys).cast_as("text[]")),
        "k",
    );
    let (sql, args) = statement(
        Query::select()
            .expr(
                Func::cust("pg_catalog.hashtextextended")
                    .arg(Expr::col("k"))
                    .arg(0_i64),
            )
            .from_subquery(unpack, "keys"),
    );
    Ok(sqlx::query_scalar_with(sql, args).fetch_all(db).await?)
}
pub(super) async fn assigned(
    db: &mut PgConnection,
    jobs: &[&str],
    runs: &[&str],
    account: Option<&str>,
    name: &str,
) -> Result<bool> {
    let lecturer = match account {
        Some(id) => Expr::col("lecturer_id").eq(uuid(id)),
        None => Expr::from(Func::cust("btrim").arg(Expr::col("display_name"))).eq(name.to_owned()),
    };
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "plan_cat_assigned"))
            .and_where(uuid_set("id", jobs).or(uuid_set("course_run_id", runs)))
            .and_where(lecturer)
            .limit(1),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}
