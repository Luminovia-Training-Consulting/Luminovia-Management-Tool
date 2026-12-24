use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::PgConnection;

pub(super) async fn participant_course(
    db: &mut PgConnection,
    run: &str,
) -> Result<Option<String>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .from(("private", "allocate_rooms"))
            .and_where(Expr::col("course_run_id").eq(uuid(run)))
            .and_where(Expr::col("kind").eq("participant_course"))
            .lock_exclusive(),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}
