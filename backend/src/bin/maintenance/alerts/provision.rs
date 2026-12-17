//! Print-only, single-use provisioning. Writable projections are restricted
//! to due work in the selected database and never confer base-table access.
#[path = "projection_dao.rs"]
mod projection_dao;
use super::{HORIZON, LOGIN, LOOKBACK, PREPARATION_LEAD, START_LEAD};
use crate::training_dao::Scope;
use sea_query::PostgresQueryBuilder;
use std::io::{self, Write};

pub(crate) fn emit(w: &mut impl Write) -> io::Result<()> {
    writeln!(
        w,
        r#"begin;
set local search_path=pg_catalog;
select (case when current_user=session_user and exists(select from pg_roles where rolname=session_user and rolsuper)
 and current_database()=current_setting('cron.database_name',true)
 and exists(select from pg_extension where extname='pg_cron')
 and exists(select from pg_roles r where r.rolname='{LOGIN}' and r.rolcanlogin
 and not (r.rolinherit or r.rolsuper or r.rolcreatedb or r.rolcreaterole or r.rolreplication or r.rolbypassrls)
 and not exists(select from pg_auth_members m where m.member=r.oid or m.roleid=r.oid))
 then '{LOGIN}' else '' end)::regrole;
create schema portal_alerts;
revoke all on schema portal_alerts from public,anon,authenticated,service_role;
grant usage on schema portal_alerts to {LOGIN};
create table portal_alerts.schedule(singleton boolean primary key default true check(singleton),
 enabled boolean not null default false,last_slot bigint not null default -1);
revoke all on portal_alerts.schedule from public,anon,authenticated,service_role,{LOGIN};
insert into portal_alerts.schedule default values;"#
    )?;
    view(
        w,
        "legacy",
        r#"select distinct true marker from cron.job where active and database=current_database()
        and (jobname='portal-course-start-alerts' or position('send_course_start_alerts' in lower(command))>0)"#,
        "select,update",
    )?;
    view(
        w,
        "identity",
        r#"select session_user='luminovia_alerts'::name and current_user=session_user
        and current_setting('role')='none' and current_setting('session_replication_role')='origin'
        and current_database()=current_setting('cron.database_name',true)
        and exists(select from pg_roles where oid=(select relowner from pg_class where oid='portal_alerts.legacy'::regclass) and rolsuper)
        and not exists(select from portal_alerts.legacy)
        and exists(select from portal_alerts.schedule where singleton and enabled) ready
        from private.installation_identity i where i.singleton
        and i.installation_id=nullif(current_setting('luminovia.alert_installation',true),'')::uuid"#,
        "select",
    )?;
    view(
        w,
        "cursor",
        "select last_slot from portal_alerts.schedule where enabled
        and (select ready from portal_alerts.identity) with local check option",
        "select,update(last_slot)",
    )?;
    // The operator cannot grant the login write access outside the alert window
    // through this installer. Only runs with a first session in scope are visible.
    view(
        w,
        "windowed",
        &format!(
            r#"select r.id,s.starts_at,c.preparation_deadline from public.course_runs r
        cross join lateral (select starts_at from public.course_sessions where course_run_id=r.id order by starts_at limit 1) s
        left join private.course_readiness_settings c on c.course_run_id=r.id
        where exists(select from portal_alerts.cursor) and r.archived_at is null
        and (r.published or exists(select from public.jobs j where j.course_run_id=r.id and j.status in('published','filled')))
        and s.starts_at between now()-interval '{LOOKBACK} hours' and now()+interval '{HORIZON} hours'
        and (s.starts_at<=now()+interval '{START_LEAD} hours' or c.preparation_deadline<=now()+interval '{PREPARATION_LEAD} hours')"#
        ),
        "select",
    )?;
    view(
        w,
        "runs",
        "select id,true lock_only from public.course_runs
        where id in(select id from portal_alerts.windowed)",
        "select,update(lock_only)",
    )?;
    view(
        w,
        "policies",
        r#"select course_run_id,responsible_user_id,backup_user_id,version,checked_at
        from private.course_start_policies where course_run_id in(select id from portal_alerts.windowed)
        with local check option"#,
        "select,insert(course_run_id),update(checked_at)",
    )?;
    view(
        w,
        "target",
        r#"select r.id,r.organisation_id,r.time_zone,r.venue,r.delivery_type,w.starts_at,
        w.preparation_deadline from public.course_runs r join portal_alerts.windowed w on w.id=r.id
        join portal_alerts.policies p on p.course_run_id=r.id and p.checked_at=transaction_timestamp()
        where r.id=nullif(current_setting('luminovia.alert_target',true),'')::uuid"#,
        "select",
    )?;
    view(
        w,
        "staff",
        &projection_dao::staff().to_string(PostgresQueryBuilder),
        "select",
    )?;
    view(
        w,
        "alerts",
        &format!(
            r#"select id,course_run_id,deadline,stage,xmin=pg_current_xact_id_if_assigned()::xid created_here from private.course_start_alerts a
        where exists(select from portal_alerts.target t where t.id=a.course_run_id
        and a.deadline=least(t.preparation_deadline,t.starts_at-interval '{PREPARATION_LEAD} hours')
        and ((a.deadline<=now() and a.stage='course_start_escalated') or (a.deadline>now() and a.stage='course_start_due')))
        with local check option"#
        ),
        "select,insert(course_run_id,deadline,stage)",
    )?;
    view(
        w,
        "notices",
        r#"select user_id,kind,resource_id from public.notifications n
        where exists(select from portal_alerts.alerts a where a.created_here and a.id=n.resource_id and a.stage=n.kind)
        and exists(select from portal_alerts.staff s where s.id=n.user_id)
        with local check option"#,
        "insert",
    )?;
    view(
        w,
        "training_slots",
        &Scope::Alerts
            .training_slots()
            .to_string(PostgresQueryBuilder),
        "select",
    )?;
    view(
        w,
        "training_staff_slots",
        &Scope::Alerts
            .training_staff_slots()
            .to_string(PostgresQueryBuilder),
        "select",
    )?;
    view(
        w,
        "training_allocations",
        &Scope::Alerts
            .training_allocations()
            .to_string(PostgresQueryBuilder),
        "select",
    )?;
    view(
        w,
        "start_contacts",
        &Scope::Alerts
            .start_contacts()
            .to_string(PostgresQueryBuilder),
        "select",
    )?;
    view(
        w,
        "training_access_checks",
        &Scope::Alerts
            .training_access_checks()
            .to_string(PostgresQueryBuilder),
        "select",
    )?;
    view(
        w,
        "training_prepared",
        &Scope::Alerts
            .training_prepared()
            .to_string(PostgresQueryBuilder),
        "select",
    )?;
    view(
        w,
        "training_outlines",
        r#"select r.id as run_id,t.lecturer_id
 from portal_alerts.target r join private.course_teaching_outlines t on t.course_run_id=r.id
 join public.document_versions v on v.id=t.version_id and v.uploaded_by=t.lecturer_id
 join public.documents d on d.id=v.document_id and d.scope='personal' and d.kind='material'
 where d.owner_id=t.lecturer_id and d.uploaded_by=t.lecturer_id and d.deleted_at is null
 and v.status='clean' and v.sha256 ~ '^[0-9a-f]{64}$'
 and not exists(select from private.deletion_operations op where (op.kind='document' and op.target_id=d.id)
 or (op.status<>'completed' and ((op.kind='account' and op.target_id in (d.owner_id,d.uploaded_by))
 or (op.kind='job' and op.target_id=d.job_id) or (op.kind='chat_room' and op.target_id=d.room_id))))
 and not exists(select from public.document_versions dv join private.deletion_storage_fences fence
 on fence.path=dv.object_path and fence.bucket in ('portal-clean','portal-quarantine') where dv.document_id=d.id)
 and not exists(select from private.company_invoice_intakes where document_id=d.id and status='pending')
 and not exists(select from private.support_attachments where document_id=d.id)
 and not exists(select from private.accounting_customer_invoices where document_id=d.id)
 and not exists(select from private.accounting_customer_credit_notes where document_id=d.id)
 and (exists(select from private.installation_identity where edition='internal')
 or (not exists(select from private.course_exam_documents x join public.document_versions dv on dv.id=x.version_id where dv.document_id=d.id)
 and not exists(select from private.academy_course_material_intake x join public.document_versions dv on dv.id=x.version_id
 where x.purpose in ('student_exam','exam_staff','attendance_evidence') and dv.document_id=d.id)))"#,
        "",
    )?;
    view(
        w,
        "training_exam_settings",
        &crate::exam_papers::ALERT_SETTINGS,
        "select",
    )?;
    view(
        w,
        "training_paper_versions",
        &crate::exam_papers::ALERT_PAPERS,
        "select",
    )?;
    view(
        w,
        "start_allocations",
        &projection_dao::start_allocations().to_string(PostgresQueryBuilder),
        "select",
    )?;
    view(
        w,
        "start_delivery",
        &projection_dao::start_delivery().to_string(PostgresQueryBuilder),
        "select",
    )?;
    view(
        w,
        "start_delivery_slots",
        &projection_dao::start_delivery_slots().to_string(PostgresQueryBuilder),
        "select",
    )?;
    view(
        w,
        "start_settings",
        &projection_dao::start_settings().to_string(PostgresQueryBuilder),
        "select",
    )?;
    view(
        w,
        "start_people",
        &projection_dao::start_people().to_string(PostgresQueryBuilder),
        "select",
    )?;
    writeln!(w, "commit;")
}
pub(super) fn view(w: &mut impl Write, name: &str, body: &str, rights: &str) -> io::Result<()> {
    writeln!(
        w,
        "create view portal_alerts.{name} with(security_barrier=true) as {body};
        revoke all on portal_alerts.{name} from public,anon,authenticated,service_role;"
    )?;
    if !rights.is_empty() {
        writeln!(w, "grant {rights} on portal_alerts.{name} to {LOGIN};")?;
    }
    Ok(())
}
