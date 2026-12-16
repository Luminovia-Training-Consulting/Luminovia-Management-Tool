use sea_query::{Expr, ExprTrait, Query};
use sqlx::PgConnection;

pub(super) async fn state(
    db: &mut PgConnection,
    published: i32,
    draft: i32,
) -> Result<Option<String>, sqlx::Error> {
    let (sql, values) = crate::invoice_repository::builder::statement(
        Query::select()
            .column("state")
            .from(("private", "materials_edit_reviews"))
            .and_where(Expr::col("published_version").eq(published))
            .and_where(Expr::col("draft_version").eq(draft))
            .lock_exclusive(),
    );
    sqlx::query_scalar_with(sql, values)
        .fetch_optional(db)
        .await
}
