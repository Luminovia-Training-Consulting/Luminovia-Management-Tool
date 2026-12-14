//! Print only. The installer must run as an operator able to see all cron jobs.
//! Intentionally single-use: never overwrite an existing schema or cursor.
use super::{JOBS, LOGIN};
use std::io::{self, Write};

pub(crate) fn emit(w: &mut impl Write) -> io::Result<()> {
    writeln!(
        w,
        r#"begin;
set local search_path='';
select (case when current_user=session_user and exists(select from pg_roles where rolname=session_user and rolsuper)
 and current_database()=current_setting('cron.database_name',true)
 and exists(select from pg_extension where extname='pg_cron')
 and exists(select from pg_roles r where r.rolname='{LOGIN}' and r.rolcanlogin
 and not (r.rolinherit or r.rolsuper or r.rolcreatedb or r.rolcreaterole or r.rolreplication or r.rolbypassrls)
 and not exists(select from pg_auth_members m where m.member=r.oid or m.roleid=r.oid))
 then '{LOGIN}' else '' end)::regrole;
create schema maintenance;
revoke all on schema maintenance from public,anon,authenticated,service_role;
grant usage on schema maintenance to {LOGIN};
create table maintenance.schedule(job text primary key,enabled boolean not null default false,last_slot bigint not null default -1);
revoke all on maintenance.schedule from public,anon,authenticated,service_role,{LOGIN};
create view maintenance.legacy with(security_barrier=true) as
 select distinct true as lock_only from cron.job where active and database=current_database() and (false"#
    )?;
    for (job, _, routine) in JOBS {
        writeln!(
            w,
            " or jobname='portal-{job}-retention' or position('{routine}' in lower(command))>0"
        )?;
    }
    writeln!(
        w,
        r#");
revoke all on maintenance.legacy from public,anon,authenticated,service_role;
grant select,update on maintenance.legacy to {LOGIN};
create view maintenance.identity with(security_barrier=true) as
 select session_user='{LOGIN}'::name and current_user=session_user
 and current_setting('role')='none' and current_setting('session_replication_role')='origin'
 and current_database()=current_setting('cron.database_name',true)
 and exists(select from pg_roles where oid=(select relowner from pg_class where oid='maintenance.legacy'::regclass) and rolsuper)
 and exists(select from private.installation_identity i where i.singleton
 and i.installation_id=nullif(current_setting('luminovia.maintenance_installation',true),'')::uuid)
 and not exists(select from maintenance.legacy) ready;
revoke all on maintenance.identity from public,anon,authenticated,service_role;
grant select on maintenance.identity to {LOGIN};
create view maintenance.cursor with(security_barrier=true) as
 select job,last_slot from maintenance.schedule where enabled and job=current_setting('luminovia.maintenance_job',true)
 and (select ready from maintenance.identity) with local check option;
revoke all on maintenance.cursor from public,anon,authenticated,service_role;
grant select,update(last_slot) on maintenance.cursor to {LOGIN};"#
    )?;
    for (job, _, _) in JOBS {
        writeln!(w, "insert into maintenance.schedule(job) values ('{job}');")?;
    }
    // Time bounds are hard upper limits on this login's DELETE rights. The
    // worker supplies its own cutoffs and cannot extend these views by SET.
    for (name, job, table, columns, guard) in [
        (
            "activity",
            "administration-activity",
            "private.administration_activity",
            "id,created_at",
            "created_at<=transaction_timestamp()-interval '720 hours'",
        ),
        (
            "plans",
            "administration-activity",
            "private.deletion_plans",
            "id,expires_at",
            "expires_at<=transaction_timestamp()",
        ),
        (
            "permits",
            "administration-activity",
            "private.deletion_permits",
            "id,expires_at",
            "expires_at<=transaction_timestamp()",
        ),
        (
            "login_attempt",
            "login-attempt",
            "private.login_attempt_budget",
            "identifier_hash,window_start",
            "window_start<transaction_timestamp()-interval '1 hour'",
        ),
        (
            "webhook",
            "company-course-webhook",
            "private.company_course_webhook_deliveries",
            "id,occurred_at",
            "occurred_at<transaction_timestamp()-interval '720 hours'",
        ),
        (
            "messages",
            "chat",
            "public.messages",
            "id,created_at,room_id",
            r#"created_at<=transaction_timestamp()-interval '8 hours'
        and exists(select from public.chat_rooms r cross join private.chat_retention_default d where r.id=x.room_id
        and coalesce(r.retention_hours,d.hours)>0
        and x.created_at<=transaction_timestamp()-make_interval(hours=>coalesce(r.retention_hours,d.hours)))
        and not exists(select from private.deletion_operations op where op.status='completed' and op.kind='message' and op.target_id=x.id)
        and exists(select from pg_trigger where tgrelid='public.messages'::regclass and tgname='permanent_deletion_fence'
          and tgenabled in ('O','A') and tgfoid='private.guard_permanent_deletion()'::regprocedure)"#,
        ),
    ] {
        view(
            w,
            name,
            table,
            columns,
            job,
            guard,
            "select,delete,update(lock_only)",
        )?;
    }
    for (name, table, columns, guard) in [
        (
            "notifications",
            "public.notifications",
            "resource_id",
            "kind='chat_message' and resource_id in (select id from maintenance.messages)",
        ),
        (
            "reactions",
            "public.message_reactions",
            "message_id",
            "message_id in (select id from maintenance.messages)",
        ),
        (
            "revisions",
            "public.chat_message_revisions",
            "message_id",
            "message_id in (select id from maintenance.messages)",
        ),
        (
            "mentions",
            "private.chat_mention_requests",
            "created_at,result->>'id' as message",
            "result->>'id' in (select id::text from maintenance.messages)",
        ),
    ] {
        view(w, name, table, columns, "chat", guard, "select,delete")?;
    }
    view(
        w,
        "tasks",
        "private.work_tasks",
        "id,source_message_id,version,updated_at,request_payload",
        "chat",
        "source_message_id in (select id from maintenance.messages)",
        "select,update(source_message_id,version,updated_at,request_payload)",
    )?;
    view(
        w,
        "defaults",
        "private.chat_retention_default",
        "hours",
        "chat",
        "true",
        "select",
    )?;
    view(
        w,
        "rooms",
        "public.chat_rooms",
        "id,retention_hours",
        "chat",
        "true",
        "select",
    )?;
    writeln!(w, "commit;")
}
fn view(
    w: &mut impl Write,
    name: &str,
    table: &str,
    columns: &str,
    job: &str,
    guard: &str,
    rights: &str,
) -> io::Result<()> {
    writeln!(
        w,
        r#"create view maintenance.{name} with(security_barrier=true) as
 select {columns},true as lock_only from {table} x
 where exists(select from maintenance.cursor where job='{job}') and ({guard});
revoke all on maintenance.{name} from public,anon,authenticated,service_role;
grant {rights} on maintenance.{name} to {LOGIN};"#
    )
}
