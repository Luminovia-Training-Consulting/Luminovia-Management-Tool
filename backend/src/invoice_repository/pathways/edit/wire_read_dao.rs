//! Scoped run titles used when saving a learning programme.
use crate::invoice_repository::builder::{statement, text, uuid, uuid_set};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::{Error, PgConnection};

pub(super) async fn titles(
    db: &mut PgConnection,
    org: &str,
    ids: &[String],
) -> Result<Vec<(String, String)>, Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .column("title")
            .from(("private", "paths_runs_v2"))
            .and_where(Expr::col("organisation_id").eq(uuid(org)))
            .and_where(uuid_set("id", ids)),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}

pub(super) async fn member(db: &mut PgConnection) -> Result<Option<sqlx::postgres::PgRow>, Error> {
    let actor = Query::select()
        .column("person")
        .from(("private", "paths_actor"))
        .take();
    let (sql, args) = statement(
        Query::select()
            .column("user_id")
            .from(("private", "paths_members"))
            .and_where(Expr::col("user_id").eq(Expr::SubQuery(None, Box::new(actor.into()))))
            .and_where(Expr::col("active")),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}
pub(super) async fn manager(db: &mut PgConnection) -> Result<Option<sqlx::postgres::PgRow>, Error> {
    let actor = Query::select()
        .column("org")
        .from(("private", "paths_actor"))
        .and_where(Expr::col("writable"))
        .take();
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "paths_orgs"))
            .and_where(Expr::col("id").eq(Expr::SubQuery(None, Box::new(actor.into()))))
            .and_where(Expr::col("manager")),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}
