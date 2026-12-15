//! Only marked, direct command statements hand off to Rust. Every other
//! path, including nested legacy effects, retains the installed trigger.
use super::job_effects::Effect;
use std::io::{self, Write};

const EFFECTS: &[Effect] = &[
    hook(
        "company_course_webhook_assignment",
        "public.job_claims",
        "AFTER INSERT OR UPDATE OF status",
        r#"
       (current_setting('luminovia.milestone_write',true)='assigned' and new.status='confirmed'
         and (starts_with(current_query(),'insert into private.allocate_claims(') or starts_with(current_query(),'with changed as (insert into private.allocate_claims(')))
       or (current_setting('luminovia.milestone_write',true)='released' and new.status='cancelled'
         and new.id::text=current_setting('luminovia.release_id',true)
         and current_query()=$stmt$update private.release_write_claims set status='cancelled' where status='confirmed'$stmt$)"#,
    ),
    hook(
        "company_course_webhook_enrolment",
        "public.course_enrolments",
        "AFTER INSERT OR UPDATE OF status",
        r#"
        current_setting('luminovia.milestone_write',true)='enrolment'
        and ((starts_with(current_query(),'insert into private.enrol_write_registration(') or starts_with(current_query(),'with changed as (insert into private.enrol_write_registration('))
         or starts_with(current_query(),'update private.enrol_write_registration set status=')
         or (current_setting('request.path',true)='/rpc/assign_company_participant_courses'
            and (starts_with(current_query(),'with changed as (insert into private.participant_assign_enrolments(')
              or starts_with(current_query(),'with changed as (update private.participant_assign_enrolments set status=')))
         or (current_setting('request.path',true) in ('/rpc/enrol_learning_program','/rpc/start_learning_program_course')
            and starts_with(current_query(),'with changed as (insert into private.path_enrol_courses(')))"#,
    ),
    hook(
        "company_course_webhook_exam_document",
        "private.course_exam_documents",
        "AFTER INSERT OR UPDATE OF removed_at",
        r#"
        current_setting('luminovia.milestone_write',true)='exam_document'
        and new.audience='students' and new.removed_at is null
        and (starts_with(current_query(),'insert into private.timed_pdf_links(')
         or starts_with(current_query(),'update private.timed_pdf_links set removed_at=null '))"#,
    ),
    hook(
        "company_course_webhook_exam_setting",
        "private.course_exam_settings",
        "AFTER INSERT OR UPDATE OF required",
        r#"
        current_setting('luminovia.milestone_write',true)='exam_setting' and new.required
        and ((starts_with(current_query(),'insert into private.timed_schedule_settings(') or starts_with(current_query(),'with changed as (insert into private.timed_schedule_settings('))
         or starts_with(current_query(),'update private.timed_schedule_settings set required=')
         or (starts_with(current_query(),'insert into private.exam_lock_settings(') or starts_with(current_query(),'with changed as (insert into private.exam_lock_settings('))
         or starts_with(current_query(),'update private.exam_lock_settings set required='))"#,
    ),
    hook(
        "company_course_webhook_attendance",
        "private.course_attendance",
        "AFTER INSERT OR UPDATE",
        r#"
        current_setting('luminovia.milestone_write',true)='attendance'
        and (new.state<>'reported' or new.register_status is not null)
        and (starts_with(current_query(),'insert into private.ws_edit_attendance(')
         or starts_with(current_query(),'update private.ws_edit_attendance set state='))"#,
    ),
    hook(
        "company_course_webhook_completion",
        "private.course_completion_records",
        "AFTER INSERT OR UPDATE OF revoked_at",
        r#"
        current_setting('luminovia.milestone_write',true)='completion'
        and ((starts_with(current_query(),'insert into private.ws_edit_cert(') or starts_with(current_query(),'with changed as (insert into private.ws_edit_cert('))
         or (starts_with(current_query(),'update private.ws_edit_cert set revoked_at=') or starts_with(current_query(),'with changed as (update private.ws_edit_cert set revoked_at=')))"#,
    ),
    hook(
        "company_course_webhook_material",
        "private.course_resources",
        "AFTER INSERT OR UPDATE OF removed_at",
        r#"
        current_setting('luminovia.milestone_write',true)='material' and new.removed_at is null
        and (starts_with(current_query(),'insert into private.ws_lock_resource(')
         or starts_with(current_query(),'with changed as (insert into private.ws_lock_resource(')
         or starts_with(current_query(),'update private.ws_lock_resource set category=')
         or starts_with(current_query(),'insert into private.material_publish_shares(')
         or starts_with(current_query(),'with changed as (insert into private.material_publish_shares(')
         or starts_with(current_query(),'update private.material_publish_shares set category='))"#,
    ),
];

