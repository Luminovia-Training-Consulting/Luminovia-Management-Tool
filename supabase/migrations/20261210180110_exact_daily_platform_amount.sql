begin;

-- An explicitly fixed daily margin is confidential and independent of the
-- percentage columns. Their values remain useful as effective reporting rates.
alter table private.job_commission_offers add column platform_share_per_teaching_day numeric(12,2)
  check (platform_share_per_teaching_day is null or (platform_share_per_teaching_day between 0 and 9999999999.99
    and pricing_mode = 'role_split' and platform_percent_override is null));

create function private.offer_daily_platform_amount(p_payload jsonb,p_percent numeric)
returns numeric language plpgsql immutable set search_path = '' as $$
declare daily_amount numeric;
begin
  if not coalesce(p_payload ? 'platform_share_per_teaching_day',false) then return null; end if;
  if p_percent is not null or jsonb_typeof(p_payload->'platform_share_per_teaching_day') is distinct from 'number'
    or not p_payload ?& array['gross_amount','gross_total_amount'] then
    raise invalid_parameter_value using message = 'Fixed daily platform pricing requires gross amounts and no percentage';
  end if;
  daily_amount := (p_payload->>'platform_share_per_teaching_day')::numeric;
  if daily_amount not between 0 and 9999999999.99 or daily_amount <> round(daily_amount,2) then
    raise invalid_parameter_value using message = 'Invalid daily platform amount';
  end if;
  return daily_amount;
end;
$$;

-- Union local half-open date ranges to count occupied days without expanding
-- long schedules into rows. The customer total is never derived from a percent.
create function private.fixed_daily_platform_split(p_job_id uuid,p_gross_rate numeric,p_gross_total numeric,p_daily numeric)
returns jsonb language plpgsql stable set search_path = '' as $$
declare
  job public.jobs;
  local_days datemultirange;
  teaching_days bigint;
  hours numeric;
  units numeric;
  platform_total numeric;
  lecturer_total numeric;
begin
  select * into job from public.jobs where id = p_job_id;
  if not found or job.company_internal or p_daily is null or p_gross_rate <= 0 or p_gross_total <= 0 then return null; end if;
  select range_agg(daterange((slot.starts_at at time zone job.time_zone)::date,
    ((slot.ends_at - interval '1 microsecond') at time zone job.time_zone)::date + 1, '[)')),
    sum(extract(epoch from slot.ends_at - slot.starts_at)) / 3600
  into local_days,hours from public.job_sessions slot where slot.job_id = job.id;
  select sum(upper(days) - lower(days)) into teaching_days from unnest(local_days) days;
  if coalesce(teaching_days,0) < 1 then return null; end if;
  platform_total := p_daily * teaching_days;
  if platform_total > p_gross_total then return null; end if;
  lecturer_total := p_gross_total - platform_total;
  units := case job.rate_unit
    when 'fixed_total' then 1
    when 'per_day' then teaching_days
    when 'per_hour' then hours
    when 'per_teaching_unit' then p_gross_total / p_gross_rate
  end;
  if coalesce(units,0) <= 0 then return null; end if;
  return jsonb_build_object('amount', round(lecturer_total / units,2), 'total_amount', lecturer_total,
    'platform_total_amount', platform_total, 'platform_percent', round(platform_total / p_gross_total * 100,2));
end;
$$;

-- Preserve released signatures and ACLs. The fixed path extends the existing
-- locks, receipt payloads, price validation, customer and edit ownership checks.
create function pg_temp.fixed_platform_patch(definition text, anchor text, replacement text)
returns text language plpgsql as $$
begin
  if cardinality(string_to_array(definition,anchor)) <> 2 then
    raise exception 'Unexpected fixed platform migration seam: %',left(anchor,110);
  end if;
  return replace(definition,anchor,replacement);
end;
$$;

