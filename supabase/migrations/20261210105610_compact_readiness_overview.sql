begin;

-- Share the existing checklist calculation. Stop the overview projection
-- before assembling tasks, receipt names, meeting links and document lists.
do $migration$
declare
  source text := pg_catalog.pg_get_functiondef('private.readiness_snapshot_for_start(uuid,boolean)'::regprocedure);
  signature constant text := 'private.readiness_snapshot_for_start(p_run uuid, p_background boolean)';
  detail_start constant text := ' select coalesce(jsonb_agg(jsonb_build_object(''id'',task.id';
  receipt_filter constant text := 'filter (where not p_background and (';
  outline_call constant text := 'private.course_teaching_outline_checks(r.id,p_background,management,finish_at>now())';
begin
  if cardinality(string_to_array(source, signature)) <> 2
    or cardinality(string_to_array(source, detail_start)) <> 2
    or cardinality(string_to_array(source, receipt_filter)) <> 3
    or cardinality(string_to_array(source, outline_call)) <> 2 then
    raise exception 'Unexpected course readiness snapshot definition';
  end if;
  source := replace(source, signature, 'private.readiness_snapshot_for_start(p_run uuid, p_background boolean, p_overview boolean)');
  source := replace(source, receipt_filter, 'filter (where not p_background and not p_overview and (');
  source := replace(source, outline_call, 'private.course_teaching_outline_checks(r.id,p_background or p_overview,management,finish_at>now())');
  source := replace(source, detail_start, $projection$
 if p_overview then
   return jsonb_build_object(
     'id', r.id, 'title', (select title from public.course_templates where id=r.template_id),
     'organisation_name', case when customer_visible then (select name from public.organisations where id=r.organisation_id) end,
     'time_zone', r.time_zone, 'starts_at', start_at, 'ends_at', finish_at, 'as_of', now(),
     'status', state, 'percentage', round(100.0*done/greatest(applicable,1)),
     'applicable_count', applicable, 'completed_count', done,
     'preparation_deadline', cfg.preparation_deadline,
     'is_mine', exists (select 1 from jsonb_to_recordset(day_snapshot) day(lecturer_id uuid) where day.lecturer_id=auth.uid()),
     'checks', (select jsonb_agg(item.value - array['blocking','href'] order by item.position)
       from jsonb_array_elements(checks) with ordinality item(value,position))
   );
 end if;
 select coalesce(jsonb_agg(jsonb_build_object('id',task.id$projection$);
  execute source;
end;
$migration$;

create or replace function private.readiness_snapshot_for_start(p_run uuid, p_background boolean)
returns jsonb language sql stable security definer set search_path = '' as $$
  select private.readiness_snapshot_for_start(p_run, p_background, false);
$$;

-- Keep the scope, recency window and order shared by the legacy and compact lists.
create function private.readiness_overview_course_ids(p_include_past boolean)
returns table (id uuid, starts_at timestamptz)
language plpgsql stable security invoker set search_path = '' as $$
declare
  actor uuid := auth.uid();
  manager boolean := private.has_permission('courses.manage');
begin
  return query
    with scoped_ids as (
      select run.id from public.course_runs run where manager and run.archived_at is null
      union all
      select distinct job.course_run_id
      from public.job_claims claim join public.jobs job on job.id = claim.job_id
      where not manager and private.lecturer_actor() and claim.lecturer_id = actor
        and claim.status = 'confirmed' and job.course_run_id is not null
    )
    select run.id,
      (select s.starts_at from public.course_sessions s
       where s.course_run_id = run.id order by s.starts_at limit 1) as first_start
    from scoped_ids scoped join public.course_runs run on run.id = scoped.id
    where run.archived_at is null and private.readiness_access(run.id)
      and coalesce((select s.ends_at from public.course_sessions s
        where s.course_run_id = run.id order by s.ends_at desc limit 1), 'infinity'::timestamptz)
        >= case when p_include_past then now() - interval '30 days' else now() end
    order by first_start nulls first, run.id
    limit 250;
end;
$$;

create or replace function private.course_readiness(p_course_run_id uuid default null)
returns jsonb language plpgsql stable security definer set search_path = '' as $$
begin
  if not private.actor_active() then
    raise exception 'Active login required' using errcode = '42501';
  end if;
  if p_course_run_id is not null then
    return jsonb_build_array(private.readiness_snapshot(p_course_run_id));
  end if;
  return (select coalesce(jsonb_agg(private.readiness_snapshot(candidate.id)
    order by candidate.starts_at nulls first, candidate.id), '[]'::jsonb)
    from private.readiness_overview_course_ids(true) candidate);
end;
$$;

create function private.course_readiness_overview(p_include_past boolean)
returns jsonb language plpgsql stable security definer set search_path = '' as $$
begin
  if not private.actor_active() then
    raise exception 'Active login required' using errcode = '42501';
  end if;
  return (select coalesce(jsonb_agg(private.readiness_snapshot_for_start(candidate.id, false, true)
    order by candidate.starts_at nulls first, candidate.id), '[]'::jsonb)
    from private.readiness_overview_course_ids(p_include_past) candidate);
end;
$$;

create function public.course_readiness_overview(p_include_past boolean)
returns jsonb language sql stable security invoker set search_path = '' as $$
  select private.course_readiness_overview(p_include_past);
$$;

revoke all on function private.readiness_snapshot_for_start(uuid, boolean, boolean),
  private.readiness_overview_course_ids(boolean), private.course_readiness_overview(boolean),
  public.course_readiness_overview(boolean) from public, anon, authenticated, service_role;
grant execute on function private.course_readiness_overview(boolean),
  public.course_readiness_overview(boolean) to authenticated;

notify pgrst, 'reload schema';
commit;
