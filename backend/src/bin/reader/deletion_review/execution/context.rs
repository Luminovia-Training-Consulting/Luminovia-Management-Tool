//! Executor role validation and the typed execution context view.
use crate::commands::{path, setting_uuid, uid};
use sea_query::extension::postgres::PgBinOper;
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

fn one(schema: &'static str, table: &'static str, alias: &'static str) -> SelectStatement {
    Query::select()
        .expr(Expr::val(1))
        .from_as((schema, table), alias)
        .take()
}

fn privilege(function: &'static str, role: &str, relation: &'static str) -> Expr {
    Func::cust(function)
        .arg(role.to_owned())
        .arg(relation)
        .arg("SELECT")
        .into()
}

pub(super) fn check(reviewer: &str, worker: &str) -> String {
    let role = one("pg_catalog", "pg_roles", "r")
        .and_where(Expr::col(("r", "rolname")).eq(worker.to_owned()))
        .and_where(Expr::col(("r", "rolcanlogin")))
        .and_where(
            Expr::col(("r", "rolsuper"))
                .or(Expr::col(("r", "rolinherit")))
                .or(Expr::col(("r", "rolcreaterole")))
                .or(Expr::col(("r", "rolcreatedb")))
                .or(Expr::col(("r", "rolreplication")))
                .not(),
        )
        .and_where(
            Expr::exists(
                one("pg_catalog", "pg_auth_members", "m")
                    .and_where(
                        Expr::col(("m", "member"))
                            .equals(("r", "oid"))
                            .or(Expr::col(("m", "roleid")).equals(("r", "oid"))),
                    )
                    .take(),
            )
            .not(),
        )
        .and_where(
            Func::cust("pg_catalog.has_table_privilege")
                .arg(reviewer.to_owned())
                .arg("private.deletion_plans")
                .arg("INSERT")
                .eq(false),
        )
        .and_where(
            Func::cust("pg_catalog.has_column_privilege")
                .arg(reviewer.to_owned())
                .arg("private.deletion_plans")
                .arg("snapshot")
                .arg("INSERT")
                .into(),
        )
        .and_where(
            Func::cust("pg_catalog.has_column_privilege")
                .arg(Expr::col(("r", "oid")))
                .arg("private.deletion_plans")
                .arg("snapshot")
                .arg("INSERT")
                .eq(false),
        )
        .and_where(privilege(
            "pg_catalog.has_table_privilege",
            reviewer,
            "private.deletion_document_target",
        ))
        .and_where(privilege(
            "pg_catalog.has_table_privilege",
            reviewer,
            "private.deletion_visible_room",
        ))
        .and_where(
            Func::cust("pg_catalog.has_table_privilege")
                .arg(Expr::col(("r", "oid")))
                .arg("auth.users")
                .arg("DELETE")
                .eq(false),
        )
        .take();
    crate::trigger_verification::role_check(worker, Expr::exists(role))
}

pub(super) fn statement(worker: &str, accounts: bool) -> SelectStatement {
    let permissions = one("public", "role_permissions", "r")
        .join_as(
            JoinType::InnerJoin,
            ("public", "user_roles"),
            "u",
            Expr::col(("r", "role")).equals(("u", "role")),
        )
        .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
        .and_where(Expr::col(("u", "role")).is_in(["admin", "owner"]))
        .and_where(Expr::col(("r", "permission")).eq("users.manage"))
        .take();
    let plans = one("private", "deletion_plans", "plan")
        .and_where(Expr::col(("plan", "id")).equals(("o", "plan_id")))
        .and_where(Expr::col(("plan", "actor_id")).equals(("p", "id")))
        .and_where(Expr::col(("plan", "kind")).equals(("o", "kind")))
        .and_where(Expr::col(("plan", "target_id")).equals(("o", "target_id")))
        .and_where(
            Expr::col(("plan", "snapshot"))
                .binary(PgBinOper::GetJsonField, "scope")
                .equals(("o", "scope")),
        )
        .and_where(
            Expr::col(("plan", "snapshot"))
                .binary(PgBinOper::GetJsonField, "blockers")
                .eq(Expr::val("[]").cast_as("jsonb")),
        )
        .take();
    let kinds = [
        "course_run",
        "job",
        "organisation",
        "organisation_contact",
        "course_template",
        "personal_event",
        "availability",
        "global_event",
        "topic",
        "announcement",
        "course_session",
        "wiki_page",
        "forum_thread",
        "forum_post",
        "chat_room",
        "message",
        "resource_comment",
        "course_review",
        "contract",
        "invoice",
        "building_block",
        "saved_job_view",
        "document",
        "assignment",
    ];
    Query::select()
        .columns([("p", "id"), ("o", "kind")])
        .expr_as(Expr::col(("o", "target_id")), "target")
        .column(("o", "applied"))
        .expr_as(
            Expr::col(("o", "authorization_context")).binary(PgBinOper::CastJsonField, "room_id"),
            "room_id",
        )
        .column(("o", "scope"))
        .expr_as(Expr::exists(permissions), "admin")
        .from_as(("private", "deletion_operations"), "o")
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id"))
                .equals(("o", "actor_id"))
                .and(Expr::col(("p", "active"))),
        )
        .and_where(
            Expr::custom_keyword("SESSION_USER").eq(Expr::val(worker.to_owned()).cast_as("name")),
        )
        .and_where(Expr::custom_keyword("CURRENT_USER").eq(Expr::custom_keyword("SESSION_USER")))
        .and_where(Expr::col(("p", "id")).eq(uid()))
        .and_where(path().eq("/rpc/deletion_execution"))
        .and_where(Expr::col(("o", "id")).eq(setting_uuid("luminovia.removal_operation")))
        .and_where(
            Expr::col(("o", "kind")).is_in(kinds.into_iter().chain(accounts.then_some("account"))),
        )
        .and_where(
            Expr::col(("o", "status"))
                .is_in(["pending", "failed"])
                .and(Expr::exists(plans))
                .or(Expr::col(("o", "applied")).and(Expr::col(("o", "status")).eq("completed"))),
        )
        .and_where(Expr::exists(
            one("private", "installation_identity", "i")
                .and_where(Expr::col(("i", "singleton")))
                .and_where(Expr::col(("i", "edition")).eq("internal"))
                .take(),
        ))
        .and_where(Expr::exists(
            one("public", "user_roles", "u")
                .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
                .and_where(Expr::col(("u", "role")).is_in([
                    "admin",
                    "owner",
                    "management",
                    "lecturer",
                    "senior_lecturer",
                    "client",
                ]))
                .take(),
        ))
        .take()
}

#[test]
fn account_kind_is_an_explicit_executor_supplement() {
    let standard = statement("removal_login", false).to_string(sea_query::PostgresQueryBuilder);
    let accounts = statement("removal_login", true).to_string(sea_query::PostgresQueryBuilder);
    assert!(!standard.contains("'account'"));
    assert!(accounts.contains("'account'"));
    for condition in [
        "CURRENT_USER = SESSION_USER",
        "luminovia.removal_operation",
        "blockers",
        "'completed'",
    ] {
        assert!(standard.contains(condition), "{standard}");
    }
}