do $migration$
declare definition text;
begin
  definition := pg_get_functiondef('private.normalize_role_offer()'::regprocedure);
  execute pg_temp.fixed_platform_patch(definition,$old$declare policy private.compensation_policy;
begin$old$,$new$declare policy private.compensation_policy; fixed_split jsonb;
begin
 if new.platform_share_per_teaching_day is not null then
  fixed_split := private.fixed_daily_platform_split(new.job_id,new.gross_amount,new.gross_total_amount,new.platform_share_per_teaching_day);
  if fixed_split is null then raise invalid_parameter_value using message = 'Daily platform total exceeds the customer total or teaching dates are missing'; end if;
  new.platform_percent := (fixed_split->>'platform_percent')::numeric;
  new.platform_total_amount := (fixed_split->>'platform_total_amount')::numeric;
  new.lecturer_net_amount := (fixed_split->>'amount')::numeric;
  new.lecturer_net_total_amount := (fixed_split->>'total_amount')::numeric;
  return new;
 end if;$new$);

  definition := pg_get_functiondef('private.set_job_commission(uuid,numeric,numeric,numeric)'::regprocedure);
  definition := pg_temp.fixed_platform_patch(definition,
    'private.set_job_commission(p_job_id uuid, p_gross_amount numeric, p_gross_total_amount numeric, p_platform_percent numeric DEFAULT NULL::numeric)',
    'private.set_job_commission_priced(p_job_id uuid, p_gross_amount numeric, p_gross_total_amount numeric, p_platform_percent numeric, p_platform_daily numeric)');
  definition := pg_temp.fixed_platform_patch(definition,'  net_total numeric;', $new$  net_total numeric;
  fixed_split jsonb;
  offered_daily numeric;$new$);
  definition := pg_temp.fixed_platform_patch(definition,'begin' || chr(10) || '  if not gross_finance', $new$begin
  if not gross_finance and not private.can_price_owned_course_offers() then raise insufficient_privilege; end if;
  -- Lock before loading the current rule so a gross-only edit cannot silently
  -- replace a concurrent explicit change in pricing mode.
  select * into j from public.jobs where id = p_job_id for update;
  select platform_share_per_teaching_day into offered_daily from private.job_commission_offers where job_id = p_job_id;
  if p_platform_percent is null then p_platform_daily := coalesce(p_platform_daily,offered_daily); end if;
  if not gross_finance$new$);
  definition := pg_temp.fixed_platform_patch(definition,
    '(private.can_price_owned_course_offers() and p_platform_percent is not null)',
    '(private.can_price_owned_course_offers() and coalesce(p_platform_percent,p_platform_daily) is not null)');
  definition := pg_temp.fixed_platform_patch(definition,
    '  if p_platform_percent is not null' || chr(10) || '     and (select edition',
    '  if coalesce(p_platform_percent,p_platform_daily) is not null' || chr(10) || '     and (select edition');
  definition := pg_temp.fixed_platform_patch(definition, $old$  select * into j from public.jobs where id = p_job_id for update;
  if not gross_finance and ($old$,$new$  if p_platform_daily is not null and (p_platform_percent is not null
    or p_platform_daily not between 0 and 9999999999.99 or p_platform_daily <> round(p_platform_daily,2)) then
    raise invalid_parameter_value;
  end if;
  if not gross_finance and ($new$);
  definition := pg_temp.fixed_platform_patch(definition,
    'where o.job_id = p_job_id and o.platform_percent_override is null',
    'where o.job_id = p_job_id and o.platform_percent_override is null and o.platform_share_per_teaching_day is null');
  definition := pg_temp.fixed_platform_patch(definition,$old$  senior_share := coalesce(100 - p_platform_percent, policy.senior_percent, 50);$old$,$new$  senior_share := coalesce(100 - p_platform_percent, policy.senior_percent, 50);
  if p_platform_daily is not null then
    fixed_split := private.fixed_daily_platform_split(p_job_id,p_gross_amount,p_gross_total_amount,p_platform_daily);
    if fixed_split is null then raise invalid_parameter_value using message = 'Daily platform total exceeds the customer total or teaching dates are missing'; end if;
    regular_share := 100 - (fixed_split->>'platform_percent')::numeric;
    senior_share := regular_share;
  end if;$new$);
  definition := pg_temp.fixed_platform_patch(definition,
    '      and o.platform_percent_override is not distinct from p_platform_percent',
    '      and o.platform_percent_override is not distinct from p_platform_percent' || chr(10) ||
    '      and o.platform_share_per_teaching_day is not distinct from p_platform_daily' || chr(10) ||
    '      and (fixed_split is null or o.platform_total_amount = (fixed_split->>''platform_total_amount'')::numeric)');
  definition := pg_temp.fixed_platform_patch(definition,
    '    platform_percent_override' || chr(10) || '  ) values (',
    '    platform_percent_override, platform_share_per_teaching_day' || chr(10) || '  ) values (');
  definition := pg_temp.fixed_platform_patch(definition,
    '    p_platform_percent' || chr(10) || '  ) on conflict',
    '    p_platform_percent, p_platform_daily' || chr(10) || '  ) on conflict');
  definition := pg_temp.fixed_platform_patch(definition,
    '    platform_percent_override = excluded.platform_percent_override,',
    '    platform_percent_override = excluded.platform_percent_override,' || chr(10) ||
    '    platform_share_per_teaching_day = excluded.platform_share_per_teaching_day,');
  execute definition;
end;
$migration$;

create or replace function private.set_job_commission(p_job_id uuid,p_gross_amount numeric,p_gross_total_amount numeric,p_platform_percent numeric default null)
returns void language sql security definer set search_path = '' as $$
  select private.set_job_commission_priced(p_job_id,p_gross_amount,p_gross_total_amount,p_platform_percent,null);
$$;

-- Both base quote and claim revenue use the same net total. The existing
-- ledger captures gross minus the confirmed claim net, with no factor round-trip.
do $migration$
declare definition text;
begin
  definition := pg_get_functiondef('private.lecturer_job_quote_before_training_components(uuid,uuid)'::regprocedure);
  definition := pg_temp.fixed_platform_patch(definition,'  units numeric;', '  units numeric; fixed_split jsonb;');
  execute pg_temp.fixed_platform_patch(definition,$old$  select * into configured
  from private.lecturer_compensation where user_id = p_user_id;$old$,$new$  if offer_row.platform_share_per_teaching_day is not null then
    fixed_split := private.fixed_daily_platform_split(p_job_id,offer_row.gross_amount,offer_row.gross_total_amount,offer_row.platform_share_per_teaching_day);
    if fixed_split is null then return null; end if;
    return (fixed_split - array['platform_total_amount','platform_percent']) ||
      jsonb_build_object('currency',job_row.currency,'rate_unit',job_row.rate_unit);
  end if;
  select * into configured
  from private.lecturer_compensation where user_id = p_user_id;$new$);
end;
$migration$;

-- Keep percentage publication signatures unchanged. Standalone gross creation
-- routes the extra amount through a private, request-bound argument only.
do $migration$
declare definition text;
begin
  definition := pg_get_functiondef('private.publish_client_request(uuid,numeric,text,boolean,timestamptz)'::regprocedure);
  definition := pg_temp.fixed_platform_patch(definition,
    'private.publish_client_request(p_request_id uuid, p_platform_percent numeric DEFAULT NULL::numeric, p_terms text DEFAULT ''Accepted lecturer assignment terms.''::text, p_requires_contract boolean DEFAULT true, p_claim_deadline timestamp with time zone DEFAULT NULL::timestamp with time zone)',
    'private.publish_client_request_priced(p_request_id uuid, p_platform_percent numeric, p_terms text, p_requires_contract boolean, p_claim_deadline timestamp with time zone, p_platform_daily numeric)');
  definition := pg_temp.fixed_platform_patch(definition,
    '(private.can_price_owned_course_offers() and p_platform_percent is not null)',
    '(private.can_price_owned_course_offers() and coalesce(p_platform_percent,p_platform_daily) is not null)');
  -- Retained percentage receipts compare numbers, including a different scale
  -- for a numerically equal rate. A fixed amount must match the source owner.
  definition := pg_temp.fixed_platform_patch(definition,
    'or r.creation_options->''platform_percent'' is distinct from to_jsonb(p_platform_percent)',
    $new$or (r.creation_options->>'platform_percent')::numeric is distinct from p_platform_percent
   or (r.creation_options->'payload'->>'platform_share_per_teaching_day')::numeric is distinct from p_platform_daily$new$);
  definition := pg_temp.fixed_platform_patch(definition,' if company_internal then', $new$ if company_internal then
  if p_platform_daily is not null then raise invalid_parameter_value; end if;$new$);
  definition := pg_temp.fixed_platform_patch(definition,$old$'platform_percent', p_platform_percent, 'claim_deadline_epoch', extract(epoch from p_claim_deadline)
 );$old$,$new$'platform_percent', p_platform_percent, 'claim_deadline_epoch', extract(epoch from p_claim_deadline)
 ) || case when p_platform_daily is null then '{}'::jsonb else jsonb_build_object('platform_share_per_teaching_day',p_platform_daily) end;$new$);
  definition := pg_temp.fixed_platform_patch(definition,
    $old$perform private.set_job_commission(job,(r.payload->>'gross_amount')::numeric,(r.payload->>'gross_total_amount')::numeric,p_platform_percent);$old$,
    $new$perform private.set_job_commission_priced(job,(r.payload->>'gross_amount')::numeric,(r.payload->>'gross_total_amount')::numeric,p_platform_percent,p_platform_daily);$new$);
  execute definition;