const fn hook(
    name: &'static str,
    table: &'static str,
    event: &'static str,
    guard: &'static str,
) -> Effect {
    Effect::new(
        table,
        event,
        name,
        "company_course_webhook_milestone",
        "e8e735fb8b0132b819b5ac4d94c01e62bba34779607063a3644866b824837f70",
        guard,
    )
}

const TEXT_EXAM: Effect = Effect::new(
    "private.course_text_exam_versions",
    "AFTER UPDATE OF published_at",
    "company_course_webhook_text_exam_published",
    "company_course_webhook_text_exam_published",
    "5ef045dab11223a496c84986a216287c8bde30c256a00d6e8dd2d764060f3a8c",
    r#"current_setting('luminovia.milestone_write',true)='text_exam'
    and current_setting('request.path',true)='/rpc/course_text_exam_action'
    and current_query()=$stmt$update private.assess_text_papers set published_at=clock_timestamp() where revision=$1 returning revision$stmt$"#,
);

pub(crate) fn trigger_pins() -> Vec<(String, String, String, String)> {
    EFFECTS
        .iter()
        .chain(std::iter::once(&TEXT_EXAM))
        .map(Effect::trigger_pin)
        .collect()
}

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    for (name, digest) in [
        (
            "enqueue_company_course_webhook(uuid,uuid,text,boolean)",
            "d36e7c6e54a46f3ac5f792c2ac2ede59c569f766136a7387f579239354abd337",
        ),
        (
            "company_course_webhook_has_scope(private.company_integration_keys,private.company_course_webhooks)",
            "62f637c12b2ecf3c3b25066816f2c5f71495ea4a084f8697c1a247687972698c",
        ),
    ] {
        writeln!(
            out,
            "select (case when encode(sha256(convert_to(pg_get_functiondef('private.{name}'::regprocedure),'UTF8')),'hex')='{digest}' then '{login}' else '' end)::regrole;"
        )?;
    }
    super::job_effects::guard(out, login, EFFECTS)?;
    super::job_effects::guard_retaining(
        out,
        login,
        &TEXT_EXAM,
        "((old.published_at IS NULL) AND (new.published_at IS NOT NULL))",
    )?;
    sources(out, login)?;
    delivery(out, login)
}

