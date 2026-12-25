use super::{PgConnection, Result};
use crate::invoice_repository::builder::{statement, text};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::postgres::PgRow;

pub(super) async fn academy_config(db: &mut PgConnection) -> Result<Option<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("licence"))
            .expr(text("release_commit"))
            .columns(["smtp_enabled", "configured"])
            .from(("private", "relay_scope"))
            .from(("private", "relay_config")),
    );
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn lock_delivery(db: &mut PgConnection, push: bool) -> Result<Option<PgRow>> {
    let mut query = Query::select();
    query
        .expr(text("state"))
        .expr(text("lease_until"))
        .expr(Expr::col("attempts").cast_as("int"))
        .expr(text("last_outcome"));
    if !push {
        query
            .expr(text("academy_release_commit"))
            .expr(text("academy_authorized_at"));
    }
    query.from(("private", if push { "relay_push" } else { "relay_email" }));
    let (sql, args) = statement(query.lock_exclusive());
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn admin_licence(db: &mut PgConnection) -> Result<Option<Option<String>>> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col(("s", "licence")).cast_as("text"))
            .from(("private", "relay_admin"))
            .from_as(("private", "relay_scope"), "s"),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}

pub(super) async fn fail_test(db: &mut PgConnection, code: &str, now: String) -> Result<()> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "relay_test"))
            .value("status", Expr::Constant("failed".into()))
            .value("error_code", code.to_owned())
            .value(
                "finished_at",
                Expr::val(now).cast_as("text").cast_as("timestamptz"),
            )
            .and_where(Expr::col("status").is_in([
                Expr::Constant("pending".into()),
                Expr::Constant("running".into()),
            ])),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn start_test(db: &mut PgConnection) -> Result<()> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "relay_test"))
            .value("status", Expr::Constant("running".into()))
            .and_where(Expr::col("status").eq(Expr::Constant("pending".into()))),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn test_status(db: &mut PgConnection) -> Result<Option<PgRow>> {
    let (s, a) = statement(
        Query::select()
            .expr(Expr::col(("t", "requested_by")).cast_as("text"))
            .expr(Expr::col(("t", "settings_version")).cast_as("int"))
            .expr(Expr::col(("t", "protocol")).cast_as("text"))
            .expr(Expr::col(("t", "status")).cast_as("text"))
            .expr(Expr::col(("c", "version")).cast_as("int"))
            .from_as(("private", "relay_test"), "t")
            .from_as(("private", "relay_config"), "c")
            .lock_with_tables(sea_query::LockType::Update, ["t"]),
    );
    Ok(sqlx::query_with(s, a).fetch_optional(db).await?)
}
