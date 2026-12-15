//! Single-course facts for the privileged JSON editor. The plan actor is
//! checked again here because a plan can change its own account roles.
use super::{Projection, commands::Commands};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "plan_tool_scope",
        r#"select r.id,r.organisation_id,a.id actor,a.manager,
 (select revision from private.course_teaching_outlines o where o.course_run_id=r.id and o.lecturer_id=a.id) outline_revision
 from public.course_runs r cross join private.start_actor a where a.internal and r.archived_at is null
 and exists(select from private.reader_roles where role in ('owner','admin','management'))
 and current_setting('request.path',true)='/rpc/platform_json_plan'
 and r.id::text=current_setting('luminovia.plan_tool_run',true)"#,
    ),
    Projection::new(
        "plan_tool_sessions",
        r#"select s.ends_at::text from public.course_sessions s join private.plan_tool_scope r on r.id=s.course_run_id"#,
    ),
    Projection::new(
        "plan_tool_staff",
        r#"select distinct p.id,p.display_name,p.id=r.actor own,o.revision,f.id file_id,f.original_name
 from private.plan_tool_scope r join public.jobs j on j.course_run_id=r.id and j.status<>'archived'
 join public.job_claims c on c.job_id=j.id and c.status='confirmed'
 join public.profiles p on p.id=c.lecturer_id and p.active
 left join private.course_teaching_outlines o on o.course_run_id=r.id and o.lecturer_id=p.id
 left join (select v.id,v.original_name,v.uploaded_by from public.document_versions v
 join private.learning_file_documents d on d.id=v.document_id and d.owner_id=v.uploaded_by and d.uploaded_by=v.uploaded_by
 where d.unfenced and d.deleted_at is null and d.scope='personal' and d.kind='material' and v.status='clean' and v.sha256 ~ '^[0-9a-f]{64}$') f
 on f.id=o.version_id and f.uploaded_by=p.id
 where (r.manager or p.id=r.actor) and exists(select from public.assignment_sessions s where s.claim_id=c.id and s.released_at is null)
 and (exists(select from public.user_roles u where u.user_id=p.id and u.role in ('lecturer','senior_lecturer'))
 or (exists(select from public.user_roles u where u.user_id=p.id and u.role='admin')
 and exists(select from public.user_roles u join public.role_permissions x using(role) where u.user_id=p.id and x.permission='jobs.manage')))"#,
    ),
    Projection::new(
        "plan_tool_readiness",
        r#"select s.version,s.materials_required,s.customer_required,s.contact_required,s.agreement_required,s.instructions_required,s.preparation_deadline,s.meeting_url,s.instructions
 from private.plan_tool_scope r left join private.course_readiness_settings s on s.course_run_id=r.id where r.manager"#,
    ),
    Projection::new(
        "plan_tool_editors",
        r#"select a.id from private.plan_tool_scope r join private.assessment_course a on a.id=r.id and a.staff and a.writable"#,
    ),
    Projection::new(
        "plan_tool_exam",
        r#"select s.version settings_version,s.required,e.version schedule_version,e.title,e.visible_from,e.starts_at,e.ends_at,e.pass_percent,e.published_at is not null published,
 exists(select from private.course_exam_results x where x.run_id=r.id) results,
 exists(select from private.course_submissions x where x.run_id=r.id and x.is_exam and x.withdrawn_at is null) submitted
 from private.plan_tool_editors r left join private.course_exam_settings s on s.run_id=r.id left join private.course_timed_exams e on e.run_id=r.id"#,
    ),
    Projection::new(
        "plan_tool_quiz",
        r#"select q.version,q.questions,q.pass_percent,q.max_attempts,q.published,
 exists(select from private.course_quiz_bank_sources s where s.run_id=r.id and s.quiz_version=coalesce(q.version,0)) sourced,
 exists(select from private.course_quiz_pool_blueprints s where s.run_id=r.id and s.quiz_version=coalesce(q.version,0)) pooled
 from private.plan_tool_editors r left join private.course_quizzes h on h.run_id=r.id left join private.course_quiz_versions q on q.run_id=r.id and q.version=h.version"#,
    ),
    Projection::new(
        "plan_tool_shares",
        r#"select f.id from private.learning_file_resources f join private.plan_tool_editors r on f.run_id=r.id"#,
    ),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("plan_tool_lock_","exists(select from private.plan_tool_scope)",&[
 ("profile","id","public.profiles","id=auth.uid() and active","select,update(id)"),
 ("run","id","public.course_runs","id::text=current_setting('luminovia.plan_tool_run',true) and archived_at is null","select,update(id)"),
 ("platform","singleton","private.platform_lms_settings","singleton and enabled","select,update(singleton)"),
 ("company","id","public.organisations","id in(select organisation_id from private.plan_tool_scope) and archived_at is null","select,update(id)"),
 ("premium","organisation_id","private.company_premium_settings","organisation_id in(select organisation_id from private.plan_tool_scope) and enabled and activation","select,update(organisation_id)"),
 ("roles","role,user_id","public.user_roles","user_id=auth.uid()","select,update(user_id)"),
 ("claims","id","public.job_claims","lecturer_id=auth.uid() and status='confirmed' and job_id in(select j.id from public.jobs j join private.plan_tool_scope r on r.id=j.course_run_id)","select,update(id)")
 ])
}
