use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::PgConnection;

pub(super) async fn answer(
    db: &mut PgConnection,
    answer: &str,
    id: &str,
    expected: i32,
    next: i32,
) -> Result<Option<sqlx::postgres::PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "ws_edit_questions"))
            .value("answer", answer)
            .value(
                "answered_by",
                crate::invoice_repository::builder::auth_uid(),
            )
            .value("version", next)
            .and_where(Expr::col("id").eq(uuid(id)))
            .and_where(Expr::col("version").eq(expected))
            .returning_col("id"),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}
