//! Retention uses the restricted maintenance views and the caller's savepoint.
use super::{PgConnection, Result, Timestamp};
use luminovia_db::invoice_repository::builder::{statement, text, uuid, uuid_set};
use sea_query::{
    Expr, ExprTrait, Func, IntoIden, JoinType, Keyword, LockBehavior, LockType, Order, Query,
    TableRef,
    extension::postgres::{PgBinOper, PgFunc},
};
const NS: &str = "maintenance";
pub(super) const MESSAGE_BATCH_SIZE: u64 = 250;
pub(super) const TASK_BATCH_SIZE: u64 = 250;
fn at(stamp: &str) -> Expr {
    Expr::val(stamp.to_owned())
        .cast_as("text")
        .cast_as("timestamptz")
}
pub(super) async fn locked(db: &mut PgConnection) -> Result<bool> {
    let (s, v) = statement(
        Query::select().expr(
            Func::cust("pg_try_advisory_xact_lock").arg(
                Func::cust("hashtextextended")
                    .arg("chat-retention")
                    .arg(0i64),
            ),
        ),
    );
    sqlx::query_scalar_with(s, v).fetch_one(db).await
}
pub(super) async fn defaults(db: &mut PgConnection) -> Result<Vec<i32>> {
    let (s, v) = statement(
        Query::select()
            .column("hours")
            .from((NS, "defaults"))
            .limit(2),
    );
    sqlx::query_scalar_with(s, v).fetch_all(db).await
}
pub(super) async fn messages(
    db: &mut PgConnection,
    before: &str,
    cursor: Option<&(String, String)>,
    limit: u64,
) -> Result<Vec<(String, String, Option<i32>)>> {
    let capped = std::cmp::Ord::min(limit, MESSAGE_BATCH_SIZE);
    if capped == 0 {
        return Ok(Vec::new());
    }
    let mut q = Query::select();
    let key = Expr::col(("m", "id"));
    let created = Expr::col(("m", "created_at"));
    q.expr(key.clone().cast_as("text"))
        .expr(created.clone().cast_as("text"))
        .column(("r", "retention_hours"))
        .from_as((NS, "messages"), "m")
        .join_as(
            JoinType::InnerJoin,
            (NS, "rooms"),
            "r",
            Expr::col(("r", "id")).equals(("m", "room_id")),
        )
        .and_where(created.clone().lte(at(before)));
    if let Some((stamp, id)) = cursor {
        q.and_where(Expr::tuple([created, key]).gt(Expr::tuple([at(stamp), uuid(id)])));
    }
    q.order_by(("m", "created_at"), Order::Asc)
        .order_by(("m", "id"), Order::Asc)
        .limit(capped)
        .lock_with_tables_behavior(LockType::Update, ["m"], LockBehavior::SkipLocked);
    let (s, v) = statement(&q);
    sqlx::query_as_with(s, v).fetch_all(db).await
}
pub(super) async fn tasks(
    db: &mut PgConnection,
    ids: &[String],
    cursor: Option<&str>,
) -> Result<Vec<(String, i32)>> {
    let mut q = Query::select();
    q.expr(text("id"))
        .column("version")
        .from((NS, "tasks"))
        .and_where(uuid_set("source_message_id", ids));
    if let Some(key) = cursor {
        q.and_where(Expr::col("id").gt(uuid(key)));
    }
    q.order_by(("tasks", "id"), Order::Asc)
        .limit(TASK_BATCH_SIZE)
        .lock(LockType::Update);
    let (s, v) = statement(&q);
    sqlx::query_as_with(s, v).fetch_all(db).await
}
pub(super) async fn detach(
    db: &mut PgConnection,
    keys: &[String],
    versions: Vec<i32>,
    now: Timestamp,
) -> Result<u64> {
    let values = Query::select()
        .expr_as(
            Func::cust("unnest").arg(Expr::val(keys.to_vec()).cast_as("text[]").cast_as("uuid[]")),
            "key",
        )
        .expr_as(
            Func::cust("unnest").arg(Expr::val(versions).cast_as("integer[]")),
            "next",
        )
        .take();
    let patch = Expr::val(r#"{"source_message_id":null}"#)
        .cast_as("text")
        .cast_as("jsonb");
    let (s, v) = statement(
        Query::update()
            .table((NS, "tasks"))
            .value("source_message_id", Expr::Keyword(Keyword::Null))
            .value(
                "request_payload",
                Expr::col("request_payload").binary(PgBinOper::Concatenate, patch),
            )
            .value("version", Expr::col(("v", "next")))
            .value("updated_at", at(&now.to_string()))
            .from(TableRef::SubQuery(Box::new(values), "v".into_iden()))
            .and_where(Expr::col("id").equals(("v", "key"))),
    );
    Ok(sqlx::query_with(s, v).execute(db).await?.rows_affected())
}
pub(super) async fn purge(db: &mut PgConnection, ids: &[String]) -> Result<u64> {
    for (table, column) in [
        ("notifications", "resource_id"),
        ("reactions", "message_id"),
        ("revisions", "message_id"),
        ("mentions", "message"),
    ] {
        let filter = if table == "mentions" {
            Expr::col(column).eq(PgFunc::any(Expr::val(ids.to_vec()).cast_as("text[]")))
        } else {
            uuid_set(column, ids)
        };
        let (s, v) = statement(Query::delete().from_table((NS, table)).and_where(filter));
        sqlx::query_with(s, v).execute(&mut *db).await?;
    }
    let (s, v) = statement(
        Query::delete()
            .from_table((NS, "messages"))
            .and_where(uuid_set("id", ids)),
    );
    Ok(sqlx::query_with(s, v).execute(db).await?.rows_affected())
}
