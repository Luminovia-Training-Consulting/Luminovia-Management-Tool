begin;

-- Resolve a missing portable total without rewriting the signed request or
-- accepting a guessed timetable. Explicit totals still follow the old path.
create function private.course_json_rate_total(
  p_rate_unit text,p_rate numeric,p_zone text,p_sessions jsonb,p_training_plan jsonb,
  p_submitted_sessions jsonb default null
)
returns numeric language plpgsql stable security invoker set search_path = '' as $$
declare
  session_interval tstzrange;
  session_intervals tstzrange[] := '{}'::tstzrange[];
  break_intervals tstzrange[] := '{}'::tstzrange[];
  occupied_days datemultirange := '{}'::datemultirange;
  teaching_days bigint;
  paid_seconds numeric := 0;
  unit_minutes integer := 45;
  unit_microseconds numeric;
  total numeric;
  slot record;
  break_item jsonb;
  break_start timestamptz;
  break_end timestamptz;
  break_minutes integer;
  breaks jsonb := p_training_plan->'unpaid_breaks';
  sub_microseconds constant text := '[.][0-9]{7,}';
begin
  if p_rate_unit is null or p_rate_unit not in ('per_day','per_hour','per_teaching_unit')
    or p_rate is null or p_rate not between 0.01 and 9999999999.99 or p_rate <> round(p_rate,2)
    or not exists (select from pg_catalog.pg_timezone_names zone where zone.name = p_zone)
    or jsonb_typeof(p_sessions) is distinct from 'array' then
    raise invalid_parameter_value using message = 'course_json_price_quantity_invalid';
  end if;
  perform private.validate_catalogue_json_patch(jsonb_build_object('sessions',p_sessions));
  if exists (
    select from jsonb_array_elements(case when jsonb_typeof(p_submitted_sessions) = 'array'
      then p_submitted_sessions else p_sessions end) item
    where item->>'starts_at' ~ sub_microseconds or item->>'ends_at' ~ sub_microseconds
  ) then raise invalid_parameter_value using message = 'course_json_price_quantity_invalid'; end if;
  if p_training_plan is not null then
    if jsonb_typeof(breaks) is distinct from 'array' then
      raise invalid_parameter_value using message = 'course_json_price_quantity_invalid';
    end if;
    if jsonb_array_length(breaks) > 60 or exists (
      select from jsonb_array_elements(breaks) item
      where item->>'starts_at' ~ sub_microseconds or item->>'ends_at' ~ sub_microseconds
    ) then raise invalid_parameter_value using message = 'course_json_price_quantity_invalid'; end if;
  end if;

  for slot in select * from jsonb_to_recordset(p_sessions) as item(starts_at timestamptz,ends_at timestamptz)
  loop
    if not coalesce(isfinite(slot.starts_at) and isfinite(slot.ends_at) and slot.starts_at < slot.ends_at,false) then
      raise invalid_parameter_value using message = 'course_json_price_quantity_invalid';
    end if;
    if p_rate_unit = 'per_day' then
      occupied_days := occupied_days + datemultirange(daterange((slot.starts_at at time zone p_zone)::date,
        ((slot.ends_at - interval '1 microsecond') at time zone p_zone)::date + 1,'[)'));
    else
      session_intervals := array_append(session_intervals,tstzrange(slot.starts_at,slot.ends_at,'[)'));
      paid_seconds := paid_seconds + extract(epoch from slot.ends_at - slot.starts_at);
    end if;
  end loop;

  if p_rate_unit = 'per_day' then
    select sum(upper(days) - lower(days)) into teaching_days from unnest(occupied_days) days;
    total := teaching_days * p_rate;
  else
    if p_training_plan is not null then
      if jsonb_typeof(p_training_plan#>'{configuration,unit_minutes}') is distinct from 'number'
        or coalesce(p_training_plan#>>'{configuration,unit_minutes}','') !~ '^[0-9]{1,4}$' then
        raise invalid_parameter_value using message = 'course_json_price_quantity_invalid';
      end if;
      unit_minutes := (p_training_plan#>>'{configuration,unit_minutes}')::integer;
      if unit_minutes not between 1 and 1440 then
        raise invalid_parameter_value using message = 'course_json_price_quantity_invalid';
      end if;
      for break_item in select value from jsonb_array_elements(breaks) loop
        if jsonb_typeof(break_item) is distinct from 'object'
          or jsonb_typeof(break_item->'minutes') is distinct from 'number'
          or coalesce(break_item->>'minutes','') !~ '^[0-9]{1,6}$' then
          raise invalid_parameter_value using message = 'course_json_price_quantity_invalid';
        end if;
        perform private.validate_catalogue_json_patch(jsonb_build_object('sessions',jsonb_build_array(break_item - 'minutes')));
        break_start := (break_item->>'starts_at')::timestamptz;
        break_end := (break_item->>'ends_at')::timestamptz;
        break_minutes := (break_item->>'minutes')::integer;
        if not coalesce(isfinite(break_start) and isfinite(break_end) and break_start < break_end,false) then
          raise invalid_parameter_value using message = 'course_json_price_quantity_invalid';
        end if;
        session_interval := tstzrange(break_start,break_end,'[)');
        if not session_interval = any(session_intervals) or session_interval = any(break_intervals)
          or break_minutes * 60 > extract(epoch from break_end - break_start) then
          raise invalid_parameter_value using message = 'course_json_price_quantity_invalid';
        end if;
        break_intervals := array_append(break_intervals,session_interval);
        paid_seconds := paid_seconds - break_minutes * 60;
      end loop;
    end if;
    if paid_seconds <= 0 then raise invalid_parameter_value using message = 'course_json_price_quantity_invalid'; end if;

    -- Work in microseconds and cents so the only rounding is the last cent.
    unit_microseconds := (case when p_rate_unit = 'per_hour' then 60 else unit_minutes end) * 60000000::numeric;
    total := div(p_rate * 100 * paid_seconds * 1000000 + div(unit_microseconds,2),unit_microseconds) / 100;
  end if;
  if total is null or total not between 0.01 and 9999999999.99 then
    raise invalid_parameter_value using message = 'course_json_price_total_invalid';
  end if;
  return round(total,2);
end;
$$;

revoke all on function private.course_json_rate_total(text,numeric,text,jsonb,jsonb,jsonb)
  from public,anon,authenticated,service_role;

-- The native staff and company import entry points also own batch and REST
-- writes. Keep their access, parsing, receipt identity and finance guards.
do $migration$
declare
  patch record;
  definition text;
begin
  for patch in select * from (values
    ('private.create_course_json_offer(uuid,uuid,jsonb,jsonb,uuid[],uuid,boolean)'::regprocedure,
      $old$  sessions jsonb;$old$,
      $new$  sessions jsonb;
  pricing_sessions jsonb;
  pricing_zone text;$new$),
    ('private.create_course_json_offer(uuid,uuid,jsonb,jsonb,uuid[],uuid,boolean)'::regprocedure,
      $old$      or jsonb_typeof(pricing->'total_amount') is distinct from 'number'$old$,
      $new$      or ((pricing->>'rate_unit' = 'fixed_total' or pricing ? 'total_amount')
        and jsonb_typeof(pricing->'total_amount') is distinct from 'number')$new$),
    ('private.create_course_json_offer(uuid,uuid,jsonb,jsonb,uuid[],uuid,boolean)'::regprocedure,
      $old$  payload := jsonb_strip_nulls(jsonb_build_object($old$,
      $new$  if not company_only and total is null then
    if linked_course then
      select run.time_zone, jsonb_agg(jsonb_build_object('starts_at',slot.starts_at,'ends_at',slot.ends_at)
        order by slot.starts_at,slot.ends_at)
      into pricing_zone,pricing_sessions
      from public.course_runs run join public.course_sessions slot on slot.course_run_id = run.id
      where run.id = p_run_id group by run.time_zone;
    else
      pricing_zone := p_schedule->>'time_zone';
      pricing_sessions := sessions;
    end if;
    total := private.course_json_rate_total(rate_unit,amount,pricing_zone,pricing_sessions,training_plan,p_schedule->'sessions');
  end if;

  payload := jsonb_strip_nulls(jsonb_build_object($new$),
    ('private.company_import_course_json(uuid,uuid,jsonb)'::regprocedure,
      $old$      or jsonb_typeof(pricing->'total_amount') is distinct from 'number'$old$,
      $new$      or ((pricing->>'rate_unit' = 'fixed_total' or pricing ? 'total_amount')
        and jsonb_typeof(pricing->'total_amount') is distinct from 'number')$new$),
    ('private.company_import_course_json(uuid,uuid,jsonb)'::regprocedure,
      $old$      'gross_amount',pricing->'amount','gross_total_amount',pricing->'total_amount',$old$,
      $new$      'gross_amount',pricing->'amount','gross_total_amount',case when pricing ? 'total_amount' then pricing->'total_amount'
        else to_jsonb(private.course_json_rate_total(pricing->>'rate_unit',(pricing->>'amount')::numeric,
          run->>'time_zone',run->'sessions',null)) end,$new$)
  ) as patches(target,anchor,replacement)
  loop
    definition := pg_get_functiondef(patch.target);
    if cardinality(string_to_array(definition,patch.anchor)) <> 2 then
      raise exception 'Expected exactly one rate-only course JSON seam in %',patch.target;
    end if;
    execute replace(definition,patch.anchor,patch.replacement);
  end loop;
end;
$migration$;

notify pgrst, 'reload schema';
commit;
