use super::{Projection, commands::Commands};
use sea_query::{Expr, Query};
use std::io::{self, Write};

#[path = "mail_settings/preflight.rs"]
mod preflight;
#[path = "mail_settings/read.rs"]
mod read;
#[path = "mail_settings/save.rs"]
mod save;
#[path = "mail_settings/write.rs"]
mod write;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("mail_retry_notice", read::mail_retry_notice()),
    built_view!("mail_retry_recipient", read::mail_retry_recipient()),
];

fn writable() -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "oversight_actor"))
            .and_where(Expr::col("mail"))
            .and_where(Expr::col("writable"))
            .take(),
    )
}

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    write::commands(c)
}

// Opt in separately from the normal reader installation. The existing
// NOINHERIT command login can create a secret, never read or rewrite one.
// No other Vault capability may be unlocked by adding USAGE.
pub(super) fn writer(out: &mut impl Write, login: &str) -> io::Result<()> {
    let check = preflight::check(login);
    writeln!(
        out,
        r#"set local lock_timeout='5s';
 {check};
 grant usage on schema vault to "{login}";
 grant execute on function vault.create_secret(text,text,text,uuid) to "{login}";"#
    )?;
    save::commands(&mut Commands::new(out, Some(login)))
}

#[test]
fn mail_writer_uses_one_installer_transaction() {
    let mut out = Vec::new();
    crate::emit(
        ["--mail-writer", "writer_fixture"]
            .into_iter()
            .map(String::from),
        &mut out,
    )
    .unwrap();
    let sql = String::from_utf8(out).unwrap();
    assert!(sql.starts_with("begin; set local search_path=pg_catalog;"));
    assert!(sql.ends_with("commit;\n"));
    assert_eq!(sql.matches("begin;").count(), 1);
    assert_eq!(sql.matches("commit;").count(), 1);
    assert!(sql.find("pg_roles").unwrap() < sql.find("grant usage on schema vault").unwrap());
}
