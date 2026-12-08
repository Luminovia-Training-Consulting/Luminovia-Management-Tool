begin;

-- The teaching dashboard needs one actionable check, even if the course sits
-- beyond the overview limit. Reuse the current readiness calculation after
-- matching the exact readable job and the caller's own upcoming allocation.
create function private.dashboard_next_course_preparation(p_job_id uuid)
returns jsonb language sql stable security definer set search_path = '' as $$
  with course as materialized (
    select run.id, private.readiness_snapshot(run.id) as snapshot
    from public.jobs job
    join public.course_runs run on run.id = job.course_run_id
    where job.id = p_job_id and run.archived_at is null and private.lecturer_actor()
      and exists (select 1 from private.installation_identity where edition = 'internal')
      and private.can_read_job(job.id) and private.readiness_access(run.id)
      and coalesce((
        select session.ends_at from public.course_sessions session
        where session.course_run_id = run.id order by session.ends_at desc limit 1
      ), 'infinity'::timestamptz) >= now() - interval '30 days'
      and exists (
        select from public.job_claims claim
        join public.assignment_sessions session on session.claim_id = claim.id
        where claim.job_id = job.id and claim.lecturer_id = auth.uid()
          and claim.status = 'confirmed' and session.released_at is null and session.ends_at > now()
      )
  )
  select jsonb_build_object('id', course.id, 'step', next_step.step)
  from course left join lateral (
    select jsonb_build_object('code', item->'code', 'responsible', item->'responsible') as step
    from jsonb_array_elements(course.snapshot->'checks') with ordinality as checks(item, position)
    where (item->>'applicable')::boolean and not (item->>'complete')::boolean
    order by (item->>'blocking')::boolean desc, position
    limit 1
  ) next_step on true;
$$;

create function public.dashboard_next_course_preparation(p_job_id uuid)
returns jsonb language sql stable security invoker set search_path = '' as $$
  select private.dashboard_next_course_preparation(p_job_id);
$$;

revoke all on function private.dashboard_next_course_preparation(uuid),
  public.dashboard_next_course_preparation(uuid) from public, anon, authenticated, service_role;
grant execute on function private.dashboard_next_course_preparation(uuid),
  public.dashboard_next_course_preparation(uuid) to authenticated;

notify pgrst, 'reload schema';
commit;
