begin;

create function private.offer_fixed_platform_amount(p_payload jsonb,p_percent numeric)
returns numeric language plpgsql immutable set search_path = '' as $$
declare amount numeric;
begin
  if not p_payload ? 'platform_share_fixed_total' then return null; end if;
  if p_percent is not null or p_payload ? 'platform_share_per_teaching_day'
    or jsonb_typeof(p_payload->'platform_share_fixed_total') is distinct from 'number'
    or jsonb_typeof(p_payload->'gross_amount') is distinct from 'number'
    or jsonb_typeof(p_payload->'gross_total_amount') is distinct from 'number' then
    raise invalid_parameter_value using message = 'Fixed platform pricing requires gross amounts and one pricing rule';
  end if;
  amount := (p_payload->>'platform_share_fixed_total')::numeric;
  if amount <> round(amount,2) or amount not between 0 and (p_payload->>'gross_total_amount')::numeric then
    raise invalid_parameter_value using message = 'Invalid fixed platform amount';
  end if;
  return amount;
end;
$$;
revoke all on function private.offer_fixed_platform_amount(jsonb,numeric) from public,anon,authenticated,service_role;

create function pg_temp.patch_creation(definition text, anchor text, replacement text)
returns text language plpgsql as $$
begin
  if cardinality(string_to_array(definition,anchor)) <> 2 then
    raise exception 'Unexpected offer creation boundary: %', left(anchor,120);
  end if;
  return replace(definition,anchor,replacement);
end;
$$;

do $migration$
declare d text;
begin
  d := pg_get_functiondef('private.publish_client_request_priced(uuid,numeric,text,boolean,timestamptz,numeric)'::regprocedure);
  d := pg_temp.patch_creation(d,'p_platform_daily numeric)', 'p_platform_daily numeric, p_platform_fixed numeric)');
  d := replace(d,'coalesce(p_platform_percent,p_platform_daily)',
    'coalesce(p_platform_percent,p_platform_daily,p_platform_fixed)');
  d := pg_temp.patch_creation(d,$a$or (r.creation_options->'payload'->>'platform_share_per_teaching_day')::numeric is distinct from p_platform_daily$a$,
    $b$or (r.creation_options->'payload'->>'platform_share_per_teaching_day')::numeric is distinct from p_platform_daily
   or (r.creation_options->'payload'->>'platform_share_fixed_total')::numeric is distinct from p_platform_fixed$b$);
  d := pg_temp.patch_creation(d,'if p_platform_daily is not null then raise invalid_parameter_value;',
    'if coalesce(p_platform_daily,p_platform_fixed) is not null then raise invalid_parameter_value;');
  d := pg_temp.patch_creation(d,$a$jsonb_build_object('platform_share_per_teaching_day',p_platform_daily) end;$a$,
    $b$jsonb_build_object('platform_share_per_teaching_day',p_platform_daily) end
   || case when p_platform_fixed is null then '{}'::jsonb else jsonb_build_object('platform_share_fixed_total',p_platform_fixed) end;$b$);
  execute pg_temp.patch_creation(d,'p_platform_percent,p_platform_daily);',
    'p_platform_percent,p_platform_daily,p_platform_fixed);');

  d := pg_get_functiondef('private.create_commission_job(uuid,jsonb,numeric,uuid)'::regprocedure);
  d := pg_temp.patch_creation(d,'declare fixed_daily numeric :=',
    'declare fixed_total numeric := private.offer_fixed_platform_amount(p_payload,p_platform_percent); fixed_daily numeric :=');
  d := replace(d,'coalesce(p_platform_percent,fixed_daily)', 'coalesce(p_platform_percent,fixed_daily,fixed_total)');
  d := pg_temp.patch_creation(d,$a$'claim_deadline','platform_share_per_teaching_day']$a$,
    $b$'claim_deadline','platform_share_per_teaching_day','platform_share_fixed_total']$b$);
  execute pg_temp.patch_creation(d,'::timestamptz,fixed_daily);','::timestamptz,fixed_daily,fixed_total);');

  d := pg_get_functiondef('private.create_capacity_job(jsonb,integer,uuid,uuid,numeric)'::regprocedure);
  execute pg_temp.patch_creation(d,$a$or p_payload?'platform_share_per_teaching_day' then$a$,
    $b$or p_payload?'platform_share_per_teaching_day' or p_payload?'platform_share_fixed_total' then$b$);

  d := pg_get_functiondef('private.create_course_run_job_priced(uuid,jsonb,numeric,uuid,boolean)'::regprocedure);
  d := pg_temp.patch_creation(d,' fixed_daily numeric:=private.offer_daily_platform_amount',
    ' fixed_total numeric:=private.offer_fixed_platform_amount(p_payload,p_platform_percent); fixed_daily numeric:=private.offer_daily_platform_amount');
  d := replace(d,'coalesce(p_platform_percent,fixed_daily)', 'coalesce(p_platform_percent,fixed_daily,fixed_total)');
  d := replace(d,'''platform_share_per_teaching_day''','''platform_share_per_teaching_day'',''platform_share_fixed_total''');
  execute pg_temp.patch_creation(d,'p_platform_percent,fixed_daily);','p_platform_percent,fixed_daily,fixed_total);');
end;
$migration$;

revoke all on function private.publish_client_request_priced(uuid,numeric,text,boolean,timestamptz,numeric,numeric)
  from public,anon,authenticated,service_role;

create or replace function private.publish_client_request_priced(p_request_id uuid,p_platform_percent numeric,
  p_terms text,p_requires_contract boolean,p_claim_deadline timestamptz,p_platform_daily numeric)
returns uuid language sql security definer set search_path = '' as $$
  select private.publish_client_request_priced(p_request_id,p_platform_percent,p_terms,p_requires_contract,p_claim_deadline,p_platform_daily,null);
$$;

commit;
