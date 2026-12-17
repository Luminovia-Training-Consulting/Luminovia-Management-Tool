//! Typed privileged activity actor facts.
use crate::reader_scope::grant;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

fn one(schema: &'static str, table: &'static str, alias: &'static str) -> SelectStatement {
    Query::select()
        .expr(Expr::val(1))
        .from_as((schema, table), alias)
        .take()
}

fn roles(roles: &[&'static str]) -> Expr {
    Expr::exists(
        one("private", "reader_roles", "r")
            .and_where(Expr::col(("r", "role")).is_in(roles.iter().copied()))
            .take(),
    )
}

fn administrator_permission(permission: &'static str) -> Expr {
    Expr::exists(
        one("public", "role_permissions", "r")
            .and_where(Expr::col(("r", "role")).eq("admin"))
            .and_where(Expr::col(("r", "permission")).eq(permission))
            .take(),
    )
}

pub(super) fn oversight_actor() -> SelectStatement {
    let can_clear = grant("audit.clear")
        .and(roles(&["owner", "admin"]))
        .and(Expr::col(("a", "writable")));
    let mail_access = grant("mail.settings.manage").and(
        Expr::col(("a", "edition"))
            .eq("internal")
            .or(roles(&["admin"])
                .and(administrator_permission("courses.manage"))
                .and(administrator_permission("mail.settings.manage"))),
    );
    let external = Expr::exists(
        one("auth", "users", "u")
            .and_where(Expr::col(("u", "id")).equals(("a", "id")))
            .and_where(Expr::col(("u", "email_confirmed_at")).is_not_null())
            .take(),
    )
    .and(Expr::exists(
        one("private", "reader_roles", "r")
            .join_as(
                JoinType::InnerJoin,
                ("public", "role_permissions"),
                "p",
                Expr::col(("p", "role")).equals(("r", "role")),
            )
            .and_where(Expr::col(("r", "role")).is_in(["admin", "management"]))
            .and_where(Expr::col(("p", "permission")).eq("courses.manage"))
            .take(),
    ));
    Query::select()
        .columns([("a", "id"), ("a", "edition"), ("a", "writable")])
        .expr_as(grant("audit.read"), "legacy")
        .expr_as(grant("audit.activity.read"), "activity")
        .expr_as(can_clear, "can_clear")
        .expr_as(grant("finance.manage"), "finance")
        .expr_as(grant("finance.gross.read"), "gross")
        .expr_as(grant("users.manage"), "users")
        .expr_as(grant("users.roles.manage"), "roles")
        .expr_as(roles(&["admin"]), "admin")
        .expr_as(roles(&["management"]), "management")
        .expr_as(mail_access, "mail")
        .from_as(("private", "paths_actor"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("private", "reader_identity"),
            "i",
            Expr::col(("i", "id"))
                .equals(("a", "id"))
                .and(Expr::col(("i", "operational"))),
        )
        .and_where(Expr::col(("a", "edition")).eq("internal").or(external))
        .take()
}

#[test]
fn oversight_actor_keeps_permission_and_external_license_role_requirements() {
    use sea_query::PostgresQueryBuilder;
    let sql = oversight_actor().to_string(PostgresQueryBuilder);
    for permission in [
        "audit.read",
        "audit.activity.read",
        "audit.clear",
        "finance.manage",
        "finance.gross.read",
        "users.manage",
        "users.roles.manage",
        "mail.settings.manage",
        "courses.manage",
    ] {
        assert!(sql.contains(permission), "missing permission {permission}");
    }
    assert!(sql.contains("email_confirmed_at"));
    assert!(sql.contains("paths_actor") && sql.contains("reader_identity"));
    assert!(sql.contains("writable") && sql.contains("can_clear"));
}
