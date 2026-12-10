begin;

-- Keep the existing portable package version. Fixed daily amounts use the
-- existing gross-price authority and the same exact native offer writer.
do $migration$
declare
  definition text;
  patch record;
begin
  for patch in select * from (values
    ('private.course_json_offer_export(uuid)'::regprocedure,
      $old$        when ledger.pricing_mode = 'role_split' and ledger.platform_percent_override is null then '{}'::jsonb$old$,
      $new$        when ledger.platform_share_per_teaching_day is not null then
          jsonb_build_object('platform_share_per_teaching_day',ledger.platform_share_per_teaching_day)
        when ledger.pricing_mode = 'role_split' and ledger.platform_percent_override is null then '{}'::jsonb$new$),
    ('private.create_course_json_offer(uuid,uuid,jsonb,jsonb,uuid[],uuid,boolean)'::regprocedure,
      '  platform_percent numeric;', '  platform_percent numeric; fixed_daily numeric;'),
    ('private.create_course_json_offer(uuid,uuid,jsonb,jsonb,uuid[],uuid,boolean)'::regprocedure,
      $old$where field not in ('basis','amount','total_amount','currency','rate_unit','platform_percent')$old$,
      $new$where field not in ('basis','amount','total_amount','currency','rate_unit','platform_percent','platform_share_per_teaching_day')$new$),
    ('private.create_course_json_offer(uuid,uuid,jsonb,jsonb,uuid[],uuid,boolean)'::regprocedure,
      $old$    platform_percent := (pricing->>'platform_percent')::numeric;$old$,
      $new$    platform_percent := (pricing->>'platform_percent')::numeric;
    if pricing ? 'platform_share_per_teaching_day' then
      if basis <> 'gross' then raise invalid_parameter_value; end if;
      fixed_daily := private.offer_daily_platform_amount(jsonb_build_object('gross_amount',pricing->'amount',
        'gross_total_amount',pricing->'total_amount','platform_share_per_teaching_day',pricing->'platform_share_per_teaching_day'),platform_percent);
    end if;$new$),
    ('private.create_course_json_offer(uuid,uuid,jsonb,jsonb,uuid[],uuid,boolean)'::regprocedure,
      '(private.can_price_owned_course_offers() and platform_percent is not null)',
      '(private.can_price_owned_course_offers() and coalesce(platform_percent,fixed_daily) is not null)'),
    ('private.create_course_json_offer(uuid,uuid,jsonb,jsonb,uuid[],uuid,boolean)'::regprocedure,
      $old$  if linked_course then
    -- The initial linked wizard limits terms$old$,
      $new$  if fixed_daily is not null then
    payload := payload || jsonb_build_object('platform_share_per_teaching_day',fixed_daily);
  end if;

  if linked_course then
    -- The initial linked wizard limits terms$new$),
    ('private.copy_training_course(uuid,text,jsonb,text,uuid)'::regprocedure,
      $old$'requires_contract',job.requires_contract,'components',price.training_components->'configuration')$old$,
      $new$'requires_contract',job.requires_contract,'components',price.training_components->'configuration') ||
      case when price.platform_share_per_teaching_day is null then '{}'::jsonb else
        jsonb_build_object('platform_share_per_teaching_day',price.platform_share_per_teaching_day) end$new$),
    ('private.copy_training_course(uuid,text,jsonb,text,uuid)'::regprocedure,
      $old$    ),(selected_offer->>'platform_percent')::numeric,gen_random_uuid());$old$,
      $new$    ) || case when selected_offer ? 'platform_share_per_teaching_day' then
      jsonb_build_object('platform_share_per_teaching_day',selected_offer->'platform_share_per_teaching_day') else '{}'::jsonb end,
      (selected_offer->>'platform_percent')::numeric,gen_random_uuid());$new$),
    -- An open offer follows its planned dates. Accepted rows still read their
    -- immutable ledger or a separately authorised financial amendment.
    ('private.commission_report(uuid)'::regprocedure,
      $old$coalesce(f.platform_percent,b.platform_percent),coalesce(f.platform_total_amount,b.platform_total_amount),
  coalesce(f.lecturer_net_amount,(effective.value->>'amount')::numeric,b.lecturer_net_amount),
  coalesce(f.lecturer_net_total_amount,(effective.value->>'total_amount')::numeric,b.lecturer_net_total_amount),$old$,
      $new$case when fee.platform_share_per_teaching_day is not null then (fixed.value->>'platform_percent')::numeric else coalesce(f.platform_percent,b.platform_percent) end,
  case when fee.platform_share_per_teaching_day is not null then (fixed.value->>'platform_total_amount')::numeric else coalesce(f.platform_total_amount,b.platform_total_amount) end,
  case when fee.platform_share_per_teaching_day is not null then (fixed.value->>'amount')::numeric else coalesce(f.lecturer_net_amount,(effective.value->>'amount')::numeric,b.lecturer_net_amount) end,
  case when fee.platform_share_per_teaching_day is not null then (fixed.value->>'total_amount')::numeric else coalesce(f.lecturer_net_total_amount,(effective.value->>'total_amount')::numeric,b.lecturer_net_total_amount) end,$new$),
    ('private.commission_report(uuid)'::regprocedure,
      $old$ from private.commission_report_before_financial_amendments(p_organisation_id)b$old$,
      $new$ from private.commission_report_before_financial_amendments(p_organisation_id)b
 left join private.job_commission_offers fee on fee.job_id=b.job_id and b.claim_id is null and fee.platform_share_per_teaching_day is not null
 left join lateral (select case when fee.platform_share_per_teaching_day is not null then
   private.fixed_daily_platform_split(fee.job_id,fee.gross_amount,fee.gross_total_amount,fee.platform_share_per_teaching_day) end as value) fixed on true$new$),
    ('private.finance_forecast(date,date,text,numeric)'::regprocedure,
      $old$      CASE WHEN fee.platform_percent_override IS NOT NULL THEN$old$,
      $new$      CASE WHEN fee.platform_share_per_teaching_day IS NOT NULL THEN (fixed.value->>'total_amount')::numeric
        WHEN fee.platform_percent_override IS NOT NULL THEN$new$),
    ('private.finance_forecast(date,date,text,numeric)'::regprocedure,
      $old$      CASE WHEN can_gross THEN CASE
        WHEN fee.platform_percent_override IS NOT NULL THEN$old$,
      $new$      CASE WHEN can_gross THEN CASE
        WHEN fee.platform_share_per_teaching_day IS NOT NULL THEN (fixed.value->>'platform_total_amount')::numeric
        WHEN fee.platform_percent_override IS NOT NULL THEN$new$),
    ('private.finance_forecast(date,date,text,numeric)'::regprocedure,
      $old$    LEFT JOIN private.job_commission_offers fee ON fee.job_id = j.id$old$,
      $new$    LEFT JOIN private.job_commission_offers fee ON fee.job_id = j.id
    LEFT JOIN LATERAL (SELECT CASE WHEN fee.platform_share_per_teaching_day IS NOT NULL THEN
      private.fixed_daily_platform_split(fee.job_id,fee.gross_amount,fee.gross_total_amount,fee.platform_share_per_teaching_day) END AS value) fixed ON true$new$)
  ) templates(routine,anchor,replacement) loop
    definition := pg_get_functiondef(patch.routine);
    if cardinality(string_to_array(definition,patch.anchor)) <> 2 then
      raise exception 'Unexpected fixed daily portability seam in %: %',patch.routine,left(patch.anchor,100);
    end if;
    execute replace(definition,patch.anchor,patch.replacement);
  end loop;
end;
$migration$;

notify pgrst, 'reload schema';
commit;
