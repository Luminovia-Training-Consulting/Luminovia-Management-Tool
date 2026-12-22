//! Token hashes are insert-only. The account manager never reads a hash,
//! factor identifier or any of the target's authentication credentials.
use super::commands::Commands;
use sea_query::PostgresQueryBuilder;
use std::io::{self, Write};

mod account {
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
}
mod metadata {
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn statement() -> SelectStatement {
        Query::select()
            .columns([
                ("t", "id"),
                ("t", "label"),
                ("t", "scopes"),
                ("t", "created_at"),
                ("t", "expires_at"),
                ("t", "last_used_at"),
                ("t", "revoked_at"),
            ])
            .from_as(("private", "account_api_tokens"), "t")
            .join_as(
                JoinType::InnerJoin,
                ("private", "api_account"),
                "a",
                Expr::col(("a", "id")).equals(("t", "user_id")),
            )
            .take()
    }
}
mod write {
    use crate::commands::{Commands, path, scalar_field};
    use sea_query::{Expr, ExprTrait, Query};
    use std::io::{self, Write};

    pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
        let target = scalar_field("api_account", "id");
        let permission = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "api_account"))
                .take(),
        );
        let definitions = [
            (
                "target",
                "id",
                "public.profiles",
                Expr::col("id").eq(target.clone()),
                "select,update(id)",
            ),
            (
                "scopes",
                "user_id,scopes",
                "private.account_api_access",
                Expr::col("user_id")
                    .eq(target.clone())
                    .and(path().eq("/rpc/set_account_api_access")),
                "select,insert,update(scopes)",
            ),
            (
                "token",
                "id,user_id,label,scopes,secret_hash,expires_at",
                "private.account_api_tokens",
                Expr::col("user_id")
                    .eq(target.clone())
                    .and(path().eq("/rpc/issue_account_api_token")),
                "insert(user_id,label,scopes,secret_hash,expires_at),select(id)",
            ),
            (
                "revoke",
                "id,user_id,scopes,revoked_at",
                "private.account_api_tokens",
                Expr::col("user_id").eq(target).and(path().is_in([
                    "/rpc/set_account_api_access",
                    "/rpc/revoke_account_api_token",
                ])),
                "select,update(revoked_at)",
            ),
        ];
        c.install_built("api_access_write_", permission, &definitions)
    }

    #[test]
    fn issuance_grants_insert_only_hash_and_revoke_only_timestamps() {
        let mut output = Vec::new();
        commands(&mut Commands::new(&mut output, Some("reader_fixture"))).unwrap();
        let sql = String::from_utf8(output).unwrap();
        for permission in [
            "grant insert(user_id,label,scopes,secret_hash,expires_at),select(id) on private.api_access_write_token",
            "grant select,update(revoked_at) on private.api_access_write_revoke",
            "grant select,insert,update(scopes) on private.api_access_write_scopes",
        ] {
            assert!(sql.contains(permission), "{sql}");
        }
        assert!(sql.contains("/rpc/issue_account_api_token"));
        assert!(sql.contains("/rpc/revoke_account_api_token"));
        assert!(!sql.contains("select(secret_hash)"));
    }
}
pub(super) fn install(out: &mut impl Write) -> io::Result<()> {
    let target = built_view!("api_account", account::account(true));
    writeln!(out, r"\if :native_factors")?;
    target.emit(out)?;
    writeln!(out, r"\else")?;
    target.emit_rows(
        out,
        &account::account(false).to_string(PostgresQueryBuilder),
    )?;
    writeln!(out, r"\endif")?;
    built_view!("api_token_metadata", metadata::statement()).emit(out)
}

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    write::commands(c)
}

#[test]
fn metadata_projection_never_selects_the_stored_secret() {
    let sql = metadata::statement().to_string(PostgresQueryBuilder);
    assert!(sql.contains(r#""a"."id" = "t"."user_id""#));
    assert!(sql.contains(r#""t"."last_used_at""#));
    assert!(!sql.contains("secret_hash"));
}
