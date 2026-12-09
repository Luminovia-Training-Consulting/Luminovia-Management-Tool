begin;

-- A portable delivery configuration contains the structured choices only.
-- It never contains an access link, code, contact record or venue identifier.
create function private.course_json_delivery_config_export(p_config jsonb, p_organisation_id uuid)
returns jsonb language sql stable security invoker set search_path = '' as $$
  select coalesce((
    select jsonb_object_agg(entry.key, entry.value)
    from jsonb_each(p_config) entry where entry.key in ('mode','meeting_platform')
  ), '{}'::jsonb)
    || case when p_config ? 'venue_id' then jsonb_build_object('venue_name', (
      select btrim(venue.details->>'name') from private.training_venues venue
      where venue.id = nullif(p_config->>'venue_id', '')::uuid
        and venue.organisation_id = p_organisation_id and venue.archived_at is null
        and venue.details->>'name' !~* '(https?://|www[.])'
    )) else '{}'::jsonb end;
$$;

create function private.course_json_delivery_export(p_run_id uuid)
returns jsonb language plpgsql stable security invoker set search_path = '' as $$
declare
  organisation_id uuid;
  defaults jsonb;
  overrides_enabled boolean;
begin
  if not private.actor_active() or not private.has_permission('courses.manage') then
    raise insufficient_privilege;
  end if;
  select run.organisation_id, delivery.defaults, delivery.overrides_enabled
  into organisation_id, defaults, overrides_enabled
  from public.course_runs run
  join private.training_course_delivery delivery on delivery.course_run_id = run.id
  where run.id = p_run_id;
  if not found then return null; end if;

  return jsonb_build_object(
    'defaults', private.course_json_delivery_config_export(defaults, organisation_id),
    'overrides_enabled', overrides_enabled,
    'overrides', coalesce((
      select jsonb_agg(jsonb_build_object(
        'starts_at', session.starts_at, 'ends_at', session.ends_at,
        'config', portable.config
      ) order by session.starts_at, session.ends_at, session.id)
      from public.course_sessions session
      join private.training_session_delivery override on override.course_session_id = session.id
      cross join lateral (
        select private.course_json_delivery_config_export(override.config, organisation_id) as config
      ) portable
      where session.course_run_id = p_run_id and portable.config <> '{}'::jsonb
    ), '[]'::jsonb)
  );
end;
$$;

-- Resolve the only active destination record with this exact name. The name
-- is portable, whereas the venue ID and its copied details are installation-local.
create function private.course_json_delivery_resolve_config(p_organisation_id uuid, p_config jsonb)
returns jsonb language plpgsql security invoker set search_path = '' as $$
declare
  venue_name text;
  venue_ids uuid[];
  config jsonb;
begin
  if jsonb_typeof(p_config) is distinct from 'object'
    or p_config - array['mode','venue_name','meeting_platform'] <> '{}'::jsonb
    or (p_config ? 'mode' and (
      jsonb_typeof(p_config->'mode') is distinct from 'string'
      or p_config->>'mode' not in ('online','onsite','hybrid')
    ))
    or (p_config ? 'meeting_platform' and (
      jsonb_typeof(p_config->'meeting_platform') not in ('string','null')
      or p_config->>'meeting_platform' not in ('teams','zoom','meet','webex','other')
    ))
    or (p_config ? 'venue_name' and jsonb_typeof(p_config->'venue_name') not in ('string','null'))
  then raise exception 'course_json_delivery_config_invalid' using errcode = '22023'; end if;

  config := p_config - 'venue_name';
  if not (p_config ? 'venue_name') then return config; end if;
  venue_name := btrim(p_config->>'venue_name');
  if venue_name is null then return config || '{"venue_id":null}'::jsonb; end if;
  if char_length(venue_name) not between 1 and 160 or venue_name ~* '(https?://|www[.])' then
    raise exception 'course_json_delivery_config_invalid' using errcode = '22023';
  end if;

  select array_agg(candidate.id) into venue_ids
  from (
    select venue.id from private.training_venues venue
    where venue.organisation_id = p_organisation_id and venue.archived_at is null
      and btrim(venue.details->>'name') collate "C" = venue_name collate "C"
    order by venue.id limit 2 for share
  ) candidate;
  if coalesce(cardinality(venue_ids), 0) <> 1 then
    raise exception 'course_json_delivery_venue_unavailable' using errcode = '22023';
  end if;
  return config || jsonb_build_object('venue_id', venue_ids[1]);
