//! Input-free catalog checks for the optional Supabase bootstrap services.
//! Report presence only. Catalog names and source text never leave PostgreSQL.
use sea_query::{Expr, ExprTrait, Func, JoinType, PostgresQueryBuilder, Query, SelectStatement};

const WEBHOOK_SCHEMAS: &[&str] = &["net", "supabase_functions"];
const OPTIONAL_SCHEMAS: &[&str] = &["net", "supabase_functions", "_analytics", "_supavisor"];
const WEBHOOK_REFERENCE: &str = r#"(^|[^[:alnum:]_$])(?:"?net"?[[:space:]]*[.][[:space:]]*"?http[[:alnum:]_]*|"?supabase_functions"?[[:space:]]*[.])"#;
const BODY_REFERENCE: &str = r#"(^|[^[:alnum:]_$])(?:"?net"?[[:space:]]*[.][[:space:]]*"?http[[:alnum:]_]*|"?supabase_functions"?[[:space:]]*[.]|"?_analytics"?[[:space:]]*[.]|"?_supavisor"?[[:space:]]*[.])"#;

pub(super) fn catalog(table: &'static str, alias: &'static str) -> SelectStatement {
    Query::select()
        .expr(Expr::val(1))
        .from_as(("pg_catalog", table), alias)
        .take()
}

fn exists(query: SelectStatement) -> Expr {
    Expr::exists(query)
}

pub(super) fn scalar(value: Expr) -> String {
    let mut statement = Query::select()
        .expr(value.cast_as("text"))
        .to_string(PostgresQueryBuilder);
    statement.push_str(";\n");
    statement
}

fn schemas(names: &[&str]) -> Expr {
    exists(
        catalog("pg_namespace", "n")
            .and_where(Expr::col(("n", "nspname")).is_in(names.iter().copied()))
            .take(),
    )
}

fn routine_join(query: &mut SelectStatement, trigger_field: &'static str) {
    query
        .join_as(
            JoinType::InnerJoin,
            ("pg_catalog", "pg_proc"),
            "p",
            Expr::col(("p", "oid")).equals(("t", trigger_field)),
        )
        .join_as(
            JoinType::InnerJoin,
            ("pg_catalog", "pg_namespace"),
            "n",
            Expr::col(("n", "oid")).equals(("p", "pronamespace")),
        );
}

fn body_reference(pattern: &'static str) -> Expr {
    Expr::from(
        Func::cust("pg_catalog.regexp_match")
            .arg(Expr::col(("p", "prosrc")))
            .arg(pattern)
            .arg("i"),
    )
    .is_not_null()
}

fn webhook_triggers() -> Expr {
    let webhook_routine = || {
        Expr::col(("n", "nspname"))
            .is_in(WEBHOOK_SCHEMAS.iter().copied())
            .or(body_reference(WEBHOOK_REFERENCE))
    };
    let mut triggers = catalog("pg_trigger", "t");
    routine_join(&mut triggers, "tgfoid");
    triggers.and_where(webhook_routine());

    let mut events = catalog("pg_event_trigger", "t");
    routine_join(&mut events, "evtfoid");
    events.and_where(webhook_routine().or(Expr::col(("t", "evtname")).eq("issue_pg_net_access")));

    exists(triggers).or(exists(events))
}

fn routine_references() -> Expr {
    exists(
        catalog("pg_proc", "p")
            .join_as(
                JoinType::InnerJoin,
                ("pg_catalog", "pg_namespace"),
                "n",
                Expr::col(("n", "oid")).equals(("p", "pronamespace")),
            )
            .and_where(Expr::col(("n", "nspname")).is_not_in([
                "pg_catalog",
                "information_schema",
                "pg_toast",
            ]))
            .and_where(body_reference(BODY_REFERENCE))
            .take(),
    )
}

fn dependencies(
    catalog_name: &'static str,
    qualified: &'static str,
    namespace: Option<&'static str>,
) -> Expr {
    let mut query = catalog("pg_depend", "d");
    query
        .join_as(
            JoinType::InnerJoin,
            ("pg_catalog", catalog_name),
            "o",
            Expr::col(("o", "oid")).equals(("d", "refobjid")),
        )
        .and_where(Expr::col(("d", "refclassid")).eq(Expr::val(qualified).cast_as("regclass")));
    let object = if let Some(column) = namespace {
        query.join_as(
            JoinType::InnerJoin,
            ("pg_catalog", "pg_namespace"),
            "n",
            Expr::col(("n", "oid")).equals(("o", column)),
        );
        "n"
    } else {
        "o"
    };
    query.and_where(Expr::col((object, "nspname")).is_in(OPTIONAL_SCHEMAS.iter().copied()));
    exists(query)
}

pub(crate) fn probes() -> Vec<(&'static str, String)> {
    [
        ("analytics_schema", schemas(&["_analytics"])),
        ("supavisor_schema", schemas(&["_supavisor"])),
        (
            "pg_net_extension",
            exists(
                catalog("pg_extension", "e")
                    .and_where(Expr::col(("e", "extname")).eq("pg_net"))
                    .take(),
            ),
        ),
        ("webhook_schemas", schemas(WEBHOOK_SCHEMAS)),
        ("webhook_triggers", webhook_triggers()),
        ("optional_routine_references", routine_references()),
        (
            "optional_catalog_dependencies",
            dependencies("pg_namespace", "pg_catalog.pg_namespace", None)
                .or(dependencies(
                    "pg_proc",
                    "pg_catalog.pg_proc",
                    Some("pronamespace"),
                ))
                .or(dependencies(
                    "pg_class",
                    "pg_catalog.pg_class",
                    Some("relnamespace"),
                )),
        ),
    ]
    .into_iter()
    .map(|(key, value)| (key, scalar(value)))
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn optional_services_probes_report_only_scalar_presence() {
        let probes: BTreeMap<_, _> = probes().into_iter().collect();
        assert_eq!(probes.len(), 7);
        for (key, query) in &probes {
            assert!(key.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
            assert!(query.starts_with("SELECT "));
            assert!(query.contains("EXISTS"));
            assert!(query.ends_with(" AS text);\n"));
        }
        assert!(probes["analytics_schema"].contains("'_analytics'"));
        assert!(probes["supavisor_schema"].contains("'_supavisor'"));
        assert!(probes["pg_net_extension"].contains("'pg_net'"));
        for schema in WEBHOOK_SCHEMAS {
            assert!(probes["webhook_schemas"].contains(schema));
        }
        assert!(probes["webhook_triggers"].contains("pg_event_trigger"));
        assert!(probes["optional_routine_references"].contains("pg_catalog.regexp_match"));
        assert!(probes["optional_catalog_dependencies"].contains("pg_depend"));
    }
}
