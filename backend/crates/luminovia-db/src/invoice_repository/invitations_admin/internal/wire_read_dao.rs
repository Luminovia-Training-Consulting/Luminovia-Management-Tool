use crate::invoice_repository::builder::{statement, text};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn actor(db: &mut PgConnection) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .columns(["admin", "management", "finance", "mail"])
            .from(("private", "account_invite_actor"))
            .and_where(Expr::col("manage")),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) async fn previous_key(db: &mut PgConnection) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .columns(["email", "display_name", "requested_role"])
            .expr_as(text("organisation_id"), "organisation_id")
            .column("status")
            .from(("private", "invite_previous"))
            .and_where(Expr::col("own"))
            .and_where(Expr::col("same_key")),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) async fn previous_email(
    db: &mut PgConnection,
    email: &str,
) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .column("requested_role")
            .expr_as(text("organisation_id"), "organisation_id")
            .column("status")
            .from(("private", "invite_previous"))
            .and_where(Expr::col("email").eq(email.to_owned()))
            .and_where(Expr::col("superseded_at").is_null()),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) async fn replacement(db: &mut PgConnection) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .columns(["status", "own", "same_key", "email"])
            .from(("private", "invite_previous"))
            .and_where(Expr::col("replacement")),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) async fn supersede(
    db: &mut PgConnection,
    timestamp: String,
) -> Result<u64, sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "invite_source"))
            .value(
                "superseded_at",
                Expr::val(timestamp).cast_as("text").cast_as("timestamptz"),
            )
            .and_where(Expr::col("superseded_at").is_null()),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}
