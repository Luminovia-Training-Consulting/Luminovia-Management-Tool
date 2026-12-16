//! Bound private quiz projection for learning assessment aggregates.
use crate::invoice_repository::builder::{statement, text, uuid_set};
use sea_query::Query;
use sqlx::PgConnection;

fn quiz_query(ids: &[String], limit: u64) -> sea_query::SelectStatement {
    Query::select()
        .expr(text("run_id"))
        .expr(text("user_id"))
        .column("score")
        .column("passed")
        .from(("private", "learning_quizzes"))
        .and_where(uuid_set("run_id", ids))
        .limit(limit)
        .to_owned()
}

pub(super) async fn quizzes(
    db: &mut PgConnection,
    ids: &[String],
    limit: u64,
) -> Result<Vec<(String, String, i32, bool)>, sqlx::Error> {
    let (sql, args) = statement(&quiz_query(ids, limit));
    sqlx::query_as_with(sql, args).fetch_all(db).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiz_projection_and_bounds_are_bound() {
        let ids = vec!["00000000-0000-0000-0000-000000000001".to_owned()];
        let (sql, _) = statement(&quiz_query(&ids, 50001));
        let sql = sql.0;
        assert!(sql.starts_with(
            r#"SELECT CAST("run_id" AS text), CAST("user_id" AS text), "score", "passed""#
        ));
        assert!(sql.contains(r#"FROM "private"."learning_quizzes""#));
        assert!(sql.contains("$1"));
        assert!(sql.ends_with("LIMIT $2"));
        assert!(!sql.contains(&ids[0]));
        assert!(!sql.contains("50001"));
    }
}
