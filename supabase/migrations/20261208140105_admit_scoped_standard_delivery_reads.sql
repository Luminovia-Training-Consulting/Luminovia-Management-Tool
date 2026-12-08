begin;

-- Standard course schedules use the same enrolled learner authority as their
-- workspace. Admit this exact read through the Internal REST entry point.
do $$
declare definition text := pg_get_functiondef('private.require_portal_access_before_display_name()'::regprocedure);
declare fallback constant text := '  perform private.require_portal_access_before_course_evaluations();';
begin
  if strpos(definition, fallback) = 0 then raise exception 'Unexpected training delivery REST gate'; end if;
  execute replace(definition, fallback, $permit$
  if current_setting('request.path', true) = '/rpc/training_delivery_view'
    and current_setting('request.method', true) in ('GET', 'HEAD', 'POST')
    and coalesce(request_headers->>'accept-profile', 'public') = 'public'
    and coalesce(request_headers->>'content-profile', 'public') = 'public'
    and private.participant_actor() then
    return;
  end if;
$permit$ || fallback);
end;
$$;

-- Learners keep the historical schedule and venue. Reusable online joining
-- credentials are disclosed while the course has an upcoming or live session.
-- Course managers and exact assigned lecturers retain their scoped access.
do $$
declare definition text := pg_get_functiondef('private.training_delivery_view(uuid)'::regprocedure);
declare credentials constant text := 'details.config->>''mode''<>''onsite'' and sensitive.visible';
declare visible_start constant text := 'select full_access or ((access->>''teacher'')::boolean and exists (';
declare visible_end constant text := ')) as visible';
begin
  if cardinality(string_to_array(definition, credentials)) <> 5
    or cardinality(string_to_array(definition, visible_start)) <> 2
    or cardinality(string_to_array(definition, visible_end)) <> 2 then
    raise exception 'Unexpected training delivery credential projection';
  end if;
  definition := replace(definition, '  mode text;', '  mode text;' || E'\n  learner_can_join boolean := false;');
  definition := replace(definition, '  if course.course_run_id is null and not manager then return null; end if;', $join$
  if course.course_run_id is null and not manager then return null; end if;
  if (access->>'learner')::boolean and not manager then
    select exists (select 1 from public.course_sessions session
      where session.course_run_id = run.id and session.ends_at > statement_timestamp()) into learner_can_join;
  end if;$join$);
  definition := replace(definition, visible_start, 'select ((access->>''teacher'')::boolean and exists (');
  definition := replace(definition, ') sensitive', $visible$) instructor
      cross join lateral (select full_access or instructor.visible as visible,
        manager or instructor.visible or learner_can_join as meeting_visible) sensitive$visible$);
  execute replace(definition, credentials, 'details.config->>''mode''<>''onsite'' and sensitive.meeting_visible');
end;
$$;

commit;
