begin;

-- Re-enrolment may restore an existing allowance. Published grades end the
-- sitting regardless of that allowance. The submit owner still returns an
-- accepted receipt for the exact submitted version before checking this window.
create or replace function private.course_timed_exam_open_for(p_run_id uuid, p_at timestamptz, p_actor_id uuid)
returns boolean language sql stable security invoker set search_path = '' as $$
  select exists (
    select 1 from private.course_timed_exams exam
    join private.course_exam_settings setting using (run_id)
    where exam.run_id = p_run_id and setting.required and exam.published_at is null
      and p_at >= exam.starts_at and p_at < exam.ends_at
        + make_interval(mins => private.course_exam_extra_minutes(p_run_id, p_actor_id))
  );
$$;

commit;
