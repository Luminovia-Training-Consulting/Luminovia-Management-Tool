//! Guard only command statements paired with the Rust scheduling effects.
use super::job_effects::Effect;
use std::io::{self, Write};

const EFFECTS: &[Effect] = &[
    Effect::new(
        "public.course_runs",
        "AFTER INSERT OR DELETE OR UPDATE",
        "company_course_webhook_run_changed",
        "company_course_webhook_run_changed",
        "e989acb38463870ff51ee03d1da49a8ca7739bc40a7c12cc86084513a0ce57c3",
        r#"current_setting('luminovia.schedule_hook_write',true)='run' and (
         (current_setting('request.path',true) in ('/rpc/archive_course_runs','/rpc/set_course_visibility')
            and starts_with(current_query(),'update private.archive_write_runs r set published='))
         or (current_setting('request.path',true)='/rpc/academy_publish_course'
            and starts_with(current_query(),'with changed as (update private.academy_publish_run set published=true returning '))
         or (current_setting('request.path',true) in ('/rpc/import_course_json','/rpc/import_course_json_batch_item')
            and starts_with(current_query(),'with changed as (update private.import_runs set published=true '))
         or (current_setting('request.path',true)='/rpc/platform_json_plan'
            and starts_with(current_query(),'with changed as (update private.plan_cat_runs set published=true '))
         or (current_setting('request.path',true)='/rpc/save_course_run'
            and (starts_with(current_query(),'with changed as (update private.edit_run set template_id=')
              or starts_with(current_query(),'with changed as (update private.edit_run set published=true where id=')
              or starts_with(current_query(),'with changed as (update private.catalogue_course_runs set published=')))
         or (current_setting('request.path',true) in ('/rpc/manage_job_offer','/rpc/apply_job_direct_edit','/rpc/decide_company_assignment_change',
             '/rpc/course_catalogue_json_apply','/rpc/save_course_run','/rpc/review_training_block')
            and starts_with(current_query(),'with changed as (update private.lifecycle_runs set template_id=')))"#,
    ),
    Effect::new(
        "public.course_sessions",
        "AFTER INSERT OR DELETE OR UPDATE",
        "company_course_webhook_schedule_changed",
        "company_course_webhook_schedule_changed",
        "e8a675418f8ab4f00dc54047762d842c2d4865fa738a640133d99c57c3d9c8a8",
        r#"current_setting('luminovia.schedule_hook_write',true)='sessions' and (
         (current_setting('request.path',true) in ('/rpc/apply_job_direct_edit','/rpc/decide_company_assignment_change')
           and (starts_with(current_query(),'with changed as (delete from private.correct_courses ')
             or starts_with(current_query(),'with changed as (insert into private.correct_courses(')))
         or (current_setting('request.path',true)='/rpc/assignment_change_action'
           and (starts_with(current_query(),'with changed as (delete from private.replan_courses ')
             or starts_with(current_query(),'with changed as (insert into private.replan_courses(')
             or starts_with(current_query(),'with changed as (update private.replan_courses set starts_at=')))
         or (current_setting('request.path',true) in ('/rpc/manage_job_offer','/rpc/apply_job_direct_edit','/rpc/decide_company_assignment_change',
             '/rpc/course_catalogue_json_apply','/rpc/save_course_run','/rpc/review_training_block')
           and (starts_with(current_query(),'with changed as (delete from private.lifecycle_course_slots ')
             or starts_with(current_query(),'with added as (insert into private.lifecycle_course_slots('))))"#,
    ),
];

