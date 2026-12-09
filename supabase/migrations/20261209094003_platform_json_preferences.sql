-- Allow a plan to read or change the same account preferences and announcement
-- lifecycle as the ordinary UI. Authentication remains bound to the JWT actor.
begin;

create function private.platform_json_preferences_snapshot(p_kind text,p_id uuid)
returns jsonb language plpgsql stable security invoker set search_path = '' set timezone = 'UTC' as $$
declare
  native jsonb;
  editable text[];
  preferences jsonb;
  native_version integer;
  snapshot jsonb;
begin
  if not private.actor_active() or
    (select edition from private.installation_identity) is distinct from 'internal' then
    raise insufficient_privilege;
  end if;
  if p_id is null and p_kind = 'announcement_publication'
    or p_id is not null and p_kind <> 'announcement_publication' then
    raise invalid_parameter_value using message = 'Invalid target for platform preferences';
  end if;

  case p_kind
    when 'notification_preferences' then
      native := private.notification_preferences();
      editable := array['chat','forum','job_updates','reminders','events','invoices'];
    when 'contact_visibility' then
      native := private.contact_visibility_preferences();
      editable := array['email_visible','phone_visible'];
    when 'ui_preferences' then
      native := private.ui_preferences();
      editable := array['language','theme','sidebar_collapsed'];
    when 'calendar_colors' then
      native := private.get_my_calendar_color_preferences();
      editable := array['personal_event_color','assignment_event_color','customer_event_color'];
    when 'dashboard_preferences' then
      native := private.dashboard_preferences();
      editable := array['widget_order','hidden_widgets'];
    when 'attention_preferences' then
      native := private.attention_preferences();
      editable := array['enabled','start_time','end_time','time_zone'];
    when 'profile_topic_preferences' then
      native := private.profile_topic_preferences();
      editable := array['visible'];
    when 'delivery_preferences' then
      native := private.delivery_preferences();
      editable := array['email_enabled','quiet_start','quiet_end','time_zone'];
    when 'announcement_publication' then
      native := private.admin_announcement(p_id);
      preferences := jsonb_build_object(
        'archived',native->>'archived_at' is not null,
        'has_publication',jsonb_typeof(native->'published') = 'object',
        'has_unpublished_changes',jsonb_typeof(native->'draft') = 'object'
          and (native->'draft'->>'id') is distinct from (native->'published'->>'id'),
        'important',native->'draft'->'important',
        'audience_roles',native->'draft'->'audience_roles',
        'starts_at',native->'draft'->'starts_at','ends_at',native->'draft'->'ends_at',
        'time_zone',native->'draft'->'time_zone'
      );
    else
      raise invalid_parameter_value using message = 'Unknown platform preference kind';
  end case;
  if editable is not null then
    -- Native getters can include contact details or a capability flag. Only the
    -- owner's portable values are returned or used to form their revision.
    select jsonb_object_agg(field.name,field.value) into preferences
    from jsonb_each(native) field(name,value) where field.name = any(editable);
  end if;
  native_version := (native->>'version')::integer;
  if native_version is null or preferences is null then raise insufficient_privilege; end if;

  snapshot := jsonb_build_object('version',native_version,'values',preferences,
    'revision',encode(sha256(convert_to(jsonb_build_array(
      p_kind,auth.uid(),p_id,native_version,preferences
    )::text,'UTF8')),'hex'));
  if p_id is not null then snapshot := snapshot || jsonb_build_object('id',p_id); end if;
  return snapshot;
end;
$$;

create function private.platform_json_preferences(
  p_action text,p_kind text,p_id uuid,p_revision text,p_values jsonb,p_request_id uuid
)
returns jsonb language plpgsql security invoker set search_path = '' set timezone = 'UTC' as $$
declare
  snapshot jsonb;
  current_values jsonb;
  next_values jsonb;
  expected_version integer;
  operation text;
