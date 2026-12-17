use crate::commands::{setting, setting_uuid, uid};
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

fn col(table: &'static str, field: &'static str) -> Expr {
    Expr::col((table, field))
}

pub(super) fn statement(login: &str) -> SelectStatement {
    let internal = Query::select()
        .expr(1)
        .from(("private", "installation_identity"))
        .and_where(Expr::col("singleton"))
        .and_where(Expr::col("edition").eq("internal"))
        .take();
    let admin = Query::select()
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
        .and_where(col("u", "role").is_in(["owner", "admin"]))
        .and_where(col("r", "permission").eq("users.manage"))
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
        .and_where(col("o", "kind").eq("assignment"))
        .and_where(col("o", "authority").eq("admin"))
        .and_where(col("o", "organisation_id").is_null())
        .and_where(col("o", "authorization_context").eq(Expr::val("{}").cast_as("jsonb")))
        .and_where(col("o", "applied").not())
        .and_where(col("o", "status").is_in(["pending", "failed"]))
        .and_where(Expr::exists(internal))
        .and_where(Expr::exists(admin))
        .take()
}

#[test]
fn gate_requires_both_operation_settings_and_the_direct_session() {
    let sql = statement("removal_login").to_string(sea_query::PostgresQueryBuilder);
    for marker in [
        "CURRENT_USER = SESSION_USER",
        "private.deletion_permit",
        "private.deletion_operation",
        "luminovia.removal_operation",
        "session_replication_role",
        "users.manage",
    ] {
        assert!(sql.contains(marker), "{sql}");
    }
}
