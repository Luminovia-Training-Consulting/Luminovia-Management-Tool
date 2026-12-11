begin;

alter table private.job_commission_offers add column platform_share_fixed_total numeric(12,2)
  check (platform_share_fixed_total is null or (platform_share_fixed_total between 0 and gross_total_amount
    and platform_share_per_teaching_day is null and platform_percent_override is null));

create function private.fixed_total_platform_split(p_rate numeric, p_gross numeric, p_platform numeric)
returns jsonb language sql immutable set search_path = '' as $$
  select case when p_rate > 0 and p_gross > 0 and p_platform between 0 and p_gross then
    jsonb_build_object('amount',round(p_rate * (p_gross-p_platform)/p_gross,2),
      'total_amount',p_gross-p_platform,'platform_total_amount',p_platform,
      'platform_percent',round(p_platform/p_gross*100,2)) end
$$;
revoke all on function private.fixed_total_platform_split(numeric,numeric,numeric) from public,anon,authenticated,service_role;

create function pg_temp.offer_price_patch(definition text, anchor text, replacement text)
returns text language plpgsql as $$
begin
  if cardinality(string_to_array(definition,anchor)) <> 2 then
    raise exception 'Unexpected fixed total price boundary: %',left(anchor,110);
  end if;
  return replace(definition,anchor,replacement);
end;
$$;

