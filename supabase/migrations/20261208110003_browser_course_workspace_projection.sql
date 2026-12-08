begin;

-- Keep the existing workspace access, licence and disclosure paths. Only the
-- legacy attendance grid and audit history can be skipped, before building them.
do $migration$
declare
  definition text := pg_catalog.pg_get_functiondef('private.course_workspace_before_premium(uuid)'::regprocedure);
  declarations constant text := 'declare c jsonb;';
  history_guard constant text := $history$'attendance_history',case when (c->>'staff')::boolean$history$;
  attendance_grid constant text := $attendance$(select coalesce(jsonb_agg(jsonb_build_object('session_id',s.id,'state',a.state,'minutes',a.minutes,'version',coalesce(a.version,0)) order by s.starts_at),'[]') from public.course_sessions s left join private.course_attendance a on a.session_id=s.id and a.user_id=e.user_id where s.course_run_id=r.id)$attendance$;
begin
  if cardinality(string_to_array(definition, declarations)) <> 2
    or cardinality(string_to_array(definition, history_guard)) <> 2
    or cardinality(string_to_array(definition, attendance_grid)) <> 2 then
    raise exception 'Unexpected legacy course workspace attendance projection';
  end if;
  definition := replace(definition, declarations, $declarations$declare
  include_legacy_attendance boolean := current_setting('portal.course_workspace_projection', true) is distinct from 'browser';
  c jsonb;$declarations$);
  definition := replace(definition, history_guard, history_guard || ' and include_legacy_attendance');
  execute replace(definition, attendance_grid,
    'case when include_legacy_attendance then ' || attendance_grid || ' else ''[]''::jsonb end');
end;
$migration$;

-- PostgREST resolves the overload only when the caller supplies p_projection.
-- It uses the same REST path and invoker as the existing workspace request.
-- Restore the caller's projection before returning so later reads keep their scope.
create function public.course_workspace(p_run_id uuid, p_projection text)
returns jsonb language plpgsql stable security invoker
set search_path = ''
as $$
declare
  previous_projection text := current_setting('portal.course_workspace_projection', true);
  workspace jsonb;
begin
  if p_projection is distinct from 'browser' then
    raise invalid_parameter_value using message = 'Unknown course workspace projection';
  end if;
  perform set_config('portal.course_workspace_projection', p_projection, true);
  workspace := public.course_workspace(p_run_id);
  perform set_config('portal.course_workspace_projection', coalesce(previous_projection, ''), true);
  return workspace;
end;
$$;
revoke all on function public.course_workspace(uuid, text) from public, anon, authenticated, service_role;
grant execute on function public.course_workspace(uuid, text) to authenticated;

notify pgrst, 'reload schema';
commit;
