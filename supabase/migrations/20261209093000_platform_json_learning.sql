begin;

-- Expose only ordinary operational configuration. Meeting links and contact
-- notes are retained by their native editors and never returned in a plan.
create function private.platform_json_learning_snapshot(p_kind text, p_id uuid)
returns jsonb language plpgsql stable security invoker set search_path = '' as $$
declare
  company_id uuid;
  values_json jsonb;
  native_revision text;
  programme private.learning_programs;
  curriculum jsonb;
begin
  if not coalesce(private.actor_active(), false) then raise insufficient_privilege; end if;
  case p_kind
  when 'company_class' then
    select class.organisation_id, class.xmin::text,
      jsonb_build_object('organisation_id', class.organisation_id, 'name', class.name)
    into company_id, native_revision, values_json
    from private.course_classes class where class.id = p_id;
    if not found or not coalesce(private.company_lms_class_allowed(company_id), false) then
      raise insufficient_privilege;
    end if;
  when 'company_contact' then
    if not coalesce(private.has_permission('organisations.manage'), false) then
      raise insufficient_privilege;
    end if;
    select contact.xmin::text, jsonb_build_object('organisation_id', contact.organisation_id,
      'name', contact.name, 'position', contact.position, 'email', contact.email,
      'phone', contact.phone, 'archived', contact.archived_at is not null)
    into native_revision, values_json from public.organisation_contacts contact where contact.id = p_id;
    if not found then raise insufficient_privilege; end if;
  when 'learning_program' then
    select * into programme from private.learning_programs where id = p_id;
    if not found or not coalesce(private.learning_program_manager(programme.organisation_id), false)
        or not coalesce(private.standard_lms_read_enabled(programme.organisation_id), false) then
      raise insufficient_privilege;
    end if;
    native_revision := programme.version::text;
    curriculum := private.learning_program_curriculum(p_id);
    -- Use course order for portable steps. The retained curriculum identity
    -- still identifies a step when its course was subsequently removed.
    select jsonb_build_object('organisation_id', programme.organisation_id, 'title', programme.title,
      'description', programme.description, 'sequential', programme.sequential,
      'archived', programme.archived_at is not null,
      'course_ids', coalesce(jsonb_agg(step.course_id order by step.position), '[]'::jsonb),
      'path_rules', (select coalesce(jsonb_agg(jsonb_build_object('position', rule.position::integer,
        'mode', rule.value->'mode', 'requires', rule.value->'positions') order by rule.position::integer), '[]'::jsonb)
        from jsonb_each(programme.path_rules) as rule(position,value)),
      'curriculum', case when curriculum is not null then (curriculum - array['revision','steps']) ||
        jsonb_build_object('steps', coalesce(jsonb_agg(curriculum->'steps'->step.curriculum_course_id::text
          order by step.position), '[]'::jsonb)) end)
    into values_json from private.learning_program_courses step where step.program_id = p_id;
  else
    raise invalid_parameter_value using message = 'Unknown learning resource';
  end case;

  return jsonb_build_object('id', p_id, 'revision', encode(sha256(convert_to(jsonb_build_array(
    p_kind, p_id, native_revision, values_json)::text, 'UTF8')), 'hex'), 'values', values_json);
end;
$$;

-- Use the same native lock order and active role checks as each interactive
-- editor. The enclosing platform dispatcher owns atomic plans and retry receipts.
create function private.platform_json_learning(
  p_action text, p_kind text, p_id uuid, p_revision text, p_values jsonb, p_request_id uuid
) returns jsonb language plpgsql volatile security invoker set search_path = '' as $$
declare
  changes jsonb := coalesce(p_values, '{}'::jsonb);
  target uuid := p_id;
  company_id uuid;
  current_snapshot jsonb;
  next_values jsonb;
  allowed text[];
  location_link text;
  contact_notes text;
  course_ids uuid[];
  programme_version integer;
  portable_curriculum jsonb;
  native_curriculum jsonb;
  old_path_rules jsonb;
  new_path_rules jsonb;
  path_change record;
