//! Optional object permissions for the restricted native removal executor.
//! Existing Storage policies and callers continue to use their assigned roles.
use std::io::{self, Write};

pub(super) fn install(out: &mut impl Write, login: &str, accounts: bool) -> io::Result<()> {
    let exclude = if accounts {
        "o.kind<>'payment'"
    } else {
        "o.kind not in ('account','payment')"
    };
    writeln!(
        out,
        r#"begin;
set local search_path=pg_catalog;
set local lock_timeout='5s';

-- The role is assigned by the Storage service only. PostgREST and GoTrue
-- must never be able to assume it on behalf of a client.
select (case when exists(
  select from pg_roles r where r.rolname='{login}' and r.rolcanlogin and r.rolbypassrls
  and not(r.rolsuper or r.rolinherit or r.rolcreaterole or r.rolcreatedb or r.rolreplication)
  and not exists(select from pg_auth_members m where m.member=r.oid or m.roleid=r.oid)
  and r.rolname not in ('supabase_storage_admin','service_role','authenticated','authenticator','anon')
) then '{login}' else '' end)::regrole;

select (case when exists(select from private.installation_identity where singleton and edition='internal')
 and exists(select from pg_class where oid='storage.objects'::regclass and relrowsecurity)
 and exists(select from storage.buckets b
        where b.id='portal-clean' and not coalesce(b.public,false)
        and coalesce(to_jsonb(b)->>'versioning_status','DISABLED')='DISABLED')
 and exists(select from storage.buckets b
        where b.id='portal-quarantine' and not coalesce(b.public,false)
        and coalesce(to_jsonb(b)->>'versioning_status','DISABLED')='DISABLED')
 then 'supabase_storage_admin' else '' end)::regrole;

select 'create role luminovia_removal_storage nologin noinherit nosuperuser nocreatedb nocreaterole noreplication nobypassrls'
where not exists(select from pg_roles where rolname='luminovia_removal_storage')
\gexec

select (case when exists(
  select from pg_roles r where r.rolname='luminovia_removal_storage'
  and not(r.rolcanlogin or r.rolinherit or r.rolsuper or r.rolcreaterole or r.rolcreatedb
          or r.rolreplication or r.rolbypassrls)
  and not exists(
    select from pg_auth_members m where m.member=r.oid
    or (m.roleid=r.oid and (m.member<>'supabase_storage_admin'::regrole
        or m.inherit_option or m.admin_option or not m.set_option)))
  and not exists(select from pg_class c where c.relowner=r.oid)
  and not has_schema_privilege(r.oid,'storage','CREATE')
  and not has_schema_privilege(r.oid,'private','CREATE')
  and not has_table_privilege(r.oid,'storage.objects','TRUNCATE,TRIGGER')
) then 'luminovia_removal_storage' else '' end)::regrole;

grant luminovia_removal_storage to supabase_storage_admin with inherit false, set true;
grant usage on schema storage,private to luminovia_removal_storage;

create table if not exists private.native_removal_storage_permits (
  permit_id uuid primary key references private.deletion_permits(id) on delete cascade,
  bucket text not null check (bucket in ('portal-clean','portal-quarantine')),
  path text not null,
  foreign key (bucket,path) references private.deletion_storage_fences(bucket,path)
);
revoke all on private.native_removal_storage_permits from public,anon,authenticated,service_role,luminovia_removal_storage;
grant insert(permit_id,bucket,path) on private.native_removal_storage_permits to "{login}";

create or replace view private.removal_storage_mode with(security_barrier=true) as select {accounts}::boolean as enabled;
revoke all on private.removal_storage_mode from public,anon,authenticated,service_role;
grant select on private.removal_storage_mode to "{login}";
create or replace view private.removal_storage_access with(security_barrier=true) as
      with headers as materialized (
        select nullif(current_setting('request.headers',true),'')::jsonb body
      ), ids as (
        select
          case when body->>'x-luminovia-removal-permit'
            ~ '^[0-9a-f]{{8}}-[0-9a-f]{{4}}-[0-9a-f]{{4}}-[0-9a-f]{{4}}-[0-9a-f]{{12}}$'
            then (body->>'x-luminovia-removal-permit')::uuid end permit_id,
          case when body->>'x-luminovia-removal-operation'
            ~ '^[0-9a-f]{{8}}-[0-9a-f]{{4}}-[0-9a-f]{{4}}-[0-9a-f]{{4}}-[0-9a-f]{{12}}$'
            then (body->>'x-luminovia-removal-operation')::uuid end operation_id
        from headers
      )
      select m.bucket,m.path,not o.applied as removable
      from ids
      join private.native_removal_storage_permits m on m.permit_id=ids.permit_id
      join private.deletion_permits p on p.id=m.permit_id and p.operation_id=ids.operation_id
      join private.deletion_operations o on o.id=p.operation_id and o.actor_id=p.actor_id
      join private.deletion_storage_fences f on (f.bucket,f.path)=(m.bucket,m.path)
      join storage.buckets b on b.id=m.bucket and not coalesce(b.public,false)
      where session_user='supabase_storage_admin'::name and current_user='luminovia_removal_storage'::name
        and current_setting('role',true)='luminovia_removal_storage'
        and current_setting('request.method',true) in ('GET','DELETE')
        and p.expires_at>statement_timestamp()
        and o.status in ('pending','failed') and {exclude}
        and coalesce(to_jsonb(b)->>'versioning_status','DISABLED')='DISABLED'
        and o.objects @> jsonb_build_array(jsonb_build_object('bucket',m.bucket,'path',m.path))
;
revoke all on private.removal_storage_access from public,anon,authenticated,service_role;
grant select on private.removal_storage_access to luminovia_removal_storage;
revoke all on storage.objects from luminovia_removal_storage;
grant select,delete on storage.objects to luminovia_removal_storage;"#
    )?;

    // A public permissive policy cannot widen these rights. An inherited
    // grant also cannot add insert or update authority for this role.
    for (suffix, policy, operation, predicate) in [
        (
            "read",
            "permissive",
            "select",
            "exists(select from private.removal_storage_access a where a.bucket=objects.bucket_id and a.path=objects.name)",
        ),
        (
            "read_limit",
            "restrictive",
            "select",
            "exists(select from private.removal_storage_access a where a.bucket=objects.bucket_id and a.path=objects.name)",
        ),
        (
            "delete",
            "permissive",
            "delete",
            "exists(select from private.removal_storage_access a where a.bucket=objects.bucket_id and a.path=objects.name and a.removable)",
        ),
        (
            "delete_limit",
            "restrictive",
            "delete",
            "exists(select from private.removal_storage_access a where a.bucket=objects.bucket_id and a.path=objects.name and a.removable)",
        ),
        ("block_insert", "restrictive", "insert", "false"),
        ("block_update", "restrictive", "update", "false"),
    ] {
        let condition = match operation {
            "insert" => "with check (false)".to_owned(),
            "update" => "using (false) with check (false)".to_owned(),
            _ => format!("using ({predicate})"),
        };
        writeln!(
            out,
            r#"drop policy if exists native_removal_{suffix} on storage.objects;
create policy native_removal_{suffix} on storage.objects as {policy}
  for {operation} to luminovia_removal_storage {condition};"#
        )?;
    }
    writeln!(
        out,
        r#"create or replace view private.removal_storage_buckets with(security_barrier=true) as
 select id,public,to_jsonb(b)->>'versioning_status' as versioning_status
 from storage.buckets b where b.id in ('portal-clean','portal-quarantine');
revoke all on private.removal_storage_buckets from public,anon,authenticated,service_role;
grant select on private.removal_storage_buckets to "{login}";
commit;"#
    )
}
