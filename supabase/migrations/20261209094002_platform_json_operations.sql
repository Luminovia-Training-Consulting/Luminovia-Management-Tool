begin;

-- Read only an explicit allowlist, including when a native record is absent.
create function private.platform_json_operations_pick(p_source jsonb,p_fields text[]) returns jsonb
language sql immutable set search_path = '' as $$
  select coalesce(jsonb_object_agg(field.name,field.value),'{}'::jsonb)
  from jsonb_each(case when jsonb_typeof(p_source) = 'object' then p_source else '{}'::jsonb end) field(name,value)
  where field.name = any(p_fields)
$$;

create function private.platform_json_operations(
  p_action text,p_kind text,p_id uuid,p_revision text,p_values jsonb,p_request_id uuid
) returns jsonb
language plpgsql security invoker set search_path = '' set timezone = 'UTC' as $$
declare
  values_json jsonb;
  next_values jsonb;
  revision text;
  native_version integer;
  venue private.training_venues;
  native_delivery jsonb;
  session jsonb;
  override_changes jsonb;
  override_patch jsonb;
  prior_override jsonb;
  override_id uuid;
  preset private.training_operational_presets;
  preset_config jsonb;
  config_patch jsonb;
  prior_preset_delivery jsonb;
  workflow private.work_task_templates;
  organisation_id uuid;
  next_contact uuid;
  returned jsonb;
  venue_fields constant text[] := array[
    'name','street','house_number','address_line','postal_code','city','region','country',
    'building','floor','room','time_zone','parking','transport','accessibility','equipment'
  ];
  delivery_fields constant text[] := array['mode','venue_id','meeting_platform'];
  preset_fields constant text[] := array['time_zone','delivery','contact_id','starts_at','ends_at'];
  workflow_fields constant text[] := array['title','shared','archived','items'];
