begin;

-- Start with a lecturer's own linked runs before checking per-course access.
-- Keep management's overview, the exact-course branch, and the ordering and cutoff.
create or replace function private.course_readiness(p_course_run_id uuid default null)
returns jsonb language plpgsql stable security definer set search_path = '' as $$
declare
  actor uuid := auth.uid();
  manager boolean;
begin
  if not private.actor_active() then
    raise exception 'Active login required' using errcode = '42501';
  end if;
  if p_course_run_id is not null then
    return jsonb_build_array(private.readiness_snapshot(p_course_run_id));
  end if;
  manager := private.has_permission('courses.manage');
  return (
    with scoped_ids as (
      select run.id from public.course_runs run where manager and run.archived_at is null
      union all
      select distinct job.course_run_id
      from public.job_claims claim join public.jobs job on job.id=claim.job_id
      where not manager and private.lecturer_actor() and claim.lecturer_id=actor
        and claim.status='confirmed' and job.course_run_id is not null
    )
    select coalesce(jsonb_agg(private.readiness_snapshot(candidate.id)
        order by candidate.starts_at nulls first, candidate.id), '[]'::jsonb)
    from (
      select run.id,
        (select min(s.starts_at) from public.course_sessions s where s.course_run_id = run.id) as starts_at
      from scoped_ids scoped join public.course_runs run on run.id=scoped.id
      where run.archived_at is null and private.readiness_access(run.id)
        and coalesce((
          select s.ends_at from public.course_sessions s
          where s.course_run_id = run.id order by s.ends_at desc limit 1
        ), 'infinity'::timestamptz) >= now() - interval '30 days'
      order by starts_at nulls first, run.id
      limit 250
    ) candidate
  );
end;
$$;

commit;
