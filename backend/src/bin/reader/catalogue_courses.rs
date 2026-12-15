//! Catalogue snapshots. Read only the resource selected by the transaction.
//! Course dependencies are facts, not permission to read individual learners.
use super::{Projection, commands::Commands};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "library_templates",
        r#"select t.id,t.title,t.description,t.syllabus,t.prerequisites,t.exam_required,t.archived_at,
 t.owner_organisation_id,t.building_block_id,t.building_block_source_id
 from public.course_templates t where current_setting('request.path',true)='/rpc/course_library'
 and exists(select from private.reader_identity where operational)
 and (exists(select from private.reader_grants where permission='courses.manage')
 or exists(select from private.reader_lms_clients x where x.organisation_id=t.owner_organisation_id)
 or (t.owner_organisation_id is null and exists(
 select from private.reader_lms_clients x join public.course_runs r on r.organisation_id=x.organisation_id
 where r.template_id=t.id and not exists(select from public.course_runs other
 where other.template_id=t.id and other.organisation_id is distinct from x.organisation_id)))
 or exists(select from public.course_runs r join private.delivery_scope s on s.id=r.id and s.teacher
 join private.reader_customer_runs v on v.id=r.id
 where r.template_id=t.id and (t.owner_organisation_id is null or t.owner_organisation_id=r.organisation_id)))"#,
    ),
    Projection::new(
        "library_topics",
        r#"select x.template_id,x.topic_id from public.course_template_topics x
 join private.library_templates t on t.id=x.template_id"#,
    ),
    Projection::new(
        "library_runs",
        r#"select r.id,r.template_id,r.organisation_id,r.time_zone,r.delivery_type,r.venue,r.published,
 r.teaching_language,r.creation_origin,r.own_lecturers_only,r.archived_at,r.created_at
 from public.course_runs r join private.reader_customer_runs v on v.id=r.id
 where current_setting('request.path',true)='/rpc/course_library'
 and exists(select from private.reader_identity where operational)
 and (exists(select from private.reader_grants where permission='courses.manage')
 or exists(select from private.reader_lms_clients x where x.organisation_id=r.organisation_id)
 or exists(select from private.delivery_scope s where s.id=r.id and s.teacher))"#,
    ),
    Projection::new(
        "library_customers",
        r#"select o.id,o.name,o.archived_at from public.organisations o where
 exists(select from private.library_runs r where r.organisation_id=o.id)"#,
    ),
    Projection::new(
        "library_slots",
        r#"select s.id,s.course_run_id,s.starts_at,s.ends_at from public.course_sessions s
 join private.library_runs r on r.id=s.course_run_id"#,
    ),
    Projection::new(
        "library_offers_v2",
        r#"select j.id,j.course_run_id,j.title,j.status,j.company_internal,j.claim_deadline,j.capacity,
 j.id in (select job_id from public.job_claims where lecturer_id=auth.uid() and status='confirmed') as mine
 from public.jobs j join private.library_runs r on r.id=j.course_run_id
 join private.reader_visible_jobs v on v.id=j.id join private.reader_customer_jobs c on c.id=j.id
"#,
    ),
    Projection::new(
        "library_offer_slots",
        "select s.job_id,s.starts_at from public.job_sessions s join private.library_offers_v2 j on j.id=s.job_id",
    ),
    Projection::new(
        "library_assignments",
        r#"select c.job_id,c.lecturer_id,p.display_name,c.lecturer_id=auth.uid() as mine
 from public.job_claims c join private.library_offers_v2 j on j.id=c.job_id
 left join public.profiles p on p.id=c.lecturer_id
 where c.status='confirmed' and (exists(select from private.reader_grants where permission='jobs.manage')
 or (c.lecturer_id=auth.uid() and exists(select from private.reader_roles where role in ('lecturer','senior_lecturer'))))"#,
    ),
    Projection::new(
        "library_export_runs",
        r#"select r.id,r.organisation_id,r.template_id,r.venue,r.delivery_type,r.time_zone,r.teaching_language,e.required
 from public.course_runs r join private.framework_companies c on c.listed and c.id=r.organisation_id
 join private.reader_customer_runs v on v.id=r.id
 join private.library_templates t on t.id=r.template_id and (t.owner_organisation_id is null or t.owner_organisation_id=r.organisation_id)
 left join private.course_exam_settings e on e.run_id=r.id
 where exists(select from private.reader_grants where permission='courses.manage')
 or exists(select from private.reader_lms_clients x where x.organisation_id=r.organisation_id)"#,
    ),
    Projection::new(
        "library_export_sessions",
        r#"select s.course_run_id,s.starts_at,s.ends_at from public.course_sessions s
 join private.library_export_runs r on r.id=s.course_run_id"#,
    ),
    Projection::new(
        "library_export_topics",
        r#"select x.template_id,t.kind,t.label_de,t.label_en from private.library_topics x
 join public.topics t on t.id=x.topic_id"#,
    ),
    Projection::new(
        "library_blocks",
        r#"select b.id,b.code,b.duration_days,b.duration_hours,b.notes from public.building_blocks b
 where current_setting('request.path',true)='/rpc/course_library'
 and exists(select from private.reader_identity where operational)
 and (exists(select from private.reader_grants where permission='courses.manage')
 or ((not exists(select from private.reader_roles where role='client')
 or exists(select from private.reader_installation where edition<>'internal'))
 and exists(select from public.course_templates t join public.course_runs r on r.template_id=t.id
 where t.building_block_id=b.id and (
 exists(select from private.delivery_scope s where s.id=r.id and (s.client or s.teacher))
 or exists(select from public.jobs j join private.dispatch_scope d on d.id=j.id and d.visible
 where j.course_run_id=r.id and exists(select from private.reader_roles where role in ('lecturer','senior_lecturer')))))))"#,
    ),
    Projection::new(
        "library_sources",
        r#"select s.id,s.building_block_id,s.file_name,s.sha256,s.page_count,s.content_pages,s.created_on,s.revision_on,s.is_primary
 from public.building_block_sources s join private.library_blocks b on b.id=s.building_block_id"#,
    ),
    Projection::new(
        "library_linked_runs",
        r#"select r.id,r.template_id,r.created_at,r.time_zone from public.course_runs r
 where current_setting('request.path',true)='/rpc/course_library'
 and exists(select from private.reader_grants where permission='courses.manage')"#,
    ),
    Projection::new(
        "library_linked_sessions",
        r#"select s.course_run_id,s.starts_at from public.course_sessions s
 join private.library_linked_runs r on r.id=s.course_run_id"#,
    ),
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
