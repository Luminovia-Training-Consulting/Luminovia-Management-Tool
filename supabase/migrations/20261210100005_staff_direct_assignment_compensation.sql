begin;

-- Keep gross accounting and the mutual-consent authority unchanged. Operational
-- management may change the lecturer's net only on an eligible confirmed job in
-- the versioned direct editor, against that job's unchanged accepted charge.
create function private.staff_direct_commission_authority(p_claim uuid)
returns boolean language sql stable set search_path = '' as $$
  select private.job_direct_edit_allowed()
    and exists (select 1 from public.user_roles membership where membership.user_id = auth.uid() and membership.role = 'management')
    and private.has_permission('finance.manage')
    and exists (
      select 1 from public.job_claims claim join public.jobs job on job.id = claim.job_id
      join private.claim_revenue_ledger accepted on accepted.claim_id = claim.id
      where claim.id = p_claim and claim.status = 'confirmed' and claim.lecturer_id <> auth.uid()
        and job.status <> 'archived' and job.capacity = 1 and not job.company_internal
        and not private.course_schedule_requires_group(job.course_run_id)
        and not exists (select 1 from public.job_claims other where other.job_id = job.id
          and other.id <> claim.id and other.status = 'confirmed')
        and exists (select 1 from public.assignment_sessions slot where slot.claim_id = claim.id and slot.released_at is null)
        and not exists (select 1 from public.assignment_sessions slot where slot.claim_id = claim.id
          and slot.released_at is null and slot.starts_at <= statement_timestamp())
        and not exists (select 1 from public.invoice_items item where item.claim_id = claim.id)
        and not exists (select 1 from private.invoice_review_requests request where request.claim_id = claim.id)
        and not private.assignment_change_customer_invoiced(claim.id) and not private.invoice_series_reserved(claim.id)
    )
$$;
revoke all on function private.staff_direct_commission_authority(uuid) from public, anon, authenticated, service_role;

-- Keep one validation of unchanged currency, unit and accepted customer caps.
-- The original signature always uses the existing gross-finance boundary.
create function pg_temp.patch_staff_direct_compensation(definition text, anchor text, replacement text)
returns text language plpgsql set search_path = '' as $$
begin
  if cardinality(string_to_array(definition,anchor)) <> 2 then
    raise exception 'Unexpected staff direct compensation integration point: %', anchor;
  end if;
  return replace(definition,anchor,replacement);
end;
$$;

do $migration$
declare
  definition text;
