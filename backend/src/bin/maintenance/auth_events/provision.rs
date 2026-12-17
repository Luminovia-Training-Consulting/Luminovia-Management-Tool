//! The offline installer never executes its output. Provisioning leaves
//! GoTrue untouched. A separate opt-in handoff seeds receipts and disables
//! exactly the attested application trigger in a single transaction.
use super::{EVENTS, LOGIN, dao};
// Exact SHA-256 pins from 453991a. Each applies only to its own projection.
const PRIOR_READ: &str = "d8165490ab04bfdb2afc2bf36a2a4c886e5d9c1093684c419a7dd0bcb4955f67";
const PRIOR_ACK: &str = "c05447729b94d235cbbb6c827c0cab80f16d569311838a859eaa60886402b623";
const PRIOR_WRITE: &str = "090d114883bc6dd1fbaf8f5cccd8582ab153bac16d5350388d803bcd00fd13d7";
const PRIOR_CONSUME: &str = "a3df58f60fc67b0877353c7fc6db4023b37378058abfcf0f0bc38c20443da92d";

use sha2::{Digest, Sha256};
use std::io::{self, Write};
include!("policy.rs");

const LEGACY: &str = r#"t.tgrelid='auth.audit_log_entries'::regclass and t.tgname='capture_auth_account_activity'
 and not t.tgisinternal and t.tgfoid='private.capture_auth_account_activity()'::regprocedure
 and pg_get_triggerdef(t.oid)='CREATE TRIGGER capture_auth_account_activity AFTER INSERT ON auth.audit_log_entries FOR EACH ROW EXECUTE FUNCTION private.capture_auth_account_activity()'
 and encode(sha256(convert_to(pg_get_functiondef(t.tgfoid),'UTF8')),'hex')='8c14cfd6e2a15a2e8f4ca0f5e4c3bf696284b53c990f30b3e9b483297cbea541'"#;
const NO_LEGACY_CLEAR: &str = r#"not exists(select from pg_proc p join pg_namespace n on n.oid=p.pronamespace
 where n.nspname in ('public','private') and p.proname='clear_administration_activity'
 and (has_function_privilege('anon',p.oid,'EXECUTE') or has_function_privilege('authenticated',p.oid,'EXECUTE')
 or has_function_privilege('service_role',p.oid,'EXECUTE')))"#;
const RESTRICTED: &str = r#"r.rolcanlogin and not (r.rolinherit or r.rolsuper or r.rolcreatedb or r.rolcreaterole or r.rolreplication or r.rolbypassrls)
 and not exists(select from pg_auth_members m where m.member=r.oid or m.roleid=r.oid)
 and not exists(select from pg_namespace n where n.nspname in ('private','auth','public','portal_auth_events') and has_schema_privilege(r.oid,n.oid,'CREATE'))
 and not exists(select from pg_class c join pg_namespace n on n.oid=c.relnamespace
 where (n.nspname in ('auth','private','portal_auth_events') and c.relkind in('r','p'))
 and (r.oid=c.relowner or has_any_column_privilege(r.oid,c.oid,'SELECT,INSERT,UPDATE,REFERENCES') or has_table_privilege(r.oid,c.oid,'DELETE,TRUNCATE,TRIGGER')))"#;
