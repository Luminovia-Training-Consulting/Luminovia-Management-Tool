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

use sea_query::{Expr, ExprTrait, Func, PostgresQueryBuilder, SelectStatement};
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
    let gate = if refresh {
        "t.tgenabled in ('O','D')"
    } else {
        "t.tgenabled='O'"
    };
    luminovia_backend::transaction_dao::ScriptProfile::Provision.begin(w)?;
    writeln!(
        w,
        r#"set local search_path=pg_catalog;
set local lock_timeout='3s';
set local statement_timeout='45s';
select (case when current_user=session_user and current_setting('session_replication_role')='origin'
 and exists(select from pg_roles where rolname=session_user and rolsuper)
 and exists(select from pg_roles r where r.rolname='{LOGIN}' and ({restricted}))
 and exists(select from pg_trigger t where ({legacy}) and {gate})
 and exists(select from pg_constraint c join pg_attribute a on a.attrelid=c.conrelid and a.attname='id'
 where c.conrelid='auth.audit_log_entries'::regclass and c.contype='p' and c.conkey=array[a.attnum])
 and exists(select from private.installation_identity where singleton and installation_id=:'installation'::uuid)
 then '{LOGIN}' else '' end)::regrole;"#
    )?;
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
    writeln!(
        w,
        r#"create schema portal_auth_events;
revoke all on schema portal_auth_events from public,anon,authenticated,service_role,{LOGIN};
grant usage on schema portal_auth_events to {LOGIN};
create table portal_auth_events.schedule(singleton boolean primary key default true check(singleton),
 installation_id uuid not null,enabled boolean not null default false);
insert into portal_auth_events.schedule(installation_id) values(:'installation'::uuid);
create table portal_auth_events.receipts(id uuid primary key);
revoke all on portal_auth_events.schedule,portal_auth_events.receipts from public,anon,authenticated,service_role,{LOGIN};
"#
    )?;
    projections(w)
}
/// Update existing gates without reseeding receipts or switching trigger ownership.
pub(crate) fn refresh(w: &mut impl Write) -> io::Result<()> {
    begin(w, true)?;
    let legacy = predicate(identity_view::trigger_match());
    writeln!(
        w,
        r#"lock table portal_auth_events.schedule in access exclusive mode;
select (case when exists(
 select from portal_auth_events.schedule s join pg_trigger t on (({legacy}))
 where s.singleton and s.installation_id=:'installation'::uuid
 and ((s.enabled and t.tgenabled='D') or (not s.enabled and t.tgenabled='O')))
 and exists(select from pg_namespace n join pg_roles r on r.oid=n.nspowner
 where n.nspname='portal_auth_events' and r.rolsuper)
 and not exists(select from pg_class c join pg_namespace n on n.oid=c.relnamespace
 join pg_roles r on r.oid=c.relowner where n.nspname='portal_auth_events' and not r.rolsuper)
 then '{LOGIN}' else '' end)::regrole;"#
    )?;
    projections(w)
}
fn view(
    w: &mut impl Write,
    schema: &str,
    name: &str,
    query: SelectStatement,
    write_check: bool,
) -> io::Result<()> {
    let check = if write_check {
        " with local check option"
    } else {
        ""
    };
    writeln!(
        w,
        "create or replace view {schema}.{name} with(security_barrier=true) as\n {}{check};",
        query.to_string(PostgresQueryBuilder),
    )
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
        view(w, "portal_auth_events", name, query, check)?;
    }
    writeln!(
        w,
        r#"revoke all on all tables in schema portal_auth_events from public,anon,authenticated,service_role,{LOGIN};
grant select on portal_auth_events.identity,portal_auth_events.pending to {LOGIN};
grant update,select on portal_auth_events.source_lock to {LOGIN};
grant insert on portal_auth_events.journal,portal_auth_events.acknowledge to {LOGIN};
grant select,delete on portal_auth_events.orphans to {LOGIN};"#,
    )?;
    for (name, query, check) in [
        ("auth_clear_gate", clear_views::clear_gate(clear), false),
        ("auth_clear_pending", clear_views::clear_pending(), false),
        ("auth_clear_receipts", clear_views::clear_receipts(), true),
    ] {
        view(w, "private", name, query, check)?;
    }
    writeln!(
        w,
        r#"revoke all on private.auth_clear_gate,private.auth_clear_pending,private.auth_clear_receipts from public,anon,authenticated,service_role,{LOGIN};
grant select on private.auth_clear_gate,private.auth_clear_pending to authenticated;
grant insert on private.auth_clear_receipts to authenticated;
commit;"#
    )
}

pub(crate) fn handoff(w: &mut impl Write) -> io::Result<()> {
    let legacy = predicate(identity_view::trigger_match());
    let no_clear = predicate(identity_view::no_legacy_clear());
    begin(w, false)?;
    writeln!(
        w,
        r#"lock table portal_auth_events.schedule in access exclusive mode;
lock table auth.audit_log_entries in share row exclusive mode;
select (case when :'confirm'='handoff-auth-events-v1'
 and ({no_clear})
 and exists(select from pg_trigger t where ({legacy}) and t.tgenabled='O')
 and exists(select from portal_auth_events.schedule where singleton and not enabled and installation_id=:'installation'::uuid)
 and not exists(select from portal_auth_events.receipts)
 and obj_description('private.journal_event'::regclass,'pg_class') collate "C"='Luminovia Rust audit producer v1 '||:'command_login'
 and has_table_privilege('{LOGIN}','portal_auth_events.journal','INSERT')
 and has_table_privilege('{LOGIN}','portal_auth_events.pending','SELECT')
 and has_table_privilege('authenticated','private.auth_clear_receipts','INSERT')
 then '{LOGIN}' else '' end)::regrole;
insert into portal_auth_events.receipts(id) select id from auth.audit_log_entries;
alter table auth.audit_log_entries disable trigger capture_auth_account_activity;
update portal_auth_events.schedule set enabled=true where singleton and not enabled;
commit;"#
    )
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
