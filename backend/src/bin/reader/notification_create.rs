//! The queue writer sees only notices inserted by the source command, in
//! the same transaction. Device endpoints and auth secrets are never projected.
#[path = "notification_create_dao.rs"]
mod dao;
use super::commands::Commands;
pub(super) use dao::{ReminderWrite, relay_insert};
use std::io::{self, Write};

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    c.install_built(
        "native_notice_",
        dao::command_gate(),
        &dao::command_definitions(),
    )
}

#[test]
fn notification_rows_require_a_current_transaction_change_and_source() {
    use super::commands::current_change;
    use sea_query::{Expr, PostgresQueryBuilder, Query};

    let statement = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "notifications"), "n")
        .and_where(current_change("n"))
        .and_where(dao::source_notice("billing_notices"))
        .take();
    let sql = statement.to_string(PostgresQueryBuilder);
    assert!(sql.contains("pg_current_xact_id"));
    assert!(sql.contains("pg_locks"));
    assert!(sql.contains("billing_notices"));
}

// Split INSERT from UPDATE so even a nested update to a native batch retains
// the original enqueue semantics. Recognize stock, reminder-only and repeated
// installations. Fail the installer transaction on an unrecognized hook.
pub(super) fn separate_writers(out: &mut impl Write, login: &str) -> io::Result<()> {
    dao::write_separate_writers(out, login)
}

#[test]
fn reminder_gates_keep_their_own_prior_and_dao_signatures() {
    use luminovia_backend::invoice_repository::mail_worker::RelayChannel;
    use sha2::{Digest, Sha256};
    for (write, expected) in [
        (
            ReminderWrite::Insert,
            "161fb46fb93b0f0ce93c18bec08b6e4fd5dd5ded660d63df32216e4a148a397b",
        ),
        (
            ReminderWrite::Deliver(RelayChannel::Email),
            "3e3ffda14618a2925d617e897b91f09b94fee10f2428520ef30e22ad2ebfa245",
        ),
        (
            ReminderWrite::Deliver(RelayChannel::Push),
            "b7af211d5f1afac49e94535629f26998fdbce6cae9450033afc313ae2bf6adf6",
        ),
    ] {
        let gate = write.gate();
        let (_, condition) = gate.split_once("||session_user::text and ").unwrap();
        assert_eq!(
            luminovia_backend::hex::encode_lower(&Sha256::digest(
                condition.lines().next().unwrap()
            )),
            expected
        );
    }
}
