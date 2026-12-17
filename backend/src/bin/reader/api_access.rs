//! Token hashes are insert-only. The account manager never reads a hash,
//! factor identifier or any of the target's authentication credentials.
use super::commands::Commands;
use sea_query::PostgresQueryBuilder;
use std::io::{self, Write};

#[path = "api_access/account.rs"]
mod account;
#[path = "api_access/metadata.rs"]
mod metadata;
#[path = "api_access/write.rs"]
mod write;

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    let target = built_view!("api_account", account::account(true));
    writeln!(out, r"\if :native_factors")?;
    target.emit(out, login)?;
    writeln!(out, r"\else")?;
    target.emit_rows(
        out,
        &account::account(false).to_string(PostgresQueryBuilder),
    )?;
    writeln!(out, r"\endif")?;
    built_view!("api_token_metadata", metadata::statement()).emit(out, login)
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
