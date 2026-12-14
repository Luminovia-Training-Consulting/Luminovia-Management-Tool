//! Offline, explicit handoff for a closed internal installation. Never called
//! by the updater. The connection must be the operator, never an API role.
use super::{identity_profiles, identity_worker};
use luminovia_backend::identifiers::UserId;
use std::io::{self, Write};

const SIGNUP: &str = "37318b2bab678a5941302b4e7103fba939ff2b64b304f3bc6f23a2e9fddb6759";
const PASSWORD: &str = "610ed2010448b9fecef10bad4f8a1b77e43481423e2239ace83b686c55328215";

/// Disabling profile provisioning on a site that has handed off signup would
/// strand fresh Auth accounts. This gate also covers an older controller
/// attempting to bootstrap with a missing identity scope.
pub(super) fn require_signup(out: &mut impl Write) -> io::Result<()> {
    writeln!(
        out,
        r#"select 1/(case when exists(select from pg_trigger t
 where t.tgrelid='auth.users'::regclass and t.tgname='portal_profile_after_signup'
 and not t.tgisinternal and t.tgenabled='O'
 and t.tgfoid='private.on_auth_user_created()'::regprocedure
 and encode(sha256(convert_to(pg_get_functiondef(t.tgfoid),'UTF8')),'hex')='{SIGNUP}'
 and pg_get_triggerdef(t.oid)='CREATE TRIGGER portal_profile_after_signup AFTER INSERT ON auth.users FOR EACH ROW EXECUTE FUNCTION private.on_auth_user_created()')
 then 1 else 0 end);"#
    )
}

pub(super) fn emit(out: &mut impl Write, login: &str, installation: &str) -> io::Result<()> {
    let key = installation
        .parse::<UserId>()
        .map_err(|_| io::Error::other("invalid installation UUID"))?;
    if key.to_string() != installation || key.as_bytes() == &[0; 16] {
        return Err(io::Error::other("canonical installation UUID required"));
    }
    let scope = identity_worker::scope(login, true);
    writeln!(
        out,
        r#"\set ON_ERROR_STOP on
begin;
set local search_path=pg_catalog;
set local lock_timeout='5s';
set local statement_timeout='60s';
select 1/(case when :'approved_profile_handoff'='closed-internal:{key}:{login}'
 and session_user=current_user and current_setting('session_replication_role')='origin'
 and exists(select from pg_roles where rolname=current_user and rolsuper)
 and exists(select from pg_roles where rolname='{login}' and rolcanlogin and not
 (rolsuper or rolcreaterole or rolcreatedb or rolinherit or rolreplication or rolbypassrls))
 and not exists(select from pg_auth_members m join pg_roles r on r.oid in(m.roleid,m.member) where r.rolname='{login}')
 then 1 else 0 end);
lock table auth.users in access exclusive mode;
lock table private.installation_identity,public.profiles,public.invitation_requests,
 private.account_creation_requests,private.academy_account_requests in share mode;
create temporary view lv_required_scope as {scope};
select 1/(case when
 exists(select from private.installation_identity i where i.singleton
 and i.installation_id='{key}'::uuid and i.edition='internal')
 and pg_get_viewdef('private.identity_scope'::regclass,false)=pg_get_viewdef('pg_temp.lv_required_scope'::regclass,false)
 and has_table_privilege('{login}','private.identity_scope','SELECT')
 and has_table_privilege('{login}','private.identity_password_facts','SELECT')
 and has_column_privilege('{login}','private.identity_password_gate','user_id','INSERT')
 and not exists(select from private.account_creation_requests where status='reserved')
 and not exists(select from public.invitation_requests where status='reserved')
 and not exists(select from private.academy_account_requests where status in ('reserved','cleanup'))
 and not exists(select from auth.users u where u.deleted_at is null and
 (u.is_sso_user or u.is_anonymous or not exists(select from public.profiles p where p.id=u.id)))
 and exists(select from pg_trigger t where t.tgrelid='auth.users'::regclass
 and t.tgname='portal_z_password_setup_after_auth_change' and t.tgenabled='O' and not t.tgisinternal
 and t.tgfoid='private.track_auth_account_password_setup()'::regprocedure
 and encode(sha256(convert_to(pg_get_functiondef(t.tgfoid),'UTF8')),'hex')='{PASSWORD}'
 and pg_get_triggerdef(t.oid)='CREATE TRIGGER portal_z_password_setup_after_auth_change AFTER INSERT OR UPDATE ON auth.users FOR EACH ROW EXECUTE FUNCTION private.track_auth_account_password_setup()')
 then 1 else 0 end);
drop view pg_temp.lv_required_scope;"#
    )?;
    identity_profiles::require_installed(out, login)?;
    require_signup(out)?;
    writeln!(
        out,
        "drop trigger portal_profile_after_signup on auth.users restrict;
drop function private.on_auth_user_created() restrict;
commit;"
    )
}
