use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::PgConnection;

pub(super) async fn lookup(
    db: &mut PgConnection,
    request_id: &str,
    class_id: &str,
    comment: &str,
) -> Result<Option<String>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col("id").cast_as("text"), "id")
            .from(("private", "class_write_notes"))
            .and_where(Expr::col("request_id").eq(uuid(request_id)))
            .and_where(Expr::col("class_id").eq(uuid(class_id)))
            .and_where(Expr::col("comment").eq(comment.to_owned())),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}