end;
$migration$;

create or replace function private.publish_client_request(p_request_id uuid,p_platform_percent numeric default null,
  p_terms text default 'Accepted lecturer assignment terms.',p_requires_contract boolean default true,p_claim_deadline timestamptz default null)
returns uuid language sql security definer set search_path = '' as $$
  select private.publish_client_request_priced(p_request_id,p_platform_percent,p_terms,p_requires_contract,p_claim_deadline,null);
$$;

do $migration$
declare definition text;
begin
  definition := pg_get_functiondef('private.create_commission_job(uuid,jsonb,numeric,uuid)'::regprocedure);
  definition := pg_temp.fixed_platform_patch(definition,$old$declare org uuid:=p_organisation_id;$old$,
    $new$declare fixed_daily numeric := private.offer_daily_platform_amount(p_payload,p_platform_percent); org uuid:=p_organisation_id;$new$);
  definition := pg_temp.fixed_platform_patch(definition,
    '(private.can_price_owned_course_offers() and p_platform_percent is not null)',
    '(private.can_price_owned_course_offers() and coalesce(p_platform_percent,fixed_daily) is not null)');
  definition := pg_temp.fixed_platform_patch(definition,
    $old$p_payload-array['customer_name','status','terms','requires_contract','claim_deadline']$old$,
    $new$p_payload-array['customer_name','status','terms','requires_contract','claim_deadline','platform_share_per_teaching_day']$new$);
  execute pg_temp.fixed_platform_patch(definition,
    $old$job=private.publish_client_request(request_id,p_platform_percent,coalesce(p_payload->>'terms','Accepted lecturer assignment terms.'),coalesce((p_payload->>'requires_contract')::boolean,true),(p_payload->>'claim_deadline')::timestamptz);$old$,
    $new$job=private.publish_client_request_priced(request_id,p_platform_percent,coalesce(p_payload->>'terms','Accepted lecturer assignment terms.'),coalesce((p_payload->>'requires_contract')::boolean,true),(p_payload->>'claim_deadline')::timestamptz,fixed_daily);$new$);

  definition := pg_get_functiondef('private.create_capacity_job(jsonb,integer,uuid,uuid,numeric)'::regprocedure);
  execute pg_temp.fixed_platform_patch(definition,
    $old$ if p_payload?'gross_amount' or p_payload?'gross_total_amount' then$old$,
    $new$ if p_payload?'gross_amount' or p_payload?'gross_total_amount' or p_payload?'platform_share_per_teaching_day' then$new$);

  definition := pg_get_functiondef('private.create_course_run_job_priced(uuid,jsonb,numeric,uuid,boolean)'::regprocedure);
  definition := pg_temp.fixed_platform_patch(definition,$old$ gross boolean:=not p_portable_net$old$,
    $new$ fixed_daily numeric:=private.offer_daily_platform_amount(p_payload,p_platform_percent);
 gross boolean:=not p_portable_net$new$);
  definition := pg_temp.fixed_platform_patch(definition,
    '(private.can_price_owned_course_offers() and p_platform_percent is not null',
    '(private.can_price_owned_course_offers() and coalesce(p_platform_percent,fixed_daily) is not null');
  definition := pg_temp.fixed_platform_patch(definition,
    $old$'gross_amount','gross_total_amount','own_lecturers_only'$old$,
    $new$'gross_amount','gross_total_amount','own_lecturers_only','platform_share_per_teaching_day'$new$);
  definition := pg_temp.fixed_platform_patch(definition,
    $old$'capacity','title','description','own_lecturers_only'$old$,
    $new$'capacity','title','description','own_lecturers_only','platform_share_per_teaching_day'$new$);
  definition := pg_temp.fixed_platform_patch(definition,
    $old$'rate_unit','requires_contract'] then$old$,
    $new$'rate_unit','requires_contract','platform_share_per_teaching_day'] then$new$);
  definition := pg_temp.fixed_platform_patch(definition,
    'perform private.set_job_commission(job,amount,total,p_platform_percent);',
    'perform private.set_job_commission_priced(job,amount,total,p_platform_percent,fixed_daily);');
  execute definition;
