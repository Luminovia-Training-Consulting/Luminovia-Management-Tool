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
