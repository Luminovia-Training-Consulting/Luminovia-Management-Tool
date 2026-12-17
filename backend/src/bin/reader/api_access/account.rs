//! API account settings projection, with a safe native-factor fallback.
use sea_query::extension::postgres::PgBinOper;
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

fn one(schema: &'static str, table: &'static str, alias: &'static str) -> SelectStatement {
    Query::select()
        .expr(Expr::val(1))
        .from_as((schema, table), alias)
        .take()
}

pub(super) fn account(native_factors: bool) -> SelectStatement {
    let enrolled = if native_factors {
        crate::identity::enrolled(Expr::col(("p", "id")))
    } else {
        Expr::val(false)
    };
    let pending = Expr::exists(
        one("private", "account_password_setup", "q")
            .and_where(Expr::col(("q", "user_id")).equals(("p", "id")))
            .take(),
    );
    let planner = Expr::exists(
        one("public", "user_roles", "r")
            .join_as(
                JoinType::InnerJoin,
                ("public", "role_permissions"),
                "rp",
                Expr::col(("rp", "role")).equals(("r", "role")),
            )
            .and_where(Expr::col(("r", "user_id")).equals(("p", "id")))
            .and_where(Expr::col(("r", "role")).is_in(["admin", "management"]))
            .and_where(Expr::col(("rp", "permission")).is_in(["courses.manage", "jobs.manage"]))
            .take(),
    );
    let administrator = Expr::exists(
        one("public", "user_roles", "r")
            .and_where(Expr::col(("r", "user_id")).equals(("p", "id")))
            .and_where(Expr::col(("r", "role")).eq("admin"))
            .take(),
    );
    Query::select()
        .expr_as(Expr::col(("a", "target")), "id")
        .column(("p", "active"))
        .expr_as(
            Expr::col(("u", "email_confirmed_at")).is_not_null(),
            "verified",
        )
        .expr_as(
            Func::cust("pg_catalog.to_jsonb")
                .arg(Expr::col("u"))
                .binary(PgBinOper::CastJsonField, "deleted_at"),
            "deleted_at",
        )
        .expr_as(
            Func::cust("pg_catalog.to_jsonb")
                .arg(Expr::col("u"))
                .binary(PgBinOper::CastJsonField, "banned_until"),
            "banned_until",
        )
        .expr_as(pending, "pending")
        .expr_as(planner, "planner")
        .expr_as(administrator, "admin")
        .column(("policy", "mode"))
        .column(("access", "scopes"))
        .expr_as(enrolled, "enrolled")
        .from_as(("private", "catalogue_actor"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("a", "target")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("auth", "users"),
            "u",
            Expr::col(("u", "id")).equals(("p", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "account_api_access"),
            "access",
            Expr::col(("access", "user_id")).equals(("a", "target")),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "privileged_authenticator_policy"),
            "policy",
            Expr::val(true),
        )
        .and_where(Expr::col(("a", "admin")))
        .and_where(Expr::col(("a", "users")))
        .and_where(Expr::col(("policy", "singleton")))
        .and_where(crate::commands::path().is_in([
            "/rpc/account_api_access",
            "/rpc/set_account_api_access",
            "/rpc/issue_account_api_token",
            "/rpc/revoke_account_api_token",
        ]))
        .take()
}

#[test]
fn account_factor_projection_is_native_only_when_supported() {
    use sea_query::PostgresQueryBuilder;
    let native = account(true).to_string(PostgresQueryBuilder);
    let fallback = account(false).to_string(PostgresQueryBuilder);
    assert!(native.contains("enrolled"));
    assert!(native.contains("mfa_factors"));
    assert!(!fallback.contains("mfa_factors"));
    assert!(fallback.contains("FALSE AS \"enrolled\""));
    for path in [
        "/rpc/account_api_access",
        "/rpc/set_account_api_access",
        "/rpc/issue_account_api_token",
        "/rpc/revoke_account_api_token",
    ] {
        assert!(native.contains(path));
        assert!(fallback.contains(path));
    }
    assert!(native.contains("account_password_setup"));
    assert!(native.contains("privileged_authenticator_policy"));
}
