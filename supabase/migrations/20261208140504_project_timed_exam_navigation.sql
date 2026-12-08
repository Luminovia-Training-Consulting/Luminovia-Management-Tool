begin;

-- Keep one source of truth for exam visibility. Navigation only needs flags
-- about the examination and never constructs a grade roster or upload draft.
do $migration$
declare
  definition text := pg_catalog.pg_get_functiondef('private.course_exam_state(uuid)'::regprocedure);
  signature_marker constant text := 'private.course_exam_state(p_run_id uuid)';
  grade_marker constant text := $old$  if required and (grader or (context->>'client')::boolean) then$old$;
begin
  if cardinality(string_to_array(definition, signature_marker)) <> 2
    or cardinality(string_to_array(definition, grade_marker)) <> 2 then
    raise exception 'Unexpected timed exam state definition';
  end if;
  definition := replace(definition, signature_marker,
    'private.course_exam_state_projection(p_run_id uuid, p_navigation boolean)');
  execute replace(definition, grade_marker, $new$  if p_navigation then
    return jsonb_build_object(
      'required', coalesce(required, false),
      'published', published,
      'open', private.course_timed_exam_open(p_run_id, statement_timestamp()),
      'can_grade', coalesce(grader, false) and private.course_submission_write_enabled(),
      'has_rows', coalesce(required, false) and (grader or coalesce((context->>'client')::boolean, false)) and exists (
        select from public.course_enrolments enrolment
        join public.profiles profile on profile.id = enrolment.user_id
        left join private.course_exam_results result
          on result.run_id = enrolment.course_run_id and result.participant_id = enrolment.user_id
        where enrolment.course_run_id = p_run_id and enrolment.status in ('enrolled', 'completed')
          and (grader or (published and result.score is not null
            and private.current_course_company_participant(p_run_id, enrolment.user_id)))
      )
    );
  end if;
  if required and (grader or (context->>'client')::boolean) then$new$);
end;
$migration$;
revoke all on function private.course_exam_state_projection(uuid, boolean) from public, anon, authenticated, service_role;

create or replace function private.course_exam_state(p_run_id uuid)
returns jsonb language sql stable security definer set search_path = '' as $$
  select private.course_exam_state_projection(p_run_id, false);
$$;

create function private.course_exam_navigation(p_run_id uuid, p_projection text)
returns jsonb language plpgsql stable security definer set search_path = '' as $$
begin
  if p_projection is distinct from 'navigation' then
    raise invalid_parameter_value using message = 'Unknown timed exam projection';
  end if;
  return private.course_exam_state_projection(p_run_id, true);
end;
$$;

create function public.course_exam_state(p_run_id uuid, p_projection text)
returns jsonb language sql stable security invoker set search_path = '' as $$
  select private.course_exam_navigation(p_run_id, p_projection);
$$;
revoke all on function private.course_exam_navigation(uuid, text), public.course_exam_state(uuid, text)
  from public, anon, authenticated, service_role;
grant execute on function private.course_exam_navigation(uuid, text), public.course_exam_state(uuid, text) to authenticated;

-- Permit the advertised read methods under the existing per-edition request
-- checks. Course membership, package and licence remain independently checked.
do $migration$
declare
  academy text := pg_catalog.pg_get_functiondef('private.require_academy_course_access()'::regprocedure);
  internal text := pg_catalog.pg_get_functiondef('private.require_portal_access_before_display_name()'::regprocedure);
  academy_marker constant text := $old$  if request_method = 'POST' and (
      (licence_status in ('active','grace') and request_path in (
        '/rpc/course_exam_state','/rpc/published_course_exam_results'))
      or (licence_status = 'active' and request_path in ($old$;
  internal_marker constant text := $old$     and current_setting('request.method', true) = 'POST'
     and current_setting('request.path', true) in ('/rpc/course_evaluations', '/rpc/course_exam_state'$old$;
begin
  if cardinality(string_to_array(academy, academy_marker)) <> 2
    or cardinality(string_to_array(internal, internal_marker)) <> 2 then
    raise exception 'Unexpected timed exam request gate';
  end if;
  execute replace(academy, academy_marker, $new$  if request_method in ('GET','HEAD','POST') and licence_status in ('active','grace') and request_path in (
    '/rpc/course_exam_state','/rpc/published_course_exam_results') then return; end if;
  if request_method = 'POST' and (
      (licence_status = 'active' and request_path in ($new$);
  execute replace(internal, internal_marker, $new$     and (current_setting('request.method', true) = 'POST' or (
       current_setting('request.method', true) in ('GET','HEAD')
       and current_setting('request.path', true) in ('/rpc/course_exam_state', '/rpc/published_course_exam_results')
     ))
     and current_setting('request.path', true) in ('/rpc/course_evaluations', '/rpc/course_exam_state'$new$);
end;
$migration$;

notify pgrst, 'reload schema';
commit;