// A claim can be inserted under a savepoint. This backend holds transaction
// ID locks for the writing subtransaction and its parent.
fn sources(out: &mut impl Write, login: &str) -> io::Result<()> {
    writeln!(
        out,
        r#"create or replace view private.course_hook_source with (security_barrier=true) as
 with scope as materialized (
    select current_setting('luminovia.milestone_kind',true) kind,
        nullif(current_setting('luminovia.milestone_key',true),'')::uuid key
    where session_user='{login}'::name and current_user='authenticated'::name
        and current_setting('request.method',true)='POST' and auth.jwt()->>'role'='authenticated'
        and exists(select from private.reader_identity where operational or participant)
 ), writes as materialized (
    select transactionid xid from pg_locks where locktype='transactionid'
        and granted and mode='ExclusiveLock' and pid=pg_backend_pid()
 ), source as (
    select j.course_run_id run,s.kind,null::text audience,true clean,true required
      from scope s join public.job_claims c on c.id=s.key join public.jobs j on j.id=c.job_id
      where c.xmin in(select xid from writes) and
       ((s.kind='assigned' and c.status='confirmed' and exists(select from private.allocate_claims a where a.id=c.id))
        or (s.kind='released' and c.status='cancelled' and exists(select from private.release_write_claims t where t.id=c.id)))
    union all
    select c.course_run_id,s.kind,null,true,true
      from scope s join private.enrol_write_registration e on e.course_run_id=s.key
      join public.course_enrolments c using(course_run_id,user_id)
      where s.kind='enrolment' and c.xmin in(select xid from writes)
    union all
    select s.key,s.kind,null,true,true
      from scope s
      where s.kind='enrolment' and (
        (current_setting('request.path',true)='/rpc/assign_company_participant_courses' and exists(
          select from private.participant_assign_enrolments a join public.course_enrolments e using(course_run_id,user_id)
          where e.course_run_id=s.key and e.status='enrolled' and e.xmin in(select xid from writes)))
        or (current_setting('request.path',true) in ('/rpc/enrol_learning_program','/rpc/start_learning_program_course') and exists(
          select from private.path_enrol_courses a join public.course_enrolments e using(course_run_id,user_id)
          where e.course_run_id=s.key and e.status='enrolled' and e.xmin in(select xid from writes))))
    union all
    select s.key,s.kind,null,true,true
      from scope s
      where s.kind='text_exam' and current_setting('request.path',true)='/rpc/course_text_exam_action'
      and exists(select from private.assess_text_papers a join private.course_text_exam_versions v using(run_id,revision)
        where v.run_id=s.key and v.published_at is not null and v.xmin in(select xid from writes))
    union all
    select d.run_id,s.kind,d.audience::text,v.status='clean' and v.sha256 is not null,
        exists(select from private.course_exam_settings e where e.run_id=d.run_id and e.required)
      from scope s join private.timed_pdf_links a on a.id=s.key
      join private.course_exam_documents d on d.id=a.id join public.document_versions v on v.id=d.version_id
      where s.kind='exam_document' and d.xmin in(select xid from writes)
        and d.audience='students' and d.removed_at is null
    union all
    select e.run_id,s.kind,null,exists(select from private.course_exam_documents d
        join public.document_versions v on v.id=d.version_id where d.run_id=e.run_id
        and d.removed_at is null and d.audience='students' and v.status='clean' and v.sha256 is not null),e.required
      from scope s join private.course_exam_settings e on e.run_id=s.key
      where s.kind='exam_setting' and e.xmin in(select xid from writes)
        and (exists(select from private.timed_schedule_settings a where a.run_id=e.run_id)
         or exists(select from private.exam_lock_settings a where a.run_id=e.run_id))
    union all
    select t.course_run_id,s.kind,null,true,true
      from scope s join private.ws_edit_attendance a on a.session_id=s.key
      join private.course_attendance c using(session_id,user_id) join public.course_sessions t on t.id=a.session_id
      where s.kind='attendance' and c.xmin in(select xid from writes)
        and (c.state<>'reported' or c.register_status is not null)
    union all
    select c.run_id,s.kind,null,true,true
      from scope s join private.ws_edit_cert a on a.id=s.key join private.course_completion_records c on c.id=a.id
      where s.kind='completion' and c.xmin in(select xid from writes)
    union all
    select d.run_id,s.kind,d.audience::text,v.status='clean' and v.sha256 is not null,true
      from scope s join private.course_resources d on d.id=s.key join public.document_versions v on v.id=d.version_id
      where s.kind='material' and d.xmin in(select xid from writes) and d.removed_at is null
        and (exists(select from private.ws_lock_resource a where a.id=d.id)
         or exists(select from private.material_publish_shares a where a.id=d.id))
 )
 select r.id course_id,r.organisation_id,x.kind,x.audience,x.clean,x.required,
        i.edition='internal' internal,i.edition<>'internal' and i.modules is distinct from '["lms"]'::jsonb standard_only,
        i.installed_release,p.enabled,p.activation,p.webhook_access_epoch,p.version
 from source x join public.course_runs r on r.id=x.run join public.organisations o on o.id=r.organisation_id
 cross join private.reader_installation i
 left join private.company_premium_settings p on p.organisation_id=r.organisation_id and i.edition='internal'
 where r.published and r.archived_at is null and o.archived_at is null
 and (i.edition='internal' or (i.licensed_release=i.installed_release
     and statement_timestamp()>=i.starts_at and statement_timestamp()<i.expires_at));
revoke all on private.course_hook_source from public,anon,authenticated,service_role;
grant select(course_id,internal,standard_only,installed_release,enabled,activation,webhook_access_epoch,version,audience,clean,required)
 on private.course_hook_source to authenticated;"#
    )
}

