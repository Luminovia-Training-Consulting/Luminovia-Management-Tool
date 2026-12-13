//! Catalogue snapshots. Read only the resource selected by the transaction.
//! Course dependencies are facts, not permission to read individual learners.
use super::{Projection, commands::Commands};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "catalogue_template",
        r#"select t.id,t.title,t.description,t.syllabus,t.prerequisites,t.exam_required,t.archived_at,t.owner_organisation_id,
 t.building_block_id,t.building_block_source_id,b.amount,b.currency,b.rate_unit,
 exists(select from public.course_runs r join public.jobs j on j.course_run_id=r.id where r.template_id=t.id and j.status in ('published','filled')) as live
 from public.course_templates t join private.catalogue_actor a on a.target=t.id and a.courses
 left join private.course_template_planning_budgets b on b.template_id=t.id"#,
    ),
    Projection::new(
        "catalogue_subjects",
        r#"select s.topic_id from public.course_template_topics s join private.catalogue_template t on t.id=s.template_id"#,
    ),
    Projection::new(
        "catalogue_runs",
        r#"select r.id,r.template_id,r.organisation_id,r.time_zone,r.delivery_type,r.venue,r.teaching_language,r.published,r.archived_at,
 e.required,e.version,exists(select from private.evaluation_courses c where c.id=r.id and (c.manager or c.teacher or c.client)) as exam_editor,
 t.archived_at is null and (r.organisation_id is null or (o.id is not null and o.archived_at is null)) as available
 from public.course_runs r join private.catalogue_actor a on a.target=r.id and a.courses
 join public.course_templates t on t.id=r.template_id left join public.organisations o on o.id=r.organisation_id
 left join private.course_exam_settings e on e.run_id=r.id"#,
    ),
    Projection::new(
        "catalogue_offers",
        r#"select j.id,j.status,j.lifecycle_version from public.jobs j join private.catalogue_runs r on r.id=j.course_run_id"#,
    ),
    Projection::new(
        "catalogue_times",
        r#"select s.id,s.starts_at,s.ends_at from public.course_sessions s join private.catalogue_runs r on r.id=s.course_run_id"#,
    ),
    Projection::new(
        "catalogue_dependencies",
        r#"select r.id from private.catalogue_runs r where
 exists(select from public.course_enrolments where course_run_id=r.id) or
 exists(select from public.chat_rooms where course_run_id=r.id and kind='participant_course') or
 exists(select from public.course_reviews where course_run_id=r.id) or
 exists(select from public.course_sessions s join private.course_attendance a on a.session_id=s.id where s.course_run_id=r.id) or
 exists(select from private.course_class_assignments where course_id=r.id) or
 exists(select from private.learning_program_courses where course_id=r.id or curriculum_course_id=r.id) or
 exists(select from private.course_completion_records where run_id=r.id) or
 exists(select from private.course_evaluations where run_id=r.id) or
 exists(select from private.course_feedback where run_id=r.id) or
 exists(select from private.course_submissions where run_id=r.id) or
 exists(select from private.course_resources where run_id=r.id) or
 exists(select from private.course_exam_documents where run_id=r.id) or
 exists(select from private.course_timed_exams where run_id=r.id) or
 exists(select from private.course_text_exam_versions where run_id=r.id) or
 exists(select from private.course_assignments where run_id=r.id) or
 exists(select from private.course_quizzes where run_id=r.id) or
 exists(select from private.course_h5p_packages where run_id=r.id) or
 exists(select from private.course_scorm_packages where run_id=r.id) or
 exists(select from private.lti_course_registrations where run_id=r.id) or
 exists(select from private.course_content_drafts where course_run_id=r.id) or
 exists(select from private.course_content_revisions where course_run_id=r.id) or
 exists(select from private.course_welcome_revisions where course_run_id=r.id) or
 exists(select from private.training_course_delivery where course_run_id=r.id) or
 exists(select from private.course_meeting_links where course_run_id=r.id and (url<>'' or company_platform)) or
 exists(select from private.course_readiness_settings where course_run_id=r.id and (instructions<>'' or meeting_url<>'' or confirmed_at is not null))"#,
    ),
    Projection::new(
        "exam_editors",
        r#"select c.id,c.organisation_id,c.edition,c.expires_at from private.evaluation_courses c
 where c.id=nullif(current_setting('luminovia.catalogue_id',true),'')::uuid and (c.manager or c.teacher or c.client)"#,
    ),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("exam_lock_","exists(select from private.reader_identity where operational)",&[
 ("installation","singleton,edition","private.installation_identity","singleton","select,update(singleton)"),
 ("profile","id","public.profiles","id=auth.uid() and active","select,update(id)"),
 ("roles","role","public.user_roles","user_id=auth.uid()","select,update(role)"),
 ("course","id","public.course_runs","id in(select id from private.exam_editors)","select,update(id)"),
 ("company","id","public.organisations","id in(select organisation_id from private.exam_editors) and archived_at is null","select,update(id)"),
 ("premium","organisation_id","private.company_premium_settings","organisation_id in(select organisation_id from private.exam_editors) and enabled and activation","select,update(organisation_id)"),
 ("membership","organisation_id","public.client_organisation_memberships","organisation_id in(select organisation_id from private.exam_editors) and user_id=auth.uid() and removed_at is null","select,update(organisation_id)"),
 ("settings","run_id,required,version,updated_by,updated_at","private.course_exam_settings","run_id in(select id from private.exam_editors)","select,insert(run_id,required,version,updated_by,updated_at),update(required,version,updated_by,updated_at)"),
 ("audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and action='course.exam_requirement_changed' and resource_id in(select id from private.exam_editors)","insert")
 ])?;
    c.install("catalogue_course_","(select courses from private.catalogue_actor)",&[
 ("templates","id","public.course_templates","id=(select target from private.catalogue_actor)","select,update(id)"),
 ("offers","id,status,lifecycle_version","public.jobs","course_run_id=(select target from private.catalogue_actor)","select,update(id)"),
 ("runs","id,organisation_id,published,archived_at,venue","public.course_runs","id=(select target from private.catalogue_actor)","select,update(published,archived_at,venue)"),
 ("move","id,organisation_id","public.course_runs","id=(select target from private.catalogue_actor) and archived_at is null and not published and not exists(select from public.jobs where course_run_id=course_runs.id) and not exists(select from private.catalogue_dependencies)","select,update(organisation_id)")
 ])
}
