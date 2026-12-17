//! Optional object permissions for the restricted native removal executor.
//! Existing Storage policies and callers continue to use their assigned roles.
use std::io::{self, Write};

use sea_query::{Expr, ExprTrait, PostgresQueryBuilder, Query, QueryBuilder};

#[path = "removal_storage/access.rs"]
mod access;
#[path = "removal_storage/preflight.rs"]
mod preflight;

fn predicate(removable: bool) -> Expr {
    let mut access = Query::select();
    access
        .expr(1)
        .from_as(("private", "removal_storage_access"), "a")
        .and_where(Expr::col(("a", "bucket")).equals(("objects", "bucket_id")))
        .and_where(Expr::col(("a", "path")).equals(("objects", "name")));
    if removable {
        access.and_where(Expr::col(("a", "removable")));
    }
    Expr::exists(access)
}

pub(super) fn install(out: &mut impl Write, login: &str, accounts: bool) -> io::Result<()> {
    let executor = preflight::executor(login);
    let environment = preflight::environment();
    let create_role = preflight::create_role();
    let role_privileges = preflight::role_privileges();
    let mode = Query::select()
        .expr_as(Expr::val(accounts).cast_as("boolean"), "enabled")
        .to_string(PostgresQueryBuilder);
    let access = access::statement(accounts).to_string(PostgresQueryBuilder);
    let buckets = preflight::buckets().to_string(PostgresQueryBuilder);
    writeln!(
        out,
        r#"begin;
set local search_path=pg_catalog;
set local lock_timeout='5s';

-- The role is assigned by the Storage service only. PostgREST and GoTrue
-- must never be able to assume it on behalf of a client.
{executor};
{environment};
{create_role} \gexec
{role_privileges};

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

create or replace view private.removal_storage_mode with(security_barrier=true) as {mode};
revoke all on private.removal_storage_mode from public,anon,authenticated,service_role;
grant select on private.removal_storage_mode to "{login}";
create or replace view private.removal_storage_access with(security_barrier=true) as {access};
revoke all on private.removal_storage_access from public,anon,authenticated,service_role;
grant select on private.removal_storage_access to luminovia_removal_storage;
revoke all on storage.objects from luminovia_removal_storage;
grant select,delete on storage.objects to luminovia_removal_storage;"#
    )?;

    // A public permissive policy cannot widen these rights. An inherited
    // grant also cannot add insert or update authority for this role.
    for (suffix, policy, operation) in [
        ("read", "permissive", "select"),
        ("read_limit", "restrictive", "select"),
        ("delete", "permissive", "delete"),
        ("delete_limit", "restrictive", "delete"),
        ("block_insert", "restrictive", "insert"),
        ("block_update", "restrictive", "update"),
    ] {
        let condition = match operation {
            "insert" => "with check (false)".to_owned(),
            "update" => "using (false) with check (false)".to_owned(),
            _ => {
                let mut sql = String::new();
                PostgresQueryBuilder.prepare_expr(&predicate(operation == "delete"), &mut sql);
                format!("using ({sql})")
            }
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
        r#"create or replace view private.removal_storage_buckets with(security_barrier=true) as {buckets};
revoke all on private.removal_storage_buckets from public,anon,authenticated,service_role;
grant select on private.removal_storage_buckets to "{login}";
commit;"#
    )
}
