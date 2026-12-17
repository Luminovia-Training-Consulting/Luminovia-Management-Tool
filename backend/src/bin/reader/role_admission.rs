//! Provision lockable policy rows and a single verified-factor fact. Never
//! grant UPDATE on the policy or expose a factor identifier or secret.
//! Keep portal_check_privileged_authenticator_role_grant as a final security
//! fence for every caller, even after the native admission check.
use sea_query::{
    Expr, ExprTrait, Func, JoinType, Keyword, PostgresQueryBuilder, Query, SelectStatement,
};
use std::io::{self, Write};

fn identity_target() -> SelectStatement {
    let authority = Query::select()
        .expr(1)
        .from_as(("private", "identity_authority"), "a")
        .and_where(Expr::col(("a", "role")).eq("admin"))
        .and_where(Expr::col(("a", "permission")).eq("users.roles.manage"))
        .take();
    let reserved = |relation| {
        Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", relation), "r")
                .and_where(Expr::col(("r", "actor_id")).equals(("s", "actor")))
                .and_where(Expr::col(("r", "status")).eq("reserved"))
                .and_where(Expr::col(("r", "requested_role")).eq("admin"))
                .and_where(
                    Expr::from(Func::lower(Expr::col(("u", "email"))))
                        .eq(Expr::col(("r", "email"))),
                )
                .take(),
        )
    };
    Query::select()
        .column(("s", "target"))
        .from_as(("private", "identity_scope"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("auth", "users"),
            "u",
            Expr::col(("u", "id")).equals(("s", "target")),
        )
        .and_where(Expr::col(("s", "actor")).ne(Expr::col(("s", "target"))))
        .and_where(Expr::exists(authority))
        .and_where(
            Expr::col(("s", "op"))
                .eq("creation")
                .and(reserved("identity_creation"))
                .or(Expr::col(("s", "op"))
                    .eq("invitation")
                    .and(reserved("identity_invitation"))),
        )
        .take()
}

pub(super) fn identity(out: &mut impl Write, login: &str) -> io::Result<()> {
    install(out, "identity", login, identity_target())
}

fn account_target(login: &str) -> SelectStatement {
    use crate::commands::setting;
    Query::select()
        .column(("a", "target"))
        .from_as(("private", "catalogue_actor"), "a")
        .and_where(
            Expr::from(Keyword::Custom("SESSION_USER".into()))
                .eq(Expr::val(login.to_owned()).cast_as("name")),
        )
        .and_where(
            Expr::from(Keyword::Custom("CURRENT_USER".into()))
                .eq(Expr::val("authenticated").cast_as("name")),
        )
        .and_where(setting("request.method").eq("POST"))
        .and_where(setting("request.path").eq("/rpc/set_account_roles_checked"))
        .and_where(Expr::col(("a", "roles")))
        .and_where(Expr::col(("a", "admin")).or(Expr::col(("a", "id")).equals(("a", "target"))))
        .and_where(Expr::col(("a", "target")).is_not_null())
        .take()
}

pub(super) fn account(out: &mut impl Write, login: &str) -> io::Result<()> {
    install(out, "account", "authenticated", account_target(login))
}

fn install(
    out: &mut impl Write,
    prefix: &str,
    grantee: &str,
    target: SelectStatement,
) -> io::Result<()> {
    // The computed lock_only column satisfies PostgreSQL's row-lock privilege
    // check. An installation without the Auth schema fails closed.
    let policy = Query::select()
        .column("mode")
        .expr_as(Expr::val(true), "lock_only")
        .from(("private", "privileged_authenticator_policy"))
        .and_where(Expr::col("singleton"))
        .and_where(Expr::exists(target.clone()))
        .to_string(PostgresQueryBuilder);
    let probe = Query::select()
        .expr_as(
            Expr::from(Func::cust("pg_catalog.to_regclass").arg("auth.mfa_factors")).is_not_null(),
            "native_role_factors",
        )
        .to_string(PostgresQueryBuilder);
    let factor = Query::select()
        .column("user_id")
        .from(("auth", "mfa_factors"))
        .and_where(Expr::col("user_id").in_subquery(target))
        .and_where(Expr::col("factor_type").eq("totp"))
        .and_where(Expr::col("status").eq("verified"))
        .to_string(PostgresQueryBuilder);
    let fallback = Query::select()
        .expr_as(Expr::val(Option::<String>::None).cast_as("uuid"), "user_id")
        .and_where(Expr::val(false))
        .to_string(PostgresQueryBuilder);
    writeln!(
        out,
        r#"create or replace view private.{prefix}_role_policy with(security_barrier=true) as {policy} with local check option;
revoke all on private.{prefix}_role_policy from public,anon,authenticated,service_role;
grant select(mode),update(lock_only) on private.{prefix}_role_policy to "{grantee}";
{probe} \gset
\if :native_role_factors
create or replace view private.{prefix}_role_factor with(security_barrier=true) as {factor};
\else
create or replace view private.{prefix}_role_factor with(security_barrier=true) as {fallback};
\endif
revoke all on private.{prefix}_role_factor from public,anon,authenticated,service_role;
grant select(user_id) on private.{prefix}_role_factor to "{grantee}";"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_factors_and_policy_require_the_same_request_scope() {
        let mut out = Vec::new();
        account(&mut out, "reader_login").unwrap();
        let sql = String::from_utf8(out).unwrap();
        for term in [
            "SESSION_USER",
            "CURRENT_USER",
            "/rpc/set_account_roles_checked",
            "reader_login",
        ] {
            assert_eq!(sql.matches(term).count(), 2, "{sql}");
        }
        assert!(sql.contains("WHERE FALSE"), "{sql}");
        assert!(
            sql.contains("grant select(mode),update(lock_only)"),
            "{sql}"
        );
    }
}
