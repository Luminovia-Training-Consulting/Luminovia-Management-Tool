//! Input-free schedule and identity-scope projections for fenced maintenance.
use sea_query::{Expr, ExprTrait, Func, JoinType, PostgresQueryBuilder, Query, SelectStatement};

const IDENTITY_CONTEXT: &str = concat!(
    "SET LOCAL SESSION AUTHORIZATION :\"identity_login\";\n",
    "SET LOCAL luminovia.identity_op='creation';\n",
    "SET LOCAL luminovia.identity_installation=:'installation';\n",
);

const PROFILE_WRITES: &[(&str, &str)] = &[
    ("private.identity_initial_profile", "id"),
    ("private.identity_initial_profile", "luminovia_user_id"),
    ("private.identity_initial_delivery", "user_id"),
    ("private.identity_initial_delivery", "time_zone"),
    ("private.identity_initial_inbox", "user_id"),
    ("private.identity_password_gate", "user_id"),
];

fn projection(
    marker: &'static str,
    table: (&'static str, &'static str),
    columns: &[&'static str],
) -> SelectStatement {
    Query::select()
        .expr(Expr::val(marker))
        .columns(columns.iter().copied())
        .from(table)
        .take()
}

fn trigger(
    marker: &'static str,
    relation: &'static str,
    name: &'static str,
    columns: &[&'static str],
) -> SelectStatement {
    projection(marker, ("pg_catalog", "pg_trigger"), columns)
        .and_where(Expr::col("tgrelid").eq(Expr::val(relation).cast_as("regclass")))
        .and_where(Expr::col("tgname").eq(name))
        .and_where(Expr::col("tgisinternal").not())
        .take()
}

fn attribute(
    marker: &'static str,
    relation: &'static str,
    name: &'static str,
    value: Expr,
) -> SelectStatement {
    projection(marker, ("pg_catalog", "pg_attribute"), &["attname"])
        .expr(value)
        .and_where(Expr::col("attrelid").eq(Expr::val(relation).cast_as("regclass")))
        .and_where(Expr::col("attname").eq(name))
        .and_where(Expr::col("attisdropped").not())
        .take()
}

fn password_fence() -> SelectStatement {
    let source = Func::cust("pg_catalog.pg_get_functiondef").arg(Expr::col(("t", "tgfoid")));
    Query::select()
        .expr(Expr::val("password-fence-source"))
        .columns([("t", "tgenabled"), ("n", "nspname"), ("p", "proname")])
        .expr(
            Func::cust("pg_catalog.encode")
                .arg(Func::cust("pg_catalog.convert_to").arg(source).arg("UTF8"))
                .arg("hex"),
        )
        .expr(Func::cust("pg_catalog.pg_get_triggerdef").arg(Expr::col(("t", "oid"))))
        .from_as(("pg_catalog", "pg_trigger"), "t")
        .join_as(
            JoinType::InnerJoin,
            ("pg_catalog", "pg_proc"),
            "p",
            Expr::col(("p", "oid")).equals(("t", "tgfoid")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("pg_catalog", "pg_namespace"),
            "n",
            Expr::col(("n", "oid")).equals(("p", "pronamespace")),
        )
        .and_where(Expr::col(("t", "tgrelid")).eq(Expr::val("auth.users").cast_as("regclass")))
        .and_where(Expr::col(("t", "tgisinternal")).not())
        .and_where(Expr::col(("t", "tgname")).eq("portal_z_password_setup_after_auth_change"))
        .take()
}

fn profile_writer() -> SelectStatement {
    let mut query = Query::select();
    query.expr(Expr::val("profile-writer"));
    for &(table, column) in PROFILE_WRITES {
        query.expr(
            Func::cust("pg_catalog.has_column_privilege")
                .arg(table)
                .arg(column)
                .arg("INSERT"),
        );
    }
    query
}

pub(super) fn render() -> String {
    let before_identity = [
        projection(
            "identity",
            ("private", "installation_identity"),
            &["installation_id", "edition"],
        )
        .and_where(Expr::col("singleton"))
        .take(),
        projection(
            "maintenance",
            ("maintenance", "schedule"),
            &["job", "enabled"],
        ),
        projection(
            "publication",
            ("portal_publication", "schedule"),
            &["family", "enabled"],
        ),
        projection(
            "alerts",
            ("portal_alerts", "schedule"),
            &["singleton", "enabled"],
        ),
        projection(
            "auth-events",
            ("portal_auth_events", "schedule"),
            &["installation_id", "enabled"],
        )
        .and_where(Expr::col("singleton"))
        .take(),
        trigger(
            "trigger",
            "auth.audit_log_entries",
            "capture_auth_account_activity",
            &["tgname", "tgenabled"],
        ),
        attribute(
            "contract-facts",
            "portal_publication.contract_facts",
            "user_id",
            Expr::col("atttypid").cast_as("regtype"),
        ),
        attribute(
            "offer",
            "portal_publication.offer",
            "creation_origin",
            Expr::val("present"),
        ),
        projection("legacy-retention", ("maintenance", "legacy"), &[]),
        projection("legacy-publication", ("portal_publication", "legacy"), &[]),
        projection("legacy-alerts", ("portal_alerts", "legacy"), &[]),
        trigger(
            "legacy-signup",
            "auth.users",
            "portal_profile_after_signup",
            &[],
        ),
        projection("legacy-signup-function", ("pg_catalog", "pg_proc"), &[])
            .and_where(Expr::col("pronamespace").eq(Expr::val("private").cast_as("regnamespace")))
            .and_where(Expr::col("proname").eq("on_auth_user_created"))
            .take(),
        password_fence(),
    ];
    let mut output = String::new();
    let append = |output: &mut String, query: SelectStatement| {
        output.push_str(&query.to_string(PostgresQueryBuilder));
        output.push_str(";\n");
    };
    for query in before_identity {
        append(&mut output, query);
    }
    output.push_str(IDENTITY_CONTEXT);
    append(
        &mut output,
        projection(
            "identity-scope",
            ("private", "identity_scope"),
            &["installation_id", "edition", "provision_profiles"],
        ),
    );
    append(&mut output, profile_writer());
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schedule_batch_matches_controller_pin() {
        use sha2::{Digest, Sha256};
        let controller =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/bin/updater/config.rs");
        let text = std::fs::read_to_string(controller).unwrap();
        let digest = luminovia_backend::hex::encode_lower(&Sha256::digest(render()));
        let grant = format!("    \"{digest}\";");
        assert!(text.contains("pub(crate) const SCHEDULE_QUERY_SHA256: &str ="));
        assert_eq!(text.lines().filter(|line| *line == grant).count(), 1);
    }

    #[test]
    fn schedule_facts_have_fixed_read_only_projections_and_identity_context() {
        let sql = render();
        let (before, after) = sql.split_once(IDENTITY_CONTEXT).unwrap();
        assert_eq!(before.lines().count(), 14);
        assert!(
            before
                .lines()
                .all(|line| line.starts_with("SELECT ") && line.ends_with(';'))
        );
        assert_eq!(after.lines().count(), 2);
        assert!(after.starts_with(r#"SELECT 'identity-scope', "installation_id", "edition", "provision_profiles" FROM "private"."identity_scope";"#));
        assert!(sql.contains(
            r#"pg_catalog.encode(pg_catalog.convert_to(pg_catalog.pg_get_functiondef("t"."tgfoid"), 'UTF8'), 'hex')"#
        ));
        assert!(sql.contains("SELECT 'password-fence-source'"));
        assert!(!sql.contains("sha256("));
        assert!(sql.ends_with(";\n"));
        assert_eq!(render(), sql);
    }

    #[test]
    fn writer_probe_checks_only_the_required_insert_columns() {
        let row = profile_writer().to_string(PostgresQueryBuilder);
        assert_eq!(
            row,
            "SELECT 'profile-writer', pg_catalog.has_column_privilege('private.identity_initial_profile', 'id', 'INSERT'), pg_catalog.has_column_privilege('private.identity_initial_profile', 'luminovia_user_id', 'INSERT'), pg_catalog.has_column_privilege('private.identity_initial_delivery', 'user_id', 'INSERT'), pg_catalog.has_column_privilege('private.identity_initial_delivery', 'time_zone', 'INSERT'), pg_catalog.has_column_privilege('private.identity_initial_inbox', 'user_id', 'INSERT'), pg_catalog.has_column_privilege('private.identity_password_gate', 'user_id', 'INSERT')"
        );
    }
}
