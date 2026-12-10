begin;

-- Match the existing private commission editor's staff and ownership scope.
-- Keep eligibility to start a new price change separate from replay authority.
create function private.job_daily_platform_authority(p_job_id uuid)
returns boolean language sql stable set search_path = '' as $$
  select private.job_direct_edit_allowed() and exists (
    select 1 from public.jobs job
    join private.job_commission_offers offer on offer.job_id = job.id
    where job.id = p_job_id and not job.company_internal
      and (private.has_permission('finance.gross.read')
        or (private.can_price_owned_course_offers() and job.created_by = auth.uid()
          and coalesce(offer.platform_percent_override,offer.platform_share_per_teaching_day) is not null))
  );
$$;
revoke all on function private.job_daily_platform_authority(uuid) from public, anon, authenticated, service_role;

alter table private.job_direct_edit_receipts drop constraint job_direct_edit_receipts_money_scope_check;
alter table private.job_direct_edit_receipts add constraint job_direct_edit_receipts_money_scope_check
  check (money_scope in ('net','gross','daily_platform'));

-- Retain the single existing version, request identity, lifecycle and audit
-- path. Only an eligible offer exposes a nullable editable daily-rate field.
do $migration$
declare
  definition text;
  patch record;
begin
  for patch in select * from (values
    ('private.job_direct_edit_snapshot(uuid)'::regprocedure,
      $old$      'sessions',sessions,'topic_ids',topics,'claim_deadline',job.claim_deadline
    )$old$,
      $new$      'sessions',sessions,'topic_ids',topics,'claim_deadline',job.claim_deadline
    ) || case when job.status in ('draft','published') and claim.id is null
      and private.job_daily_platform_authority(job.id)
      and not exists(select 1 from public.job_claims history where history.job_id=job.id) then
      jsonb_build_object('platform_share_per_teaching_day',offer.platform_share_per_teaching_day)
      else '{}'::jsonb end$new$),
    ('private.apply_job_direct_edit(uuid,integer,uuid,jsonb,text)'::regprocedure,
      $old$      when field.key in ('amount','total_amount','gross_amount','gross_total_amount')$old$,
      $new$      when field.key in ('amount','total_amount','gross_amount','gross_total_amount','platform_share_per_teaching_day')$new$),
    ('private.apply_job_direct_edit(uuid,integer,uuid,jsonb,text)'::regprocedure,
      $old$      or (prior.money_scope='gross' and not private.has_permission('finance.gross.read'))$old$,
      $new$      or (prior.money_scope='gross' and not private.has_permission('finance.gross.read'))
      or (prior.money_scope='daily_platform' and not private.job_daily_platform_authority(p_job_id))$new$),
    ('private.apply_job_direct_edit(uuid,integer,uuid,jsonb,text)'::regprocedure,
      $old$    where money_field.key in ('amount','total_amount','gross_amount','gross_total_amount')$old$,
      $new$    where money_field.key in ('amount','total_amount','gross_amount','gross_total_amount','platform_share_per_teaching_day')$new$),
    ('private.apply_job_direct_edit(uuid,integer,uuid,jsonb,text)'::regprocedure,
      $old$    if patch ?| array['currency','gross_amount','gross_total_amount','requires_contract','topic_ids','time_zone','delivery_type']$old$,
      $new$    if patch ?| array['currency','gross_amount','gross_total_amount','platform_share_per_teaching_day','requires_contract','topic_ids','time_zone','delivery_type']$new$),
    ('private.apply_unaccepted_job_direct_edit(public.jobs,jsonb,text)'::regprocedure,
      $old$  lifecycle := p_patch - array['status','amount','total_amount','gross_amount','gross_total_amount','currency','rate_unit','requires_contract'];$old$,
      $new$  lifecycle := p_patch - array['status','amount','total_amount','gross_amount','gross_total_amount','currency','rate_unit','requires_contract','platform_share_per_teaching_day'];
  if p_patch ? 'platform_share_per_teaching_day' and not private.job_daily_platform_authority(p_job.id) then
    raise insufficient_privilege;
  end if;$new$),
    ('private.apply_unaccepted_job_direct_edit(public.jobs,jsonb,text)'::regprocedure,
      $old$  if p_patch ?| array['amount','total_amount','gross_amount','gross_total_amount','currency','rate_unit','requires_contract'] then$old$,
      $new$  if p_patch ?| array['amount','total_amount','gross_amount','gross_total_amount','currency','rate_unit','requires_contract','platform_share_per_teaching_day'] then$new$),
    ('private.apply_unaccepted_job_direct_edit(public.jobs,jsonb,text)'::regprocedure,
      $old$    if p_patch ?| array['amount','total_amount','gross_amount','gross_total_amount','currency','rate_unit'] then$old$,
      $new$    if p_patch ?| array['amount','total_amount','gross_amount','gross_total_amount','currency','rate_unit','platform_share_per_teaching_day'] then$new$),
    ('private.apply_unaccepted_job_direct_edit(public.jobs,jsonb,text)'::regprocedure,
      $old$        if not private.has_permission('finance.gross.read') then raise insufficient_privilege; end if;$old$,
      $new$        if not private.has_permission('finance.gross.read') and (
          not p_patch ? 'platform_share_per_teaching_day'
          or p_patch ?| array['gross_amount','gross_total_amount','currency','rate_unit']
        ) then raise insufficient_privilege; end if;$new$),
    ('private.apply_unaccepted_job_direct_edit(public.jobs,jsonb,text)'::regprocedure,
      $old$        perform private.set_job_commission(p_job.id,
          coalesce((p_patch->>'gross_amount')::numeric,offer.gross_amount),
          coalesce((p_patch->>'gross_total_amount')::numeric,offer.gross_total_amount),offer.platform_percent_override);
        money := 'gross';$old$,
      $new$        if p_patch ? 'platform_share_per_teaching_day' then
          perform private.set_job_commission_daily(p_job.id,
            coalesce((p_patch->>'gross_amount')::numeric,offer.gross_amount),
            coalesce((p_patch->>'gross_total_amount')::numeric,offer.gross_total_amount),
            (p_patch->>'platform_share_per_teaching_day')::numeric);
          money := case when private.has_permission('finance.gross.read') then 'gross' else 'daily_platform' end;
        else
          perform private.set_job_commission(p_job.id,
            coalesce((p_patch->>'gross_amount')::numeric,offer.gross_amount),
            coalesce((p_patch->>'gross_total_amount')::numeric,offer.gross_total_amount),offer.platform_percent_override);
          money := 'gross';
        end if;$new$),
    ('private.run_platform_json_plan(jsonb,uuid,uuid,boolean,jsonb)'::regprocedure,
      $old$    operation_values := private.platform_json_resolve(raw_values, created, 0);$old$,
      $new$    operation_values := private.platform_json_resolve(raw_values, created, 0);
    -- Cached plan receipts omit the inner writer. Enforce live price authority
    -- on replay before returning its result to a human or an account token.
    if operation_kind = 'job' and operation_action = 'update'
      and operation_values ? 'platform_share_per_teaching_day'
      and (not private.job_daily_platform_authority(target_id)
        or (operation_values ?| array['gross_amount','gross_total_amount','currency','rate_unit']
          and not private.has_permission('finance.gross.read'))) then
      raise insufficient_privilege;
    end if;$new$)
  ) templates(routine,anchor,replacement) loop
    definition := pg_get_functiondef(patch.routine);
    if cardinality(string_to_array(definition,patch.anchor)) <> 2 then
      raise exception 'Unexpected fixed daily plan seam in %: %',patch.routine,left(patch.anchor,100);
    end if;
    execute replace(definition,patch.anchor,patch.replacement);
  end loop;
end;
$migration$;

notify pgrst, 'reload schema';
commit;
