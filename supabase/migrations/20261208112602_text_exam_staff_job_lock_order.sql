begin;

create or replace function private.lock_course_text_exam_actor(p_run_id uuid, p_action text)
returns void language plpgsql security definer set search_path = '' as $$
declare
  who uuid := auth.uid();
  course_org uuid;
  context jsonb;
  internal boolean := (select edition from private.installation_identity) = 'internal';
  assignment_locked boolean := false;
  locked_jobs uuid[];
begin
  if who is null then raise insufficient_privilege; end if;
  if internal then
    -- Linked course edits lock offers before the run. Only use those same
    -- already-locked offers when rechecking the teacher's assignment below.
    if p_action not in ('save_answers','submit') then
      locked_jobs := array(
        select job.id from public.jobs job
        where job.course_run_id = p_run_id and exists (
          select 1 from public.job_claims claim
          where claim.job_id = job.id and claim.lecturer_id = who and claim.status = 'confirmed'
        )
        order by job.id for share of job
      );
    end if;
    perform private.lock_course_premium(p_run_id);
  else
    perform private.lock_academy_course_access();
  end if;
  perform 1 from public.profiles where id = who and active for share;
  if not found then raise insufficient_privilege; end if;
  perform 1 from public.user_roles where user_id = who order by role for share;
  select run.organisation_id into course_org from public.course_runs run
    join public.organisations company on company.id = run.organisation_id
    where run.id = p_run_id and run.archived_at is null and company.archived_at is null
    for no key update of run for share of company;
  if not found then raise insufficient_privilege; end if;
  if p_action in ('save_answers','submit') then
    perform 1 from private.company_participant_memberships
      where organisation_id = course_org and user_id = who and status = 'active' for share;
    if not found then raise insufficient_privilege; end if;
    perform 1 from public.course_enrolments
      where course_run_id = p_run_id and user_id = who and status in ('enrolled','completed') for share;
    if not found then raise insufficient_privilege; end if;
  elsif internal then
    perform 1 from public.job_claims claim
      where claim.job_id = any(locked_jobs) and claim.lecturer_id = who and claim.status = 'confirmed'
      for share of claim;
    assignment_locked := found;
  else
    -- Academy assignment administration already owns the course before
    -- acquiring its technical offer.
    perform 1 from public.job_claims claim join public.jobs job on job.id = claim.job_id
      where job.course_run_id = p_run_id and claim.lecturer_id = who and claim.status = 'confirmed'
      for share of claim, job;
    assignment_locked := found;
  end if;
  context := private.course_workspace_context(p_run_id);
  if (context->>'lms_enabled')::boolean is not true or (case
    when p_action in ('save_exam','publish') then (context->>'manager')::boolean
      or (internal and assignment_locked and (context->>'teacher')::boolean)
    when p_action = 'set_extra_time' then (context->>'manager')::boolean
    when p_action in ('save_answers','submit') then (context->>'learner')::boolean
    when internal then (context->>'manager')::boolean or (assignment_locked and (context->>'teacher')::boolean)
    else (context->>'staff')::boolean end) is not true then
    raise insufficient_privilege;
  end if;
end;
$$;

commit;
