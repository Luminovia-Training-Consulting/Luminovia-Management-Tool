begin;

-- Compose the shared rows as an ordinary view so that a job filter can reach
-- the indexed offer and claim joins before evaluating money for any other job.
-- This private view is never exposed directly to a caller.
create view private.commission_report_rows as
with base as (
  select fee.job_id, ledger.claim_id, fee.organisation_id, organisation.name as organisation_name,
    job.title, job.status, coalesce(ledger.currency, fee.currency) as currency,
    coalesce(ledger.gross_amount, fee.gross_amount) as gross_amount,
    coalesce(ledger.gross_total_amount, fee.gross_total_amount) as gross_total_amount,
    coalesce(ledger.platform_percent, fee.platform_percent) as platform_percent,
    coalesce(ledger.platform_total_amount, fee.platform_total_amount) as platform_total_amount,
    coalesce(ledger.lecturer_net_amount, fee.lecturer_net_amount) as lecturer_net_amount,
    coalesce(ledger.lecturer_net_total_amount, fee.lecturer_net_total_amount) as lecturer_net_total_amount,
    ledger.lecturer_id, lecturer.display_name as lecturer_name, ledger.accepted_at,
    'commission'::text as pricing_model, job.capacity
  from private.job_commission_offers fee
  join public.jobs job on job.id = fee.job_id
  join public.organisations organisation on organisation.id = fee.organisation_id
  left join private.claim_revenue_ledger ledger on ledger.job_id = fee.job_id and exists (
    select 1 from public.job_claims claim where claim.id = ledger.claim_id and claim.status = 'confirmed'
  )
  left join public.profiles lecturer on lecturer.id = ledger.lecturer_id
  where not job.company_internal

  union all

  select job.id, claim.id, run.organisation_id, coalesce(organisation.name, job.customer_name),
    job.title, job.status, coalesce(claim.currency, job.currency),
    null::numeric, null::numeric, null::numeric, null::numeric,
    coalesce(claim.amount, job.amount), coalesce(claim.total_amount, job.total_amount),
    claim.lecturer_id, lecturer.display_name, claim.created_at, 'legacy_net'::text, job.capacity
  from public.jobs job
  left join public.course_runs run on run.id = job.course_run_id
  left join public.organisations organisation on organisation.id = run.organisation_id
  left join public.job_claims claim on claim.job_id = job.id and claim.status = 'confirmed'
  left join public.profiles lecturer on lecturer.id = claim.lecturer_id
  where not job.company_internal and not exists (
    select 1 from private.job_commission_offers offer where offer.job_id = job.id
  )
)
select base.job_id, base.claim_id, base.organisation_id, base.organisation_name, base.title,
  base.status, base.currency, base.gross_amount, base.gross_total_amount,
  case when fee.platform_share_per_teaching_day is not null then (fixed.value->>'platform_percent')::numeric
    else coalesce(financial.platform_percent, base.platform_percent) end as platform_percent,
  case when fee.platform_share_per_teaching_day is not null then (fixed.value->>'platform_total_amount')::numeric
    else coalesce(financial.platform_total_amount, base.platform_total_amount) end as platform_total_amount,
  case when fee.platform_share_per_teaching_day is not null then (fixed.value->>'amount')::numeric
    else coalesce(financial.lecturer_net_amount, (effective.value->>'amount')::numeric, base.lecturer_net_amount) end as lecturer_net_amount,
  case when fee.platform_share_per_teaching_day is not null then (fixed.value->>'total_amount')::numeric
    else coalesce(financial.lecturer_net_total_amount, (effective.value->>'total_amount')::numeric, base.lecturer_net_total_amount) end as lecturer_net_total_amount,
  base.lecturer_id, base.lecturer_name, base.accepted_at, base.pricing_model, base.capacity
from base
left join private.job_commission_offers fee on fee.job_id = base.job_id and base.claim_id is null
  and fee.platform_share_per_teaching_day is not null
left join lateral (
  select case when fee.platform_share_per_teaching_day is not null then
    private.fixed_daily_platform_split(fee.job_id, fee.gross_amount, fee.gross_total_amount, fee.platform_share_per_teaching_day)
  end as value
) fixed on true
left join lateral (
  select amendment.platform_percent, amendment.platform_total_amount,
    amendment.lecturer_net_amount, amendment.lecturer_net_total_amount
  from private.assignment_financial_amendments amendment
  join private.assignment_amendments revision on revision.id = amendment.amendment_id
  where amendment.claim_id = base.claim_id order by revision.version desc limit 1
) financial on true
left join lateral (select private.effective_assignment(base.claim_id) as value) effective on base.claim_id is not null;

revoke all on private.commission_report_rows from public, anon, authenticated, service_role;

-- Preserve the published report signature and its organisation selection.
create or replace function private.commission_report(p_organisation_id uuid default null)
returns table(job_id uuid, claim_id uuid, organisation_id uuid, organisation_name text, title text,
  status text, currency text, gross_amount numeric, gross_total_amount numeric, platform_percent numeric,
  platform_total_amount numeric, lecturer_net_amount numeric, lecturer_net_total_amount numeric,
  lecturer_id uuid, lecturer_name text, accepted_at timestamptz, pricing_model text, capacity integer)
language plpgsql stable security definer set search_path = '' as $$
begin
  if not private.has_permission('finance.gross.read') then
    raise exception 'Gross finance permission required' using errcode = '42501';
  end if;
  return query select report.* from private.commission_report_rows report
    where p_organisation_id is null or report.organisation_id = p_organisation_id;
end;
$$;

create function private.job_commission_report(p_job_id uuid)
returns table(job_id uuid, claim_id uuid, organisation_id uuid, organisation_name text, title text,
  status text, currency text, gross_amount numeric, gross_total_amount numeric, platform_percent numeric,
  platform_total_amount numeric, lecturer_net_amount numeric, lecturer_net_total_amount numeric,
  lecturer_id uuid, lecturer_name text, accepted_at timestamptz, pricing_model text, capacity integer)
language plpgsql stable security definer set search_path = '' as $$
begin
  if not private.has_permission('finance.gross.read') then
    raise exception 'Gross finance permission required' using errcode = '42501';
  end if;
  if p_job_id is null then
    raise exception 'A job ID is required' using errcode = '22023';
  end if;
  return query select report.* from private.commission_report_rows report where report.job_id = p_job_id;
end;
$$;

create function public.job_commission_report(p_job_id uuid)
returns table(job_id uuid, claim_id uuid, organisation_id uuid, organisation_name text, title text,
  status text, currency text, gross_amount numeric, gross_total_amount numeric, platform_percent numeric,
  platform_total_amount numeric, lecturer_net_amount numeric, lecturer_net_total_amount numeric,
  lecturer_id uuid, lecturer_name text, accepted_at timestamptz, pricing_model text, capacity integer)
language sql stable security invoker set search_path = '' as $$
  select * from private.job_commission_report(p_job_id);
$$;

revoke all on function private.job_commission_report(uuid), public.job_commission_report(uuid)
  from public, anon, authenticated, service_role;
grant execute on function private.job_commission_report(uuid), public.job_commission_report(uuid) to authenticated;

commit;
