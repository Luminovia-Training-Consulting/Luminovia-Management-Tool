begin;

-- Read the latest end from one index entry even for courses with long schedules.
-- Overlapping sessions need not end in the same order as their start times.
create index course_sessions_run_end on public.course_sessions(course_run_id, ends_at desc);

create or replace function private.course_readiness(p_course_run_id uuid default null)
returns jsonb language plpgsql stable security definer set search_path = '' as $$
begin
  if not private.actor_active() then
    raise exception 'Active login required' using errcode = '42501';
  end if;
  if p_course_run_id is not null then
    return jsonb_build_array(private.readiness_snapshot(p_course_run_id));
  end if;

  return (
    select coalesce(jsonb_agg(private.readiness_snapshot(candidate.id)
        order by candidate.starts_at nulls first, candidate.id), '[]'::jsonb)
    from (
      select run.id,
        (select min(s.starts_at) from public.course_sessions s where s.course_run_id = run.id) as starts_at
      from public.course_runs run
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