end;
$migration$;

-- The existing staff projection is the only public mode/rate read. Lecturer
-- offers use the scoped quote and contain neither gross nor daily margin.
do $migration$
declare definition text;
begin
  definition := pg_get_functiondef('private.commission_offer_policy(uuid)'::regprocedure);
  definition := pg_temp.fixed_platform_patch(definition,
    'where o.job_id = p_job_id and o.platform_percent_override is null',
    'where o.job_id = p_job_id and o.platform_percent_override is null and o.platform_share_per_teaching_day is null');
  execute pg_temp.fixed_platform_patch(definition,
    $old$else '{}'::jsonb end || case when not gross_finance then$old$,
    $new$else '{}'::jsonb end || case when platform_share_per_teaching_day is not null then
    jsonb_build_object('platform_share_per_teaching_day',platform_share_per_teaching_day,
      'platform_total_amount', (private.fixed_daily_platform_split(job_id,gross_amount,gross_total_amount,platform_share_per_teaching_day)->>'platform_total_amount')::numeric)
  else '{}'::jsonb end || case when not gross_finance then$new$);
end;
$migration$;

revoke all on function private.offer_daily_platform_amount(jsonb,numeric),
  private.fixed_daily_platform_split(uuid,numeric,numeric,numeric),
  private.set_job_commission_priced(uuid,numeric,numeric,numeric,numeric),
  private.publish_client_request_priced(uuid,numeric,text,boolean,timestamptz,numeric)
  from public, anon, authenticated, service_role;

notify pgrst, 'reload schema';
commit;
