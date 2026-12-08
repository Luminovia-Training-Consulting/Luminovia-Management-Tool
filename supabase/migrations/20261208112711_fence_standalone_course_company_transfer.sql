begin;

-- Keep the owner of course work and participant history fixed. Planning dates
-- and default exam requirements can exist on a draft before any tenant use.
-- The planner calls this with the existing course row locked for update.
create function private.standalone_course_company_reassignable(p_run public.course_runs)
returns boolean language sql stable security invoker set search_path = '' as $$
  select (p_run).archived_at is null and not (p_run).published
    and not exists (
      select 1 from public.course_sessions session
      where session.course_run_id = (p_run).id and session.starts_at <= statement_timestamp()
    )
    and not exists (
      select 1 from public.course_enrolments where course_run_id = (p_run).id
      union all select 1 from public.chat_rooms where course_run_id = (p_run).id and kind = 'participant_course'
      union all select 1 from public.course_reviews where course_run_id = (p_run).id
      union all select 1 from public.course_sessions session
        join private.course_attendance attendance on attendance.session_id = session.id
        where session.course_run_id = (p_run).id
      union all select 1 from private.course_class_assignments where course_id = (p_run).id
      union all select 1 from private.learning_program_courses where course_id = (p_run).id or curriculum_course_id = (p_run).id
      union all select 1 from private.course_completion_records where run_id = (p_run).id
      union all select 1 from private.course_evaluations where run_id = (p_run).id
      union all select 1 from private.course_feedback where run_id = (p_run).id
      union all select 1 from private.course_submissions where run_id = (p_run).id
      union all select 1 from private.course_resources where run_id = (p_run).id
      union all select 1 from private.course_exam_documents where run_id = (p_run).id
      union all select 1 from private.course_timed_exams where run_id = (p_run).id
      union all select 1 from private.course_text_exam_versions where run_id = (p_run).id
      union all select 1 from private.course_assignments where run_id = (p_run).id
      union all select 1 from private.course_quizzes where run_id = (p_run).id
      union all select 1 from private.course_h5p_packages where run_id = (p_run).id
      union all select 1 from private.course_scorm_packages where run_id = (p_run).id
      union all select 1 from private.lti_course_registrations where run_id = (p_run).id
      union all select 1 from private.course_content_drafts where course_run_id = (p_run).id
      union all select 1 from private.course_content_revisions where course_run_id = (p_run).id
      union all select 1 from private.course_welcome_revisions where course_run_id = (p_run).id
      union all select 1 from private.training_course_delivery where course_run_id = (p_run).id
      union all select 1 from private.course_meeting_links
        where course_run_id = (p_run).id and (url <> '' or company_platform)
      union all select 1 from private.course_readiness_settings
        where course_run_id = (p_run).id and (instructions <> '' or meeting_url <> '' or confirmed_at is not null)
    );
$$;
revoke all on function private.standalone_course_company_reassignable(public.course_runs)
  from public, anon, authenticated, service_role;

do $migration$
declare
  planner text := pg_catalog.pg_get_functiondef('private.save_course_run(uuid,jsonb)'::regprocedure);
  enrolment text := pg_catalog.pg_get_functiondef('private.manage_course_enrolment_before_chat_autosync(uuid,uuid,text)'::regprocedure);
  planner_anchor constant text := $old$    update public.course_runs run
    set template_id = (p_payload->>'template_id')::uuid,$old$;
  enrolment_anchor constant text := '  if is_internal then perform private.lock_standard_lms_course(p_course_run_id); end if;';
begin
  if cardinality(string_to_array(planner, planner_anchor)) <> 2
     or cardinality(string_to_array(enrolment, enrolment_anchor)) <> 2 then
    raise exception 'Expected the locked standalone course and enrolment boundaries';
  end if;
  execute replace(planner, planner_anchor, $new$
    if run_row.organisation_id is distinct from nullif(p_payload->>'organisation_id', '')::uuid
       and not private.standalone_course_company_reassignable(run_row) then
      raise exception 'course_company_locked' using errcode = 'PT409';
    end if;
$new$ || planner_anchor);

  -- The early check prevents unrelated contacts from queuing on course locks.
  -- Recheck after the wait because a valid draft reassignment changes scope.
  execute replace(enrolment, enrolment_anchor, $new$  if is_internal then
    perform private.lock_standard_lms_course(p_course_run_id);
    context := private.course_workspace_context(p_course_run_id);
    if not ((context->>'manager')::boolean or (context->>'client')::boolean) then
      raise exception 'Course enrolment management required' using errcode = '42501';
    end if;
  end if;$new$);
end;
$migration$;

commit;
