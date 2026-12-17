//! Token hashes are insert-only. The account manager never reads a hash,
//! factor identifier or any of the target's authentication credentials.
use super::{Projection, commands::Commands};
use std::io::{self, Write};
pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    let target = Projection::new(
        "api_account",
        r#"select a.target id,p.active,u.email_confirmed_at is not null as verified,
 to_jsonb(u)->>'deleted_at' as deleted_at,to_jsonb(u)->>'banned_until' as banned_until,
 exists(select from private.account_password_setup q where q.user_id=p.id) pending,
 exists(select from public.user_roles r join public.role_permissions rp using(role)
 where r.user_id=p.id and r.role in ('admin','management') and rp.permission in ('courses.manage','jobs.manage')) planner,
 exists(select from public.user_roles r where r.user_id=p.id and r.role='admin') admin,
 policy.mode,access.scopes,
 exists(select from auth.mfa_factors f where f.user_id=p.id and f.factor_type='totp' and f.status='verified') enrolled
 from private.catalogue_actor a join public.profiles p on p.id=a.target left join auth.users u on u.id=p.id
 left join private.account_api_access access on access.user_id=a.target
 cross join private.privileged_authenticator_policy policy
 where a.admin and a.users and policy.singleton and current_setting('request.path',true) in
 ('/rpc/account_api_access','/rpc/set_account_api_access','/rpc/issue_account_api_token','/rpc/revoke_account_api_token')"#,
    );
    writeln!(out, r"\if :native_factors")?;
    target.emit(out, login)?;
    writeln!(out, r"\else")?;
    let mut fallback = target.rows().to_owned();
    let start = fallback
        .find("exists(select from auth.mfa_factors")
        .expect("factor check");
    let end = fallback.find(" enrolled\n").expect("factor alias");
    fallback.replace_range(start..end, "false");
    target.emit_rows(out, login, &fallback)?;
    writeln!(out, r"\endif")?;
    Projection::new(
        "api_token_metadata",
        r#"select t.id,t.label,t.scopes,t.created_at,t.expires_at,t.last_used_at,t.revoked_at
 from private.account_api_tokens t join private.api_account a on a.id=t.user_id"#,
    )
    .emit(out, login)
}
pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    c.install("api_access_write_","exists(select from private.api_account)",&[
 ("target","id","public.profiles","id=(select id from private.api_account)","select,update(id)"),
 ("scopes","user_id,scopes","private.account_api_access","user_id=(select id from private.api_account) and current_setting('request.path',true)='/rpc/set_account_api_access'","select,insert,update(scopes)"),
 ("token","id,user_id,label,scopes,secret_hash,expires_at","private.account_api_tokens","user_id=(select id from private.api_account) and current_setting('request.path',true)='/rpc/issue_account_api_token'","insert(user_id,label,scopes,secret_hash,expires_at),select(id)"),
 ("revoke","id,user_id,scopes,revoked_at","private.account_api_tokens","user_id=(select id from private.api_account) and current_setting('request.path',true) in ('/rpc/set_account_api_access','/rpc/revoke_account_api_token')","select,update(revoked_at)")
 ])
}
