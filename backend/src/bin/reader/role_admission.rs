//! Provision lockable policy rows and a single verified-factor fact. Never
//! grant UPDATE on the policy or expose a factor identifier or secret.
//! Keep portal_check_privileged_authenticator_role_grant as a final security
//! fence for every caller, even after the native admission check.
use std::io::{self, Write};

pub(super) fn identity(out: &mut impl Write, login: &str) -> io::Result<()> {
    let target = r#"select s.target from private.identity_scope s
 join auth.users u on u.id=s.target
 where s.actor<>s.target and exists(select from private.identity_authority a
 where a.role='admin' and a.permission='users.roles.manage')
 and ((s.op='creation' and exists(select from private.identity_creation c
 where c.actor_id=s.actor and c.status='reserved' and c.requested_role='admin' and lower(u.email)=c.email))
 or (s.op='invitation' and exists(select from private.identity_invitation i
 where i.actor_id=s.actor and i.status='reserved' and i.requested_role='admin' and lower(u.email)=i.email)))"#;
    install(out, "identity", login, target)
}

pub(super) fn account(out: &mut impl Write, login: &str) -> io::Result<()> {
    let target = format!(
        r#"select a.target from private.catalogue_actor a
 where session_user='{login}'::name and current_user='authenticated'::name
 and current_setting('request.method',true)='POST'
 and current_setting('request.path',true)='/rpc/set_account_roles_checked'
 and a.roles and (a.admin or a.id=a.target) and a.target is not null"#
    );
    install(out, "account", "authenticated", &target)
}

fn install(out: &mut impl Write, prefix: &str, grantee: &str, target: &str) -> io::Result<()> {
    // The non-writable lock_only column satisfies PostgreSQL's row-lock
    // privilege check. An installation without the Auth schema cannot supply
    // verified factors and must fail closed in required mode.
    writeln!(
        out,
        r#"create or replace view private.{prefix}_role_policy with(security_barrier=true) as
 select mode,true as lock_only from private.privileged_authenticator_policy
 where singleton and exists({target}) with local check option;
revoke all on private.{prefix}_role_policy from public,anon,authenticated,service_role;
grant select(mode),update(lock_only) on private.{prefix}_role_policy to "{grantee}";
select to_regclass('auth.mfa_factors') is not null as native_role_factors \gset
\if :native_role_factors
create or replace view private.{prefix}_role_factor with(security_barrier=true) as
 select user_id from auth.mfa_factors where user_id in({target})
 and factor_type='totp' and status='verified';
\else
create or replace view private.{prefix}_role_factor with(security_barrier=true) as
 select null::uuid user_id where false;
\endif
revoke all on private.{prefix}_role_factor from public,anon,authenticated,service_role;
grant select(user_id) on private.{prefix}_role_factor to "{grantee}";"#
    )
}
