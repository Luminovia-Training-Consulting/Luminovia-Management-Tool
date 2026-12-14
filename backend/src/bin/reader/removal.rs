//! Offline operator commands. No worker has role administration, DDL, or a
//! grant to delete from a physical table.
use luminovia_backend::invoice_repository::removal::fence;
use sqlx::{Connection, postgres::PgConnectOptions};
use std::io::{self, Write};
fn invalid() -> io::Error {
    io::Error::other("expected distinct dedicated review and execution logins")
}

pub(super) fn pin(login: &str, socket: &str, database: &str) -> io::Result<()> {
    if !fence::valid(login) || !std::path::Path::new(socket).is_absolute() || database.is_empty() {
        return Err(invalid());
    }
    let opt = PgConnectOptions::new_without_pgpass()
        .username(login)
        .socket(socket)
        .database(database);
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let error = |_| io::Error::other("removal policy inspection failed");
            let mut db = sqlx::PgConnection::connect_with(&opt)
                .await
                .map_err(error)?;
            let mut tx = db.begin().await.map_err(error)?;
            for sql in [
                "set transaction isolation level repeatable read, read only",
                "set local search_path=''",
                "set local statement_timeout='5s'",
            ] {
                sqlx::query(sql).execute(&mut *tx).await.map_err(error)?;
            }
            let hash = fence::fingerprint(&mut tx, login)
                .await
                .map_err(|_| io::Error::other("unrecognized removal policy"))?;
            tx.rollback().await.map_err(error)?;
            writeln!(io::stdout().lock(), "{hash}")
        })
}

