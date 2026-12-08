begin;

-- A company reader's access to a course does not include former participants.
-- Both published-result projections already require a current enrolment or a
-- completion. Keep records and independent teaching, management and self access.
create or replace function private.course_exam_result_visible(p_run_id uuid,p_user_id uuid)
returns boolean language plpgsql stable security invoker set search_path = '' as $$
declare context jsonb;
begin
  context := private.course_submission_context(p_run_id);
  if p_user_id = auth.uid() and (context->>'learner')::boolean then return true; end if;
  return coalesce((context->>'teacher')::boolean, false)
    or coalesce((context->>'manager')::boolean, false)
    or (
      coalesce((context->>'client')::boolean, false)
      and private.current_course_company_participant(p_run_id, p_user_id)
    );
exception when insufficient_privilege then return false;
end;
$$;

commit;
