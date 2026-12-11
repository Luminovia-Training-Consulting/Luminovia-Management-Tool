begin;

-- Keep one earnings authority for the legacy table, the full snapshot and an
-- exact claim. Count active-for-invoicing sessions once per claim, preserving
-- the existing review reasons, accepted prices and customer visibility.
create function private.finance_earnings_rows(p_all boolean, p_claim_id uuid)
returns table(
  claim_id uuid, job_id uuid, lecturer_id uuid, lecturer_name text,
  title text, customer_name text, starts_at timestamptz, ends_at timestamptz,
  amount numeric, rate_unit text, total_amount numeric, currency text,
  stage text, invoice_id uuid, invoice_eligible_at timestamptz,
  invoice_review_required boolean, invoice_review_reason text,
  invoice_review_status text, invoice_review_note text
)
language plpgsql stable security definer set search_path = '' as $$
begin
  if not private.actor_active()
    or (coalesce(p_all, false) and not private.has_permission('finance.manage'))
    or (not private.lecturer_actor() and not private.has_permission('finance.manage')) then
    raise exception 'Own earnings or finance management required' using errcode = '42501';
  end if;
  return query
    select claim.id, claim.job_id, claim.lecturer_id, profile.display_name,
      job.title, private.visible_job_customer(job.id, job.customer_name),
      session_data.first_start, session_data.last_end,
      case when claim.status = 'cancelled' then claim.amount else (agreement.value->>'amount')::numeric end,
      case when claim.status = 'cancelled' then claim.rate_unit else agreement.value->>'rate_unit' end,
      case
        when invoice.series_approval_id is not null then approval.gross_amount
        when invoice.exception_approval_id is not null then invoice.total_amount
        when claim.status = 'cancelled' then claim.total_amount
        else (agreement.value->>'total_amount')::numeric
      end,
      claim.currency,
      case
        when claim.status = 'cancelled' and invoice.series_approval_id is null
          and invoice.exception_approval_id is null then 'review'
        when invoice.status = 'paid' then 'paid'
        when invoice.id is not null then 'invoiced'
        when review_info.reason is not null then 'review'
        when session_data.last_end <= now() then 'completed'
        else 'expected'
      end,
      invoice.id,
      case when review_info.reason is null then session_data.last_end end,
      review_info.reason is not null, review_info.reason, review.status, review.resolution_note
    from public.job_claims claim
    join public.jobs job on job.id = claim.job_id and not job.company_internal
    join public.profiles profile on profile.id = claim.lecturer_id
    left join public.invoice_items item on item.claim_id = claim.id and item.active and not item.interim
    left join public.invoices invoice on invoice.id = item.invoice_id
    left join private.invoice_series_approvals approval on approval.id = invoice.series_approval_id
    left join lateral (
      -- Keep the effective agreement calculation shared by the amount, unit
      -- and total. Cancelled claims retain their original accepted amounts.
      select private.effective_assignment(claim.id) as value
      where claim.status = 'confirmed'
      offset 0
    ) agreement on true
    cross join lateral (
      select count(*) as session_count,
        coalesce(bool_or(s.released_at is not null), false) as has_released,
        min(s.starts_at) as first_start, max(s.ends_at) as last_end
      from public.assignment_sessions s
      where s.claim_id = claim.id and private.assignment_session_counts_for_invoice(s.id)
    ) session_data
    cross join lateral (
      select count(*) as session_count from public.job_sessions s where s.job_id = claim.job_id
    ) planned
    cross join lateral (
      select case
        when claim.status = 'cancelled' then 'cancelled'
        when session_data.session_count = 0 or session_data.session_count <> planned.session_count then 'schedule_mismatch'
        when session_data.has_released then 'partial_delivery'
      end as reason
    ) review_info
    left join lateral (
      select request.status, request.resolution_note from private.invoice_review_requests request
      where request.claim_id = claim.id and request.requested_by = claim.lecturer_id
      order by request.requested_at desc, request.id desc limit 1
    ) review on true
    where claim.status in ('confirmed', 'cancelled')
      and (coalesce(p_all, false) or claim.lecturer_id = auth.uid())
      and (p_claim_id is null or claim.id = p_claim_id)
    order by claim.created_at desc, claim.id;
end;
$$;

-- Retain both existing public operations and their scope, fields and order.
create or replace function private.finance_earnings(p_all boolean default false)
returns table(
  claim_id uuid, job_id uuid, lecturer_id uuid, lecturer_name text,
  title text, customer_name text, starts_at timestamptz, ends_at timestamptz,
  amount numeric, rate_unit text, total_amount numeric, currency text,
  stage text, invoice_id uuid, invoice_eligible_at timestamptz,
  invoice_review_required boolean, invoice_review_reason text,
  invoice_review_status text, invoice_review_note text
)
language sql stable security definer set search_path = '' as $$
  select * from private.finance_earnings_rows(p_all, null);
$$;

drop function private.finance_earnings_before_invoice_eligibility(boolean);

-- A scalar result keeps the complete authorised selection within one DB
-- snapshot. An exact claim applies its filter before the financial projection.
create function public.finance_earnings_snapshot(p_all boolean default false, p_claim_id uuid default null)
returns jsonb language plpgsql stable security invoker set search_path = '' as $$
begin
  if coalesce(current_setting('request.method', true), '') not in ('', 'POST') then
    raise sqlstate 'PT405' using message = 'Finance earnings snapshots require a JSON request body';
  end if;
  return (
    select coalesce(jsonb_agg(to_jsonb(earning) - 'ordinality' order by earning.ordinality), '[]'::jsonb)
    from private.finance_earnings_rows(p_all, p_claim_id) with ordinality earning
  );
end;
$$;

-- Execute the gross report once even when it contains more than one page.
-- Keep the existing authority and every row field of the legacy table reader.
create function public.commission_report_snapshot(p_organisation_id uuid default null)
returns jsonb language plpgsql stable security invoker set search_path = '' as $$
begin
  if coalesce(current_setting('request.method', true), '') not in ('', 'POST') then
    raise sqlstate 'PT405' using message = 'Commission report snapshots require a JSON request body';
  end if;
  return (
    select coalesce(jsonb_agg(report order by report.job_id, report.claim_id), '[]'::jsonb)
    from private.commission_report(p_organisation_id) report
  );
end;
$$;

revoke all on function private.finance_earnings_rows(boolean, uuid),
  public.finance_earnings_snapshot(boolean, uuid), public.commission_report_snapshot(uuid)
  from public, anon, authenticated, service_role;
grant execute on function private.finance_earnings_rows(boolean, uuid),
  public.finance_earnings_snapshot(boolean, uuid), public.commission_report_snapshot(uuid) to authenticated;

notify pgrst, 'reload schema';
commit;
