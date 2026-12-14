//! Single organisation/course/plan facts for internal operations. These views
//! do not give customers broader access to instructor or LMS records.
use super::{Projection, commands::Commands};

pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "organisation_action_actor",
        r#"select a.id,i.installation_id,
 exists(select from private.reader_roles where role='admin') admin,
 exists(select from private.reader_grants where permission='organisations.manage') companies,
 exists(select from private.reader_grants where permission='jobs.manage') jobs,
 exists(select from private.reader_roles where role in ('lecturer','senior_lecturer')) teacher,
 exists(select from public.user_roles u join public.role_permissions p on p.role=u.role
   where u.user_id=a.id and u.role in ('owner','admin') and p.permission='users.manage') deletion_admin,
 nullif(current_setting('luminovia.organisation_target',true),'')::uuid target
 from private.reader_identity a cross join private.installation_identity i
 where a.operational and i.singleton and i.edition='internal'
 and current_setting('request.path',true) in ('/rpc/company_course_assignments','/rpc/platform_lms_settings',
 '/rpc/set_platform_lms_enabled','/rpc/retained_company_lms','/rpc/create_account_organisation','/rpc/deletion_contact_choices')"#,
    ),
    Projection::new(
        "organisation_platform_read",
        r#"select s.enabled,s.version from private.platform_lms_settings s cross join private.organisation_action_actor a
 where s.singleton and a.admin and current_setting('request.path',true)='/rpc/platform_lms_settings'"#,
    ),
    // Keep retired columns typed for in-place upgrades of the existing views.
    // The Rust reader counts scoped facts without exposing messages or identities.
    Projection::new(
        "organisation_retained_company",
        r#"select o.id,(o.archived_at is null and exists(select from private.company_premium_settings p
   where p.organisation_id=o.id and p.enabled and p.activation)) premium_enabled,
 null::bigint course_count
 from public.organisations o join private.organisation_action_actor a on a.target=o.id and a.admin
 where current_setting('request.path',true)='/rpc/retained_company_lms'
 and exists(select from private.platform_lms_settings s where s.singleton and s.enabled)"#,
    ),
    Projection::new(
        "organisation_retained_courses",
        r#"select r.id,t.title,r.archived_at,
 null::bigint sessions,null::bigint enrolments,null::bigint attendance_entries,
 null::bigint course_group_messages,null::bigint questions,null::bigint quiz_attempts,null::bigint completion_records,
 t.id is not null has_template
 from private.organisation_retained_company o join public.course_runs r on r.organisation_id=o.id
 left join public.course_templates t on t.id=r.template_id"#,
    ),
    Projection::new(
        "organisation_retained_facts",
        r#"select r.id run_id,f.kind
 from private.organisation_retained_courses r cross join lateral (
 select 0 kind from public.course_sessions s where s.course_run_id=r.id
 union all select 1 from public.course_enrolments e where e.course_run_id=r.id
 union all select 2 from private.course_attendance a join public.course_sessions s on s.id=a.session_id where s.course_run_id=r.id
 union all select 3 from public.messages m join public.chat_rooms room on room.id=m.room_id
  where room.course_run_id=r.id and room.kind='participant_course' and m.deleted_at is null
 union all select 4 from private.course_questions q where q.run_id=r.id
 union all select 5 from private.course_quiz_attempts a where a.run_id=r.id
 union all select 6 from private.course_completion_records c where c.run_id=r.id
 ) f where r.has_template"#,
    ),
    Projection::new(
        "organisation_retained_resources",
        r#"select f.run_id,v.original_name name,v.version,f.audience,f.removed_at is not null removed
 from private.organisation_retained_company o join public.course_runs r on r.organisation_id=o.id
 join private.course_resources f on f.run_id=r.id join public.document_versions v on v.id=f.version_id"#,
    ),
    Projection::new(
        "organisation_contact_plan",
        r#"select p.id,p.target_id,c.id source_id,c.organisation_id,
 (a.companies or a.deletion_admin) authorised,p.snapshot->'contact_reassignment' reassignment,
 exists(select from private.deletion_operations op where op.plan_id=p.id) confirmed
 from private.organisation_action_actor a
 join private.deletion_plans p on p.actor_id=a.id and p.kind='organisation_contact'
 left join public.organisation_contacts c on c.id=p.target_id
 where p.id=nullif(current_setting('luminovia.organisation_deletion_plan',true),'')::uuid
 and p.expires_at>statement_timestamp() and current_setting('request.path',true)='/rpc/deletion_contact_choices'"#,
    ),
    Projection::new(
        "organisation_contact_options",
        r#"select c.id,c.name,lower(c.name) sort_name from private.organisation_contact_plan p
 join public.organisation_contacts c on c.organisation_id=p.organisation_id
 and c.archived_at is null and c.id<>p.target_id where p.authorised and not p.confirmed
 and (p.reassignment->>'compatible')::boolean is true
 and ((p.reassignment->>'course_count')::bigint>0 or (p.reassignment->>'company_default_count')::bigint>0)"#,
    ),
    Projection::new(
        "organisation_company_course",
        r#"select r.id,r.organisation_id,r.archived_at is not null archived,a.id actor_id,a.jobs,a.teacher
 from private.organisation_action_actor a join public.course_runs r on r.id=a.target
 join private.dashboard_memberships m on m.organisation_id=r.organisation_id
 where current_setting('request.path',true)='/rpc/company_course_assignments'"#,
    ),
    Projection::new(
        "organisation_course_jobs",
        r#"select j.id,j.course_run_id,j.status,j.capacity,j.title,j.created_at,r.archived,r.jobs actor_jobs,
 null::bigint confirmed,
 c.company_match,c.actor_claim,c.slots,c.started,
 null::text[] confirmations
 from private.organisation_company_course r join public.jobs j on j.course_run_id=r.id
 join private.reader_job_owners owner on owner.job_id=j.id and owner.organisation_id=r.organisation_id
 left join lateral (
  select coalesce(l.organisation_id,r.organisation_id)=r.organisation_id company_match,
   c.lecturer_id=r.actor_id and r.teacher actor_claim,
   exists(select from public.assignment_sessions s where s.claim_id=c.id and s.released_at is null) slots,
   exists(select from public.assignment_sessions s where s.claim_id=c.id
     and s.released_at is null and s.starts_at<=statement_timestamp()) started
  from public.job_claims c left join private.claim_revenue_ledger l on l.claim_id=c.id
  where c.job_id=j.id and c.status='confirmed' order by c.id limit 1
 ) c on true"#,
    ),
    Projection::new(
        "organisation_schedule_course",
        r#"select r.id,r.archived,
 null::bigint job_count,null::integer max_capacity,null::bigint total_capacity,null::boolean staffed,
 null::boolean started,null::boolean upcoming,
 exists(select from public.course_sessions s join public.job_sessions offer on offer.course_session_id=s.id
   join public.jobs job on job.id=offer.job_id where s.course_run_id=r.id and job.course_run_id is distinct from r.id) foreign_offer,
 exists(select from public.course_enrolments e where e.course_run_id=r.id and (e.status='completed' or (
   e.status='enrolled' and not exists(select from private.company_premium_settings p
     join public.organisations o on o.id=p.organisation_id and o.archived_at is null
     where p.organisation_id=r.organisation_id and p.enabled and p.activation)))) restricted_enrolment,
 exists(select from private.course_completion_records c where c.run_id=r.id) completion,
 exists(select from private.course_quiz_attempts q where q.run_id=r.id) quizzes,
 exists(select from private.course_exam_documents d where d.run_id=r.id) exam_documents,
 exists(select from private.course_exam_settings e where e.run_id=r.id and e.required) exam_required,
 exists(select from private.course_readiness_settings s where s.course_run_id=r.id and s.confirmed_at is not null) ready,
 (select s.starts_at from public.course_sessions s where s.course_run_id=r.id order by s.starts_at limit 1) first_start,
 (select s.starts_at from public.course_sessions s where s.course_run_id=r.id order by s.starts_at desc limit 1) last_start
 from private.organisation_company_course r"#,
    ),
    Projection::new(
        "organisation_schedule_jobs",
        r#"select j.id,j.status,j.capacity,
 null::bigint staffed,
 exists(select from private.client_course_requests q where q.job_id=j.id and
   (q.creation_options->>'kind' is distinct from 'course_run_job'
    or q.creation_options->>'course_run_id' is distinct from r.id::text)) external_request,
 null::bigint offer_slots,null::bigint course_slots,null::boolean mismatched_slots,
 null::text[] confirmations
 from private.organisation_company_course r join public.jobs j on j.course_run_id=r.id"#,
    ),
    // The same capped occupancy facts as the old confirmations arrays.
    // Only the scoped job token leaves the view, never the claim or lecturer.
    Projection::new(
        "organisation_confirmed_slots",
        r#"select j.id job_id from private.organisation_schedule_jobs j
 cross join lateral(select from public.job_claims c
  where c.job_id=j.id and c.status='confirmed' limit 21) occupied"#,
    ),
    // A non-matching offer slot yields a null token. Neither the identity of
    // another course nor a teacher or their calendar crosses this boundary.
    Projection::new(
        "organisation_schedule_slots",
        r#"select null::uuid job_id,s.id slot
 from private.organisation_company_course r join public.course_sessions s on s.course_run_id=r.id
 union all
 select j.id job_id,s.id slot from private.organisation_company_course r
 join public.jobs j on j.course_run_id=r.id join public.job_sessions o on o.job_id=j.id
 left join public.course_sessions s on s.id=o.course_session_id and s.course_run_id=r.id
 and s.starts_at=o.starts_at and s.ends_at=o.ends_at"#,
    ),
];

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install(
       "organisation_platform_write_",
       "current_setting('request.path',true)='/rpc/set_platform_lms_enabled' and exists(select from private.organisation_action_actor where admin)",
       &[
          ("actor","id","public.profiles","id=auth.uid() and active","select,update(id)"),
          ("roles","role","public.user_roles","user_id=auth.uid() and role in ('admin','owner')","select,update(role)"),
          ("flag","enabled,version","private.platform_lms_settings","singleton","select,update(enabled,version)"),
          ("audit","actor_id,action,resource_id,details","public.audit_events",
           "actor_id=auth.uid() and action='platform.lms_changed'
            and resource_id in(select installation_id from private.organisation_action_actor)","insert"),
       ],
    )?;
    c.install(
       "organisation_create_",
       "current_setting('request.path',true)='/rpc/create_account_organisation' and exists(select from private.organisation_action_actor where companies)",
       &[
          ("org","id,name,country,time_zone,industry,city,tags,archived_at","public.organisations",
           "id in(select target from private.organisation_action_actor)","insert"),
          ("details","organisation_id,private_notes","public.organisation_private_details",
           "organisation_id in(select target from private.organisation_action_actor)","select,insert,update(private_notes)"),
          ("audit","actor_id,action,resource_id,details","public.audit_events",
           "actor_id=auth.uid() and action='organisation.saved' and resource_id in(select target from private.organisation_action_actor)","insert"),
          ("receipt","actor_id,request_id,name_fingerprint,organisation_id","private.account_organisation_creations",
           "actor_id=auth.uid() and request_id=nullif(current_setting('luminovia.organisation_create_request',true),'')::uuid","select,insert"),
       ],
    )?;
    c.install(
        "organisation_retained_",
        "exists(select from private.organisation_retained_company)",
        &[(
            "audit",
            "actor_id,action,resource_id,details",
            "public.audit_events",
            "actor_id=auth.uid() and action='company.premium_retained_data_viewed'
            and resource_id in(select id from private.organisation_retained_company)",
            "insert",
        )],
    )
}
