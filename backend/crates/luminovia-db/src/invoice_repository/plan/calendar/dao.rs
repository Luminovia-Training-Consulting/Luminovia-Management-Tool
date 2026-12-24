use super::Scope;
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::{PgConnection, postgres::PgRow};
pub(super) async fn entry(
    db: &mut PgConnection,
    scope: Scope,
    key: &str,
) -> Result<Option<PgRow>, sqlx::Error> {
    let mut q = Query::select()
        .expr_as(text("starts_at"), "starts_at")
        .expr_as(text("ends_at"), "ends_at")
        .column("time_zone")
        .take();
    match scope {
        Scope::Personal => q
            .expr_as(Expr::col("edit_version"), "version")
            .columns(["title", "description", "meeting_url"])
            .from(("private", "planner_personal")),
        Scope::Availability => q
            .columns(["version", "notes", "share_with_management"])
            .expr_as(text("kind"), "kind")
            .from(("private", "personal_availability")),
        Scope::Global => q
            .columns(["version", "title", "description", "link_url", "published"])
            .expr_as(text("archived_at"), "archived_at")
            .from(("private", "planner_global")),
    };
    let (sql, args) = statement(q.and_where(Expr::col("id").eq(uuid(key))));
    sqlx::query_with(sql, args).fetch_optional(db).await
}
