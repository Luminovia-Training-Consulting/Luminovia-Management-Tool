use sea_query::{Expr, ExprTrait, Query};
use sqlx::PgConnection;

pub(super) async fn enable_dispatch(
    db: &mut PgConnection,
    run: &str,
    subject: &str,
) -> Result<Option<sqlx::postgres::PgRow>, sqlx::Error> {
    let (sql, values) = crate::invoice_repository::builder::statement(
        Query::update()
            .table(("private", "class_vote_own"))
            .value("available_via_dispatch", true)
            .and_where(Expr::col("run_id").eq(crate::invoice_repository::builder::uuid(run)))
            .and_where(
                Expr::col("subject_id").eq(crate::invoice_repository::builder::uuid(subject)),
            )
            .returning_col("id"),
    );
    sqlx::query_with(sql, values).fetch_optional(db).await
}
