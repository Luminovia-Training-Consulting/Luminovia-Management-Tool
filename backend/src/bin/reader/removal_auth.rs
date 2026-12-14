//! Grant only the creation instant of the already authorized account.
//! A denied query returns no row; an absent account returns one NULL.
use luminovia_backend::invoice_repository::removal::fence;
use std::io::{self, Write};

pub(super) fn install(out: &mut impl Write, reviewer: &str, worker: &str) -> io::Result<()> {
    if !fence::valid(worker) || !fence::valid(reviewer) || worker == reviewer {
        return Err(io::Error::other("expected distinct dedicated logins"));
    }
    writeln!(
        out,
        r#"
select 1/(case when count(*)=2 then 1 else 0 end)
 from pg_roles r where r.rolname in ('{worker}','{reviewer}') and r.rolcanlogin
 and not exists(select from pg_roles where rolname='luminovia_removal_auth')
 and not has_any_column_privilege(r.oid,'auth.users','SELECT,INSERT,UPDATE')
 and not has_table_privilege(r.oid,'auth.users','DELETE,TRUNCATE');
create or replace view private.removal_account_identity with(security_barrier=true) as
 -- Existing readers must reject a present account until their upgrade.
 -- They interpret NULL as absence. Empty text cannot match an approved digest.
 select case when u.id is not null then ''::text end as fingerprint,
 u.created_at as identity_created_at
 from (
   select t.id from private.deletion_account_target t
   where session_user='{reviewer}'::name and current_user=session_user
     and current_setting('request.path',true) in ('/rpc/deletion_preview','/rpc/deletion_confirm')
   union all
   select o.target_id from private.removal_operations o
   where session_user='{worker}'::name and current_user=session_user
     and current_setting('request.path',true)='/rpc/deletion_execution'
     and o.id::text=current_setting('luminovia.removal_operation',true)
     and o.kind='account' and o.authority='admin' and o.actor_id=auth.uid() and o.target_id<>auth.uid()
     and o.status in ('pending','failed') and o.target_rank between 0 and 3
     and exists(select from private.deletion_plans d where d.id=o.plan_id
       and d.actor_id=o.actor_id and d.kind=o.kind and d.target_id=o.target_id
       and d.snapshot->'scope'=o.scope and d.snapshot->'blockers'='[]'::jsonb
       and d.snapshot->'hashes'->>'auth.users' ~ '^[0-9a-f]{{64}}$')
     and exists(select from public.profiles a join public.user_roles r on r.user_id=a.id
       join public.role_permissions p on p.role=r.role
       where a.active and a.id=o.actor_id and p.permission='users.roles.manage')
 ) target left join auth.users u on u.id=target.id
 where target.id::text=current_setting('luminovia.removal_account',true)
 and target.id<>auth.uid() and (u.id is null or u.created_at is not null)
 and exists(select from private.installation_identity where singleton and edition='internal');
revoke all on private.removal_account_identity from public,anon,authenticated,service_role;
grant select on private.removal_account_identity to "{reviewer}","{worker}";
"#
    )
}
