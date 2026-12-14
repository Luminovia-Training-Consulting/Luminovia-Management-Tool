//! Explicit account supplement to the pinned removal installer. No Auth DML,
//! grants on source tables or mutations through the preview login.
use std::io::{self, Write};

pub(super) const OPERATION: &str = r#"
 or (o.kind='account' and o.authority='admin' and o.target_id<>auth.uid()
 and o.target_rank between 0 and 3 and o.organisation_id is null
 and exists(select from public.profiles a join public.user_roles u on u.user_id=a.id
 join public.role_permissions r on r.role=u.role
 where a.id=auth.uid() and a.active and r.permission='users.roles.manage')
 and exists(select from public.user_roles u where u.user_id=auth.uid()
 and (u.role='admin' or (u.role='management' and o.target_rank<2)
 or (u.role in ('lecturer','senior_lecturer','client') and o.target_rank=0))))"#;

pub(super) const REVIEW: &str = r#"
 union all
 select e.id,e.target,e.kind from private.deletion_execution_context e
 join private.removal_operations o on o.kind='account' and o.actor_id=e.id and o.target_id=e.target
 join public.profiles p on p.id=e.target and not p.active
 where not e.applied and e.kind='account'
 and current_setting('luminovia.deletion_review_kind',true)='account'
 and e.target::text=current_setting('luminovia.deletion_review_target',true)
 and e.target::text=current_setting('luminovia.removal_account',true)"#;

