//! Print-only, single-use provisioning. Writable projections are restricted
//! to due work in the selected database and never confer base-table access.
use super::LOGIN;
#[path = "../../reader/audit_producers.rs"]
mod audit_producers;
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
create schema portal_publication;
revoke all on schema portal_publication from public,anon,authenticated,service_role;
grant usage on schema portal_publication to {LOGIN};
create table portal_publication.schedule(family text primary key check(family in ('course','job')),
 enabled boolean not null default false,last_slot bigint not null default -1);
revoke all on portal_publication.schedule from public,anon,authenticated,service_role,{LOGIN};
insert into portal_publication.schedule(family) values ('course'),('job');"#
    )?;
    view(
        w,
        "legacy",
        r#"select distinct true marker from cron.job where active and database=current_database()
 and (jobname in ('portal-job-publication','portal-course-curriculum-publication')
 or position('run_scheduled_job_publications' in lower(command))>0
 or position('run_scheduled_course_publications' in lower(command))>0)"#,
        "select,update",
    )?;
    view(
        w,
        "identity",
        r#"select i.edition='internal' internal,
 session_user='luminovia_publication'::name and current_user=session_user
 and current_setting('role')='none' and current_setting('session_replication_role')='origin'
 and current_database()=current_setting('cron.database_name',true)
 and exists(select from pg_roles where oid=(select relowner from pg_class where oid='portal_publication.legacy'::regclass) and rolsuper)
 and not exists(select from portal_publication.legacy)
 and not exists(select from portal_publication.schedule where not enabled)
 and exists(select from portal_publication.schedule where family='job')
 and exists(select from portal_publication.schedule where family='course') ready
 from private.installation_identity i where i.singleton
 and i.installation_id=nullif(current_setting('luminovia.publication_installation',true),'')::uuid"#,
        "select",
    )?;
    view(
        w,
        "cursor",
        r#"select family,last_slot from portal_publication.schedule
 where family=current_setting('luminovia.publication_family',true) and enabled
 and (select ready from portal_publication.identity) with local check option"#,
        "select,update(last_slot)",
    )?;
    view(
        w,
        "scope",
        r#"select family,(select internal from portal_publication.identity) internal,
 nullif(current_setting('luminovia.publication_target',true),'')::uuid target,
 nullif(current_setting('luminovia.publication_published',true),'')::int published,
 nullif(current_setting('luminovia.publication_draft',true),'')::int draft,
 current_setting('luminovia.publication_stage',true) stage from portal_publication.cursor
 where family='course' or (select internal from portal_publication.identity)"#,
        "",
    )?;
    view(w,"due_reviews","select run_id,published_version,draft_version,publish_at from private.course_curriculum_reviews
       where state='scheduled' and publish_at<=clock_timestamp() and exists(select from portal_publication.scope where family='course')","select")?;
    view(w,"due_jobs","select job_id,state,reviewed_by,opens_at,selection_ends_at from private.job_publication_plans
       where ((state='scheduled' and opens_at<=clock_timestamp()) or (state='active' and selection_ends_at<=clock_timestamp()))
        and exists(select from portal_publication.scope where family='job')","select")?;
    view(
        w,
        "target",
        r#"select s.*,r.organisation_id company,d.scheduler_id actor,null::uuid request_id
 from portal_publication.scope s join private.course_curriculum_reviews d on (d.run_id,d.published_version,d.draft_version)=(s.target,s.published,s.draft)
 join public.course_runs r on r.id=s.target where s.family='course' and d.publish_at<=clock_timestamp() and (d.state='scheduled' or (d.state in ('published','blocked') and d.xmin in(select transactionid from pg_locks where locktype='transactionid' and mode='ExclusiveLock' and granted and pid=pg_backend_pid())))
 union all
 select s.*,r.organisation_id,p.reviewed_by,p.worker_request_id from portal_publication.scope s
 join private.job_publication_plans p on p.job_id=s.target join public.jobs j on j.id=s.target
 left join public.course_runs r on r.id=j.course_run_id
 where s.family='job' and ((s.stage='open' and p.opens_at<=clock_timestamp() and p.state='scheduled')
 or (s.stage='close' and p.selection_ends_at<=clock_timestamp() and p.state='active')
 or (p.xmin in(select transactionid from pg_locks where locktype='transactionid' and mode='ExclusiveLock' and granted and pid=pg_backend_pid())
 and ((s.stage='open' and p.state in ('blocked','active','released')) or (s.stage='close' and p.state in ('released','expired')))))"#,
        "",
    )?;
    let locks = [
        (
            "pin",
            "installation_id",
            "private.installation_identity",
            "singleton and exists(select from portal_publication.scope where family='course')",
        ),
        (
            "runs",
            "id",
            "public.course_runs",
            "id in(select run_id from portal_publication.due_reviews)",
        ),
        (
            "jobs",
            "id,status",
            "public.jobs",
            "id in(select job_id from portal_publication.due_jobs)",
        ),
        (
            "company",
            "id",
            "public.organisations",
            "archived_at is null and id in(select t.company from portal_publication.target t where t.family='job' or exists(select from public.course_runs r where r.id=t.target and r.archived_at is null))",
        ),
        (
            "premium",
            "organisation_id",
            "private.company_premium_settings",
            "enabled and activation and organisation_id in(select company from portal_publication.target where family='course' and internal)",
        ),
        (
            "platform",
            "singleton",
            "private.platform_lms_settings",
            "singleton and enabled and exists(select from portal_publication.target where family='course' and internal)",
        ),
        (
            "reviewer",
            "id",
            "public.profiles",
            "active and id in(select actor from portal_publication.target)",
        ),
        (
            "roles",
            "role",
            "public.user_roles",
            "user_id in(select id from portal_publication.reviewer)",
        ),
        (
            "permissions",
            "role",
            "public.role_permissions",
            "role in(select role from portal_publication.roles) and permission in(select family||'s.manage' from portal_publication.target)",
        ),
    ];
    for (name, fields, table, gate) in locks {
        view(
            w,
            name,
            &format!("select {fields},true lock_only from {table} where {gate}"),
            "select,update(lock_only)",
        )?;
    }
    view(
        w,
        "licence",
        r#"select a.installation_id from private.installation_verified_licence l
 join private.academy_course_access a using(installation_id) join portal_publication.pin i using(installation_id)
 where l.terms->>'release_commit'=a.release_commit and statement_timestamp()>=l.starts_at and statement_timestamp()<l.expires_at"#,
        "select",
    )?;
    view(
        w,
        "course_authority",
        r#"select * from portal_publication.target t where t.family='course'
 and exists(select from portal_publication.company) and exists(select from portal_publication.permissions)
 and ((internal and exists(select from portal_publication.platform) and exists(select from portal_publication.premium))
 or (not internal and exists(select from portal_publication.licence)))"#,
        "",
    )?;
    view(
        w,
        "review",
        r#"select scheduler_id,state,publish_at from private.course_curriculum_reviews d
 where (d.run_id,d.published_version,d.draft_version) in(select target,published,draft from portal_publication.target where family='course')
 and state in ('scheduled','blocked','published') with local check option"#,
        "select,update(state)",
    )?;
    view(
        w,
        "draft",
        r#"select course_run_id,content,true lock_only from private.course_content_drafts
 where (course_run_id,base_version,version) in (select target,published,draft from portal_publication.course_authority)"#,
        "select,delete,update(lock_only)",
    )?;
    view(
        w,
        "revisions",
        r#"select course_run_id,version,content,published_by from private.course_content_revisions r
 where exists(select from portal_publication.course_authority t join portal_publication.draft d on d.course_run_id=t.target
 where t.target=r.course_run_id and r.published_by=t.actor and r.version=t.published+1 and r.content=d.content)
 with local check option"#,
        "insert",
    )?;
    view(
        w,
        "enrolments",
        r#"select course_content_version from public.course_enrolments e where status='enrolled'
 and exists(select from portal_publication.course_authority t join private.course_content_revisions r
 on r.course_run_id=t.target and r.version=t.published+1 and r.published_by=t.actor
 where e.course_run_id=t.target and (e.course_content_version is null or e.course_content_version=r.version)) with local check option"#,
        "select,update(course_content_version)",
    )?;
    let audit = sea_query::Query::select()
        .columns(["actor_id", "action", "resource_id", "details"])
        .from_as(("public", "audit_events"), "a")
        .and_where(audit_filter())
        .to_string(sea_query::PostgresQueryBuilder);
    view(
        w,
        "audit",
        &format!("{audit} with local check option"),
        "insert",
    )?;
    audit_views(w)?;
    super::job_views::install(w)?;
    writeln!(w, "commit;")
}
fn audit_filter() -> sea_query::Expr {
    use sea_query::{Expr, ExprTrait, Query};
    let event = |family: &str, action: &str| {
        Expr::col(("t", "family"))
            .eq(family)
            .and(Expr::col(("a", "action")).eq(action))
    };
    let blocked = Expr::col(("a", "actor_id")).is_null().and(
        event("course", "course.content.review_blocked")
            .or(event("job", "job.publication.blocked")),
    );
    let published = Expr::col(("a", "actor_id")).equals(("t", "actor")).and(
        event("course", "course.content.published").or(event("job", "job.lifecycle.published")),
    );
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("portal_publication", "target"), "t")
            .and_where(Expr::col(("t", "target")).equals(("a", "resource_id")))
            .and_where(blocked.or(published))
            .take(),
    )
}
fn audit_views(w: &mut impl Write) -> io::Result<()> {
    audit_producers::PUBLICATION.source(w, LOGIN, audit_filter())?;
    audit_producers::PUBLICATION.target(w, LOGIN)?;
    audit_producers::install(w, LOGIN)
}
pub(super) fn view(w: &mut impl Write, name: &str, body: &str, rights: &str) -> io::Result<()> {
    writeln!(
        w,
        "create view portal_publication.{name} with(security_barrier=true) as {body};
        revoke all on portal_publication.{name} from public,anon,authenticated,service_role;"
    )?;
    if !rights.is_empty() {
        writeln!(w, "grant {rights} on portal_publication.{name} to {LOGIN};")?;
    }
    Ok(())
}