fn delivery(out: &mut impl Write, login: &str) -> io::Result<()> {
    writeln!(
        out,
        r#"create or replace view private.course_hook_recipients with (security_barrier=true) as
 select s.id,s.premium_events,x.course_id,x.kind,x.internal,x.installed_release,x.webhook_access_epoch,x.version
 from private.course_hook_source x
 join private.company_integration_keys k on k.organisation_id=x.organisation_id
 join private.integration_authorities a on a.id=k.issued_by
 join private.company_course_webhooks s on s.integration_id=k.id
 where s.accounting_issuer is null and s.revoked_at is null and s.integration_version=k.version
 and k.revoked_at is null and k.expires_at>statement_timestamp()
 and ((x.internal and k.purpose='course-index' and a.internal_admin)
   or (not x.internal and k.purpose='academy-webhook' and a.academy_admin))
 and (x.kind in ('assigned','released') or (s.premium_events
   and ((x.internal and x.enabled and x.activation)
     or (not x.internal and (not x.standard_only or x.kind not in ('exam_document','exam_setting','text_exam','completion'))))))
 and x.clean and x.required
 and (x.kind<>'material' or x.audience in ('all','client') or (x.audience='participants' and not x.internal));
revoke all on private.course_hook_recipients from public,anon,authenticated,service_role;
grant select(id,premium_events) on private.course_hook_recipients to authenticated;
create or replace view private.course_hook_queue with (security_barrier=true) as
 select event_id,subscription_id,course_id,event_type,premium_version,academy_release_commit
 from private.company_course_webhook_deliveries d
 where session_user='{login}'::name and current_user='authenticated'::name
 and d.event_id=nullif(current_setting('luminovia.milestone_event',true),'')::uuid
 and exists(select from private.course_hook_recipients x where x.id=d.subscription_id and x.course_id=d.course_id
   and ((x.kind in ('assigned','released') and d.event_type='course.assignment_changed')
     or (x.kind='enrolment' and d.event_type='course.enrolment_changed')
     or (x.kind in ('exam_document','exam_setting','text_exam') and d.event_type='course.exam_published')
     or (x.kind='attendance' and d.event_type='course.attendance_changed')
     or (x.kind='completion' and d.event_type='course.completion_changed')
     or (x.kind='material' and d.event_type='course.material_published'))
   and d.premium_version is not distinct from
     (case when x.internal and x.kind not in ('assigned','released') then coalesce(x.webhook_access_epoch,x.version) end)
   and d.academy_release_commit is not distinct from (case when not x.internal then x.installed_release end))
 with local check option;
revoke all on private.course_hook_queue from public,anon,authenticated,service_role;
grant insert(event_id,subscription_id,course_id,event_type,premium_version,academy_release_commit)
 on private.course_hook_queue to authenticated;"#
    )
}
