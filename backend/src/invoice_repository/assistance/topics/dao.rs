use sea_query::Query;
use sqlx::PgConnection;

use crate::invoice_repository::builder;

use super::super::Result;

fn projection() -> sea_query::SelectStatement {
    Query::select()
        .expr(builder::text("id"))
        .expr(builder::text("parent_id"))
        .column("selected")
        .from(("private", "assist_topic_facts"))
        .limit(50001)
        .to_owned()
}

pub(super) async fn facts(db: &mut PgConnection) -> Result<Vec<(String, Option<String>, bool)>> {
    let (sql, args) = builder::statement(&projection());
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn topic_facts_projection_preserves_columns_and_limit() {
        let (sql, _) = builder::statement(&projection());
        let sql = sql.0;
        assert!(sql.contains(r#"CAST("id" AS text)"#));
        assert!(sql.contains(r#"CAST("parent_id" AS text)"#));
        assert!(sql.contains(r#""selected" FROM "private"."assist_topic_facts""#));
        assert!(sql.ends_with("LIMIT $1"));
    }
}