begin
  if not coalesce(private.actor_active(), false) then raise insufficient_privilege; end if;
  if p_kind is null or p_kind not in ('company_class','company_contact','learning_program')
      or p_action is null or p_action not in ('read','create','update','archive')
      or jsonb_typeof(changes) is distinct from 'object' or octet_length(changes::text) > 160000 then
    raise invalid_parameter_value using message = 'Invalid learning configuration operation';
  end if;
  if p_action = 'read' then
    if target is null or p_revision is not null or changes <> '{}'::jsonb then
      raise invalid_parameter_value using message = 'Learning reads require exactly one resource ID';
    end if;
    return private.platform_json_learning_snapshot(p_kind, target);
  end if;
  if p_request_id is null or (p_action = 'create' and (target is not null or p_revision is not null))
      or (p_action <> 'create' and (target is null or p_revision is null)) then
    raise invalid_parameter_value using message = 'Learning mutations require a reviewed target and revision';
  end if;
  if p_action = 'archive' then
    if p_kind = 'company_class' or changes <> '{}'::jsonb then
      raise invalid_parameter_value using message = 'No archive operation for this selection';
    end if;
    changes := '{"archived":true}'::jsonb;
  end if;
  if p_action = 'create' then
    if jsonb_typeof(changes->'organisation_id') is distinct from 'string' then
      raise invalid_parameter_value using message = 'Select the destination company';
    end if;
    company_id := (changes->>'organisation_id')::uuid;
    changes := changes - 'organisation_id';
  else
    current_snapshot := private.platform_json_learning_snapshot(p_kind, target);
    company_id := (current_snapshot->'values'->>'organisation_id')::uuid;
    -- An exported snapshot can include its company, but cannot move a resource.
    if changes ? 'organisation_id' then
      if jsonb_typeof(changes->'organisation_id') is distinct from 'string'
          or (changes->>'organisation_id')::uuid is distinct from company_id then
        raise invalid_parameter_value using message = 'A learning resource cannot change company';
      end if;
      changes := changes - 'organisation_id';
    end if;
  end if;
  if changes = '{}'::jsonb then
    raise invalid_parameter_value using message = 'Provide at least one editable field';
  end if;

  case p_kind
  when 'company_class' then
    allowed := array['name'];
    if not coalesce(private.company_lms_class_allowed(company_id), false) then
      raise insufficient_privilege;
    end if;
    perform pg_advisory_xact_lock(hashtextextended('course-class:' || company_id::text, 0));
    if target is not null then
      select class.meeting_url into location_link from private.course_classes class
      where class.id = target and class.organisation_id = company_id for update;
      if not found then raise insufficient_privilege; end if;
    end if;
  when 'company_contact' then
    allowed := array['name','position','email','phone','archived'];
    perform 1 from public.profiles where id = auth.uid() and active for share;
    if not found or not coalesce(private.has_permission('organisations.manage'), false)
        or not exists (select 1 from public.organisations where id = company_id) then
      raise insufficient_privilege;
    end if;
    if target is not null then
      select contact.notes into contact_notes from public.organisation_contacts contact
      where contact.id = target and contact.organisation_id = company_id for update;
      if not found then raise insufficient_privilege; end if;
    end if;
  when 'learning_program' then
    allowed := array['title','description','sequential','course_ids','archived','curriculum','path_rules'];
    if not coalesce(private.learning_program_manager(company_id), false)
        or not coalesce(private.standard_lms_read_enabled(company_id), false) then
      raise insufficient_privilege;
    end if;
    if (select edition from private.installation_identity) is distinct from 'internal' then
      perform private.lock_academy_course_access();
    end if;
    if target is not null then
      perform pg_advisory_xact_lock(hashtextextended('learning-program:' || target::text, 0));
      select programme.version into programme_version from private.learning_programs programme
      where programme.id = target and programme.organisation_id = company_id for update;
      if not found then raise insufficient_privilege; end if;
    end if;
  end case;

  if changes - allowed <> '{}'::jsonb or exists (
    select 1 from jsonb_each(changes) field(name, value)
    where case field.name
      when 'archived' then jsonb_typeof(field.value) <> 'boolean'
      when 'sequential' then jsonb_typeof(field.value) <> 'boolean'
      when 'course_ids' then jsonb_typeof(field.value) <> 'array'
      when 'path_rules' then jsonb_typeof(field.value) <> 'array'
      when 'curriculum' then jsonb_typeof(field.value) not in ('object','null')
      else jsonb_typeof(field.value) <> 'string'
    end
  ) then raise invalid_parameter_value using message = 'Invalid editable learning field'; end if;

  if target is not null then
    current_snapshot := private.platform_json_learning_snapshot(p_kind, target);
    if current_snapshot->>'revision' is distinct from p_revision then
      raise exception 'Learning configuration changed' using errcode = 'PT409';
    end if;
  end if;
  next_values := coalesce(current_snapshot->'values', '{}'::jsonb) || changes;

  case p_kind
  when 'company_class' then
    perform private.save_company_dispatch_class(company_id, target, next_values->>'name', location_link);
    if target is null then
      -- The native writer and this lookup share the same company lock and
      -- case-insensitive unique name constraint.
      select class.id into strict target from private.course_classes class
      where class.organisation_id = company_id and lower(class.name) = lower(btrim(next_values->>'name'));
    end if;
  when 'company_contact' then
    if length(coalesce(next_values->>'position','')) > 120 or length(coalesce(next_values->>'phone','')) > 50 then
      raise invalid_parameter_value using message = 'Invalid contact fields';
    end if;
    target := private.save_organisation_contact(target, company_id,
      (next_values - 'organisation_id') || jsonb_build_object('notes', coalesce(contact_notes,'')));
  when 'learning_program' then
    if jsonb_typeof(next_values->'course_ids') is distinct from 'array'
        or jsonb_array_length(next_values->'course_ids') not between 2 and 30 then
      raise invalid_parameter_value using message = 'Select 2–30 programme courses';
    end if;
    if changes ? 'course_ids' and exists (
      select 1 from jsonb_array_elements(changes->'course_ids') as item(value)
      where jsonb_typeof(item.value) <> 'string'
    ) then raise invalid_parameter_value using message = 'Programme course IDs are required'; end if;
    select array_agg(item.value::uuid order by item.position) into course_ids
    from jsonb_array_elements_text(next_values->'course_ids') with ordinality as item(value,position);
    if p_action <> 'update' or changes ?| array['title','description','sequential','course_ids','archived'] then
      target := private.save_learning_program(coalesce(target, gen_random_uuid()), company_id,
        next_values->>'title', coalesce(next_values->>'description',''),
        coalesce((next_values->>'sequential')::boolean,false),course_ids,
        coalesce((next_values->>'archived')::boolean,false),coalesce(programme_version,0));
    end if;
    if changes ? 'curriculum' then
      portable_curriculum := nullif(changes->'curriculum','null'::jsonb);
      if portable_curriculum is not null then
        if portable_curriculum - array['overview','elective_count','steps'] <> '{}'::jsonb
            or jsonb_typeof(portable_curriculum->'steps') is distinct from 'array'
            or jsonb_array_length(portable_curriculum->'steps') <> cardinality(course_ids)
            or array_position(course_ids, null) is not null then
          raise invalid_parameter_value using message = 'Curriculum steps must follow the programme course order';
        end if;
        select (portable_curriculum - 'steps') || jsonb_build_object('steps',
          jsonb_object_agg(course_ids[step.position::integer]::text, step.value)) into native_curriculum
        from jsonb_array_elements(portable_curriculum->'steps') with ordinality as step(value,position);
      end if;
      select version into strict programme_version from private.learning_programs where id = target;
      perform private.configure_learning_program_curriculum(target,native_curriculum,programme_version);
    end if;
    if changes ? 'path_rules' then
      if jsonb_array_length(changes->'path_rules') > 29 or exists (
        select 1 from jsonb_array_elements(changes->'path_rules') item(rule)
        where jsonb_typeof(rule) is distinct from 'object'
          or rule - array['position','mode','requires'] <> '{}'::jsonb
          or jsonb_typeof(rule->'position') is distinct from 'number'
          or rule->>'position' !~ '^([2-9]|[12][0-9]|30)$'
          or jsonb_typeof(rule->'mode') is distinct from 'string' or rule->>'mode' not in ('all','any')
          or jsonb_typeof(rule->'requires') is distinct from 'array'
      ) then raise invalid_parameter_value using message = 'Invalid programme prerequisites'; end if;
      if exists (
        select 1 from jsonb_array_elements(changes->'path_rules') item(rule)
        where jsonb_array_length(rule->'requires') not between 1 and 29 or exists (
          select 1 from jsonb_array_elements(rule->'requires') dependency(position)
          where jsonb_typeof(position) <> 'number' or position::text !~ '^([1-9]|[12][0-9])$'
        )
      ) or exists (
        select 1 from jsonb_array_elements(changes->'path_rules') item(rule)
        group by rule->>'position' having count(*) > 1
      ) then raise invalid_parameter_value using message = 'Invalid programme prerequisites'; end if;
      select coalesce(jsonb_object_agg(rule->>'position', jsonb_build_object(
        'mode', rule->'mode', 'positions', rule->'requires')), '{}'::jsonb)
      into new_path_rules from jsonb_array_elements(changes->'path_rules') item(rule);
      select path_rules into strict old_path_rules from private.learning_programs where id = target;
      -- Native prerequisites validate dependencies and the active roster for
      -- each changed step. Unchanged rules require no new write or revision.
      for path_change in
        select coalesce(after.position, before.position)::integer as position,
          coalesce(after.rule->>'mode','all') as mode,
          array(select value::integer from jsonb_array_elements_text(after.rule->'positions')) as requires
        from jsonb_each(new_path_rules) after(position,rule)
        full join jsonb_each(old_path_rules) before(position,rule) using (position)
        where after.rule is distinct from before.rule order by position
      loop
        select version into strict programme_version from private.learning_programs where id = target;
        perform private.set_learning_program_prerequisite(
          target,path_change.position,path_change.mode,path_change.requires,programme_version);
      end loop;
    end if;
  end case;

  return private.platform_json_learning_snapshot(p_kind, target);
end;
$$;

revoke all on function private.platform_json_learning_snapshot(text,uuid),
  private.platform_json_learning(text,text,uuid,text,jsonb,uuid)
  from public, anon, authenticated, service_role;

commit;
