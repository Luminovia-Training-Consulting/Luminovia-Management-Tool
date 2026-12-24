use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Query, SelectStatement};
use sqlx::{PgConnection, postgres::PgRow};
pub(super) enum Access<'a> {
    Class(&'a str),
    Contacts,
    Programme(&'a str),
}
pub(super) async fn allowed(
    db: &mut PgConnection,
    scope: Access<'_>,
) -> Result<Option<PgRow>, sqlx::Error> {
    let mut q = Query::select().column("id").take();
    match scope {
        Access::Class(org) => q
            .from(("private", "class_directory"))
            .and_where(Expr::col("id").eq(uuid(org)))
            .and_where(Expr::col("enabled").eq(true)),
        Access::Contacts => q
            .from(("private", "plan_learning_scope"))
            .and_where(Expr::col("contacts").eq(true)),
        Access::Programme(org) => q
            .from(("private", "paths_orgs"))
            .and_where(Expr::col("manager").eq(true))
            .and_where(Expr::col("id").eq(uuid(org))),
    };
    let (sql, args) = statement(&q);
    sqlx::query_with(sql, args).fetch_optional(db).await
}
fn selected() -> SelectStatement {
    Query::select()
        .from(("private", "paths_selected"))
        .and_where(Expr::col("manager").eq(true))
        .take()
}
pub(super) async fn snapshot(db: &mut PgConnection) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        selected()
            .expr_as(text("organisation_id"), "organisation_id")
            .columns(["title", "description", "sequential"])
            .expr_as(text("version"), "version")
            .expr_as(Expr::col("archived_at").is_not_null(), "archived")
            .expr_as(text("path_rules"), "path_rules"),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}
pub(super) async fn version(db: &mut PgConnection) -> Result<Option<i32>, sqlx::Error> {
    let (sql, args) = statement(selected().expr(Expr::col("version").cast_as("integer")));
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}
pub(super) async fn rules(db: &mut PgConnection) -> Result<Option<String>, sqlx::Error> {
    let (sql, args) = statement(selected().expr(text("path_rules")));
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}
