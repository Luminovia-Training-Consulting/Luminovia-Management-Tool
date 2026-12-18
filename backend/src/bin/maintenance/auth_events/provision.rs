//! The offline installer never executes its output. Provisioning leaves
//! GoTrue untouched. A separate opt-in handoff seeds receipts and disables
//! exactly the attested application trigger in a single transaction.
use super::{EVENTS, LOGIN, dao};
// Exact SHA-256 pins from 453991a. Each applies only to its own projection.
const PRIOR_READ: &str = "d8165490ab04bfdb2afc2bf36a2a4c886e5d9c1093684c419a7dd0bcb4955f67";
const PRIOR_ACK: &str = "c05447729b94d235cbbb6c827c0cab80f16d569311838a859eaa60886402b623";
const PRIOR_WRITE: &str = "090d114883bc6dd1fbaf8f5cccd8582ab153bac16d5350388d803bcd00fd13d7";
const PRIOR_CONSUME: &str = "a3df58f60fc67b0877353c7fc6db4023b37378058abfcf0f0bc38c20443da92d";

#[path = "clear_views.rs"]
mod clear_views;
#[path = "event_views.rs"]
mod event_views;
#[path = "identity_view.rs"]
mod identity_view;
#[path = "provision_dao.rs"]
mod provision_dao;

use sea_query::{Expr, ExprTrait, Func, PostgresQueryBuilder};
use sha2::{Digest, Sha256};
use std::io::{self, Write};
include!("policy.rs");

fn predicate(expr: Expr) -> String {
    use sea_query::QueryBuilder;
    let mut sql = String::new();
    PostgresQueryBuilder.prepare_expr(&expr, &mut sql);
    sql
}
fn begin(w: &mut impl Write, refresh: bool) -> io::Result<()> {
    let legacy = predicate(identity_view::trigger_match());
    let restricted = predicate(identity_view::restricted_role());
    luminovia_backend::transaction_dao::ScriptProfile::Provision.begin(w)?;
    provision_dao::write_begin_guard(w, LOGIN, &restricted, &legacy, refresh)?;
    verify_activity(w, LOGIN)
}
fn rolling_gate(previous: &'static str, current: &str) -> Expr {
    let digest = format!("{:x}", Sha256::digest(current.as_bytes()));
    let source = Func::cust("pg_catalog.convert_to")
        .arg(Func::cust("pg_catalog.current_query"))
        .arg("UTF8");
    let hash = Func::cust("pg_catalog.encode")
        .arg(Func::cust("pg_catalog.sha256").arg(source))
        .arg("hex");
    Expr::from(hash).is_in([Expr::val(previous), Expr::val(digest)])
}

pub(crate) fn emit(w: &mut impl Write) -> io::Result<()> {
    begin(w, false)?;
    provision_dao::write_emit_schema(w, LOGIN)?;
    projections(w)
}
/// Update existing gates without reseeding receipts or switching trigger ownership.
pub(crate) fn refresh(w: &mut impl Write) -> io::Result<()> {
    begin(w, true)?;
    let legacy = predicate(identity_view::trigger_match());
    provision_dao::write_refresh_guard(w, LOGIN, &legacy)?;
    projections(w)
}

fn projections(w: &mut impl Write) -> io::Result<()> {
    let [typed_read, typed_ack, typed_write] = dao::signatures();
    let read = rolling_gate(PRIOR_READ, &typed_read);
    let ack = rolling_gate(PRIOR_ACK, &typed_ack);
    let write = rolling_gate(PRIOR_WRITE, &typed_write);
    let clear = rolling_gate(
        PRIOR_CONSUME,
        &luminovia_backend::invoice_repository::auth_clear_signature(),
    );
    for (name, query, check) in [
        ("source_lock", event_views::source_lock(), false),
        ("identity", identity_view::identity(), false),
        ("pending", event_views::pending(read), false),
        ("acknowledge", event_views::acknowledge(ack), true),
        ("orphans", event_views::orphans(), false),
        ("journal", event_views::journal(write), true),
    ] {
        provision_dao::write_view(w, "portal_auth_events", name, query, check)?;
    }
    provision_dao::write_portal_auth_events_grants(w, LOGIN)?;
    for (name, query, check) in [
        ("auth_clear_gate", clear_views::clear_gate(clear), false),
        ("auth_clear_pending", clear_views::clear_pending(), false),
        ("auth_clear_receipts", clear_views::clear_receipts(), true),
    ] {
        provision_dao::write_view(w, "private", name, query, check)?;
    }
    provision_dao::write_private_auth_clear_grants(w, LOGIN)
}

pub(crate) fn handoff(w: &mut impl Write) -> io::Result<()> {
    let legacy = predicate(identity_view::trigger_match());
    let no_clear = predicate(identity_view::no_legacy_clear());
    begin(w, false)?;
    provision_dao::write_handoff(w, LOGIN, &legacy, &no_clear)
}

#[test]
fn refresh_keeps_each_pair_of_grants_and_all_receipts() {
    let mut bytes = Vec::new();
    refresh(&mut bytes).unwrap();
    let script = String::from_utf8(bytes).unwrap();
    let previous = [PRIOR_READ, PRIOR_ACK, PRIOR_WRITE, PRIOR_CONSUME];
    assert_eq!(
        format!("{:x}", Sha256::digest(previous.concat())),
        "7acfd1ccdc52462e21224ced279575f26b5b43caded58e17aba35fc77b133b0f"
    );
    let current = dao::signatures()
        .into_iter()
        .chain([luminovia_backend::invoice_repository::auth_clear_signature()]);
    for ((name, prior), current) in ["pending", "acknowledge", "journal", "auth_clear_gate"]
        .into_iter()
        .zip(previous)
        .zip(current)
    {
        let marker = format!(".{name} with(security_barrier=true)");
        let body = script
            .split_once(&marker)
            .unwrap()
            .1
            .split(';')
            .next()
            .unwrap();
        assert!(body.contains(&format!("'{prior}'")));
        assert!(body.contains(&format!("'{:x}'", Sha256::digest(current.as_bytes()))));
        assert_eq!(body.matches("pg_catalog.current_query()").count(), 1);
    }
    for forbidden in [
        "disable trigger",
        "create table",
        "insert into portal_auth_events.receipts",
        "update portal_auth_events.schedule",
        "delete from",
    ] {
        assert!(!script.contains(forbidden));
    }
}