fn begin(w: &mut impl Write, refresh: bool) -> io::Result<()> {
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
 and exists(select from pg_roles r where r.rolname='{LOGIN}' and {RESTRICTED})
 and exists(select from pg_trigger t where {LEGACY} and {gate})
 and exists(select from pg_constraint c join pg_attribute a on a.attrelid=c.conrelid and a.attname='id'
 where c.conrelid='auth.audit_log_entries'::regclass and c.contype='p' and c.conkey=array[a.attnum])
 and exists(select from private.installation_identity where singleton and installation_id=:'installation'::uuid)
 then '{LOGIN}' else '' end)::regrole;"#
    )?;
    verify_activity(w, LOGIN)
}
fn rolling_gate(previous: &'static str, current: &str) -> String {
    let gate =
        |pin: &str| format!("encode(sha256(convert_to(current_query(),'UTF8')),'hex')='{pin}'");
    let digest = format!("{:x}", Sha256::digest(current.as_bytes()));
    format!("({} or {})", gate(previous), gate(&digest))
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
    writeln!(
        w,
        r#"lock table portal_auth_events.schedule in access exclusive mode;
select (case when exists(
 select from portal_auth_events.schedule s join pg_trigger t on ({LEGACY})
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
fn projections(w: &mut impl Write) -> io::Result<()> {
    let sources = EVENTS
        .iter()
        .map(|(tag, _, _)| format!("'{tag}'"))
        .collect::<Vec<_>>()
        .join(",");
    let accounts = EVENTS
        .iter()
        .filter(|(_, _, actor)| *actor)
        .map(|(tag, _, _)| format!("'{tag}'"))
        .collect::<Vec<_>>()
        .join(",");
    let labels = EVENTS
        .iter()
        .map(|(_, label, _)| format!("'{label}'"))
        .collect::<Vec<_>>()
        .join(",");
    let anonymous = EVENTS
        .iter()
        .filter(|(_, _, actor)| !*actor)
        .map(|(_, label, _)| format!("'{label}'"))
        .collect::<Vec<_>>()
        .join(",");
    let [typed_read, typed_ack, typed_write] = dao::signatures();
    let read = rolling_gate(PRIOR_READ, &typed_read);
    let ack = rolling_gate(PRIOR_ACK, &typed_ack);
    let write = rolling_gate(PRIOR_WRITE, &typed_write);
    let clear = rolling_gate(
        PRIOR_CONSUME,
        &luminovia_backend::invoice_repository::auth_clear_signature(),
    );
    writeln!(
        w,
        r#"create or replace view portal_auth_events.source_lock with(security_barrier=true) as
 select distinct true as lock_only from auth.audit_log_entries where false;
create or replace view portal_auth_events.identity with(security_barrier=true) as
 select current_user=session_user and session_user='{LOGIN}'::name and current_setting('role')='none'
 and current_setting('session_replication_role')='origin'
 and exists(select from pg_roles r where r.rolname=session_user and {RESTRICTED})
 and exists(select from pg_trigger t where {LEGACY} and t.tgenabled='D')
 and {NO_LEGACY_CLEAR} and s.enabled as ready
 from portal_auth_events.schedule s join private.installation_identity i using(installation_id)
 where i.singleton and s.singleton and i.installation_id=nullif(current_setting('luminovia.auth_event_installation',true),'')::uuid;
create or replace view portal_auth_events.pending with(security_barrier=true) as
 select a.id,case when a.payload->>'action' collate "C" in ({sources}) then a.payload->>'action' end tag,
 case when a.payload->>'action' collate "C" in ({accounts})
 and a.payload->>'actor_id' collate "C" ~ '^[0-9a-fA-F]{{8}}(-[0-9a-fA-F]{{4}}){{3}}-[0-9a-fA-F]{{12}}$'
 then a.payload->>'actor_id' end actor,a.created_at occurred
 from auth.audit_log_entries a where {read} and (select ready from portal_auth_events.identity)
 and not exists(select from portal_auth_events.receipts s where s.id=a.id);
create or replace view portal_auth_events.acknowledge with(security_barrier=true) as
 select id from portal_auth_events.receipts s where {ack} and (select ready from portal_auth_events.identity)
 and exists(select from auth.audit_log_entries a where a.id=s.id) with local check option;
create or replace view portal_auth_events.orphans with(security_barrier=true) as
 select id from portal_auth_events.receipts s where (select ready from portal_auth_events.identity)
 and not exists(select from auth.audit_log_entries a where a.id=s.id);
create or replace view portal_auth_events.journal with(security_barrier=true) as
 select actor_id,action,created_at from private.administration_activity
 where {write} and (select ready from portal_auth_events.identity)
 and action in ({labels}) and (actor_id is null or action not in ({anonymous}))
 and created_at<=clock_timestamp() with local check option;
revoke all on all tables in schema portal_auth_events from public,anon,authenticated,service_role,{LOGIN};
grant select on portal_auth_events.identity,portal_auth_events.pending to {LOGIN};
grant update,select on portal_auth_events.source_lock to {LOGIN};
grant insert on portal_auth_events.journal,portal_auth_events.acknowledge to {LOGIN};
grant select,delete on portal_auth_events.orphans to {LOGIN};

create or replace view private.auth_clear_gate with(security_barrier=true) as
 select s.enabled from portal_auth_events.schedule s join private.installation_identity i using(installation_id)
 where s.singleton and i.singleton and {clear}
 and current_user='authenticated'::name and current_setting('request.method',true)='POST'
 and current_setting('request.path',true)='/rpc/clear_administration_activity'
 and obj_description(to_regclass('private.journal_event'),'pg_class') collate "C"='Luminovia Rust audit producer v1 '||session_user::text
 and exists(select from private.oversight_actor where can_clear);
create or replace view private.auth_clear_pending with(security_barrier=true) as
 select a.id from auth.audit_log_entries a where (select enabled from private.auth_clear_gate)
 and not exists(select from portal_auth_events.receipts s where s.id=a.id);
create or replace view private.auth_clear_receipts with(security_barrier=true) as
 select id from portal_auth_events.receipts s where (select enabled from private.auth_clear_gate)
 and exists(select from auth.audit_log_entries a where a.id=s.id) with local check option;
revoke all on private.auth_clear_gate,private.auth_clear_pending,private.auth_clear_receipts from public,anon,authenticated,service_role,{LOGIN};
grant select on private.auth_clear_gate,private.auth_clear_pending to authenticated;
grant insert on private.auth_clear_receipts to authenticated;
commit;"#
    )
}

pub(crate) fn handoff(w: &mut impl Write) -> io::Result<()> {
    begin(w, false)?;
    writeln!(
        w,
        r#"lock table portal_auth_events.schedule in access exclusive mode;
lock table auth.audit_log_entries in share row exclusive mode;
select (case when :'confirm'='handoff-auth-events-v1'
 and {NO_LEGACY_CLEAR}
 and exists(select from pg_trigger t where {LEGACY} and t.tgenabled='O')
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
    for (prior, current) in previous.into_iter().zip(current) {
        assert!(script.contains(&rolling_gate(prior, &current)));
        assert!(script.contains(&format!("='{prior}'")));
        assert!(script.contains(&format!("='{:x}'", Sha256::digest(current.as_bytes()))));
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
