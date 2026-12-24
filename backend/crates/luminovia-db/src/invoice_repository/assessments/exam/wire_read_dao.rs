//! Exam attempt projection on the caller's scoped connection.
use super::{PgConnection, Result};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Query};

pub(super) async fn attempt(
    db: &mut PgConnection,
    revision: i32,
    user: &str,
) -> Result<Option<(i32, String, Option<String>)>> {
    let (sql, args) = statement(
        Query::select()
            .column("revision")
            .expr(text("answers"))
            .expr(text("submitted_at"))
            .from(("private", "assessment_text_attempts"))
            .and_where(Expr::col("exam_revision").eq(revision))
            .and_where(Expr::col("learner_id").eq(uuid(user))),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}