do $migration$
declare d text;
begin
  d := pg_get_functiondef('private.set_job_commission_priced(uuid,numeric,numeric,numeric,numeric)'::regprocedure);
  d := pg_temp.offer_price_patch(d,'p_platform_daily numeric)', 'p_platform_daily numeric, p_platform_fixed numeric)');
  d := replace(d,'coalesce(p_platform_percent,p_platform_daily)', 'coalesce(p_platform_percent,p_platform_daily,p_platform_fixed)');
  d := replace(d,'and o.platform_share_per_teaching_day is null','and o.platform_share_per_teaching_day is null and o.platform_share_fixed_total is null');
  d := pg_temp.offer_price_patch(d,'  offered_daily numeric;', '  offered_daily numeric; offered_fixed numeric;');
  d := pg_temp.offer_price_patch(d,$old$  select platform_share_per_teaching_day into offered_daily from private.job_commission_offers where job_id = p_job_id;
  if p_platform_percent is null then p_platform_daily := coalesce(p_platform_daily,offered_daily); end if;$old$,$new$  select platform_share_per_teaching_day,platform_share_fixed_total into offered_daily,offered_fixed
  from private.job_commission_offers where job_id = p_job_id;
  if coalesce(p_platform_percent,p_platform_daily,p_platform_fixed) is null then
    p_platform_daily := offered_daily;
    p_platform_fixed := offered_fixed;
  end if;
  if p_platform_fixed is not null and (p_platform_percent is not null or p_platform_daily is not null
    or p_platform_fixed <> round(p_platform_fixed,2) or p_platform_fixed not between 0 and p_gross_total_amount) then
    raise invalid_parameter_value;
  end if;$new$);
  d := pg_temp.offer_price_patch(d,$old$  if p_platform_daily is not null then
    fixed_split := private.fixed_daily_platform_split(p_job_id,p_gross_amount,p_gross_total_amount,p_platform_daily);$old$,$new$  if p_platform_fixed is not null or p_platform_daily is not null then
    fixed_split := case when p_platform_fixed is not null then
      private.fixed_total_platform_split(p_gross_amount,p_gross_total_amount,p_platform_fixed)
      else private.fixed_daily_platform_split(p_job_id,p_gross_amount,p_gross_total_amount,p_platform_daily) end;$new$);
  d := pg_temp.offer_price_patch(d,'and o.platform_share_per_teaching_day is not distinct from p_platform_daily',
    'and o.platform_share_per_teaching_day is not distinct from p_platform_daily and o.platform_share_fixed_total is not distinct from p_platform_fixed');
  d := pg_temp.offer_price_patch(d,'platform_percent_override, platform_share_per_teaching_day',
    'platform_percent_override, platform_share_per_teaching_day, platform_share_fixed_total');
  d := pg_temp.offer_price_patch(d,'p_platform_percent, p_platform_daily' || chr(10) || '  ) on conflict',
    'p_platform_percent, p_platform_daily, p_platform_fixed' || chr(10) || '  ) on conflict');
  execute pg_temp.offer_price_patch(d,'platform_share_per_teaching_day = excluded.platform_share_per_teaching_day,',
    'platform_share_per_teaching_day = excluded.platform_share_per_teaching_day, platform_share_fixed_total = excluded.platform_share_fixed_total,');

  d := pg_get_functiondef('private.normalize_role_offer()'::regprocedure);
  execute pg_temp.offer_price_patch(d,$old$ if new.platform_share_per_teaching_day is not null then
  fixed_split := private.fixed_daily_platform_split(new.job_id,new.gross_amount,new.gross_total_amount,new.platform_share_per_teaching_day);$old$,$new$ if new.platform_share_fixed_total is not null or new.platform_share_per_teaching_day is not null then
  fixed_split := case when new.platform_share_fixed_total is not null then
    private.fixed_total_platform_split(new.gross_amount,new.gross_total_amount,new.platform_share_fixed_total)
    else private.fixed_daily_platform_split(new.job_id,new.gross_amount,new.gross_total_amount,new.platform_share_per_teaching_day) end;$new$);

  d := pg_get_functiondef('private.lecturer_job_quote_before_training_components(uuid,uuid)'::regprocedure);
  execute pg_temp.offer_price_patch(d,$old$  if offer_row.platform_share_per_teaching_day is not null then
    fixed_split := private.fixed_daily_platform_split(p_job_id,offer_row.gross_amount,offer_row.gross_total_amount,offer_row.platform_share_per_teaching_day);$old$,$new$  if offer_row.platform_share_fixed_total is not null or offer_row.platform_share_per_teaching_day is not null then
    fixed_split := case when offer_row.platform_share_fixed_total is not null then
      private.fixed_total_platform_split(offer_row.gross_amount,offer_row.gross_total_amount,offer_row.platform_share_fixed_total)
      else private.fixed_daily_platform_split(p_job_id,offer_row.gross_amount,offer_row.gross_total_amount,offer_row.platform_share_per_teaching_day) end;$new$);

  d := pg_get_functiondef('private.commission_offer_policy(uuid)'::regprocedure);
  d := replace(d,'and o.platform_share_per_teaching_day is null','and o.platform_share_per_teaching_day is null and o.platform_share_fixed_total is null');
  execute pg_temp.offer_price_patch(d,$old$  else '{}'::jsonb end || case when not gross_finance then$old$,$new$  else '{}'::jsonb end || case when platform_share_fixed_total is not null then
    jsonb_build_object('platform_share_fixed_total',platform_share_fixed_total,'platform_total_amount',platform_share_fixed_total)
  else '{}'::jsonb end || case when not gross_finance then$new$);
end;
$migration$;

create or replace function private.set_job_commission_priced(p_job_id uuid,p_gross_amount numeric,
  p_gross_total_amount numeric,p_platform_percent numeric,p_platform_daily numeric)
returns void language sql security definer set search_path = '' as $$
  select private.set_job_commission_priced(p_job_id,p_gross_amount,p_gross_total_amount,p_platform_percent,p_platform_daily,null);
$$;

create function private.set_job_commission_fixed_total(p_job_id uuid,p_gross_amount numeric,
  p_gross_total_amount numeric,p_platform_share_fixed_total numeric)
returns void language plpgsql security definer set search_path = '' as $$
begin
  if p_platform_share_fixed_total is null then raise invalid_parameter_value; end if;
  perform private.set_job_commission_priced(p_job_id,p_gross_amount,p_gross_total_amount,null,null,p_platform_share_fixed_total);
end;
$$;

create function public.set_job_commission_fixed_total(p_job_id uuid,p_gross_amount numeric,
  p_gross_total_amount numeric,p_platform_share_fixed_total numeric)
