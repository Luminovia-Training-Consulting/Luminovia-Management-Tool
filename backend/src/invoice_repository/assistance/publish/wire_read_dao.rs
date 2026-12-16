//! Bound publication lookups and replay receipts.
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Func, Query};
use sqlx::PgConnection;

pub(super) async fn revision(
    db: &mut PgConnection,
    draft: &str,
    key: &str,
) -> Result<Option<(Vec<String>, bool, String, String)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("audience_roles")
            .column("important")
            .expr(text("starts_at"))
            .expr(text("ends_at"))
            .from(("private", "assist_revisions"))
            .and_where(Expr::col("id").eq(uuid(draft)))
            .and_where(Expr::col("announcement_id").eq(uuid(key))),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}

pub(super) async fn prior(
    db: &mut PgConnection,
    token: &str,
    signature: &str,
) -> Result<Option<(bool, String)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(
                Expr::col("payload").eq(Expr::val(signature.to_owned())
                    .cast_as("text")
                    .cast_as("jsonb")),
            )
            .expr(text("result"))
            .from(("private", "assist_edit_requests"))
            .and_where(Expr::col("request_id").eq(uuid(token))),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}

pub(super) async fn receipt(
    db: &mut PgConnection,
    token: &str,
    signature: &str,
    result: &str,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "assist_edit_requests"))
            .columns(["actor_id", "request_id", "payload", "result"])
            .values_panic([
                Func::cust("auth.uid").into(),
                uuid(token),
                Expr::val(signature.to_owned())
                    .cast_as("text")
                    .cast_as("jsonb"),
                Expr::val(result.to_owned())
                    .cast_as("text")
                    .cast_as("jsonb"),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
