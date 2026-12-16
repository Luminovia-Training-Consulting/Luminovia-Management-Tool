//! Read the complete Supabase migration journal for isolated upgrade checks.
//! Preserve nullable names and every statement for verification by the caller.
use crate::summary::array;
use sea_query::{ExprTrait, Order, PostgresQueryBuilder, Query};

pub(crate) fn render() -> String {
    let entries = Query::select()
        .columns(["version", "name", "statements"])
        .from(("supabase_migrations", "schema_migrations"))
        .order_by("version", Order::Asc)
        .take();
    let mut query = Query::select()
        .expr(array(entries).cast_as("text"))
        .to_string(PostgresQueryBuilder);
    query.push_str(";\n");
    query
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn journal_projects_whole_arrays_in_version_order() {
        let query = render();
        assert!(query.contains(r#""version", "name", "statements""#));
        assert!(query.contains(r#""supabase_migrations"."schema_migrations""#));
        assert!(query.contains(r#"ORDER BY "version" ASC"#));
        assert!(!query.contains("[1]"));
    }

    #[test]
    fn journal_returns_a_single_json_document_even_when_empty() {
        let query = render();
        assert!(query.contains("pg_catalog.json_agg"));
        assert!(query.contains("pg_catalog.row_to_json"));
        assert!(query.contains("COALESCE"));
        assert!(query.contains("'[]'"));
        assert_eq!(query.matches(';').count(), 1);
        assert!(query.ends_with(";\n"));
    }
}