returns void language sql security invoker set search_path = '' as $$
  select private.set_job_commission_fixed_total(p_job_id,p_gross_amount,p_gross_total_amount,p_platform_share_fixed_total);
$$;
revoke all on function private.set_job_commission_priced(uuid,numeric,numeric,numeric,numeric,numeric),
  private.set_job_commission_fixed_total(uuid,numeric,numeric,numeric),
  public.set_job_commission_fixed_total(uuid,numeric,numeric,numeric) from public,anon,authenticated,service_role;
grant execute on function private.set_job_commission_fixed_total(uuid,numeric,numeric,numeric),
  public.set_job_commission_fixed_total(uuid,numeric,numeric,numeric) to authenticated;
-- Keep a fixed commercial amount when exporting and reimporting a course.
do $migration$
declare d text;
begin
  d := pg_get_functiondef('private.course_json_offer_export(uuid)'::regprocedure);
  execute pg_temp.offer_price_patch(d,$old$        when ledger.platform_share_per_teaching_day is not null then$old$,$new$        when ledger.platform_share_fixed_total is not null then
          jsonb_build_object('platform_share_fixed_total',ledger.platform_share_fixed_total)
        when ledger.platform_share_per_teaching_day is not null then$new$);
  d := pg_get_functiondef('private.create_course_json_offer(uuid,uuid,jsonb,jsonb,uuid[],uuid,boolean)'::regprocedure);
  d := pg_temp.offer_price_patch(d,'fixed_daily numeric;', 'fixed_daily numeric; fixed_platform numeric;');
  d := pg_temp.offer_price_patch(d,$old$'platform_percent','platform_share_per_teaching_day')$old$,
    $new$'platform_percent','platform_share_per_teaching_day','platform_share_fixed_total')$new$);
  d := pg_temp.offer_price_patch(d,$old$    if basis = 'gross' and not private.has_permission('finance.gross.read')$old$,$new$    if pricing ? 'platform_share_fixed_total' then
      if basis <> 'gross' or pricing ?| array['platform_percent','platform_share_per_teaching_day']
        or jsonb_typeof(pricing->'platform_share_fixed_total') is distinct from 'number' then raise invalid_parameter_value; end if;
      fixed_platform := (pricing->>'platform_share_fixed_total')::numeric;
      if fixed_platform not between 0 and total or fixed_platform <> round(fixed_platform,2) then raise invalid_parameter_value; end if;
      -- Create the authorized draft through the normal price writer, then set
      -- its exact split before the same transaction can publish the record.
      platform_percent := 0;
    end if;
    if basis = 'gross' and not private.has_permission('finance.gross.read')$new$);
  execute pg_temp.offer_price_patch(d,$old$  if p_publish then
    select * into strict job from public.jobs where id = job_id;$old$,$new$  if fixed_platform is not null then
    perform private.set_job_commission_priced(job_id,amount,total,null,null,fixed_platform);
  end if;
  if p_publish then
    select * into strict job from public.jobs where id = job_id;$new$);
  d := pg_get_functiondef('private.finance_forecast(date,date,text,numeric)'::regprocedure);
  d := replace(d,'fee.platform_share_per_teaching_day IS NOT NULL THEN (fixed.value',
    '(fee.platform_share_per_teaching_day IS NOT NULL OR fee.platform_share_fixed_total IS NOT NULL) THEN (fixed.value');
  execute pg_temp.offer_price_patch(d,$old$SELECT CASE WHEN fee.platform_share_per_teaching_day IS NOT NULL THEN
      private.fixed_daily_platform_split$old$,$new$SELECT CASE WHEN fee.platform_share_fixed_total IS NOT NULL THEN
      private.fixed_total_platform_split(fee.gross_amount,fee.gross_total_amount,fee.platform_share_fixed_total)
      WHEN fee.platform_share_per_teaching_day IS NOT NULL THEN private.fixed_daily_platform_split$new$);
end;
$migration$;

notify pgrst, 'reload schema';
commit;
