begin;

-- Cards need counts only for their visible runs. Keep the existing readiness
-- authority and score so opening the detail shows the same progress.
create function private.course_card_readiness(p_course_run_ids uuid[])
returns jsonb language plpgsql stable security definer set search_path = '' as $$
begin
  if not private.actor_active() then raise insufficient_privilege; end if;
  if p_course_run_ids is null or cardinality(p_course_run_ids) > 24
    or coalesce(array_ndims(p_course_run_ids), 1) <> 1
    or exists (select 1 from unnest(p_course_run_ids) as input(id) where input.id is null)
  then
    raise invalid_parameter_value using message = 'Expected up to 24 course run IDs';
  end if;

  return (
    with requested as (
      select input.id, min(input.position) as position
      from unnest(p_course_run_ids) with ordinality as input(id, position)
      group by input.id
    ), authorized as materialized (
      select run.id, requested.position
      from requested join public.course_runs run on run.id = requested.id
      where run.archived_at is null and private.readiness_access(run.id)
    ), snapshots as materialized (
      select authorized.position, private.readiness_snapshot(authorized.id) as snapshot
      from authorized
    )
    select coalesce(jsonb_agg(jsonb_build_object(
      'id', snapshot->'id', 'title', snapshot->'title', 'percentage', snapshot->'percentage',
      'completed_count', snapshot->'completed_count', 'applicable_count', snapshot->'applicable_count'
    ) order by position), '[]'::jsonb)
    from snapshots
  );
end;
$$;

create function public.course_card_readiness(p_course_run_ids uuid[])
returns jsonb language sql stable security invoker set search_path = '' as $$
  select private.course_card_readiness(p_course_run_ids)
$$;

revoke all on function private.course_card_readiness(uuid[]), public.course_card_readiness(uuid[])
  from public, anon, authenticated, service_role;
grant execute on function private.course_card_readiness(uuid[]), public.course_card_readiness(uuid[])
  to authenticated;

notify pgrst, 'reload schema';
commit;
