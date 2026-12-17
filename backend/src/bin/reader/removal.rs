//! Offline operator commands. No worker has role administration, DDL, or a
//! grant to delete from a physical table.
use crate::commands::{path, setting, uid};
use luminovia_backend::invoice_repository::removal::fence;
use sea_query::{
    Expr, ExprTrait, Func, JoinType, PostgresQueryBuilder, Query, SelectStatement,
    extension::postgres::PgBinOper,
};
use sqlx::{Connection, postgres::PgConnectOptions};
use std::io::{self, Write};

fn c(alias: &'static str, field: &'static str) -> Expr {
    Expr::col((alias, field))
}
fn namespaces<const N: usize>(schemas: [&str; N]) -> Expr {
    c("c", "relnamespace").is_in(schemas.map(|s| Expr::val(s).cast_as("regnamespace")))
}

fn preflight(worker: &str) -> String {
    let schemas = ["private", "auth", "storage", "public"];
    let creates = Query::select()
        .expr(1)
        .from_as(("pg_catalog", "pg_namespace"), "n")
        .and_where(c("n", "nspname").is_in(schemas))
        .and_where(
            Func::cust("pg_catalog.has_schema_privilege")
                .arg(c("r", "oid"))
                .arg(c("n", "oid"))
                .arg("CREATE")
                .into(),
        )
        .take();
    let writable = Query::select()
        .expr(1)
        .from_as(("pg_catalog", "pg_class"), "c")
        .and_where(namespaces(schemas))
        .and_where(
            c("c", "relowner").equals(("r", "oid")).or(c("c", "relkind")
                .is_in(["r", "p", "f"])
                .and(
                    Func::cust("pg_catalog.has_table_privilege")
                        .arg(c("r", "oid"))
                        .arg(c("c", "oid"))
                        .arg("DELETE,TRUNCATE"),
                )),
        )
        .take();
    let mut role = crate::worker_login::removal(worker);
    role.and_where(
        Expr::from(
            Func::cust("pg_catalog.has_database_privilege")
                .arg(c("r", "oid"))
                .arg(Func::cust("pg_catalog.current_database"))
                .arg("CREATE"),
        )
        .not(),
    )
    .and_where(Expr::exists(creates).not())
    .and_where(Expr::exists(writable).not())
    .and_where(
        Expr::from(
            Func::cust("pg_catalog.has_column_privilege")
                .arg(c("r", "oid"))
                .arg("private.deletion_operations")
                .arg("scope")
                .arg("INSERT,UPDATE"),
        )
        .not(),
    );
    crate::trigger_verification::role_check(worker, Expr::exists(role))
}

fn grants(reviewer: &str, worker: &str) -> [String; 3] {
    let inherits = |acl| {
        Expr::exists(
            Query::select()
                .expr(1)
                .from_function(Func::cust("pg_catalog.aclexplode").arg(acl), "g")
                .and_where(c("g", "grantee").eq(Expr::val(reviewer).cast_as("regrole")))
                .and_where(c("g", "privilege_type").eq("SELECT"))
                .take(),
        )
    };
    let relation = || c("c", "oid").cast_as("regclass");
    let base = || {
        Query::select()
            .from_as(("pg_catalog", "pg_class"), "c")
            .and_where(namespaces(["private", "public"]))
            .and_where(c("c", "relkind").is_in(["r", "p"]))
            .take()
    };
    let tables = base()
        .expr(
            Func::cust("pg_catalog.format")
                .arg("grant select on %s to %I")
                .arg(relation())
                .arg(worker),
        )
        .and_where(inherits(c("c", "relacl")))
        .to_string(PostgresQueryBuilder);
    let columns = base()
        .expr(
            Func::cust("pg_catalog.format")
                .arg("grant select(%I) on %s to %I")
                .arg(c("a", "attname"))
                .arg(relation())
                .arg(worker),
        )
        .join_as(
            JoinType::InnerJoin,
            ("pg_catalog", "pg_attribute"),
            "a",
            c("a", "attrelid").equals(("c", "oid")),
        )
        .and_where(c("a", "attnum").gt(0))
        .and_where(c("a", "attisdropped").not())
        .and_where(inherits(c("a", "attacl")))
        .to_string(PostgresQueryBuilder);
    let locks = Query::select()
        .expr(
            Func::cust("pg_catalog.format")
                .arg("grant update on %s to %I")
                .arg(relation())
                .arg(worker),
        )
        .from_as(("pg_catalog", "pg_class"), "c")
        .and_where(namespaces(["private"]))
        .and_where(c("c", "relkind").eq("v"))
        .and_where(c("c", "relname").binary(PgBinOper::Regex, "^deletion_lock_[0-9]+$"))
        .and_where(
            Func::cust("pg_catalog.has_table_privilege")
                .arg(reviewer)
                .arg(c("c", "oid"))
                .arg("UPDATE")
                .into(),
        )
        .and_where(
            Func::cust("pg_catalog.pg_relation_is_updatable")
                .arg(c("c", "oid"))
                .arg(false)
                .eq(0),
        )
        .to_string(PostgresQueryBuilder);
    [tables, columns, locks]
}

