//! Only the reserved target's setup facts are visible to the identity worker.
//! No secrets, hashes, arbitrary metadata or operations on another account.
//! Leave GoTrue's synchronous security hook fully enabled on all paths.
use std::io::{self, Write};

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    writeln!(
        out,
        r#"select (case when exists(select from pg_trigger t
 where t.tgrelid='auth.users'::regclass and t.tgname='portal_z_password_setup_after_auth_change'
 and not t.tgisinternal and t.tgenabled='O'
 and t.tgfoid='private.track_auth_account_password_setup()'::regprocedure
 and encode(sha256(convert_to(pg_get_functiondef(t.tgfoid),'UTF8')),'hex')='610ed2010448b9fecef10bad4f8a1b77e43481423e2239ace83b686c55328215'
 and pg_get_triggerdef(t.oid)='CREATE TRIGGER portal_z_password_setup_after_auth_change AFTER INSERT OR UPDATE ON auth.users FOR EACH ROW EXECUTE FUNCTION private.track_auth_account_password_setup()')
 then '{login}' else '' end)::regrole;
select not exists(select from (values ('invited_at'),('encrypted_password'),('raw_app_meta_data')) required(col)
 where not exists(select from pg_attribute where attrelid='auth.users'::regclass and attname=required.col
 and attnum>0 and not attisdropped)) as native_password_facts \gset
\if :native_password_facts
create or replace view private.identity_password_facts with (security_barrier=true) as
 with operations as (
 select s.target,r.email,r.created_at reserved_at,'password'::text as mode
 from private.identity_scope s join private.account_creation_requests r
 on s.op='creation' and r.id=s.request_id and r.actor_id=s.actor
 where r.status='reserved' and r.auth_user_id is null and s.actor<>s.target
 union all
 select s.target,r.email,r.created_at,'invite'::text
 from private.identity_scope s join public.invitation_requests r
 on s.op='invitation' and r.id=s.request_id and s.invitation=r.id and r.actor_id=s.actor
 where r.status='reserved' and r.auth_user_id is null and s.actor<>s.target
 union all
 select s.target,r.email,r.created_at,r.mode::text
 from private.identity_scope s join private.academy_account_requests r
 on s.op='academy' and r.id=s.request_id and r.actor_id=s.actor and r.installation_id=s.installation_id
 where r.status='reserved' and r.user_id is null and s.actor<>s.target
 )
 select r.target,r.mode,u.created_at as registered_at,r.reserved_at,
 u.email_confirmed_at is not null as confirmed,u.invited_at is not null as invited,
 nullif(u.encrypted_password,'') is not null as password_present,
 (u.raw_app_meta_data->'portal_temporary_password') is not distinct from 'true'::jsonb as temporary,
 exists(select from private.account_password_setup p where p.user_id=r.target) as pending
 from operations r join auth.users u on u.id=r.target and lower(u.email)=r.email;
\else
-- Minimal installations without the provider columns cannot establish a
-- password transition. Other worker operations remain available.
create or replace view private.identity_password_facts with (security_barrier=true) as
 select null::uuid target,null::text as mode,null::timestamptz registered_at,
 null::timestamptz reserved_at,false confirmed,false invited,false password_present,
 false temporary,false pending where false;
\endif
create or replace view private.identity_password_gate with (security_barrier=true) as
 select user_id from private.account_password_setup
 where user_id in(select target from private.identity_password_facts
 where registered_at>=reserved_at and ((mode='password' and temporary and confirmed and password_present)
 or (mode='invite' and invited and (not confirmed or not password_present))))
 with local check option;
revoke all on private.identity_password_facts,private.identity_password_gate from public,anon,authenticated,service_role;
grant select on private.identity_password_facts to "{login}";
grant select(user_id),insert(user_id) on private.identity_password_gate to "{login}";"#
    )
}
