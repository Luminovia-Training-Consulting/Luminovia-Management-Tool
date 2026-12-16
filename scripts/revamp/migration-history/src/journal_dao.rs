//! Supabase migration journal access for isolated upgrade checks.
//! Preserve nullable names and every statement for verification by the caller.
use crate::summary::array;
use sea_query::{Expr, ExprTrait, Func, Order, PostgresQueryBuilder, Query};

const JOURNAL: (&str, &str) = ("supabase_migrations", "schema_migrations");
const COLUMNS: [&str; 3] = ["version", "name", "statements"];

pub(crate) fn bootstrap() -> String {
    use sea_query::{ColumnDef, ColumnType, Table};
    let table = Table::create()
        .table(JOURNAL)
        .if_not_exists()
        .col(ColumnDef::new("version").text().primary_key())
        .col(ColumnDef::new("statements").array(ColumnType::Text))
        .col(ColumnDef::new("name").text())
        .to_string(PostgresQueryBuilder);
    // SeaQuery 1.0 has no CREATE SCHEMA builder. The namespace is fixed.
    format!("CREATE SCHEMA IF NOT EXISTS supabase_migrations;\n{table};")
}

pub(crate) fn lock() -> String {
    let key = Func::cust("pg_catalog.hashtext").arg("luminovia.schema_migrations");
    let mut query = Query::select()
        .expr(Func::cust("pg_catalog.pg_advisory_xact_lock").arg(key))
        .to_string(PostgresQueryBuilder);
    query.push(';');
    query
}

// A psql script has no bind channel. Encode UTF-8 bytes before interpolation
// so data cannot introduce quotes, line breaks or psql meta-commands.
pub(crate) fn source_hex(source: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(source.len() * 2);
    for byte in source.bytes() {
        output.push(HEX[(byte >> 4) as usize] as char);
        output.push(HEX[(byte & 15) as usize] as char);
    }
    output
}

/// Callers validate the migration filename and nonempty source first. A
/// zero-length separator preserves the entire source as one text[] element.
pub(crate) fn insert(version: &str, name: &str, source: &str) -> String {
    let bytes = Func::cust("pg_catalog.decode")
        .arg(source_hex(source))
        .arg("hex");
    let text = Func::cust("pg_catalog.convert_from").arg(bytes).arg("UTF8");
    let statements = Func::cust("pg_catalog.string_to_array").arg(text).arg("");
    let mut query = Query::insert()
        .into_table(JOURNAL)
        .columns(COLUMNS)
        .values_panic([Expr::val(version), Expr::val(name), statements.into()])
        .to_string(PostgresQueryBuilder);
    query.push(';');
    query
}

/// One record per line for large restored ledgers, with no server aggregation.
pub(crate) fn stream() -> String {
    let records = Query::select()
        .columns(["version", "statements"])
        .from(JOURNAL)
        .order_by("version", Order::Asc)
        .take();
    let mut sql = Query::select()
        .expr(Func::cust("pg_catalog.row_to_json").arg(Expr::col("record")))
        .from_subquery(records, "record")
        .to_string(PostgresQueryBuilder);
    sql.push_str(";\n");
    sql
}

pub(crate) fn render() -> String {
    let entries = Query::select()
        .columns(COLUMNS)
        .from(JOURNAL)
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
    fn journal_lock_preserves_the_shared_transaction_key() {
        let query = lock();
        assert!(query.contains(
            "pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtext('luminovia.schema_migrations'))"
        ));
        assert_eq!(query.matches(';').count(), 1);
        assert!(query.ends_with(';'));
    }

    #[test]
    fn journal_insert_preserves_utf8_and_never_exposes_source_to_psql() {
        let source = "ä'\r\n\\q;\n";
        let query = insert("20261201000000", "fixture", source);
        assert!(query.contains(r#""supabase_migrations"."schema_migrations""#));
        assert!(query.contains(r#""version", "name", "statements""#));
        assert!(query.contains("'20261201000000', 'fixture'"));
        assert!(query.contains("pg_catalog.string_to_array(pg_catalog.convert_from(pg_catalog.decode('c3a4270d0a5c713b0a', 'hex'), 'UTF8'), '')"));
        assert!(!query.contains(source));
        assert_eq!(query.lines().count(), 1);
        assert_eq!(query.matches(';').count(), 1);
        assert!(query.ends_with(';'));
    }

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
