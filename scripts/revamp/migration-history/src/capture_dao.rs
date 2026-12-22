//! Input-free backup capture projections. Row streams do not aggregate the data.
use sea_query::{
    Expr, ExprTrait, Func, Order, PostgresQueryBuilder, Query, SelectStatement, UnionType,
};
use serde_json::{Value, json};

pub(crate) fn stream(rows: SelectStatement, order: Option<&'static str>) -> String {
    let mut query = Query::select();
    query
        .expr(Func::cust("pg_catalog.row_to_json").arg(Expr::col("fact")))
        .from_subquery(rows, "fact");
    if let Some(column) = order {
        query.order_by(("fact", column), Order::Asc);
    }
    let mut sql = query.to_string(PostgresQueryBuilder);
    sql.push_str(";\n");
    sql
}

fn clients() -> String {
    stream(
        Query::select()
            .column("state")
            .expr_as(Expr::col("backend_type"), "type")
            .from(("pg_catalog", "pg_stat_activity"))
            .and_where(Expr::col("backend_type").eq("client backend"))
            .and_where(Expr::col("pid").ne(Func::cust("pg_catalog.pg_backend_pid")))
            .take(),
        None,
    )
}

fn databases() -> String {
    stream(
        Query::select()
            .expr_as(Expr::col("datname"), "name")
            .expr_as(
                Func::cust("pg_catalog.pg_get_userbyid").arg(Expr::col("datdba")),
                "owner",
            )
            .expr_as(Expr::col("datistemplate"), "template")
            .expr_as(
                Func::cust("pg_catalog.pg_encoding_to_char").arg(Expr::col("encoding")),
                "encoding",
            )
            .expr_as(Expr::col("datlocprovider"), "localeProvider")
            .expr_as(Expr::col("datlocale"), "locale")
            .expr_as(Expr::col("datcollate"), "collate")
            .expr_as(Expr::col("datctype"), "ctype")
            .expr_as(Expr::col("datcollversion"), "collationVersion")
            .expr_as(
                Func::cust("pg_catalog.pg_database_size").arg(Expr::col("oid")),
                "sizeBytes",
            )
            .from(("pg_catalog", "pg_database"))
            .and_where(Expr::col("datallowconn"))
            .take(),
        Some("name"),
    )
}

fn tablespaces() -> String {
    stream(
        Query::select()
            .expr_as(Expr::col("spcname"), "name")
            .from(("pg_catalog", "pg_tablespace"))
            .and_where(Expr::col("spcname").is_not_in(["pg_default", "pg_global"]))
            .take(),
        Some("name"),
    )
}

fn configuration() -> String {
    let mut paths = Query::select();
    paths
        .expr_as(Expr::col("sourcefile"), "path")
        .from(("pg_catalog", "pg_file_settings"))
        .and_where(Expr::col("sourcefile").is_not_null());
    for name in ["config_file", "hba_file", "ident_file"] {
        paths.union(
            UnionType::Distinct,
            Query::select()
                .expr(Func::cust("pg_catalog.current_setting").arg(name))
                .take(),
        );
    }
    stream(
        Query::select()
            .column("path")
            .expr_as(
                Func::cust("pg_catalog.pg_read_file").arg(Expr::col("path")),
                "contents",
            )
            .from_subquery(paths, "files")
            .take(),
        Some("path"),
    )
}

fn settings() -> String {
    stream(
        Query::select()
            .column("name")
            .expr_as(Expr::col("setting"), "value")
            .columns(["unit", "source", "context"])
            .from(("pg_catalog", "pg_settings"))
            .take(),
        Some("name"),
    )
}

// A detached legacy controller has no Rust binary. Give it only the same
// reviewed probes and the three fixed data slots of the journal insert.
fn updater() -> Value {
    let source = "journal-source";
    let query = crate::journal_dao::insert("journal-version", "journal-name", source);
    let Some((prefix, tail)) = query.split_once("journal-version") else {
        panic!("missing journal-version placeholder in journal insert");
    };
    let Some((version, tail)) = tail.split_once("journal-name") else {
        panic!("missing journal-name placeholder in journal insert");
    };
    let Some((name, suffix)) = tail.split_once(&crate::journal_dao::source_hex(source)) else {
        panic!("missing journal-source placeholder in journal insert");
    };
    json!({
        "record": [prefix, version, name, suffix],
        "lock": crate::journal_dao::lock(),
        "history": crate::probe_queries::history(4097),
        "probes": crate::probe_queries::probes(),
    })
}

pub(crate) fn plan() -> Value {
    json!({
        "summary": crate::summary::render(),
        "preflight": crate::preflight_dao::plan(),
        "updater": updater(),
        "journal": crate::journal_dao::stream(),
        "clients": clients(),
        "databases": databases(),
        "tablespaces": tablespaces(),
        "configuration": configuration(),
        "settings": settings(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backup_plan_preserves_row_shapes_order_and_filters() {
        let plan = plan();
        let field = |key| plan[key].as_str().unwrap();
        assert_eq!(plan.as_object().unwrap().len(), 9);
        assert_eq!(field("summary"), crate::summary::render());
        assert_eq!(field("journal"), crate::journal_dao::stream());
        for key in [
            "journal",
            "clients",
            "databases",
            "tablespaces",
            "configuration",
            "settings",
        ] {
            let sql = field(key);
            assert!(sql.starts_with("SELECT pg_catalog.row_to_json("), "{key}");
            assert!(sql.ends_with(";\n"), "{key}");
            assert!(!sql.contains("json_agg"), "{key}");
        }
        let sql = field("clients");
        assert!(sql.contains(r#""backend_type" AS "type""#));
        assert!(sql.contains("'client backend'"));
        assert!(sql.contains("pg_catalog.pg_backend_pid()"));
        let sql = field("databases");
        assert!(sql.contains(r#""datlocale" AS "locale""#));
        assert!(sql.contains(r#"pg_catalog.pg_database_size("oid") AS "sizeBytes""#));
        assert!(sql.contains(r#"WHERE "datallowconn""#));
        assert!(sql.ends_with("ORDER BY \"fact\".\"name\" ASC;\n"));
        let sql = field("tablespaces");
        assert!(sql.contains("NOT IN ('pg_default', 'pg_global')"));
        let sql = field("configuration");
        assert_eq!(sql.matches(" UNION ").count(), 3);
        assert!(!sql.contains("UNION ALL"));
        assert!(sql.contains(r#"pg_catalog.pg_read_file("path") AS "contents""#));
        for name in ["config_file", "hba_file", "ident_file"] {
            assert!(sql.contains(&format!("pg_catalog.current_setting('{name}')")));
        }
        assert!(
            field("settings")
                .contains(r#""name", "setting" AS "value", "unit", "source", "context""#)
        );
    }
}
