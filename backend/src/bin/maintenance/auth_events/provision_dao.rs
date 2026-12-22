//! Offline psql provisioning scripts and SeaQuery DML builders for `auth_events`.
use luminovia_backend::invoice_repository::builder::SelectFromChecked as _;
use sea_query::{Expr, ExprTrait, PostgresQueryBuilder, Query, SelectStatement};
use std::io::{self, Write};

// SET LOCAL protocol guards, pg_catalog introspection, and psql :'installation' variable binding.
const BEGIN_GUARD_TEMPLATE: &str = r#"set local search_path=pg_catalog;
set local lock_timeout='3s';
set local statement_timeout='45s';
select (case when current_user=session_user and current_setting('session_replication_role')='origin'
 and exists(select from pg_roles where rolname=session_user and rolsuper)
 and exists(select from pg_roles r where r.rolname='{login}' and ({restricted}))
 and exists(select from pg_trigger t where ({legacy}) and {gate})
 and exists(select from pg_constraint c join pg_attribute a on a.attrelid=c.conrelid and a.attname='id'
 where c.conrelid='auth.audit_log_entries'::regclass and c.contype='p' and c.conkey=array[a.attnum])
 and exists(select from private.installation_identity where singleton and installation_id=:'installation'::uuid)
 then '{login}' else '' end)::regrole;"#;

// DDL schema/tables, GRANT/REVOKE, and psql :'installation' variable schedule insert.
const EMIT_SCHEMA_TEMPLATE: &str = r#"create schema portal_auth_events;
revoke all on schema portal_auth_events from public,anon,authenticated,service_role,{login};
grant usage on schema portal_auth_events to {login};
create table portal_auth_events.schedule(singleton boolean primary key default true check(singleton),
 installation_id uuid not null,enabled boolean not null default false);
insert into portal_auth_events.schedule(installation_id) values(:'installation'::uuid);
create table portal_auth_events.receipts(id uuid primary key);
revoke all on portal_auth_events.schedule,portal_auth_events.receipts from public,anon,authenticated,service_role,{login};
"#;

// LOCK TABLE, pg_catalog ownership/trigger introspection, and psql :'installation' variable binding.
const REFRESH_GUARD_TEMPLATE: &str = r#"lock table portal_auth_events.schedule in access exclusive mode;
select (case when exists(
 select from portal_auth_events.schedule s join pg_trigger t on (({legacy}))
 where s.singleton and s.installation_id=:'installation'::uuid
 and ((s.enabled and t.tgenabled='D') or (not s.enabled and t.tgenabled='O')))
 and exists(select from pg_namespace n join pg_roles r on r.oid=n.nspowner
 where n.nspname='portal_auth_events' and r.rolsuper)
 and not exists(select from pg_class c join pg_namespace n on n.oid=c.relnamespace
 join pg_roles r on r.oid=c.relowner where n.nspname='portal_auth_events' and not r.rolsuper)
 then '{login}' else '' end)::regrole;"#;

// GRANT/REVOKE DCL statements on portal_auth_events views.
const PORTAL_AUTH_EVENTS_GRANTS_TEMPLATE: &str = r#"revoke all on all tables in schema portal_auth_events from public,anon,authenticated,service_role,{login};
grant select on portal_auth_events.identity,portal_auth_events.pending to {login};
grant update,select on portal_auth_events.source_lock to {login};
grant insert on portal_auth_events.journal,portal_auth_events.acknowledge to {login};
grant select,delete on portal_auth_events.orphans to {login};"#;

// GRANT/REVOKE DCL statements on private auth_clear views and transaction COMMIT.
const PRIVATE_AUTH_CLEAR_GRANTS_TEMPLATE: &str = r#"revoke all on private.auth_clear_gate,private.auth_clear_pending,private.auth_clear_receipts from public,anon,authenticated,service_role,{login};
grant select on private.auth_clear_gate,private.auth_clear_pending to authenticated;
grant insert on private.auth_clear_receipts to authenticated;
commit;"#;

// LOCK TABLE, pg_catalog trigger/privilege introspection, and psql variable guard for handoff.
const HANDOFF_GUARD_TEMPLATE: &str = r#"lock table portal_auth_events.schedule in access exclusive mode;
lock table auth.audit_log_entries in share row exclusive mode;
select (case when :'confirm'='handoff-auth-events-v1'
 and ({no_clear})
 and exists(select from pg_trigger t where ({legacy}) and t.tgenabled='O')
 and exists(select from portal_auth_events.schedule where singleton and not enabled and installation_id=:'installation'::uuid)
 and not exists(select from portal_auth_events.receipts)
 and obj_description('private.journal_event'::regclass,'pg_class') collate "C"='Luminovia Rust audit producer v1 '||:'command_login'
 and has_table_privilege('{login}','portal_auth_events.journal','INSERT')
 and has_table_privilege('{login}','portal_auth_events.pending','SELECT')
 and has_table_privilege('authenticated','private.auth_clear_receipts','INSERT')
 then '{login}' else '' end)::regrole;"#;

