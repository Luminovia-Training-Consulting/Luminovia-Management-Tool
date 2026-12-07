begin;

-- Select result candidates before checking their course permissions. Separate
-- branches let PostgreSQL use the course and participant keys for a course
-- request even if it reuses a generic function plan.
create function private.published_course_exam_results(
  p_user_id uuid, p_organisation_id uuid, p_run_id uuid
)
returns jsonb language sql stable security definer set search_path = '' as $$
  with candidates as materialized (
    select run_id, participant_id, score
    from private.course_exam_results
    where p_run_id is not null and run_id = p_run_id
      and participant_id = coalesce(p_user_id, auth.uid()) and score is not null
    union all
    select run_id, participant_id, score
    from private.course_exam_results
    where p_run_id is null
      and participant_id = coalesce(p_user_id, auth.uid()) and score is not null
  )
  select jsonb_build_object('average', round(avg(score), 2), 'results',
    coalesce(jsonb_agg(to_jsonb(visible) order by published_at desc, run_id), '[]'::jsonb))
  from (
    select r.run_id, template.title as course, exam.title, r.score,
      r.score >= exam.pass_percent as passed, exam.published_at
    from candidates r
    join private.course_timed_exams exam using (run_id)
    join private.course_exam_settings setting using (run_id)
    join public.course_runs run on run.id = r.run_id
    join public.course_templates template on template.id = run.template_id
    join public.course_enrolments enrolment on enrolment.course_run_id = r.run_id
      and enrolment.user_id = r.participant_id and enrolment.status in ('enrolled', 'completed')
    where (p_organisation_id is null or run.organisation_id = p_organisation_id)
      and setting.required and exam.published_at is not null
      and private.course_exam_result_visible(r.run_id, r.participant_id)
  ) visible;
$$;

-- Preserve the history API and keep the visibility logic shared by both reads.
create or replace function private.published_course_exam_results(
  p_user_id uuid default null, p_organisation_id uuid default null
)
returns jsonb language sql stable security invoker set search_path = '' as $$
  select private.published_course_exam_results(p_user_id, p_organisation_id, null);
$$;

-- A course request supplies all three keys. An explicit null course must not
-- turn into a request for the complete history.
create function public.published_course_exam_results(
  p_user_id uuid, p_organisation_id uuid, p_run_id uuid
)
returns jsonb language plpgsql stable security invoker set search_path = '' as $$
begin
  if p_run_id is null then
    raise invalid_parameter_value using message = 'Course is required';
  end if;
  return private.published_course_exam_results(p_user_id, p_organisation_id, p_run_id);
end;
$$;

revoke all on function private.published_course_exam_results(uuid, uuid, uuid),
  public.published_course_exam_results(uuid, uuid, uuid)
from public, anon, authenticated, service_role;
grant execute on function private.published_course_exam_results(uuid, uuid, uuid),
  public.published_course_exam_results(uuid, uuid, uuid)
to authenticated;

notify pgrst, 'reload schema';
commit;
