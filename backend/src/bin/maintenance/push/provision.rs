//! Installation only. No runtime execution.
use super::LOGIN;
use std::io::{self, Write};
pub(crate) fn emit(w: &mut impl Write) -> io::Result<()> {
    writeln!(
        w,
        r#"begin;
set local search_path=pg_catalog;
set local lock_timeout='5s';
select (case when current_user=session_user and exists(select from pg_roles where rolname=session_user and rolsuper)
 and exists(select from pg_roles r where r.rolname='{LOGIN}' and r.rolcanlogin
 and not (r.rolinherit or r.rolsuper or r.rolcreatedb or r.rolcreaterole or r.rolreplication or r.rolbypassrls)
 and not exists(select from pg_auth_members m where m.member=r.oid or m.roleid=r.oid))
 then '{LOGIN}' else '' end)::regrole;
create schema portal_push;
revoke all on schema portal_push from public,anon,authenticated,service_role;
grant usage on schema portal_push to {LOGIN};
create view portal_push.configuration with(security_barrier=true) as
 select singleton,public_key,enabled from private.push_configuration
 where singleton and session_user='{LOGIN}'::name and current_user=session_user
 and inet_server_addr() is null and exists(select from private.installation_identity i
 where i.singleton and i.edition='internal' and i.installation_id=nullif(current_setting('luminovia.push_installation',true),'')::uuid)
 with local check option;
create view portal_push.devices with(security_barrier=true) as
 select id,active,updated_at,consent_generation from private.push_subscriptions
 where exists(select from portal_push.configuration)
 with local check option;
revoke all on portal_push.configuration,portal_push.devices from public,anon,authenticated,service_role;
grant select,update(public_key,enabled) on portal_push.configuration to {LOGIN};
grant select(id,active,consent_generation),update(active,updated_at,consent_generation) on portal_push.devices to {LOGIN};
commit;"#
    )
}