// DDL trigger state change cannot be expressed by SeaQuery DML builders.
const DISABLE_LEGACY_TRIGGER_SQL: &str =
    "alter table auth.audit_log_entries disable trigger capture_auth_account_activity;";

// Transaction terminator for the psql handoff script.
const COMMIT_SQL: &str = "commit;";

pub(super) fn write_begin_guard(
    w: &mut impl Write,
    login: &str,
    restricted: &str,
    legacy: &str,
    refresh: bool,
) -> io::Result<()> {
    let gate = if refresh {
        "t.tgenabled in ('O','D')"
    } else {
        "t.tgenabled='O'"
    };
    let sql = BEGIN_GUARD_TEMPLATE
        .replace("{gate}", gate)
        .replace("{legacy}", legacy)
        .replace("{restricted}", restricted)
        .replace("{login}", login);
    writeln!(w, "{sql}")
}

pub(super) fn write_emit_schema(w: &mut impl Write, login: &str) -> io::Result<()> {
    let sql = EMIT_SCHEMA_TEMPLATE.replace("{login}", login);
    writeln!(w, "{sql}")
}

pub(super) fn write_refresh_guard(w: &mut impl Write, login: &str, legacy: &str) -> io::Result<()> {
    let sql = REFRESH_GUARD_TEMPLATE
        .replace("{legacy}", legacy)
        .replace("{login}", login);
    writeln!(w, "{sql}")
}

pub(super) fn write_view(
    w: &mut impl Write,
    schema: &str,
    name: &str,
    query: SelectStatement,
    write_check: bool,
) -> io::Result<()> {
    let check = if write_check {
        " with local check option"
    } else {
        ""
    };
    writeln!(
        w,
        "create or replace view {schema}.{name} with(security_barrier=true) as\n {}{check};",
        query.to_string(PostgresQueryBuilder),
    )
}

pub(super) fn write_portal_auth_events_grants(w: &mut impl Write, login: &str) -> io::Result<()> {
    writeln!(
        w,
        "{}",
        PORTAL_AUTH_EVENTS_GRANTS_TEMPLATE.replace("{login}", login)
    )
}

pub(super) fn write_private_auth_clear_grants(w: &mut impl Write, login: &str) -> io::Result<()> {
    writeln!(
        w,
        "{}",
        PRIVATE_AUTH_CLEAR_GRANTS_TEMPLATE.replace("{login}", login)
    )
}

pub(super) fn seed_receipts_sql() -> String {
    Query::insert()
        .into_table(("portal_auth_events", "receipts"))
        .columns(["id"])
        .select_from_checked(
            Query::select()
                .column("id")
                .from(("auth", "audit_log_entries"))
                .take(),
        )
        .to_string(PostgresQueryBuilder)
}

pub(super) fn enable_schedule_sql() -> String {
    Query::update()
        .table(("portal_auth_events", "schedule"))
        .value("enabled", true)
        .and_where(Expr::col("singleton"))
        .and_where(Expr::col("enabled").not())
        .to_string(PostgresQueryBuilder)
}

pub(super) fn write_handoff(
    w: &mut impl Write,
    login: &str,
    legacy: &str,
    no_clear: &str,
) -> io::Result<()> {
    let guard = HANDOFF_GUARD_TEMPLATE
        .replace("{no_clear}", no_clear)
        .replace("{legacy}", legacy)
        .replace("{login}", login);
    let seed_receipts = seed_receipts_sql();
    let enable_schedule = enable_schedule_sql();
    writeln!(
        w,
        "{guard}\n{seed_receipts};\n{DISABLE_LEGACY_TRIGGER_SQL}\n{enable_schedule};\n{COMMIT_SQL}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handoff_builds_receipts_insert_and_schedule_update_via_sea_query() {
        assert_eq!(
            seed_receipts_sql(),
            r#"INSERT INTO "portal_auth_events"."receipts" ("id") SELECT "id" FROM "auth"."audit_log_entries""#
        );
        assert_eq!(
            enable_schedule_sql(),
            r#"UPDATE "portal_auth_events"."schedule" SET "enabled" = TRUE WHERE "singleton" AND (NOT "enabled")"#
        );
    }
}