const TITLE_CHANGED: Effect = Effect::new(
    "public.course_templates",
    "AFTER UPDATE OF title",
    "company_course_webhook_template_title_changed",
    "company_course_webhook_template_title_changed",
    "537f64472dc87a17422e41713469b217d61f2f565c46e95c09942385c4651eb6",
    r#"current_setting('luminovia.schedule_hook_write',true)='template'
    and ((current_setting('request.path',true)='/rpc/save_course_template'
       and starts_with(current_query(),'with changed as (update private.edit_template set title='))
      or (current_setting('request.path',true)='/rpc/review_training_block'
       and starts_with(current_query(),'with changed as (update private.block_edit_templates set title=')))"#,
);

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    // The existing course_hooks installer verifies the shared enqueue and
    // issuer helpers. Validate the additional Academy event eligibility rule.
    writeln!(
        out,
        "select (case when encode(sha256(convert_to(pg_get_functiondef(
         'private.academy_webhook_event_available(text)'::regprocedure),'UTF8')),'hex')=
         '8321cd0c1885769edc4c9a4eccf26732eaacd2f7a010c6aba56ce1790336ea69' then '{login}' else '' end)::regrole;"
    )?;
    super::job_effects::guard(out, login, EFFECTS)?;
    super::job_effects::guard_retaining(
        out,
        login,
        &TITLE_CHANGED,
        "(old.title IS DISTINCT FROM new.title)",
    )?;
    writeln!(
        out,
        r#"create or replace view private.schedule_hook_targets with (security_barrier=true) as
 with scope as materialized (
   select event->>1 event_type,coalesce(event->>2,event->>1) delivery,(event->>0)::uuid course_id,current_setting('request.path',true) path
   from jsonb_array_elements(coalesce(nullif(current_setting('luminovia.schedule_hook_events',true),'')::jsonb,'[]')) event
   where session_user='{login}'::name and current_user='authenticated'::name
    and current_setting('request.method',true)='POST' and auth.jwt()->>'role'='authenticated'
    and exists(select from private.reader_identity where operational)
 ), requested as (
   select course_id,event_type,delivery,path from scope where event_type<>'template_title' and event_type=delivery
   union all
   select r.id,s.event_type,'course.updated'::text,s.path
   from scope s join public.course_templates t on t.id=s.course_id
   join public.course_runs r on r.template_id=t.id and r.published and r.archived_at is null
   where s.event_type='template_title' and s.delivery in ('course.updated','template_title')
   and t.xmin in(select transactionid from pg_locks where locktype='transactionid'
     and granted and mode='ExclusiveLock' and pid=pg_backend_pid())
   and ((s.path='/rpc/save_course_template' and exists(select from private.edit_template a where a.id=t.id))
     or (s.path='/rpc/review_training_block' and exists(select from private.block_edit_templates a where a.id=t.id)))
 )
 select r.id course_id,r.organisation_id,
   s.delivery event_type,
   i.edition='internal' internal,
   case when i.edition<>'internal' then i.installed_release end academy_release,
   i.edition='internal' or (i.licensed_release=i.installed_release and
     statement_timestamp()>=i.starts_at and statement_timestamp()<i.expires_at) enabled
 from requested s join public.course_runs r on r.id=s.course_id cross join private.reader_installation i
 where (case when s.event_type='cancel' then not r.published or r.archived_at is not null
        else r.published and r.archived_at is null and r.organisation_id is not null end)
 and (case when s.event_type not in ('course.schedule_changed','template_title') then
      r.xmin in(select transactionid from pg_locks where locktype='transactionid'
        and granted and mode='ExclusiveLock' and pid=pg_backend_pid())
      else true end)
 and (
   s.event_type='template_title'
   or (s.event_type in ('cancel','course.published') and (
        (s.path in ('/rpc/archive_course_runs','/rpc/set_course_visibility')
          and exists(select from private.archive_write_runs a where a.id=r.id))
        or (s.path='/rpc/save_course_run' and (
          exists(select from private.edit_run a where a.id=r.id)
          or exists(select from private.catalogue_course_runs a where a.id=r.id)))
        or (s.path='/rpc/academy_publish_course' and s.event_type='course.published'
          and exists(select from private.academy_publish_run a where a.id=r.id))
        or (s.path in ('/rpc/import_course_json','/rpc/import_course_json_batch_item','/rpc/platform_json_plan')
          and exists(select from private.authoring_runs a where a.id=r.id))))
   or (s.event_type='course.schedule_changed' and (
        (s.path in ('/rpc/apply_job_direct_edit','/rpc/decide_company_assignment_change')
          and exists(select from private.correct_runs a where a.id=r.id))
        or (s.path='/rpc/assignment_change_action'
          and exists(select from private.replan_runs a where a.id=r.id))))
   or (s.event_type in ('cancel','course.updated','course.schedule_changed')
     and s.path in ('/rpc/manage_job_offer','/rpc/apply_job_direct_edit','/rpc/decide_company_assignment_change',
        '/rpc/course_catalogue_json_apply','/rpc/save_course_run','/rpc/review_training_block')
     and exists(select from private.dispatch_scope a where a.course_run_id=r.id and a.manager and a.courses))
 );
revoke all on private.schedule_hook_targets from public,anon,authenticated,service_role;

create or replace view private.schedule_hook_cancellations with (security_barrier=true) as
 select state,lease_token from private.company_course_webhook_deliveries d
 where d.state in ('pending','cancelled') and exists(select from private.schedule_hook_targets x
   where x.course_id=d.course_id and x.event_type='cancel')
 with local check option;
revoke all on private.schedule_hook_cancellations from public,anon,authenticated,service_role;
grant select(state),update(state,lease_token) on private.schedule_hook_cancellations to authenticated;

create or replace view private.schedule_hook_recipients with (security_barrier=true) as
 select x.course_id,x.event_type,x.academy_release,s.id subscription_id
 from private.schedule_hook_targets x
 join public.organisations o on o.id=x.organisation_id and o.archived_at is null
 join private.company_integration_keys k on k.organisation_id=o.id
 join private.integration_authorities a on a.id=k.issued_by
 join private.company_course_webhooks s on s.integration_id=k.id
 where x.enabled and x.event_type<>'cancel'
 and s.accounting_issuer is null and s.revoked_at is null and s.integration_version=k.version
 and k.revoked_at is null and k.expires_at>statement_timestamp()
 and ((x.internal and k.purpose='course-index' and a.internal_admin)
   or (not x.internal and k.purpose='academy-webhook' and a.academy_admin));
revoke all on private.schedule_hook_recipients from public,anon,authenticated,service_role;
grant select on private.schedule_hook_recipients to authenticated;

create or replace view private.schedule_hook_queue with (security_barrier=true) as
 select event_id,subscription_id,course_id,event_type,academy_release_commit
 from private.company_course_webhook_deliveries d
 where exists(select from private.schedule_hook_recipients x where x.course_id=d.course_id
   and x.subscription_id=d.subscription_id and x.event_type=d.event_type
   and d.academy_release_commit is not distinct from x.academy_release)
 with local check option;
revoke all on private.schedule_hook_queue from public,anon,authenticated,service_role;
grant insert(event_id,subscription_id,course_id,event_type,academy_release_commit)
 on private.schedule_hook_queue to authenticated;"#
    )
}
