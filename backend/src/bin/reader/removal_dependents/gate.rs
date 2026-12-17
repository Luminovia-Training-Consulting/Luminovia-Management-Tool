use crate::commands::{setting, setting_uuid, uid};
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

fn col(table: &'static str, field: &'static str) -> Expr {
    Expr::col((table, field))
}

fn role(user: &'static str, roles: &[&'static str]) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "user_roles"), "u")
            .and_where(col("u", "user_id").equals(("o", user)))
            .and_where(col("u", "role").is_in(roles.iter().copied()))
            .take(),
    )
}

pub(super) fn statement(login: &str) -> SelectStatement {
    let internal = Query::select()
        .expr(1)
        .from(("private", "installation_identity"))
        .and_where(Expr::col("singleton"))
        .and_where(Expr::col("edition").eq("internal"))
        .take();
    let authority = Query::select()
        .expr(1)
        .from_as(("public", "profiles"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "user_roles"),
            "u",
            col("u", "user_id").equals(("a", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "role_permissions"),
            "r",
            col("r", "role").equals(("u", "role")),
        )
        .and_where(col("a", "id").equals(("o", "actor_id")))
        .and_where(col("a", "active"))
        .and_where(col("r", "permission").eq("users.roles.manage"))
        .take();
    Query::select()
        .columns([("o", "id"), ("o", "target_id")])
        .expr_as(col("p", "id"), "permit_id")
        .from_as(("private", "deletion_operations"), "o")
        .join_as(
            JoinType::InnerJoin,
            ("private", "deletion_permits"),
            "p",
            col("p", "operation_id")
                .equals(("o", "id"))
                .and(col("p", "actor_id").equals(("o", "actor_id"))),
        )
        .and_where(
            Expr::custom_keyword("SESSION_USER").eq(Expr::val(login.to_owned()).cast_as("name")),
        )
        .and_where(Expr::custom_keyword("CURRENT_USER").eq(Expr::custom_keyword("SESSION_USER")))
        .and_where(
            Func::cust("pg_catalog.current_setting")
                .arg("role")
                .eq("none"),
        )
        .and_where(
            Func::cust("pg_catalog.current_setting")
                .arg("session_replication_role")
                .eq("origin"),
        )
        .and_where(setting("request.path").eq("/rpc/deletion_execution"))
        .and_where(col("p", "id").eq(setting_uuid("private.deletion_permit")))
        .and_where(col("p", "expires_at").gt(Func::cust("pg_catalog.clock_timestamp")))
        .and_where(col("o", "actor_id").eq(uid()))
        .and_where(col("o", "id").eq(setting_uuid("private.deletion_operation")))
        .and_where(col("o", "id").eq(setting_uuid("luminovia.removal_operation")))
        .and_where(col("o", "kind").eq("account"))
        .and_where(col("o", "authority").eq("admin"))
        .and_where(col("o", "organisation_id").is_null())
        .and_where(col("o", "authorization_context").eq(Expr::val("{}").cast_as("jsonb")))
        .and_where(col("o", "applied").not())
        .and_where(col("o", "status").is_in(["pending", "failed"]))
        .and_where(Expr::exists(internal))
        .and_where(col("o", "target_id").ne(col("o", "actor_id")))
        .and_where(col("o", "target_rank").between(0, 3))
        .and_where(Expr::exists(authority))
        .and_where(
            role("actor_id", &["admin"])
                .or(col("o", "target_rank")
                    .lt(2)
                    .and(role("actor_id", &["management"]))
                    .and(role("target_id", &["admin", "management"]).not()))
                .or(col("o", "target_rank")
                    .eq(0)
                    .and(role(
                        "actor_id",
                        &[
                            "senior_lecturer",
                            "lecturer",
                            "client",
                            "participant",
                            "guest",
                        ],
                    ))
                    .and(
                        role(
                            "target_id",
                            &[
                                "admin",
                                "management",
                                "senior_lecturer",
                                "lecturer",
                                "client",
                                "participant",
                                "guest",
                            ],
                        )
                        .not(),
                    )),
        )
        .take()
}

#[test]
fn gate_preserves_separate_permission_and_rank_checks() {
    let sql = statement("dependent_login").to_string(sea_query::PostgresQueryBuilder);
    assert!(sql.contains("users.roles.manage"), "{sql}");
    assert!(sql.contains("BETWEEN 0 AND 3"), "{sql}");
    assert!(sql.contains("CURRENT_USER = SESSION_USER"), "{sql}");
}
