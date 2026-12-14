//! Same uncommitted draft restrictions as deletion_review::authority.
//! Organizational membership is rechecked separately from the owner match.
pub(super) const ROWS: &str = r#"select d.id,d.organisation_id,d.kind
 from private.deletion_index_actor a cross join lateral (
 select r.id,r.organisation_id,'course_run'::text kind from public.course_runs r join public.course_templates t on t.id=r.template_id
 where r.organisation_id is not null and r.creation_origin='company' and r.archived_at is null and not r.published
 and t.owner_organisation_id=r.organisation_id and t.building_block_id is null and t.building_block_source_id is null
 and exists(select from private.installation_identity where edition='internal')
 and not exists(select from public.jobs where course_run_id=r.id)
 and not exists(select from private.course_readiness_settings where course_run_id=r.id)
 and not exists(select from private.course_readiness_tasks where course_run_id=r.id)
 and not exists(select from private.course_preparation_items where run_id=r.id)
 and not exists(select from private.course_workspace_settings where run_id=r.id)
    and not exists (
      select 1 from public.course_sessions session
      where session.course_run_id = r.id and session.starts_at <= statement_timestamp()
    )
    and not exists (
      select 1 from public.course_enrolments where course_run_id = r.id
      union all select 1 from public.chat_rooms where course_run_id = r.id and kind = 'participant_course'
      union all select 1 from public.course_reviews where course_run_id = r.id
      union all select 1 from public.course_sessions session
        join private.course_attendance attendance on attendance.session_id = session.id
        where session.course_run_id = r.id
      union all select 1 from private.course_class_assignments where course_id = r.id
      union all select 1 from private.learning_program_courses where course_id = r.id or curriculum_course_id = r.id
      union all select 1 from private.course_completion_records where run_id = r.id
      union all select 1 from private.course_evaluations where run_id = r.id
      union all select 1 from private.course_feedback where run_id = r.id
      union all select 1 from private.course_submissions where run_id = r.id
      union all select 1 from private.course_resources where run_id = r.id
      union all select 1 from private.course_exam_documents where run_id = r.id
      union all select 1 from private.course_timed_exams where run_id = r.id
      union all select 1 from private.course_text_exam_versions where run_id = r.id
      union all select 1 from private.course_assignments where run_id = r.id
      union all select 1 from private.course_quizzes where run_id = r.id
      union all select 1 from private.course_h5p_packages where run_id = r.id
      union all select 1 from private.course_scorm_packages where run_id = r.id
      union all select 1 from private.lti_course_registrations where run_id = r.id
      union all select 1 from private.course_content_drafts where course_run_id = r.id
      union all select 1 from private.course_content_revisions where course_run_id = r.id
      union all select 1 from private.course_welcome_revisions where course_run_id = r.id
      union all select 1 from private.training_course_delivery where course_run_id = r.id
      union all select 1 from private.course_meeting_links
        where course_run_id = r.id and (url <> '' or company_platform)
      union all select 1 from private.course_readiness_settings
        where course_run_id = r.id and (instructions <> '' or meeting_url <> '' or confirmed_at is not null)
    )
 union all select t.id,t.owner_organisation_id,'course_template'::text
 from public.course_templates t where t.owner_organisation_id is not null
 and t.building_block_id is null and t.building_block_source_id is null
 and not exists(select from public.course_runs r where r.template_id=t.id)
 ) d
 where (a.route='/rpc/deletion_resources' and a.kind=d.kind and a.client
 and d.organisation_id in(select organisation_id from private.dashboard_memberships))
 or (a.route in ('/rpc/deletion_operations','/rpc/deletion_status') and (a.manager or a.client)
 and exists(select from private.deletion_operations op where op.target_id=d.id
 and op.kind=d.kind and op.authority='company' and not op.applied and op.status<>'completed'
 and (a.route='/rpc/deletion_operations' or op.id=nullif(current_setting('luminovia.deletion_status_id',true),'')::uuid)
 and (op.actor_id=a.id or a.manager)))"#;
