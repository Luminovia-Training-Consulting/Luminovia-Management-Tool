use sea_query::{Expr, ExprTrait, Func, JoinType::InnerJoin, Query, SelectStatement};

const LEGACY_FUNCTION_SHA256: &str =
    "8c14cfd6e2a15a2e8f4ca0f5e4c3bf696284b53c990f30b3e9b483297cbea541";

use crate::maintenance::scheduler;

/// A helper login is admitted only if it cannot inherit privileges, create
/// objects, or mutate the auth and private relation families directly.
pub(super) fn restricted_role() -> Expr {
    let schema_creation = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("pg_catalog", "pg_namespace"), "n")
            .and_where(Expr::col(("n", "nspname")).is_in([
                "private",
                "auth",
                "public",
                "portal_auth_events",
            ]))
            .and_where(
                Func::cust("pg_catalog.has_schema_privilege")
                    .arg(Expr::col(("r", "oid")))
                    .arg(Expr::col(("n", "oid")))
                    .arg("CREATE")
                    .into(),
            )
            .take(),
    );
    let table_mutation = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("pg_catalog", "pg_class"), "c")
            .join_as(
                InnerJoin,
                ("pg_catalog", "pg_namespace"),
                "n",
                Expr::col(("n", "oid")).eq(Expr::col(("c", "relnamespace"))),
            )
            .and_where(Expr::col(("n", "nspname")).is_in(["auth", "private", "portal_auth_events"]))
            .and_where(Expr::col(("c", "relkind")).is_in(["r", "p"]))
            .and_where(
                Expr::col(("r", "oid"))
                    .eq(Expr::col(("c", "relowner")))
                    .or(Func::cust("pg_catalog.has_any_column_privilege")
                        .arg(Expr::col(("r", "oid")))
                        .arg(Expr::col(("c", "oid")))
                        .arg("SELECT,INSERT,UPDATE,REFERENCES"))
                    .or(Func::cust("pg_catalog.has_table_privilege")
                        .arg(Expr::col(("r", "oid")))
                        .arg(Expr::col(("c", "oid")))
                        .arg("DELETE,TRUNCATE,TRIGGER")),
            )
            .take(),
    );
    scheduler::restricted_role()
        .and(Expr::not(schema_creation))
        .and(Expr::not(table_mutation))
}

pub(super) fn trigger_match() -> Expr {
    let function_oid = Expr::val("private.capture_auth_account_activity()").cast_as("regprocedure");
    let function_def = Func::cust("pg_catalog.pg_get_functiondef").arg(Expr::col(("t", "tgfoid")));
    let fingerprint = Func::cust("pg_catalog.encode")
        .arg(
            Func::cust("pg_catalog.sha256").arg(
                Func::cust("pg_catalog.convert_to")
                    .arg(function_def)
                    .arg("UTF8"),
            ),
        )
        .arg("hex");
    (Expr::col(("t", "tgrelid")).eq(Expr::val("auth.audit_log_entries").cast_as("regclass")))
        .and(Expr::col(("t", "tgname")).eq("capture_auth_account_activity"))
        .and(Expr::col(("t", "tgisinternal")).eq(false))
        .and(Expr::col(("t", "tgfoid")).eq(function_oid))
        .and(Func::cust("pg_catalog.pg_get_triggerdef").arg(Expr::col(("t", "oid"))).eq(
            "CREATE TRIGGER capture_auth_account_activity AFTER INSERT ON auth.audit_log_entries FOR EACH ROW EXECUTE FUNCTION private.capture_auth_account_activity()"))
        .and(fingerprint.eq(LEGACY_FUNCTION_SHA256))
}

fn trigger_attestation() -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("pg_catalog", "pg_trigger"), "t")
            .and_where(trigger_match())
            .and_where(Expr::col(("t", "tgenabled")).eq("D"))
            .take(),
    )
}

pub(super) fn no_legacy_clear() -> Expr {
    let clear_exec = |grantee: &'static str| {
        Func::cust("pg_catalog.has_function_privilege")
            .arg(grantee)
            .arg(Expr::col(("p", "oid")))
            .arg("EXECUTE")
    };
    Expr::not(Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("pg_catalog", "pg_proc"), "p")
            .join_as(
                InnerJoin,
                ("pg_catalog", "pg_namespace"),
                "n",
                Expr::col(("n", "oid")).eq(Expr::col(("p", "pronamespace"))),
            )
            .and_where(Expr::col(("n", "nspname")).is_in(["public", "private"]))
            .and_where(Expr::col(("p", "proname")).eq("clear_administration_activity"))
            .and_where(
                clear_exec("anon")
                    .or(clear_exec("authenticated"))
                    .or(clear_exec("service_role")),
            )
            .take(),
    ))
}

pub(super) fn identity() -> SelectStatement {
    let role = scheduler::login(super::LOGIN)
        .and(scheduler::setting("role").eq("none"))
        .and(scheduler::setting("session_replication_role").eq("origin"));
    let role_ok = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("pg_catalog", "pg_roles"), "r")
            .and_where(Expr::col(("r", "rolname")).eq(Expr::custom_keyword("SESSION_USER")))
            .and_where(restricted_role())
            .take(),
    );
    let installation = scheduler::parameter("luminovia.auth_event_installation", "uuid");
    Query::select()
        .expr_as(
            role.and(role_ok)
                .and(trigger_attestation())
                .and(no_legacy_clear())
                .and(Expr::col(("s", "enabled"))),
            "ready",
        )
        .from_as(("portal_auth_events", "schedule"), "s")
        .join_as(
            InnerJoin,
            ("private", "installation_identity"),
            "i",
            Expr::col(("i", "installation_id")).eq(Expr::col(("s", "installation_id"))),
        )
        .and_where(Expr::col(("i", "singleton")))
        .and_where(Expr::col(("s", "singleton")))
        .and_where(Expr::col(("i", "installation_id")).eq(installation))
        .take()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn identity_keeps_catalogue_trigger_and_clear_fences() {
        let sql = identity().to_string(PostgresQueryBuilder);
        assert!(sql.contains("pg_trigger"));
        assert!(sql.contains("pg_get_triggerdef"));
        assert!(sql.contains("capture_auth_account_activity"));
        assert!(sql.contains("clear_administration_activity"));
        assert!(sql.contains("pg_auth_members"));
        assert!(sql.contains("auth_event_installation"));
    }
}
