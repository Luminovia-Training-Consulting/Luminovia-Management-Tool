begin;

-- Keep shared JSON endpoints (course planning, contacts and finance) usable
-- while the LMS-only resource types are paused. Check the discriminator in
-- the live dispatcher, including rehearsals and structural receipt replays.
-- Hold the availability lock before a mixed plan can acquire company rows.
create function private.platform_json_lms_kind(p_kind text) returns boolean
language sql immutable set search_path = '' as $$
  select p_kind in ('company_lms', 'company_class', 'learning_program',
    'course_exam_configuration', 'course_quiz_draft', 'course_curriculum_draft')
$$;
revoke all on function private.platform_json_lms_kind(text)
from public, anon, authenticated, service_role;

do $migration$
declare
  patch record;
  definition text;
begin
  for patch in select * from (values
    ('private.run_platform_json_plan(jsonb,uuid,uuid,boolean,jsonb)'::regprocedure,
      $before$    operation_action := step.operation->>'action';$before$,
      $after$    operation_action := step.operation->>'action';
    if operation_action = 'read' and private.platform_json_lms_kind(operation_kind) then
      perform private.require_platform_lms();
    end if;$after$),
    ('private.run_platform_json_plan(jsonb,uuid,uuid,boolean,jsonb)'::regprocedure,
      $before$begin
  for step in select value as operation,$before$,
      $after$begin
  select operation->>'key' into operation_key from jsonb_array_elements(p_operations) item(operation)
    where private.platform_json_lms_kind(operation->>'kind') and operation->>'action' <> 'read'
    limit 1;
  if found then perform private.lock_platform_lms(); end if;

  for step in select value as operation,$after$),
    ('private.platform_json_targets(text,text,uuid,integer)'::regprocedure,
      $before$  perform private.require_catalogue_json_actor();$before$,
      $after$  perform private.require_catalogue_json_actor();
  if private.platform_json_lms_kind(p_kind) then
    perform private.require_platform_lms();
  end if;$after$),
    ('private.course_series_classes(uuid)'::regprocedure,
      $before$    from private.course_classes c where c.organisation_id = p_organisation_id), '[]'::jsonb);$before$,
      $after$    from private.course_classes c where private.platform_lms_enabled()
      and c.organisation_id = p_organisation_id
      and ((select edition from private.installation_identity) <> 'internal'
        or private.has_permission('courses.manage')
        or private.lms_client_has_organisation(p_organisation_id))), '[]'::jsonb);$after$),
    ('private.plan_course_series(uuid,uuid,text,jsonb,uuid)'::regprocedure,
      $before$  if jsonb_array_length(p_runs) not between 2 and 12 then raise invalid_parameter_value; end if;$before$,
      $after$  if jsonb_array_length(p_runs) not between 2 and 12 then raise invalid_parameter_value; end if;
  -- Ordinary scheduling remains available. A class assignment shares the
  -- availability lock before the planner locks the organisation.
  if exists (select 1 from jsonb_array_elements(p_runs) proposed(row_data)
    where jsonb_typeof(proposed.row_data->'class_id') = 'string') then
    if internal_edition and not manages_courses
      and not private.lms_client_has_organisation(p_organisation_id) then
      raise insufficient_privilege;
    end if;
    if p_request_id is null then
      perform private.require_platform_lms();
    else
      perform private.lock_platform_lms();
    end if;
  end if;$after$)
  ) rules(signature, before, after)
  loop
    definition := pg_catalog.pg_get_functiondef(patch.signature);
    if strpos(definition, patch.before) = 0 then
      raise exception 'Unexpected platform JSON LMS integration point: %', patch.signature;
    end if;
    execute replace(definition, patch.before, patch.after);
  end loop;
end;
$migration$;

notify pgrst, 'reload schema';
commit;