end;
$$;

create function private.import_course_json_delivery(p_run_id uuid, p_config jsonb)
returns void language plpgsql security invoker set search_path = '' as $$
declare
  run public.course_runs;
  defaults jsonb;
  slot jsonb;
  starts timestamptz;
  ends timestamptz;
  session_ids uuid[];
  session_id uuid;
  overrides jsonb := '{}'::jsonb;
  iso_instant constant text := '^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}(:[0-9]{2}([.][0-9]+)?)?(Z|[+-][0-9]{2}:[0-9]{2})$';
begin
  if p_config is null or p_config = 'null'::jsonb then return; end if;
  if not private.actor_active() or not private.has_permission('courses.manage') then
    raise insufficient_privilege;
  end if;
  select * into run from public.course_runs
  where id = p_run_id and archived_at is null for no key update;
  if not found then raise insufficient_privilege; end if;

  if jsonb_typeof(p_config) is distinct from 'object'
    or p_config - array['defaults','overrides_enabled','overrides'] <> '{}'::jsonb
    or jsonb_typeof(p_config->'defaults') is distinct from 'object'
    or jsonb_typeof(p_config->'overrides_enabled') is distinct from 'boolean'
    or (p_config ? 'overrides' and jsonb_typeof(p_config->'overrides') is distinct from 'array')
  then raise exception 'course_json_delivery_config_invalid' using errcode = '22023'; end if;
  if jsonb_array_length(p_config->'overrides') > 60 then
    raise exception 'course_json_delivery_config_invalid' using errcode = '22023';
  end if;

  defaults := jsonb_build_object('mode', run.delivery_type)
    || private.course_json_delivery_resolve_config(run.organisation_id, p_config->'defaults');
  for slot in select value from jsonb_array_elements(p_config->'overrides') loop
    if jsonb_typeof(slot) is distinct from 'object'
      or slot - array['starts_at','ends_at','config'] <> '{}'::jsonb
      or jsonb_typeof(slot->'starts_at') is distinct from 'string'
      or jsonb_typeof(slot->'ends_at') is distinct from 'string'
      or coalesce(slot->>'starts_at','') !~ iso_instant
      or coalesce(slot->>'ends_at','') !~ iso_instant
    then raise exception 'course_json_delivery_session_invalid' using errcode = '22023'; end if;

    begin
      starts := (slot->>'starts_at')::timestamptz;
      ends := (slot->>'ends_at')::timestamptz;
    exception when invalid_datetime_format or datetime_field_overflow or invalid_time_zone_displacement_value then
      raise exception 'course_json_delivery_session_invalid' using errcode = '22023';
    end;
    select array_agg(session.id) into session_ids from public.course_sessions session
    where session.course_run_id = run.id and session.starts_at = starts and session.ends_at = ends;
    if coalesce(cardinality(session_ids), 0) <> 1 or overrides ? (session_ids[1]::text) then
      raise exception 'course_json_delivery_session_invalid' using errcode = '22023';
    end if;
    session_id := session_ids[1];
    overrides := overrides || jsonb_build_object(
      session_id::text, private.course_json_delivery_resolve_config(run.organisation_id, slot->'config')
    );
  end loop;

  -- The existing save applies current role, revision, delivery locks and
  -- destination venue snapshots. Local completion rules still apply before publication.
  perform private.save_training_delivery(run.id, 0, jsonb_build_object(
    'defaults', defaults, 'overrides_enabled', p_config->'overrides_enabled', 'overrides', overrides
  ));
end;
$$;

revoke all on function private.course_json_delivery_config_export(jsonb,uuid),
  private.course_json_delivery_export(uuid), private.course_json_delivery_resolve_config(uuid,jsonb),
  private.import_course_json_delivery(uuid,jsonb) from public, anon, authenticated, service_role;

commit;