pub(super) fn install(out: &mut impl Write, reviewer: &str, worker: &str) -> io::Result<()> {
    writeln!(
        out,
        r#"
grant select on private.deletion_account_target,private.deletion_account_audit to "{worker}";
-- Never grant the worker access to the profile deactivation command.
select (case when not has_table_privilege('{worker}','auth.users','DELETE,TRUNCATE')
 and not has_any_column_privilege('{worker}','private.deletion_account_fence','UPDATE')
 and not has_table_privilege('{worker}','public.profiles','DELETE,TRUNCATE')
 and not has_table_privilege('{worker}','public.user_roles','DELETE,TRUNCATE')
 then '{worker}' else '' end)::regrole;

-- Only the single inactive target and its own roles are writable. No grant
-- on auth.users and no action against another profile, even with fabricated
-- removal_keys. The worker rechecks rank and scope before supplying keys.
with roots(id,keys,target) as (values
 ('public.profiles'::regclass,'id','x.id'),
 ('public.user_roles'::regclass,'user_id,role','x.user_id'))
select format($view$
 create or replace view private.removal_%1$s with(security_barrier=true) as
 select %2$s from %3$s x where
 row(%2$s)::text in (select jsonb_array_elements_text(nullif(current_setting('private.removal_keys',true),'')::jsonb))
 and exists(select from private.removal_operations o
 join private.deletion_permits p on p.operation_id=o.id and p.actor_id=o.actor_id
 join private.deletion_plans plan on plan.id=o.plan_id and plan.actor_id=o.actor_id
 and plan.target_id=o.target_id and plan.kind=o.kind
 join private.deletion_account_target a on a.id=o.target_id
 where o.kind='account' and o.status in ('pending','failed') and not o.applied
 and o.target_id=%4$s and o.target_id::text=current_setting('luminovia.removal_account',true)
 and o.id::text=current_setting('private.deletion_operation',true)
 and p.id::text=current_setting('private.deletion_permit',true) and p.expires_at>clock_timestamp()
 and plan.snapshot->'scope'=o.scope and plan.snapshot->'blockers'='[]'::jsonb
 and plan.snapshot->'hashes'->>'auth.users' ~ '^[0-9a-f]{{64}}$'
 and exists(select from jsonb_array_elements(o.scope) e where e->>'table'=%5$L))
$view$,id::oid,keys,id,target,id::text),
 format('revoke all on private.removal_%s from public,anon,authenticated,service_role',id::oid),
 format('grant select,delete on private.removal_%s to %I',id::oid,'{worker}')
 from roots where exists(select from pg_trigger g where g.tgrelid=id and not g.tgisinternal
 and g.tgenabled in ('O','A') and (g.tgtype & 31)=31 and g.tgfoid='private.guard_permanent_deletion()'::regprocedure)
 order by id::oid
\gexec

create or replace view private.removal_account_inventory with(security_barrier=true) as
 select n.nspname||'.'||c.relname as relation
 from pg_class c join pg_namespace n on n.oid=c.relnamespace
 join pg_class v on v.relname='removal_'||c.oid::text and v.relnamespace='private'::regnamespace
 where current_user=session_user and session_user in ('{reviewer}','{worker}')
 and exists(select from private.deletion_account_target t where t.id::text=current_setting('luminovia.removal_account',true))
 and n.nspname in ('private','public') and c.relkind in ('r','p') and v.relkind='v'
 and has_table_privilege('{worker}',v.oid,'SELECT') and has_table_privilege('{worker}',v.oid,'DELETE')
 and case when c.oid='public.documents'::regclass
 then has_column_privilege('{worker}',v.oid,'current_version_id','UPDATE') else true end
 and exists(select from pg_constraint k where k.conrelid=c.oid and k.contype='p')
 and exists(select from pg_trigger g where g.tgrelid=c.oid and not g.tgisinternal and g.tgenabled in ('O','A') and (g.tgtype & 31)=31
 and g.tgfoid='private.guard_permanent_deletion()'::regprocedure);
revoke all on private.removal_account_inventory from public,anon,authenticated,service_role;
grant select on private.removal_account_inventory to "{reviewer}","{worker}";

-- Direct application references to auth.users can bypass the profile graph.
-- Return only primary-key hashes under the same authorized target. A left
-- join emits a marker for each empty FK, so missing grants, newly installed
-- constraints or a missing target cannot be mistaken for an empty graph.
with refs as (
 select k.oid,k.conrelid,a.attname,
 (select string_agg(format('x.%I',p.attname),',' order by key.n) from pg_constraint pk
 cross join lateral unnest(pk.conkey) with ordinality key(att,n)
 join pg_attribute p on p.attrelid=pk.conrelid and p.attnum=key.att
 where pk.contype='p' and pk.conrelid=k.conrelid) cols
 from pg_constraint k
 join pg_attribute a on a.attrelid=k.conrelid and a.attnum=k.conkey[1]
 join pg_attribute b on b.attrelid=k.confrelid and b.attnum=k.confkey[1] and b.attname='id'
 where k.contype='f' and k.confrelid='auth.users'::regclass
 and k.connamespace in ('public'::regnamespace,'private'::regnamespace)
 and cardinality(k.conkey)=1 and k.convalidated and a.atttypid='uuid'::regtype
)
select format($sql$
 create or replace view private.removal_account_references with(security_barrier=true) as
 with permitted as materialized (
  select a.id from private.deletion_account_target a where session_user='{reviewer}'::name
  union all select o.target_id from private.removal_operations o
  where session_user='{worker}'::name and o.kind='account' and o.status in ('pending','failed')
 ), target as materialized (
  select id from permitted where id<>auth.uid()
  and id::text=current_setting('luminovia.removal_account',true)
 )
 %s
$sql$,string_agg(format($fk$
 select t.id target,%s::bigint constraint_id,r.key_hash from target t
 left join lateral (select %s key_hash from %s x where x.%I=t.id limit 50001) r on true
$fk$,oid,case when cols is null then $$'unsupported'::text$$
 else format($hash$encode(sha256(convert_to(row(%s)::text,'UTF8')),'hex')$hash$,cols) end,
 conrelid::regclass,attname),' union all ' order by oid))
from refs
\gexec
revoke all on private.removal_account_references from public,anon,authenticated,service_role;
grant select on private.removal_account_references to "{reviewer}","{worker}";
"#
    )
}
