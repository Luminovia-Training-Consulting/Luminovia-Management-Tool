//! Login is the only point that needs to distinguish an unfinished password
//! or authenticator challenge from an inactive account. These views never
//! expose a factor identifier, JWT, licence text or release identifier.
use super::Projection;
use crate::commands::{path, uid};
use sea_query::{
    BinOper, Expr, ExprTrait,
    JoinType::{InnerJoin, LeftJoin},
    Query, SelectStatement,
    extension::postgres::PgBinOper,
};

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("portal_sign_in", portal_sign_in()),
    built_view!("portal_installation", portal_installation()),
];

fn portal_sign_in() -> SelectStatement {
    let password_pending = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "account_password_setup"), "pw")
            .and_where(Expr::col(("pw", "user_id")).eq(uid()))
            .take(),
    );
    let privileged = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "profiles"), "p")
            .join_as(
                InnerJoin,
                ("public", "user_roles"),
                "u",
                Expr::col(("u", "user_id")).equals(("p", "id")),
            )
            .and_where(Expr::col(("p", "id")).eq(uid()))
            .and_where(Expr::col(("p", "active")))
            .and_where(Expr::col(("u", "role")).is_in(["owner", "admin"]))
            .take(),
    );
    Query::select()
        .expr_as(uid(), "id")
        .expr_as(password_pending, "password_pending")
        .expr_as(Expr::col(("a", "id")).is_not_null(), "admitted")
        .columns([("a", "operational"), ("a", "participant"), ("a", "guest")])
        .expr_as(privileged, "privileged")
        .from_as(("private", "privileged_authenticator_policy"), "policy")
        .join_as(
            LeftJoin,
            ("private", "reader_identity"),
            "a",
            Expr::col(("a", "id")).eq(uid()),
        )
        .and_where(Expr::col(("policy", "singleton")))
        .and_where(uid().is_not_null())
        .take()
}

fn portal_installation() -> SelectStatement {
    let module_list = Expr::val(r#"["lms-standard"]"#).cast_as("jsonb");
    let enabled = Expr::col(("s", "enabled")).binary(BinOper::Custom("IS"), true);
    let installed_release =
        Expr::col(("l", "terms")).binary(PgBinOper::CastJsonField, "release_commit");
    let modules = Expr::col(("l", "terms"))
        .binary(PgBinOper::GetJsonField, "modules")
        .eq(module_list);
    let internal_path = path().eq("/rpc/installation_capabilities");
    let portal_path = path().is_in([
        "/rpc/portal_access",
        "/rpc/get_my_permissions",
        "/rpc/portal_bootstrap",
    ]);
    Query::select()
        .columns([("i", "installation_id"), ("i", "edition")])
        .expr_as(enabled, "enabled")
        .expr_as(
            Expr::col(("l", "installation_id")).is_not_null(),
            "licensed",
        )
        .columns([
            ("l", "starts_at"),
            ("l", "expires_at"),
            ("l", "grace_until"),
        ])
        .expr_as(
            Expr::val(Option::<String>::None).cast_as("timestamptz"),
            "observed",
        )
        .expr_as(
            Expr::col(("a", "release_commit")).eq(installed_release),
            "matching_release",
        )
        .expr_as(modules, "standard_modules")
        .from_as(("private", "installation_identity"), "i")
        .join_as(
            LeftJoin,
            ("private", "platform_lms_settings"),
            "s",
            Expr::col(("s", "singleton")).equals(("i", "singleton")),
        )
        .join_as(
            LeftJoin,
            ("private", "installation_verified_licence"),
            "l",
            Expr::col(("l", "installation_id")).equals(("i", "installation_id")),
        )
        .join_as(
            LeftJoin,
            ("private", "academy_course_access"),
            "a",
            Expr::col(("a", "installation_id")).equals(("i", "installation_id")),
        )
        .and_where(Expr::col(("i", "singleton")))
        .and_where(internal_path.or(uid().is_not_null().and(portal_path)))
        .take()
}

#[test]
fn portal_views_keep_null_sensitive_installation_facts_and_login_scope() {
    use sea_query::PostgresQueryBuilder;
    let sign_in = portal_sign_in().to_string(PostgresQueryBuilder);
    let installation = portal_installation().to_string(PostgresQueryBuilder);
    assert!(sign_in.contains("account_password_setup"));
    assert!(sign_in.contains("owner"));
    assert!(sign_in.contains("privileged_authenticator_policy"));
    assert!(installation.contains("IS TRUE"));
    assert!(installation.contains("licensed"));
    assert!(installation.contains("lms-standard"));
    assert!(installation.contains("portal_access"));
    assert!(installation.contains("portal_bootstrap"));
    assert!(installation.contains("observed"));
    assert!(installation.contains("release_commit"));
}
