//! Recheck mail authority after acquiring role locks and stream retry history.
use crate::invoice_repository::builder::{statement, text};
use sea_query::{Expr, ExprTrait, JoinType, Query};
use sqlx::{Error, PgConnection, postgres::PgRow};
pub(super) async fn edition(db: &mut PgConnection) -> Result<Option<String>, Error> {
    let (s, a) = statement(
        Query::select()
            .expr(text("edition"))
            .from(("private", "oversight_actor"))
            .and_where(Expr::col("mail"))
            .and_where(Expr::col("writable")),
    );
    sqlx::query_scalar_with(s, a).fetch_optional(db).await
}
pub(super) fn history(
    db: &mut PgConnection,
) -> futures_core::stream::BoxStream<'_, Result<PgRow, Error>> {
    let (s, a) = statement(
        Query::select()
            .expr(Expr::col(("n", "id")).cast_as("text"))
            .expr(Expr::col(("n", "user_id")).cast_as("text"))
            .columns([("n", "kind"), ("n", "same_occurrence")])
            .expr(Expr::col(("h", "request_id")).cast_as("text"))
            .expr(Expr::col(("h", "failed_at")).cast_as("text"))
            .expr_as(
                Expr::col(("h", "actor_id")).eq(crate::invoice_repository::builder::auth_uid()),
                "own",
            )
            .from_as(("private", "mail_retry_notice"), "n")
            .join_as(
                JoinType::LeftJoin,
                ("private", "mail_retry_history"),
                "h",
                Expr::col(("h", "outbox_id")).equals(("n", "outbox_id")),
            ),
    );
    sqlx::query_with(s, a).fetch(db)
}