begin
  definition := pg_get_functiondef('private.validate_commissioned_amendment(uuid,jsonb,jsonb)'::regprocedure);
  definition := pg_temp.patch_staff_direct_compensation(definition,
    $old$p_proposed jsonb)$old$, $new$p_proposed jsonb, p_staff_direct boolean)$new$);
  definition := pg_temp.patch_staff_direct_compensation(definition,
    $old$if not private.has_permission('finance.gross.read') then$old$,
    $new$if not private.has_permission('finance.gross.read')
      and not (p_staff_direct is true and private.staff_direct_commission_authority(p_claim)) then$new$);
  execute definition;

  definition := pg_get_functiondef('private.can_apply_assignment_direct_correction(private.assignment_change_requests)'::regprocedure);
  execute pg_temp.patch_staff_direct_compensation(definition,
    $old$or private.assignment_change_money_authority(p_request.claim_id))$old$,
    $new$or private.assignment_change_money_authority(p_request.claim_id)
      or private.staff_direct_commission_authority(p_request.claim_id))$new$);

  definition := pg_get_functiondef('private.job_direct_edit_snapshot(uuid)'::regprocedure);
  definition := pg_temp.patch_staff_direct_compensation(definition,
    $old$  gross_allowed boolean;$old$, $new$  gross_allowed boolean;
  scoped_compensation boolean;$new$);
  definition := pg_temp.patch_staff_direct_compensation(definition,
    $old$  if gross_allowed then$old$,
    $new$  scoped_compensation := not gross_allowed and claim.id is not null
    and private.staff_direct_commission_authority(claim.id);
  if gross_allowed or scoped_compensation then$new$);
  definition := pg_temp.patch_staff_direct_compensation(definition,
    $old$  net_allowed := case when claim.id is not null then private.assignment_change_money_authority(claim.id)$old$,
    $new$  net_allowed := case when claim.id is not null
    then private.assignment_change_money_authority(claim.id) or scoped_compensation$new$);
  definition := pg_temp.patch_staff_direct_compensation(definition,
    $old$    'can_edit_gross',gross_allowed$old$,
    $new$    'compensation_cap',case when scoped_compensation
      then jsonb_build_object('amount',gross_rate,'total_amount',gross_total,'currency',job.currency) end,
    'can_edit_gross',gross_allowed$new$);
  -- Catalogue and exported change files use fields, never this top-level cap.
  definition := pg_temp.patch_staff_direct_compensation(definition,
    $old$      'gross_amount',gross_rate,'gross_total_amount',gross_total,$old$,
    $new$      'gross_amount',case when gross_allowed then gross_rate end,
      'gross_total_amount',case when gross_allowed then gross_total end,$new$);
  execute definition;

  definition := pg_get_functiondef('private.apply_job_direct_edit(uuid,integer,uuid,jsonb,text)'::regprocedure);
  definition := pg_temp.patch_staff_direct_compensation(definition,
    $old$        if not private.assignment_change_money_authority(claim.id) then raise insufficient_privilege; end if;
        money := case when exists(select 1 from private.claim_revenue_ledger accepted where accepted.claim_id=claim.id)$old$,
    $new$        if not private.assignment_change_money_authority(claim.id)
          and not private.staff_direct_commission_authority(claim.id) then raise insufficient_privilege; end if;
        money := case when private.has_permission('finance.gross.read')
          and exists(select 1 from private.claim_revenue_ledger accepted where accepted.claim_id=claim.id)$new$);
  execute definition;

  definition := pg_get_functiondef('private.assignment_change_action(uuid,text,integer,text,uuid)'::regprocedure);
  definition := pg_temp.patch_staff_direct_compensation(definition,
    $old$if p_action in ('apply','apply_direct_correction') and (not private.has_permission('jobs.manage') or (private.assignment_change_price_changed(r.original,r.proposed) and not private.assignment_change_money_authority(r.claim_id))) then$old$,
    $new$if p_action in ('apply','apply_direct_correction') and (not private.has_permission('jobs.manage') or (
   private.assignment_change_price_changed(r.original,r.proposed)
   and not private.assignment_change_money_authority(r.claim_id)
   and not (p_action='apply_direct_correction' and r.staff_direct and private.staff_direct_commission_authority(r.claim_id))
  )) then$new$);
  definition := pg_temp.patch_staff_direct_compensation(definition,
    $old$  if private.assignment_change_price_changed(r.original,proposal)and not private.assignment_change_money_authority(r.claim_id) then raise exception 'Permitted finance amendment required' using errcode='42501';end if;
  perform private.validate_commissioned_amendment(r.claim_id,r.original,proposal);$old$,
    $new$  if private.assignment_change_price_changed(r.original,proposal)
   and not private.assignment_change_money_authority(r.claim_id)
   and not (p_action='apply_direct_correction' and r.staff_direct and private.staff_direct_commission_authority(r.claim_id))
   then raise exception 'Permitted finance amendment required' using errcode='42501'; end if;
  perform private.validate_commissioned_amendment(r.claim_id,r.original,proposal,
    p_action='apply_direct_correction' and r.staff_direct);$new$);
  execute definition;

  -- A ledger insert independently proves that the authorization came from the
  -- actual scoped staff-direct draft in the same transaction, not user JSON.
  definition := pg_get_functiondef('private.capture_assignment_financial_amendment()'::regprocedure);
  definition := pg_temp.patch_staff_direct_compensation(definition,
    $old$ perform private.validate_commissioned_amendment(new.claim_id,new.original,new.accepted);$old$,
    $new$ perform private.validate_commissioned_amendment(new.claim_id,new.original,new.accepted,
   new.approval_mode = 'staff_correction' and new.manager_id = auth.uid() and exists (
     select 1 from private.assignment_change_requests request where request.id = new.change_id
       and request.claim_id = new.claim_id and request.lecturer_id = new.lecturer_id
       and request.staff_direct and private.can_apply_assignment_direct_correction(request)
   ));$new$);
  execute definition;
end;
$migration$;

create or replace function private.validate_commissioned_amendment(p_claim uuid, p_original jsonb, p_proposed jsonb)
returns void language sql stable security definer set search_path = '' as $$
  select private.validate_commissioned_amendment(p_claim,p_original,p_proposed,false)
$$;
revoke all on function private.validate_commissioned_amendment(uuid,jsonb,jsonb,boolean),
  private.validate_commissioned_amendment(uuid,jsonb,jsonb)
  from public, anon, authenticated, service_role;

notify pgrst,'reload schema';
commit;
