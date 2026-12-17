use super::super::Result;
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Func, Query};
use sqlx::PgConnection;

pub(super) async fn can_share(db: &mut PgConnection) -> Result<Option<bool>> {
    let (sql, args) = statement(
        Query::select()
            .column("jobs")
            .from(("private", "workflow_actor")),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}
pub(super) async fn current(db: &mut PgConnection) -> Result<Option<sqlx::postgres::PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .columns(["shared", "version"])
            .from(("private", "workflow_template_write_row"))
            .lock_exclusive(),
    );
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn actor(db: &mut PgConnection) -> Result<Option<(String, String)>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .column("time_zone")
            .from(("private", "workflow_actor")),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}
pub(super) async fn prior(db: &mut PgConnection) -> Result<Option<sqlx::postgres::PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("template_id"), "template_id")
            .column("template_version")
            .expr_as(Expr::col("task_ids").cast_as("text[]"), "task_ids")
            .from(("private", "workflow_template_apply_receipt")),
    );
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}
pub(super) async fn template(db: &mut PgConnection) -> Result<Option<sqlx::postgres::PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .column("version")
            .expr_as(Expr::col("items").cast_as("text"), "items")
            .from(("private", "workflow_template_apply_row"))
            .lock_shared(),
    );
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}
pub(super) async fn receipt(
    db: &mut PgConnection,
    client: &str,
    key: &str,
    version: i32,
    tasks: &[String],
) -> Result<()> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "workflow_template_apply_receipt"))
            .columns([
                "user_id",
                "client_id",
                "template_id",
                "template_version",
                "task_ids",
            ])
            .values_panic([
                Func::cust("auth.uid").into(),
                uuid(client),
                uuid(key),
                Expr::val(version),
                Expr::val(tasks.to_vec())
                    .cast_as("text[]")
                    .cast_as("uuid[]"),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
