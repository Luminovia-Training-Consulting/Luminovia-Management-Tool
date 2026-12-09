begin;

-- Keep the generic dispatcher away from infrastructure secrets and service APIs.
-- Each supported document exposes only the editable parts of an ordinary native
-- setting, together with a private revision used by that setting's writer.
create function private.platform_json_settings_snapshot(p_kind text,p_id uuid) returns jsonb
language plpgsql stable security invoker set search_path = '' set timezone = 'UTC' as $$
declare
  native jsonb;
  values_json jsonb;
  native_version integer;
  topic public.topics;
  announcement_fields constant text[] := array[
    'title_de','title_en','body_de','body_en','important','audience_roles','starts_at','ends_at','time_zone'
  ];
begin
  if not private.actor_active() or
    (select edition from private.installation_identity) is distinct from 'internal' then
    raise insufficient_privilege;
  end if;
  if (p_kind in ('job_publication_window','taxonomy_topic','announcement_draft') and p_id is null)
    or (p_kind in ('assignment_customer_visibility','lecturer_compensation_policy','notification_channels',
      'course_chat_protection') and p_id is not null) then
    raise invalid_parameter_value using message = 'Invalid target for platform setting';
  end if;

  case p_kind
    when 'assignment_customer_visibility' then
      native := private.assignment_customer_settings();
      native_version := (native->>'revision')::integer;
      values_json := jsonb_build_object('mode',native->'mode','lead_hours',native->'lead_hours');
    when 'chat_retention' then
      if not private.deletion_admin(auth.uid()) then raise insufficient_privilege; end if;
      native := private.chat_retention_policy(p_id);
      native_version := (native->>'version')::integer;
      values_json := jsonb_build_object('hours',native->'hours');
    when 'lecturer_compensation_policy' then
      if not private.has_permission('finance.gross.read') then raise insufficient_privilege; end if;
      native := private.commission_access();
      native_version := (native->>'policy_version')::integer;
      values_json := jsonb_build_object('regular_lecturer_percent',native->'regular_lecturer_percent',
        'senior_lecturer_percent',native->'senior_lecturer_percent');
    when 'notification_channels' then
      native := private.notification_channel_preferences();
      native_version := (native->>'version')::integer;
      values_json := jsonb_build_object('channels',native->'channels');
    when 'course_chat_protection' then
      native := private.course_chat_protection(null)->'global';
      native_version := (native->>'version')::integer;
      values_json := jsonb_build_object('enabled',native->'enabled');
    when 'job_publication_window' then
      native := private.job_publication_plan(p_id);
      native_version := (native->>'version')::integer;
      values_json := jsonb_build_object(
        'state',native->'state','audience',native->'audience','opens_at',native->'opens_at',
        'selection_ends_at',native->'selection_ends_at','can_schedule',native->'can_schedule',
        'time_zone',native->'time_zone',
        'invitee_ids',(select coalesce(jsonb_agg(invitee->'id' order by invitee->>'id'),'[]'::jsonb)
          from jsonb_array_elements(native->'invitees') item(invitee)
          where invitee->>'status' <> 'cancelled')
      );
    when 'taxonomy_topic' then
      if not private.has_permission('taxonomy.manage') then raise insufficient_privilege; end if;
      select * into topic from public.topics where id = p_id;
      if not found then raise insufficient_privilege; end if;
      native_version := topic.version;
      values_json := jsonb_build_object('label_de',topic.label_de,'label_en',topic.label_en,'kind',topic.kind,
        'parent_id',topic.parent_id,'aliases',topic.aliases,'description_de',topic.description_de,
        'description_en',topic.description_en,'archived',topic.archived_at is not null);
    when 'announcement_draft' then
      native := private.admin_announcement(p_id);
      if jsonb_typeof(native->'draft') is distinct from 'object' then raise insufficient_privilege; end if;
      native_version := (native->>'version')::integer;
      select jsonb_object_agg(field.name,field.value) into values_json
      from jsonb_each(native->'draft') field(name,value) where field.name = any(announcement_fields);
      values_json := values_json || jsonb_build_object('archived',native->>'archived_at' is not null);
    else
      raise invalid_parameter_value using message = 'Unknown platform setting';
  end case;

  return jsonb_build_object(
    'version',native_version,'values',values_json,
    'revision',encode(sha256(convert_to(jsonb_build_array(
      p_kind,p_id,case when p_kind = 'notification_channels' then auth.uid() end,native_version,values_json
    )::text,'UTF8')),'hex')
  );
end;
$$;