begin
  if not private.actor_active() or
    (select edition from private.installation_identity) is distinct from 'internal' then
    raise insufficient_privilege;
  end if;
  if p_action is null or p_action not in ('read','create','update','archive')
    or p_kind is null or p_kind not in (
      'training_venue','training_delivery','company_dispatch_settings','training_operational_preset','work_template'
    )
    or (p_action = 'create' and (p_id is not null or p_revision is not null))
    or (p_action <> 'create' and p_id is null)
    or (p_action = 'read' and p_revision is not null)
    or (p_action <> 'read' and p_request_id is null)
    or (p_action in ('create','update') and (jsonb_typeof(p_values) is distinct from 'object' or p_values = '{}'::jsonb))
    or (p_action in ('read','archive') and coalesce(p_values,'{}'::jsonb) <> '{}'::jsonb)
    or (p_action in ('create','archive') and p_kind in ('training_delivery','company_dispatch_settings')) then
    raise invalid_parameter_value using message = 'Invalid platform operations resource or action';
  end if;

  if p_kind = 'training_venue' then
    if not private.has_permission('courses.manage') then raise insufficient_privilege; end if;
    if p_action = 'create' then
      if jsonb_typeof(p_values->'organisation_id') is distinct from 'string'
        or not pg_input_is_valid(p_values->>'organisation_id','uuid') then raise invalid_parameter_value; end if;
      organisation_id := (p_values->>'organisation_id')::uuid;
      native_version := 0;
      values_json := jsonb_build_object('organisation_id',organisation_id,'details','{}'::jsonb,'is_default',false,'archived',false);
    else
      select * into venue from private.training_venues where id = p_id;
      if not found or not exists (
        select 1 from public.organisations org where org.id = venue.organisation_id and org.archived_at is null
      ) then raise insufficient_privilege; end if;
      organisation_id := venue.organisation_id;
      native_version := venue.revision;
      values_json := jsonb_build_object('organisation_id',organisation_id,
        'details',private.platform_json_operations_pick(venue.details,venue_fields),
        'is_default',venue.is_default,'archived',venue.archived_at is not null);
    end if;
  elsif p_kind = 'training_delivery' then
    if not private.has_permission('courses.manage') then raise insufficient_privilege; end if;
    -- Match the writer's lock order. Session ownership and accepted-delivery
    -- protections are rechecked by the writer after it takes its advisory lock.
    if p_action = 'update' then
      perform 1 from public.course_runs where id = p_id and archived_at is null for no key update;
      if not found then raise insufficient_privilege; end if;
    end if;
    native_delivery := private.training_delivery_view(p_id);
    if jsonb_typeof(native_delivery->'defaults') is distinct from 'object' then raise insufficient_privilege; end if;
    native_version := (native_delivery->>'revision')::integer;
    values_json := jsonb_build_object(
      'organisation_id',native_delivery->'organisation_id','can_edit',native_delivery->'can_edit',
      'defaults',private.platform_json_operations_pick(native_delivery->'defaults',delivery_fields),
      'overrides_enabled',native_delivery->'overrides_enabled',
      'overrides',(select coalesce(jsonb_object_agg(slot->>'id',portable.config),'{}'::jsonb)
        from jsonb_array_elements(native_delivery->'sessions') source(slot)
        cross join lateral (select private.platform_json_operations_pick(slot->'override',delivery_fields) config) portable
        where portable.config <> '{}'::jsonb),
      'sessions',(select coalesce(jsonb_agg(private.platform_json_operations_pick(
        slot,array['id','starts_at','ends_at']) order by position),'[]'::jsonb)
        from jsonb_array_elements(native_delivery->'sessions') with ordinality source(slot,position))
    );
  elsif p_kind = 'company_dispatch_settings' then
    if not private.company_dispatch_allowed(p_id) then raise insufficient_privilege; end if;
    -- The ordinary dispatcher has no public integer version. Its organisation
    -- lock makes the current effective contact and opaque revision atomic.
    if p_action = 'update' then
      perform 1 from public.organisations where id = p_id and archived_at is null for update;
      if not found or not private.company_dispatch_allowed(p_id) then raise insufficient_privilege; end if;
    end if;
    select jsonb_build_object('contact_id',contact.id) into values_json
    from private.company_dispatch_settings settings
    left join public.organisation_contacts contact on contact.id = settings.contact_id
      and contact.organisation_id = p_id and contact.archived_at is null
    where settings.organisation_id = p_id;
    values_json := coalesce(values_json,'{"contact_id":null}'::jsonb);
  elsif p_kind = 'training_operational_preset' then
    if p_action = 'create' then
      if jsonb_typeof(p_values->'organisation_id') is distinct from 'string'
        or not pg_input_is_valid(p_values->>'organisation_id','uuid') then raise invalid_parameter_value; end if;
      organisation_id := (p_values->>'organisation_id')::uuid;
      perform private.require_training_operational_presets(organisation_id);
      native_version := 0;
      preset_config := '{"time_zone":null,"delivery":null,"contact_id":null,"starts_at":null,"ends_at":null}'::jsonb;
      values_json := jsonb_build_object('organisation_id',organisation_id,'name',null,'config',preset_config,'archived',false);
    else
      select * into preset from private.training_operational_presets where id = p_id;
      if not found then raise insufficient_privilege; end if;
      organisation_id := preset.organisation_id;
      perform private.require_training_operational_presets(organisation_id);
      native_version := preset.revision;
      preset_config := preset.config;
      values_json := jsonb_build_object('organisation_id',organisation_id,'name',preset.name,
        'archived',preset.archived_at is not null,'config',
        private.platform_json_operations_pick(preset_config,array_remove(preset_fields,'delivery'))
        || jsonb_build_object('delivery',
          case when jsonb_typeof(preset_config->'delivery') = 'object'
            then private.platform_json_operations_pick(preset_config->'delivery',delivery_fields)
          end));
    end if;
  else
    if p_action = 'create' then
      native_version := 0;
      values_json := '{"shared":false,"archived":false}'::jsonb;
    else
      select * into workflow from private.work_task_templates where id = p_id and creator_id = auth.uid();
      if not found or (workflow.shared and not private.has_permission('jobs.manage')) then
        raise insufficient_privilege;
      end if;
      native_version := workflow.version;
      values_json := jsonb_build_object('title',workflow.title,
        'items',(select coalesce(jsonb_agg(private.platform_json_operations_pick(
          item,array['title','days']) order by position),'[]'::jsonb)
          from jsonb_array_elements(workflow.items) with ordinality source(item,position)),
        'shared',workflow.shared,'archived',workflow.archived);
    end if;
  end if;

  revision := encode(sha256(convert_to(jsonb_build_array(p_kind,p_id,native_version,values_json)::text,'UTF8')),'hex');
  if p_action = 'read' then
    return jsonb_build_object('id',p_id,'revision',revision,'values',values_json);
  end if;
  if p_action <> 'create' and p_revision is distinct from revision then
    raise exception 'Operations record changed; read it again' using errcode = 'PT409';
  end if;

  if p_kind = 'training_venue' then
    if p_action = 'archive' then
      p_values := '{"archived":true,"is_default":false}'::jsonb;
    end if;
    if p_values - array['organisation_id','details','is_default','archived'] <> '{}'::jsonb
      or (p_values ? 'organisation_id' and p_values->'organisation_id' is distinct from values_json->'organisation_id')
      or (p_values ? 'details' and (jsonb_typeof(p_values->'details') is distinct from 'object'
        or (p_values->'details') - venue_fields <> '{}'::jsonb)) then
      raise invalid_parameter_value using message = 'Unsupported venue property';
    end if;
    next_values := (values_json || p_values) - 'organisation_id';
    -- Hidden entry instructions and contacts remain in the native directory.
    next_values := jsonb_set(next_values,'{details}',
      coalesce(venue.details,'{}'::jsonb) || coalesce(p_values->'details','{}'::jsonb));
    p_id := private.save_training_venue(organisation_id,p_id,native_version,next_values);
  elsif p_kind = 'training_delivery' then
    if not (native_delivery->>'can_edit')::boolean then
      raise exception 'Agreed or started delivery is retained' using errcode = 'PT409';
    end if;
    if p_values - array['defaults','overrides_enabled','overrides'] <> '{}'::jsonb
      or (p_values ? 'defaults' and (jsonb_typeof(p_values->'defaults') is distinct from 'object'
        or (p_values->'defaults') - delivery_fields <> '{}'::jsonb))
      or (p_values ? 'overrides' and jsonb_typeof(p_values->'overrides') is distinct from 'object') then
      raise invalid_parameter_value using message = 'Unsupported delivery property';
    end if;
    override_changes := '{}'::jsonb;
    for session in select value from jsonb_array_elements(native_delivery->'sessions') loop
      override_id := (session->>'id')::uuid;
      if (p_values->'overrides') ? override_id::text then
        override_patch := p_values->'overrides'->override_id::text;
        prior_override := coalesce(nullif(session->'override','null'::jsonb),'{}'::jsonb) - 'venue';
        if override_patch = 'null'::jsonb then
          -- Clearing portable adjustments keeps any private override material.
          override_patch := prior_override - delivery_fields;
        elsif jsonb_typeof(override_patch) is distinct from 'object'
          or override_patch - delivery_fields <> '{}'::jsonb then
          raise invalid_parameter_value using message = 'Unsupported session delivery property';
        else
          override_patch := prior_override || override_patch;
        end if;
        override_changes := override_changes || jsonb_build_object(override_id::text,override_patch);
      end if;
    end loop;
    if (coalesce(p_values->'overrides','{}'::jsonb) - array(select jsonb_object_keys(override_changes))) <> '{}'::jsonb then
      raise insufficient_privilege using message = 'Session does not belong to this course';
    end if;
    next_values := jsonb_build_object(
      'defaults',((native_delivery->'defaults') - 'venue') || coalesce(p_values->'defaults','{}'::jsonb),
      'overrides_enabled',coalesce(p_values->'overrides_enabled',native_delivery->'overrides_enabled'),
      'overrides',override_changes
    );
    perform private.save_training_delivery(p_id,native_version,next_values);
  elsif p_kind = 'company_dispatch_settings' then
    if p_values - 'contact_id' <> '{}'::jsonb or jsonb_typeof(p_values->'contact_id') not in ('string','null')
      or (p_values->>'contact_id' is not null and not pg_input_is_valid(p_values->>'contact_id','uuid')) then
      raise invalid_parameter_value;
    end if;
    next_contact := (p_values->>'contact_id')::uuid;
    perform private.save_company_dispatch_settings(p_id,next_contact,null);
  elsif p_kind = 'training_operational_preset' then
    if p_action = 'archive' then p_values := '{"archived":true}'::jsonb; end if;
    if p_values - array['organisation_id','name','config','archived'] <> '{}'::jsonb
      or (p_values ? 'organisation_id' and p_values->'organisation_id' is distinct from values_json->'organisation_id')
      or (p_values ? 'config' and (jsonb_typeof(p_values->'config') is distinct from 'object'
        or (p_values->'config') - preset_fields <> '{}'::jsonb)) then
      raise invalid_parameter_value using message = 'Unsupported operational preset property';
    end if;
    config_patch := coalesce(p_values->'config','{}'::jsonb);
    if config_patch ? 'delivery' then
      prior_preset_delivery := coalesce(nullif(preset_config->'delivery','null'::jsonb),
        '{"venue_id":null,"meeting_platform":null,"teaching_instructions":""}'::jsonb);
      if config_patch->'delivery' = 'null'::jsonb then
        if coalesce(prior_preset_delivery->>'teaching_instructions','') <> '' then
          raise invalid_parameter_value using message = 'Review removal of existing teaching instructions in the normal preset editor';
        end if;
      elsif jsonb_typeof(config_patch->'delivery') is distinct from 'object'
        or (config_patch->'delivery') - delivery_fields <> '{}'::jsonb then
        raise invalid_parameter_value using message = 'Unsupported preset delivery property';
      else
        config_patch := jsonb_set(config_patch,'{delivery}',prior_preset_delivery || (config_patch->'delivery'));
      end if;
    end if;
    next_values := ((values_json || p_values) - 'organisation_id') || jsonb_build_object('config',preset_config || config_patch);
    returned := private.save_training_operational_preset(organisation_id,p_id,native_version,next_values);
    p_id := (returned->>'id')::uuid;
  else
    if p_action = 'archive' then p_values := '{"archived":true}'::jsonb; end if;
    if p_values - workflow_fields <> '{}'::jsonb then raise invalid_parameter_value; end if;
    returned := private.save_work_template(p_id,values_json || p_values,native_version);
    p_id := (returned->>'id')::uuid;
  end if;

  -- Reuse the authorized plaintext projection. Native write receipts can carry
  -- credentials in delivery defaults or personal details in company records.
  return private.platform_json_operations('read',p_kind,p_id,null,'{}'::jsonb,p_request_id);
end;
$$;

revoke all on function private.platform_json_operations_pick(jsonb,text[]),
  private.platform_json_operations(text,text,uuid,text,jsonb,uuid) from public,anon,authenticated,service_role;

commit;
