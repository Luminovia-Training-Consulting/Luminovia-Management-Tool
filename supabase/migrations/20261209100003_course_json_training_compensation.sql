begin;

-- Replace the native job-session UUID keys with exact portable intervals.
-- A stale setting must be repaired in the offer editor rather than dropped.
create function private.course_json_training_intervals_export(p_job_id uuid,p_settings jsonb,p_value_key text)
returns jsonb language plpgsql stable security invoker set search_path = '' set timezone = 'UTC' as $$
declare
  result jsonb;
  matched integer;
begin
  if jsonb_typeof(p_settings) is distinct from 'object' or p_value_key not in ('rate','minutes') then
    raise invalid_parameter_value using message = 'Invalid stored training compensation settings';
  end if;
  if exists (
    select 1 from jsonb_each(p_settings) item
    where (p_value_key = 'rate' and jsonb_typeof(item.value) <> 'string')
      or (p_value_key = 'minutes' and coalesce(item.value #>> '{}','') !~ '^[0-9]{1,6}$')
  ) then raise invalid_parameter_value using message = 'Invalid stored training compensation value'; end if;

  select coalesce(jsonb_agg(jsonb_build_object('starts_at',slot.starts_at,'ends_at',slot.ends_at,
      p_value_key,case when p_value_key = 'minutes' then to_jsonb((item.value #>> '{}')::integer)
        else item.value end) order by slot.starts_at,slot.ends_at),'[]'::jsonb),count(*)::integer
    into result,matched
    from jsonb_each(p_settings) item
    join public.job_sessions slot on slot.job_id = p_job_id and slot.id::text = item.key;
  if matched <> (select count(*) from jsonb_object_keys(p_settings)) or matched > 60 then
    raise invalid_parameter_value using message = 'course_json_training_session_unmatched';
  end if;
  return result;
end;
$$;

create function private.course_json_training_components_export(p_job_id uuid,p_linked boolean)
returns jsonb language plpgsql stable security invoker set search_path = '' set timezone = 'UTC' as $$
declare
  plan jsonb;
  pricing_mode text;
  original_configuration jsonb;
  components jsonb;
  physical_sessions jsonb;
begin
  select offer.training_components,offer.pricing_mode into plan,pricing_mode
  from private.job_commission_offers offer where offer.job_id = p_job_id;
  if plan is null then return null; end if;
  if not private.has_permission('finance.gross.read') then raise insufficient_privilege; end if;
  if pricing_mode <> 'role_split' or jsonb_typeof(plan) is distinct from 'object'
    or plan - array['configuration','unpaid_breaks'] <> '{}'::jsonb then
    raise invalid_parameter_value using message = 'Invalid stored training compensation configuration';
  end if;

  -- Standalone packages keep one delivery mode. They cannot represent a
  -- synthetic run whose effective physical sessions contradict its offer mode.
  if not p_linked and exists (
    select 1 from public.job_sessions slot join public.jobs job on job.id = slot.job_id
    where slot.job_id = p_job_id and private.training_physical_job_session(job.id,slot.id)
      is distinct from (job.delivery_type = 'onsite')
  ) then raise invalid_parameter_value using message = 'course_json_training_delivery_mismatch'; end if;

  original_configuration := plan->'configuration';
  perform private.validate_training_components(original_configuration);
  select coalesce(jsonb_agg(
    case when source.component ? 'session_rates' then (source.component - 'session_rates')
      || jsonb_build_object('session_rates',private.course_json_training_intervals_export(
        p_job_id,source.component->'session_rates','rate'))
    else source.component end order by source.position
  ),'[]'::jsonb) into components
  from jsonb_array_elements(original_configuration->'components') with ordinality source(component,position);

  select coalesce(jsonb_agg(jsonb_build_object('starts_at',slot.starts_at,'ends_at',slot.ends_at)
    order by slot.starts_at,slot.ends_at),'[]'::jsonb) into physical_sessions
  from public.job_sessions slot
  where slot.job_id = p_job_id and private.training_physical_job_session(p_job_id,slot.id);

  -- Deliberately never project calculated or accepted claim amounts, history,
  -- source IDs, invoicing, or any separate user or customer records.
  return jsonb_build_object(
    'configuration',jsonb_build_object('unit_minutes',original_configuration->'unit_minutes','components',components),
    'unpaid_breaks',private.course_json_training_intervals_export(p_job_id,plan->'unpaid_breaks','minutes'),
    'physical_sessions',physical_sessions
  );
end;
$$;

-- Convert a portable array back to native job-session keys in the destination.
-- The two instants determine the slot, so offsets or array order do not affect
-- matching. Supplying the same slot twice is ambiguous and rejected.
create function private.course_json_training_intervals_import(p_job_id uuid,p_entries jsonb,p_value_key text)
returns jsonb language plpgsql stable security invoker set search_path = '' as $$
declare
  entry jsonb;
  slot_id uuid;
  start_at timestamptz;
  end_at timestamptz;
  interval_text constant text := '^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}(:[0-9]{2}([.][0-9]+)?)?(Z|[+-][0-9]{2}:[0-9]{2})$';
  fields text[] := array['starts_at','ends_at'];
  result jsonb := '{}'::jsonb;
begin
  if jsonb_typeof(p_entries) is distinct from 'array' or p_value_key not in ('rate','minutes','physical') then
    raise invalid_parameter_value using message = 'Invalid training compensation intervals';
  end if;
  if jsonb_array_length(p_entries) > 60 then raise invalid_parameter_value; end if;
  if p_value_key <> 'physical' then fields := array_append(fields,p_value_key); end if;
  for entry in select value from jsonb_array_elements(p_entries) loop
    if jsonb_typeof(entry) is distinct from 'object' or entry - fields <> '{}'::jsonb
      or not entry ?& fields
      or coalesce(entry->>'starts_at','') !~ interval_text or coalesce(entry->>'ends_at','') !~ interval_text
      or not pg_input_is_valid(entry->>'starts_at','timestamptz')
      or not pg_input_is_valid(entry->>'ends_at','timestamptz')
      or (p_value_key = 'rate' and jsonb_typeof(entry->p_value_key) is distinct from 'string')
      or (p_value_key = 'minutes' and (jsonb_typeof(entry->p_value_key) is distinct from 'number'
        or coalesce(entry->>p_value_key,'') !~ '^[0-9]{1,6}$')) then
      raise invalid_parameter_value using message = 'Invalid training compensation interval or value';
    end if;
    start_at := (entry->>'starts_at')::timestamptz;
    end_at := (entry->>'ends_at')::timestamptz;
    select slot.id into slot_id from public.job_sessions slot
    where slot.job_id = p_job_id and (slot.starts_at,slot.ends_at) = (start_at,end_at);
    if not found or result ? slot_id::text then
      raise invalid_parameter_value using message = 'course_json_training_session_unmatched';
    end if;
    if p_value_key = 'physical' then
      if not coalesce(private.training_physical_job_session(p_job_id,slot_id),false) then
        raise invalid_parameter_value using message = 'course_json_training_delivery_mismatch';
      end if;
      result := result || jsonb_build_object(slot_id::text,true);
    else
      result := result || jsonb_build_object(slot_id::text,entry->p_value_key);
    end if;
  end loop;
  return result;
end;
$$;

create function private.apply_course_json_training_components(p_job_id uuid,p_plan jsonb)
returns void language plpgsql security invoker set search_path = '' as $$
declare
  configuration jsonb;
  component jsonb;
  components jsonb := '[]'::jsonb;
  unpaid_breaks jsonb;
  physical jsonb;
  current_terms_version integer;
begin
  if not private.has_permission('finance.gross.read') then raise insufficient_privilege; end if;
  if not exists (
    select 1 from private.job_commission_offers offer where offer.job_id = p_job_id and offer.pricing_mode = 'role_split'
  ) then raise invalid_parameter_value using message = 'course_json_training_gross_required'; end if;
  if jsonb_typeof(p_plan) is distinct from 'object'
    or p_plan - array['configuration','unpaid_breaks','physical_sessions'] <> '{}'::jsonb
    or jsonb_typeof(p_plan->'configuration') is distinct from 'object' then
    raise invalid_parameter_value using message = 'Invalid portable training compensation configuration';
  end if;

  configuration := p_plan->'configuration';
  if configuration - array['unit_minutes','components'] <> '{}'::jsonb
    or jsonb_typeof(configuration->'components') is distinct from 'array' then
    raise invalid_parameter_value;
  end if;
  if jsonb_array_length(configuration->'components') not between 1 and 24 then
    raise invalid_parameter_value;
  end if;
  for component in select value from jsonb_array_elements(configuration->'components') loop
    if jsonb_typeof(component) is distinct from 'object' then raise invalid_parameter_value; end if;
    if component ? 'session_rates' then
      component := (component - 'session_rates') || jsonb_build_object('session_rates',
        private.course_json_training_intervals_import(p_job_id,component->'session_rates','rate'));
    end if;
    components := components || jsonb_build_array(component);
  end loop;
  unpaid_breaks := private.course_json_training_intervals_import(p_job_id,p_plan->'unpaid_breaks','minutes');
  physical := private.course_json_training_intervals_import(p_job_id,p_plan->'physical_sessions','physical');
  if (select count(*) from jsonb_object_keys(physical)) <> (
    select count(*) from public.job_sessions slot where slot.job_id = p_job_id
      and private.training_physical_job_session(p_job_id,slot.id)
  ) then raise invalid_parameter_value using message = 'course_json_training_delivery_mismatch'; end if;

  -- The new draft and its exact terms version go through the ordinary finance
  -- writer before any publication or assignment. It validates component shape,
  -- units, limits, payment amounts, access and the lack of accepted history.
  select terms_version into strict current_terms_version from public.jobs where id = p_job_id;
  perform private.training_offer_compensation(p_job_id,'save',current_terms_version,
    jsonb_build_object('configuration',jsonb_build_object(
      'unit_minutes',configuration->'unit_minutes','components',components),'unpaid_breaks',unpaid_breaks));
end;
$$;

-- Keep the existing RPC and package version. These seams extend only offer
-- exchange and leave ordinary finance, linked prices and venue writes intact.
do $migration$
declare
  original text;
  anchor constant text := $anchor$    else jsonb_build_object('topics',offer_topics)
  end;$anchor$;
  pre_validation constant text := $anchor$  if exists (
    select 1 from jsonb_object_keys(p_offer) as field$anchor$;
  pre_publish constant text := $anchor$  if p_publish then
    select * into strict job from public.jobs where id = job_id;$anchor$;
begin
  original := pg_get_functiondef('private.course_json_offer_export(uuid)'::regprocedure);
  if cardinality(string_to_array(original,anchor)) <> 2 then
    raise exception 'Expected the portable offer export extension point';
  end if;
  execute replace(original,anchor,$next$    else jsonb_build_object('topics',offer_topics)
  end || jsonb_strip_nulls(jsonb_build_object('training_components',
    private.course_json_training_components_export(job.id,linked_course)));$next$);

  original := pg_get_functiondef('private.create_course_json_offer(uuid,uuid,jsonb,jsonb,uuid[],uuid,boolean)'::regprocedure);
  if cardinality(string_to_array(original,'  assignment jsonb;')) <> 2
    or cardinality(string_to_array(original,pre_validation)) <> 2
    or cardinality(string_to_array(original,pre_publish)) <> 2 then
    raise exception 'Expected the portable offer import extension points';
  end if;
  original := replace(original,'  assignment jsonb;',$next$  assignment jsonb;
  training_plan jsonb := nullif(p_offer->'training_components','null'::jsonb);$next$);
  original := replace(original,pre_validation,$next$  if training_plan is not null and not private.has_permission('finance.gross.read') then
    raise insufficient_privilege;
  end if;
  p_offer := p_offer - 'training_components';
$next$ || pre_validation);
  execute replace(original,pre_publish,$next$  if training_plan is not null then
    perform private.apply_course_json_training_components(job_id,training_plan);
  end if;

$next$ || pre_publish);
end;
$migration$;

revoke all on function private.course_json_training_intervals_export(uuid,jsonb,text),
  private.course_json_training_components_export(uuid,boolean),
  private.course_json_training_intervals_import(uuid,jsonb,text),
  private.apply_course_json_training_components(uuid,jsonb)
from public,anon,authenticated,service_role;

commit;
