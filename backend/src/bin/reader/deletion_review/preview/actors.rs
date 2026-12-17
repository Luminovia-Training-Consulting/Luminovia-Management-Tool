//! Typed preview actor scopes shared by deletion review projections.
use crate::commands::{path, setting, setting_uuid, uid};
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

fn one(schema: &'static str, table: &'static str, alias: &'static str) -> SelectStatement {
    Query::select()
        .expr(Expr::val(1))
        .from_as((schema, table), alias)
        .take()
}

fn internal_installation() -> Expr {
    Expr::exists(
        one("private", "installation_identity", "i")
            .and_where(Expr::col(("i", "singleton")))
            .and_where(Expr::col(("i", "edition")).eq("internal"))
            .take(),
    )
}

fn caller(login: &str) -> Expr {
    Expr::custom_keyword("SESSION_USER")
        .eq(Expr::val(login.to_owned()).cast_as("name"))
        .and(Expr::custom_keyword("CURRENT_USER").eq(Expr::custom_keyword("SESSION_USER")))
}

fn admin(id: Expr) -> Expr {
    Expr::exists(
        one("public", "user_roles", "u")
            .join_as(
                JoinType::InnerJoin,
                ("public", "role_permissions"),
                "r",
                Expr::col(("r", "role")).equals(("u", "role")),
            )
            .and_where(Expr::col(("u", "user_id")).eq(id))
            .and_where(Expr::col(("u", "role")).is_in(["admin", "owner"]))
            .and_where(Expr::col(("r", "permission")).eq("users.manage"))
            .take(),
    )
}

pub(super) fn review_actor(login: &str) -> SelectStatement {
    Query::select()
        .column(("p", "id"))
        .expr_as(setting_uuid("luminovia.review_id"), "target")
        .expr_as(setting("luminovia.review_kind"), "kind")
        .expr_as(admin(Expr::col(("p", "id"))), "admin")
        .from_as(("public", "profiles"), "p")
        .and_where(Expr::col(("p", "active")))
        .and_where(Expr::col(("p", "id")).eq(uid()))
        .and_where(caller(login))
        .and_where(path().is_in(["/rpc/deletion_preview", "/rpc/deletion_confirm"]))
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
        .and_where(internal_installation())
        .take()
}

pub(super) fn other_actor(login: &str) -> SelectStatement {
    Query::select()
        .column(("p", "id"))
        .expr_as(setting_uuid("luminovia.deletion_review_target"), "target")
        .expr_as(setting("luminovia.deletion_review_kind"), "kind")
        .from_as(("public", "profiles"), "p")
        .and_where(Expr::col(("p", "active")))
        .and_where(Expr::col(("p", "id")).eq(uid()))
        .and_where(caller(login))
        .and_where(path().is_in(["/rpc/deletion_preview", "/rpc/deletion_confirm"]))
        .and_where(internal_installation())
        .take()
}

#[test]
fn actor_scopes_keep_their_distinct_role_and_pin_gates() {
    use sea_query::PostgresQueryBuilder;
    let review = review_actor("review_fixture").to_string(PostgresQueryBuilder);
    let other = other_actor("review_fixture").to_string(PostgresQueryBuilder);
    assert!(review.contains("luminovia.review_id"));
    assert!(review.contains("luminovia.review_kind"));
    assert!(review.contains("users.manage"));
    assert!(review.contains("senior_lecturer"));
    assert!(review.contains("/rpc/deletion_preview"));
    assert!(review.contains("installation_identity"));
    assert!(other.contains("luminovia.deletion_review_target"));
    assert!(other.contains("luminovia.deletion_review_kind"));
    assert!(!other.contains("users.manage"));
    assert!(other.contains("/rpc/deletion_confirm"));
}
