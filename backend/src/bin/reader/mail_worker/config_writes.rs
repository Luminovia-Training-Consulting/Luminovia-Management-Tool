use sea_query::extension::postgres::PgExpr;
use sea_query::{Expr, ExprTrait, Query, SelectStatement};

fn exists(query: SelectStatement) -> Expr {
    Expr::exists(query)
}

pub(super) fn statements() -> Vec<(&'static str, SelectStatement, &'static str)> {
    let claim_scope = Query::select()
        .expr(Expr::val(1))
        .from(("private", "relay_scope"))
        .and_where(Expr::col("operation").eq("claim"))
        .take();
    let target_scope = Query::select()
        .column("target")
        .from(("private", "relay_scope"))
        .and_where(Expr::col("operation").is_in(["claim", "complete"]))
        .take();
    let test_requesters = Query::select()
        .column("requested_by")
        .from(("private", "relay_test"))
        .take();
    let audit_rows = Query::select()
        .columns(["requested_by", "settings_version"])
        .expr(Expr::col("protocol").concatenate("_tested"))
        .from(("private", "relay_test"))
        .and_where(Expr::col("status").is_in(["failed", "succeeded"]))
        .take();
    let activity_scope = Query::select()
        .expr(Expr::val(1))
        .from(("private", "relay_scope"))
        .and_where(Expr::col("operation").eq("activity"))
        .take();

    vec![
        (
            "installation",
            Query::select()
                .column("singleton")
                .from(("private", "installation_identity"))
                .and_where(Expr::col("singleton"))
                .and_where(exists(claim_scope))
                .take(),
            "select,update(singleton)",
        ),
        (
            "test",
            Query::select()
                .columns([
                    "id",
                    "protocol",
                    "requested_by",
                    "status",
                    "settings_version",
                    "expires_at",
                    "finished_at",
                    "error_code",
                ])
                .from(("private", "mail_connection_tests"))
                .and_where(Expr::col("id").in_subquery(target_scope))
                .take(),
            "select,update(status,error_code,finished_at)",
        ),
        (
            "profile",
            Query::select()
                .column("id")
                .from(("public", "profiles"))
                .and_where(Expr::col("active"))
                .and_where(Expr::col("id").in_subquery(test_requesters.clone()))
                .take(),
            "select,update(id)",
        ),
        (
            "roles",
            Query::select()
                .columns(["role", "user_id"])
                .from(("public", "user_roles"))
                .and_where(Expr::col("user_id").in_subquery(test_requesters))
                .take(),
            "select,update(user_id)",
        ),
        (
            "audit",
            Query::select()
                .columns(["actor_id", "settings_version", "action", "details"])
                .from(("private", "mail_configuration_audit"))
                .and_where(
                    Expr::tuple([
                        Expr::col("actor_id"),
                        Expr::col("settings_version"),
                        Expr::col("action"),
                    ])
                    .in_subquery(audit_rows),
                )
                .take(),
            "insert",
        ),
        (
            "activity",
            Query::select()
                .columns(["id", "action", "created_at"])
                .from(("private", "administration_activity"))
                .and_where(exists(activity_scope))
                .and_where(Expr::col("action").is_in([
                    "mail.auth.accepted",
                    "mail.auth.failed",
                    "mail.auth.uncertain",
                ]))
                .take(),
            "insert",
        ),
    ]
}
