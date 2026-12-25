use super::{DENIED, PgConnection, Result, STALE};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Order, Query};

type History = (i64, String, Option<String>, Option<String>);
pub(super) async fn history(db: &mut PgConnection) -> Result<Vec<History>> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .expr(text("created_at"))
            .expr(text("before_state"))
            .expr(text("after_state"))
            .from(("private", "workflow_history"))
            .order_by("id", Order::Desc)
            .limit(100),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}
pub(super) async fn scope(db: &mut PgConnection) -> Result<(String, bool)> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("run_id"))
            .column("can_update")
            .from(("private", "workflow_task_scope")),
    );
    sqlx::query_as_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)
}
pub(super) async fn lock_comment(db: &mut PgConnection, key: &str) -> Result<(String, i32, bool)> {
    let (sql, args) = statement(
        Query::select()
            .columns(["body", "version"])
            .expr(Expr::col("deleted_at").is_not_null())
            .from(("private", "workflow_comment_row"))
            .and_where(Expr::col("id").eq(uuid(key)))
            .lock_exclusive(),
    );
    sqlx::query_as_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)
}
pub(super) async fn withdraw(
    db: &mut PgConnection,
    key: &str,
    body: String,
    version: i32,
    next: i32,
    at: String,
) -> Result<()> {
    // Keep the revision before the update. Its insert policy requires a live comment.
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "workflow_comment_revision"))
            .columns([
                "comment_id",
                "version",
                "actor_id",
                "previous_body",
                "action",
            ])
            .values_panic([
                uuid(key),
                Expr::val(version),
                crate::invoice_repository::builder::auth_uid(),
                Expr::val(body),
                Expr::Constant("withdraw".into()),
            ]),
    );
    if sqlx::query_with(sql, args)
        .execute(&mut *db)
        .await?
        .rows_affected()
        != 1
    {
        return Err(STALE);
    }
    let time = Expr::val(at).cast_as("text").cast_as("timestamptz");
    let (sql, args) = statement(
        Query::update()
            .table(("private", "workflow_comment_row"))
            .value("body", "")
            .value("deleted_at", time.clone())
            .value("version", next)
            .value("updated_at", time)
            .and_where(Expr::col("id").eq(uuid(key)))
            .and_where(Expr::col("version").eq(version))
            .and_where(Expr::col("deleted_at").is_null()),
    );
    if sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        != 1
    {
        return Err(STALE);
    }
    Ok(())
}