/// Print an atomic update for an existing, paused scheduler. Never recreate
/// the schema, schedule, cursor or journal rows. Refresh the audit gates
/// together with the job views so both writer generations remain usable.
pub(crate) fn refresh_job_views(w: &mut impl Write) -> io::Result<()> {
    writeln!(
        w,
        r#"begin;
set local search_path=pg_catalog;
set local lock_timeout='3s';
select pg_advisory_xact_lock(hashtextextended('luminovia:publication-cutover',0));
lock table portal_publication.schedule in access exclusive mode nowait;
select (case when current_user=session_user and exists(select from pg_roles where rolname=session_user and rolsuper)
 and current_database()=current_setting('cron.database_name',true)
 and exists(select from pg_namespace where nspname='portal_publication' and nspowner=session_user::regrole)
 and exists(select from pg_roles r where r.rolname='{LOGIN}' and r.rolcanlogin
 and not (r.rolinherit or r.rolsuper or r.rolcreatedb or r.rolcreaterole or r.rolreplication or r.rolbypassrls)
 and not exists(select from pg_auth_members m where m.member=r.oid or m.roleid=r.oid))
 and not exists(select from pg_stat_activity where datname=current_database() and usename='{LOGIN}')
 and not exists(select from portal_publication.schedule where enabled)
 and exists(select from portal_publication.schedule where family='job')
 and exists(select from portal_publication.schedule where family='course')
 and not exists(select from pg_class where relnamespace='portal_publication'::regnamespace and relowner<>session_user::regrole)
 then '{LOGIN}' else '' end)::regrole;"#
    )?;
    for view in [
        "notices",
        "credentials",
        "contract_facts",
        "candidates",
        "topics",
        "claims",
        "slots",
        "offer",
        "job",
        "receipts",
        "publish",
        "permitted",
        "plan",
    ] {
        writeln!(w, "drop view if exists portal_publication.{view} restrict;")?;
    }
    audit_views(w)?;
    super::job_views::install(w)?;
    writeln!(w, "commit;")
}

#[test]
fn refresh_keeps_legacy_and_bound_receipts_without_touching_scheduler_state() {
    use sha2::{Digest, Sha256};
    let mut bytes = Vec::new();
    refresh_job_views(&mut bytes).unwrap();
    let script = String::from_utf8(bytes).unwrap();
    let current =
        luminovia_backend::invoice_repository::worker_receipts_dao::publication_audit_signature();
    let current_hash = format!("{:x}", Sha256::digest(current.as_bytes()));
    for hash in [
        "6dadae54882eceacd0b2be5673f7c75ccbb4d2fa9f6e093b413c701bc1014a48",
        current_hash.as_str(),
    ] {
        // One signature each in source view, journal target and trigger fence.
        assert!(script.matches(hash).count() >= 3);
    }
    assert!(!script.contains("update portal_publication.schedule"));
}