create function private.platform_json_settings(
  p_action text,p_kind text,p_id uuid,p_revision text,p_values jsonb,p_request_id uuid
) returns jsonb
language plpgsql security invoker set search_path = '' set timezone = 'UTC' as $$
declare
  snapshot jsonb;
  current_values jsonb;
  next_values jsonb;
  expected_version integer;
  changed boolean;
  operation text;
  delivery_channel text;
  merged_channels jsonb;
  publication_fields constant text[] := array[
    'operation','audience','opens_at','selection_ends_at','lecturer_ids'
  ];
  taxonomy_fields constant text[] := array[
    'label_de','label_en','kind','parent_id','aliases','description_de','description_en'
  ];
  announcement_fields constant text[] := array[
    'title_de','title_en','body_de','body_en','important','audience_roles','starts_at','ends_at','time_zone'
  ];
begin
  if p_action is null or p_action not in ('create','read','update') then
    raise invalid_parameter_value using message = 'Invalid platform setting action';
  end if;
  if p_action = 'read' and (p_revision is not null or coalesce(p_values,'{}'::jsonb) <> '{}'::jsonb) then
    raise invalid_parameter_value using message = 'Reading a platform setting does not accept a revision or values';
  end if;

  -- Normal account administration locks these rows before changing permissions.
  -- Recheck through native read/write functions once the requested scope is pinned.
  if p_action in ('create','update') then
    if jsonb_typeof(p_values) is distinct from 'object' or p_values = '{}'::jsonb or p_request_id is null then
      raise invalid_parameter_value using message = 'Nonempty setting values and request ID are required';
    end if;
    perform 1 from public.profiles where id = auth.uid() and active for share;
    if not found then raise insufficient_privilege; end if;
    perform 1 from public.user_roles where user_id = auth.uid() order by role for share;
  end if;
  if p_action = 'create' then
    if not private.actor_active() or
      (select edition from private.installation_identity) is distinct from 'internal' then
      raise insufficient_privilege;
    end if;
    if p_id is not null or p_revision is not null then
      raise invalid_parameter_value using message = 'Creation does not accept a target or revision';
    end if;
    case p_kind
      when 'taxonomy_topic' then
        if p_values - taxonomy_fields <> '{}'::jsonb then raise invalid_parameter_value; end if;
        p_id := private.save_taxonomy_topic(null,p_values,0);
      when 'announcement_draft' then
        if p_values - announcement_fields <> '{}'::jsonb then raise invalid_parameter_value; end if;
        next_values := '{"important":false,"audience_roles":[],"time_zone":"Europe/Berlin"}'::jsonb || p_values;
        p_id := (private.manage_announcement(null,'save',0,p_request_id,next_values)->>'id')::uuid;
      else
        raise invalid_parameter_value using message = 'This platform setting already has a configured scope';
    end case;
  end if;
  snapshot := private.platform_json_settings_snapshot(p_kind,p_id);

  if p_action = 'update' then
    if p_revision is distinct from (snapshot->>'revision') then
      raise exception 'Platform setting changed; read it again' using errcode = 'PT409';
    end if;

    current_values := snapshot->'values';
    next_values := current_values || p_values;
    expected_version := (snapshot->>'version')::integer;

    case p_kind
      when 'assignment_customer_visibility' then
        if p_values - array['mode','lead_hours'] <> '{}'::jsonb
          or jsonb_typeof(next_values->'mode') is distinct from 'string'
          or jsonb_typeof(next_values->'lead_hours') is distinct from 'number'
          or coalesce(next_values->>'lead_hours','') !~ '^[0-9]{1,4}$' then
          raise invalid_parameter_value;
        end if;
        perform private.save_assignment_customer_settings(
          next_values->>'mode',(next_values->>'lead_hours')::integer,expected_version
        );
      when 'chat_retention' then
        if p_values - 'hours' <> '{}'::jsonb or
          (p_values->'hours' not in ('0'::jsonb,'8'::jsonb,'168'::jsonb,'336'::jsonb)
            and (p_id is null or p_values->'hours' <> 'null'::jsonb)) then
          raise invalid_parameter_value;
        end if;
        perform private.set_chat_retention_policy(p_id,(p_values->>'hours')::numeric::integer,expected_version);
      when 'lecturer_compensation_policy' then
        if p_values - array['regular_lecturer_percent','senior_lecturer_percent'] <> '{}'::jsonb
          or jsonb_typeof(next_values->'regular_lecturer_percent') is distinct from 'number'
          or jsonb_typeof(next_values->'senior_lecturer_percent') is distinct from 'number' then
          raise invalid_parameter_value;
        end if;
        perform private.configure_compensation_policy((next_values->>'regular_lecturer_percent')::numeric,
          (next_values->>'senior_lecturer_percent')::numeric,expected_version);
      when 'notification_channels' then
        if p_values - 'channels' <> '{}'::jsonb or jsonb_typeof(p_values->'channels') is distinct from 'object'
          or p_values->'channels' = '{}'::jsonb or (p_values->'channels') - array['email','push'] <> '{}'::jsonb then
          raise invalid_parameter_value;
        end if;
        merged_channels := current_values->'channels';
        for delivery_channel in select jsonb_object_keys(p_values->'channels') loop
          if jsonb_typeof(p_values->'channels'->delivery_channel) is distinct from 'object'
            or p_values->'channels'->delivery_channel = '{}'::jsonb then
            raise invalid_parameter_value;
          end if;
          merged_channels := jsonb_set(merged_channels,array[delivery_channel],
            (merged_channels->delivery_channel) || (p_values->'channels'->delivery_channel));
        end loop;
        perform private.save_notification_channel_preferences(merged_channels,expected_version);
      when 'course_chat_protection' then
        if p_values - 'enabled' <> '{}'::jsonb or jsonb_typeof(p_values->'enabled') is distinct from 'boolean' then
          raise invalid_parameter_value;
        end if;
        perform private.set_course_chat_protection(null,true,(p_values->>'enabled')::boolean,expected_version);
      when 'job_publication_window' then
        operation := p_values->>'operation';
        case operation
          when 'schedule' then
            -- The normal publisher permits an empty opening instant to publish
            -- immediately. This settings import requires an explicit future time.
            if p_values - publication_fields <> '{}'::jsonb
              or jsonb_typeof(p_values->'audience') is distinct from 'string'
              or jsonb_typeof(p_values->'opens_at') is distinct from 'string'
              or (p_values->>'opens_at') !~ '(Z|[+-][0-9]{2}:[0-9]{2})$'
              or not pg_input_is_valid(p_values->>'opens_at','timestamptz')
              or (p_values ? 'selection_ends_at' and jsonb_typeof(p_values->'selection_ends_at') not in ('null','string'))
              or jsonb_typeof(p_values->'lecturer_ids') is distinct from 'array' then
              raise invalid_parameter_value using message = 'A scheduled publication requires a future opening instant and audience';
            end if;
            if not isfinite((p_values->>'opens_at')::timestamptz)
              or (p_values->>'opens_at')::timestamptz <= clock_timestamp()
              or exists (select 1 from jsonb_array_elements(p_values->'lecturer_ids') item
                where jsonb_typeof(item) <> 'string') then
              raise invalid_parameter_value;
            end if;
          when 'cancel' then
            if p_values - 'operation' <> '{}'::jsonb then raise invalid_parameter_value; end if;
          when 'cancel_invitation' then
            if p_values - array['operation','lecturer_id'] <> '{}'::jsonb
              or jsonb_typeof(p_values->'lecturer_id') is distinct from 'string'
              or not pg_input_is_valid(p_values->>'lecturer_id','uuid') then raise invalid_parameter_value; end if;
          else
            raise invalid_parameter_value using message = 'Unknown job publication operation';
        end case;
        perform private.job_publication_action(p_id,operation,expected_version,p_request_id,p_values - 'operation');
      when 'taxonomy_topic' then
        if p_values - (taxonomy_fields || 'archived'::text) <> '{}'::jsonb
          or (p_values ? 'archived' and jsonb_typeof(p_values->'archived') is distinct from 'boolean') then
          raise invalid_parameter_value;
        end if;
        changed := current_values->'archived' is distinct from next_values->'archived';
        if changed then
          if (current_values - 'archived') is distinct from (next_values - 'archived') then
            raise invalid_parameter_value using message = 'Review the taxonomy archive action separately from content edits';
          end if;
          perform private.set_taxonomy_topic_archived(p_id,(next_values->>'archived')::boolean,expected_version);
        elsif current_values is distinct from next_values then
          perform private.save_taxonomy_topic(p_id,next_values - 'archived',expected_version);
        end if;
      when 'announcement_draft' then
        if p_values - (announcement_fields || 'archived'::text) <> '{}'::jsonb
          or (p_values ? 'archived' and jsonb_typeof(p_values->'archived') is distinct from 'boolean') then
          raise invalid_parameter_value;
        end if;
        changed := current_values->'archived' is distinct from next_values->'archived';
        if changed then
          if (current_values - 'archived') is distinct from (next_values - 'archived')
            or exists (select 1 from private.portal_announcements
              where id = p_id and published_revision_id is not null) then
            raise invalid_parameter_value using message = 'Review the draft archive action separately; published announcements use their own lifecycle';
          end if;
          operation := case when (next_values->>'archived')::boolean then 'archive' else 'recover' end;
          perform private.manage_announcement(p_id,operation,expected_version,p_request_id,'{}'::jsonb);
        elsif current_values is distinct from next_values then
          -- A draft save leaves any published revision untouched and sends no notices.
          perform private.manage_announcement(p_id,'save',expected_version,p_request_id,next_values - 'archived');
        end if;
    end case;
    snapshot := private.platform_json_settings_snapshot(p_kind,p_id);
  end if;

  return (snapshot - 'version') || case when p_id is null then '{}'::jsonb else jsonb_build_object('id',p_id) end;
end;
$$;

revoke all on function private.platform_json_settings_snapshot(text,uuid),
  private.platform_json_settings(text,text,uuid,text,jsonb,uuid) from public,anon,authenticated,service_role;

commit;
