begin;

-- Keep both existing projections. A compact browser view omits only the
-- selectable reviewed versions, which the manager's picker can load on entry.
do $migration$
declare
  premium text := pg_catalog.pg_get_functiondef('private.course_workspace_before_premium(uuid)'::regprocedure);
  standard text := pg_catalog.pg_get_functiondef('private.standard_course_workspace(uuid,jsonb)'::regprocedure);
  attendance_marker constant text := $old$current_setting('portal.course_workspace_projection', true) is distinct from 'browser'$old$;
  premium_marker constant text := $old$'share_options',case when (c->>'manager')::boolean$old$;
  standard_marker constant text := $old$'share_options', case when (p_context->>'manager')::boolean and run.archived_at is null$old$;
  compact_guard constant text := $new$ and current_setting('portal.course_workspace_projection', true) is distinct from 'browser_compact'$new$;
begin
  if cardinality(string_to_array(premium, attendance_marker)) <> 2
    or cardinality(string_to_array(premium, premium_marker)) <> 2
    or cardinality(string_to_array(standard, standard_marker)) <> 2 then
    raise exception 'Unexpected course workspace projection';
  end if;
  premium := replace(premium, attendance_marker,
    $new$coalesce(current_setting('portal.course_workspace_projection', true), '') not in ('browser', 'browser_compact')$new$);
  execute replace(premium, premium_marker, premium_marker || compact_guard);
  execute replace(standard, standard_marker, standard_marker || compact_guard);
end;
$migration$;

create or replace function public.course_workspace(p_run_id uuid, p_projection text)
returns jsonb language plpgsql stable security invoker
set search_path = ''
as $$
declare
  previous_projection text := current_setting('portal.course_workspace_projection', true);
  workspace jsonb;
begin
  if p_projection is null or p_projection not in ('browser', 'browser_compact') then
    raise invalid_parameter_value using message = 'Unknown course workspace projection';
  end if;
  perform set_config('portal.course_workspace_projection', p_projection, true);
  workspace := public.course_workspace(p_run_id);
  perform set_config('portal.course_workspace_projection', coalesce(previous_projection, ''), true);
  return workspace;
end;
$$;

commit;