begin
  if p_action is null or p_action not in ('read','update')
    or jsonb_typeof(p_values) is distinct from 'object' then
    raise invalid_parameter_value using message = 'Invalid platform preference action';
  end if;
  if p_action = 'read' then
    if p_revision is not null or p_values <> '{}'::jsonb then
      raise invalid_parameter_value using message = 'Preference reads accept no values or revision';
    end if;
    return private.platform_json_preferences_snapshot(p_kind,p_id) - 'version';
  end if;

  if p_request_id is null or p_revision is null or p_revision !~ '^[0-9a-f]{64}$' or p_values = '{}'::jsonb then
    raise invalid_parameter_value using message = 'Preference updates require a revision and explicit values';
  end if;
  if p_kind = 'ui_preferences' then
    -- The native UI preference writer serializes on the profile. Take the same
    -- lock before checking the digest so manual saves cannot slip between.
    perform 1 from public.profiles where id = auth.uid() and active for update;
  else
    perform 1 from public.profiles where id = auth.uid() and active for share;
  end if;
  if not found then raise insufficient_privilege; end if;
  perform 1 from public.user_roles where user_id = auth.uid() order by role for share;

  snapshot := private.platform_json_preferences_snapshot(p_kind,p_id);
  if p_revision is distinct from snapshot->>'revision' then
    raise exception 'Preference values changed; read them again' using errcode = 'PT409';
  end if;
  expected_version := (snapshot->>'version')::integer;

  if p_kind = 'announcement_publication' then
    operation := p_values->>'operation';
    if p_values - 'operation' <> '{}'::jsonb or jsonb_typeof(p_values->'operation') is distinct from 'string'
      or operation not in ('publish','archive','recover') then
      raise invalid_parameter_value using message = 'Choose a native announcement publication action';
    end if;
    -- The native command writes only database state and enqueue rows. Those
    -- effects share both the platform rehearsal rollback and apply transaction.
    perform private.manage_announcement(p_id,operation,expected_version,p_request_id,'{}'::jsonb);
    return private.platform_json_preferences_snapshot(p_kind,p_id) - 'version';
  end if;

  current_values := snapshot->'values';
  if exists (select 1 from jsonb_object_keys(p_values) field where not current_values ? field) then
    raise invalid_parameter_value using message = 'Invalid platform preference field';
  end if;
  next_values := current_values || p_values;
  if next_values = current_values then return snapshot - 'version'; end if;

  case p_kind
    when 'notification_preferences' then
      perform private.save_notification_preferences(next_values,expected_version);
    when 'contact_visibility' then
      perform private.save_contact_visibility_preferences(next_values,expected_version);
    when 'ui_preferences' then
      perform private.save_ui_preferences(p_values);
    when 'calendar_colors' then
      perform private.save_my_calendar_color_preferences(expected_version,
        next_values->>'personal_event_color',next_values->>'assignment_event_color',next_values->>'customer_event_color');
    when 'dashboard_preferences' then
      perform private.save_dashboard_preferences(next_values,expected_version);
    when 'attention_preferences' then
      perform private.save_attention_preferences(next_values,expected_version);
    when 'profile_topic_preferences' then
      if jsonb_typeof(next_values->'visible') is distinct from 'boolean' then
        raise invalid_parameter_value using message = 'Topic visibility needs a boolean';
      end if;
      perform private.save_profile_topic_preferences((next_values->>'visible')::boolean,expected_version);
    when 'delivery_preferences' then
      perform private.save_delivery_preferences(next_values,expected_version);
    else
      raise invalid_parameter_value using message = 'Unknown platform preference kind';
  end case;
  return private.platform_json_preferences_snapshot(p_kind,p_id) - 'version';
end;
$$;

revoke all on function private.platform_json_preferences_snapshot(text,uuid),
  private.platform_json_preferences(text,text,uuid,text,jsonb,uuid)
from public,anon,authenticated,service_role;

commit;