pub(super) fn install(
    out: &mut impl Write,
    reviewer: &str,
    worker: &str,
    accounts: bool,
) -> io::Result<()> {
    if reviewer == worker || !fence::valid(reviewer) {
        return Err(invalid());
    }
    let condition = fence::condition(worker).ok_or_else(invalid)?;
    let base = fence::BASE;
    let original = fence::ORIGINAL;
    let account = if accounts {
        super::removal_account::OPERATION
    } else {
        ""
    };
    writeln!(
        out,
        r#"\set ON_ERROR_STOP 1
begin;
set local search_path='';
set local lock_timeout='3s';
select (case when exists(select from pg_roles r where r.rolname='{worker}' and r.rolcanlogin and r.rolbypassrls
 and not(r.rolsuper or r.rolinherit or r.rolcreaterole or r.rolcreatedb or r.rolreplication)
 and not exists(select from pg_auth_members m where m.member=r.oid or m.roleid=r.oid)
 and not has_database_privilege(r.oid,current_database(),'CREATE')
 and not exists(select from pg_namespace n where n.nspname in ('private','auth','storage','public') and has_schema_privilege(r.oid,n.oid,'CREATE'))
 and not exists(select from pg_class c where c.relnamespace in ('auth'::regnamespace,'public'::regnamespace,'private'::regnamespace,'storage'::regnamespace)
 and (c.relowner=r.oid or (c.relkind in ('r','p','f') and has_table_privilege(r.oid,c.oid,'DELETE,TRUNCATE'))))
 and not has_column_privilege(r.oid,'private.deletion_operations','scope','INSERT')
 and not has_column_privilege(r.oid,'private.deletion_operations','scope','UPDATE'))
 then '{worker}' else '' end)::regrole;
-- Preserve the existing checks for other roles, unrelated operations and completed identities.
with src as (select pg_get_functiondef('private.deletion_row_fenced(text,jsonb)'::regprocedure) def)
 select case when encode(sha256(convert_to(def,'UTF8')),'hex')='{base}'
 then replace(def,$old${original}$old$,$new${condition}$new$)
 when strpos(def,$new${condition}$new$)>0 and
 encode(sha256(convert_to(replace(def,$new${condition}$new$,$old${original}$old$),'UTF8')),'hex')='{base}' then 'select 1'
 else 'select 1/0' end from src
\gexec
grant usage on schema public,auth,private,storage to "{worker}";
grant execute on function auth.uid() to "{worker}";
grant select(bucket_id,name) on storage.objects to "{worker}";
grant select(id,actor_id,operation_id,expires_at),update(id) on private.deletion_permits to "{worker}";
grant insert(actor_id,action,resource_id,details) on public.audit_events to "{worker}";
-- Review data only. Do not copy insert, delete, plan administration or handover.
select format('grant select on %s to %I',c.oid::regclass,'{worker}')
 from pg_class c where c.relnamespace in ('private'::regnamespace,'public'::regnamespace)
 and c.relkind in ('r','p') and exists(select from aclexplode(c.relacl) g where g.grantee='{reviewer}'::regrole and g.privilege_type='SELECT')
\gexec
select format('grant select(%I) on %s to %I',a.attname,c.oid::regclass,'{worker}')
 from pg_attribute a join pg_class c on c.oid=a.attrelid
 where a.attnum>0 and not a.attisdropped and c.relnamespace in ('private'::regnamespace,'public'::regnamespace)
 and c.relkind in ('r','p') and exists(select from aclexplode(a.attacl) g where g.grantee='{reviewer}'::regrole and g.privilege_type='SELECT')
\gexec
select format('grant update on %s to %I',c.oid::regclass,'{worker}')
 from pg_class c where c.relnamespace='private'::regnamespace and c.relkind='v' and c.relname ~ '^deletion_lock_[0-9]+$'
 and has_table_privilege('{reviewer}',c.oid,'UPDATE') and pg_relation_is_updatable(c.oid,false)=0
\gexec
grant update(id) on public.profiles,public.organisations to "{worker}";
grant update(user_id) on public.user_roles,public.client_organisation_memberships to "{worker}";
create or replace view private.removal_operations with(security_barrier=true) as
 select * from private.deletion_operations o where session_user='{worker}' and current_user=session_user
 and current_setting('request.path',true)='/rpc/deletion_execution'
 and o.id::text=current_setting('luminovia.removal_operation',true) and o.actor_id=auth.uid()
 and (o.kind not in ('payment','account'){account}) with local check option;
create or replace view private.removal_account_mode with(security_barrier=true) as
 select {accounts} as enabled where current_user=session_user
 and session_user in ('{worker}','{reviewer}');
revoke all on private.removal_account_mode from public,anon,authenticated,service_role;
grant select on private.removal_account_mode to "{worker}","{reviewer}";
create or replace view private.removal_permits with(security_barrier=true) as
 select id,operation_id,actor_id from private.deletion_permits p where actor_id=auth.uid()
 and exists(select from private.removal_operations o where o.id=p.operation_id) with local check option;
revoke all on private.removal_operations,private.removal_permits from public,anon,authenticated,service_role;
grant select,update(applied) on private.removal_operations to "{worker}";
grant select,insert(actor_id,operation_id),delete on private.removal_permits to "{worker}";
"#
    )?;
    super::deletion_review::execution::install(out, reviewer, worker, accounts)?;
    if accounts {
        super::removal_account::install(out, reviewer, worker)?;
        super::removal_dependents::install(out, worker)?;
        super::removal_auth::install(out, reviewer, worker)?;
    }
    super::removal_assignment::install(out, worker)?;
    super::audit_producers::REMOVAL.target(out, worker)?;
    super::audit_producers::install(out, worker)?;
    super::removal_cleanup::install(out, worker)?;
    targets(out, reviewer, worker)?;
    writeln!(out, "commit;")
}
fn targets(out: &mut impl Write, reviewer: &str, worker: &str) -> io::Result<()> {
    writeln!(
        out,
        r#"
with targets as (
 select c.oid, c.oid::regclass rel, n.nspname||'.'||c.relname label,
 c.oid='public.documents'::regclass documents,
 array_to_string(array(select quote_ident(a.attname) from unnest(k.conkey) with ordinality key(att,pos)
 join pg_attribute a on a.attrelid=c.oid and a.attnum=key.att order by key.pos),',') keys
 from pg_class c join pg_namespace n on n.oid=c.relnamespace
 join pg_constraint k on k.conrelid=c.oid and k.contype='p'
 where n.nspname in ('private','public') and c.relkind in ('r','p')
 and c.relname ~ '^[a-z][a-z0-9_]*$' and c.relname !~ '^(deletion_|removal_)'
 and c.relname not in ('payment_records','profiles','user_roles','audit_events','installation_identity')
 and exists(select from pg_trigger g where g.tgrelid=c.oid and not g.tgisinternal
 and g.tgenabled in ('O','A') and g.tgfoid='private.guard_permanent_deletion()'::regprocedure)
 and has_any_column_privilege('{reviewer}',c.oid,'SELECT')
 and has_table_privilege('{reviewer}',to_regclass('private.deletion_lock_'||c.oid::text),'UPDATE')
)
select format($view$
 create or replace view private.removal_%1$s with(security_barrier=true) as
 select %2$s%3$s from %4$s x where
 row(%2$s)::text in (select jsonb_array_elements_text(nullif(current_setting('private.removal_keys',true),'')::jsonb))
 and exists(select from private.removal_operations o join private.deletion_permits p on p.operation_id=o.id and p.actor_id=o.actor_id
 where o.status in ('pending','failed') and not o.applied and p.expires_at>clock_timestamp()
 and o.id::text=current_setting('private.deletion_operation',true) and p.id::text=current_setting('private.deletion_permit',true)
 and exists(select from jsonb_array_elements(o.scope) e where e->>'table'=%5$L)) %6$s
$view$,oid,keys,case when documents then ',current_version_id' else '' end,rel,label,
 case when documents then 'with local check option' else '' end),
 format('revoke all on private.removal_%s from public,anon,authenticated,service_role',oid),
 format('grant select,delete on private.removal_%s to %I',oid,'{worker}'),
 case when documents then format('grant update(current_version_id) on private.removal_%s to %I',oid,'{worker}') end
from targets order by oid
\gexec"#
    )
}