fn account() -> Expr {
    let role = c("u", "role");
    let rank = c("o", "target_rank");
    let permitted = Query::select()
        .expr(1)
        .from_as(("public", "user_roles"), "u")
        .and_where(c("u", "user_id").eq(uid()))
        .and_where(
            role.clone()
                .eq("admin")
                .or(role.clone().eq("management").and(rank.clone().lt(2)))
                .or(role
                    .is_in(["lecturer", "senior_lecturer", "client"])
                    .and(rank.clone().eq(0))),
        )
        .take();
    c("o", "kind")
        .eq("account")
        .and(c("o", "authority").eq("admin"))
        .and(c("o", "target_id").ne(uid()))
        .and(rank.between(0, 3))
        .and(c("o", "organisation_id").is_null())
        .and(crate::removal_auth::active_manager(uid()))
        .and(Expr::exists(permitted))
}

fn operations(worker: &str, accounts: bool) -> SelectStatement {
    let mut kinds = c("o", "kind").is_not_in(["payment", "account"]);
    if accounts {
        kinds = kinds.or(account());
    }
    Query::select()
        .column(sea_query::Asterisk)
        .from_as(("private", "deletion_operations"), "o")
        .and_where(crate::participant_hooks::worker_session(worker, false))
        .and_where(path().eq("/rpc/deletion_execution"))
        .and_where(
            c("o", "id")
                .cast_as("text")
                .eq(setting("luminovia.removal_operation")),
        )
        .and_where(c("o", "actor_id").eq(uid()))
        .and_where(kinds)
        .take()
}

fn permits() -> SelectStatement {
    let operation = Query::select()
        .expr(1)
        .from_as(("private", "removal_operations"), "o")
        .and_where(c("o", "id").equals(("p", "operation_id")))
        .take();
    Query::select()
        .columns(["id", "operation_id", "actor_id"])
        .from_as(("private", "deletion_permits"), "p")
        .and_where(c("p", "actor_id").eq(uid()))
        .and_where(Expr::exists(operation))
        .take()
}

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
            let hash = fence::inspect(&mut db, login)
                .await
                .map_err(|_| io::Error::other("unrecognized removal policy"))?;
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
    let role = preflight(worker);
    let [tables, columns, locks] = grants(reviewer, worker);
    let operations = operations(worker, accounts).to_string(PostgresQueryBuilder);
    let permits = permits().to_string(PostgresQueryBuilder);
    let mode = Query::select()
        .expr_as(accounts, "enabled")
        .and_where(Expr::custom_keyword("CURRENT_USER").eq(Expr::custom_keyword("SESSION_USER")))
        .and_where(Expr::custom_keyword("SESSION_USER").is_in([worker, reviewer]))
        .to_string(PostgresQueryBuilder);
    writeln!(
        out,
        r#"\set ON_ERROR_STOP 1
begin;
set local search_path='';
set local lock_timeout='3s';
{role};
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
{tables}
\gexec
{columns}
\gexec
{locks}
\gexec
grant update(id) on public.profiles,public.organisations to "{worker}";
grant update(user_id) on public.user_roles,public.client_organisation_memberships to "{worker}";
create or replace view private.removal_operations with(security_barrier=true) as
 {operations} with local check option;
create or replace view private.removal_account_mode with(security_barrier=true) as
 {mode};
revoke all on private.removal_account_mode from public,anon,authenticated,service_role;
grant select on private.removal_account_mode to "{worker}","{reviewer}";
create or replace view private.removal_permits with(security_barrier=true) as
 {permits} with local check option;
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
