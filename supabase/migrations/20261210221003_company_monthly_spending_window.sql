begin;

-- The historical report remains available. The portal's chart and CSV need
-- only twelve company-local months, fixed at one instant across all pages.
create function private.company_monthly_spending_window(
  p_organisation_id uuid, p_as_of timestamptz
) returns table (
  organisation_id uuid, organisation_name text, time_zone text,
  currency text, month_start date, gross_amount numeric, claim_count bigint
) language plpgsql stable security definer set search_path = '' as $$
begin
  if not private.actor_active() or not exists (
    select 1 from public.client_organisation_memberships membership
    where membership.user_id = auth.uid() and membership.removed_at is null
      and private.client_has_organisation(membership.organisation_id)
  ) or (p_organisation_id is not null and not private.client_has_organisation(p_organisation_id)) then
    raise exception 'Current company membership required' using errcode = '42501';
  end if;
  if p_as_of is null or not isfinite(p_as_of)
    or p_as_of < timestamptz '1900-01-01 00:00:00+00'
    or p_as_of >= timestamptz '2200-01-01 00:00:00+00' then
    raise invalid_parameter_value using message = 'A finite reporting instant is required';
  end if;

  return query
  select company.id, company.name, company.time_zone,
    grouped.currency, grouped.month_start, grouped.gross_amount, grouped.claim_count
  from public.client_organisation_memberships membership
  join public.organisations company on company.id = membership.organisation_id
  cross join lateral (
    select date_trunc('month', p_as_of at time zone company.time_zone) as current_month
  ) calendar
  cross join lateral (
    select calendar.current_month - interval '11 months' as local_start,
      calendar.current_month + interval '1 month' as local_end
  ) bounds
  cross join lateral (
    select ledger.currency,
      date_trunc('month', ledger.accepted_at at time zone company.time_zone)::date as month_start,
      sum(ledger.gross_total_amount) as gross_amount, count(*) as claim_count
    from private.claim_revenue_ledger ledger
    where ledger.organisation_id = company.id
      -- Bound the ledger index on its original timestamps before grouping.
      -- An extra UTC day covers both offset directions and historic changes.
      and ledger.accepted_at >= (bounds.local_start at time zone 'UTC') - interval '24 hours'
      and ledger.accepted_at < (bounds.local_end at time zone 'UTC') + interval '24 hours'
      -- Compare civil timestamps directly to preserve skipped/repeated local midnights.
      and (ledger.accepted_at at time zone company.time_zone) >= bounds.local_start
      and (ledger.accepted_at at time zone company.time_zone) < bounds.local_end
    group by ledger.currency, 2
  ) grouped
  where membership.user_id = auth.uid() and membership.removed_at is null
    and (p_organisation_id is null or company.id = p_organisation_id)
    and private.client_has_organisation(company.id)
  order by company.name, company.id, grouped.currency, grouped.month_start;
end;
$$;

create function public.company_monthly_spending_window(
  p_organisation_id uuid, p_as_of timestamptz
) returns table (
  organisation_id uuid, organisation_name text, time_zone text,
  currency text, month_start date, gross_amount numeric, claim_count bigint
) language plpgsql stable security invoker set search_path = '' as $$
begin
  if coalesce(current_setting('request.method', true), '') not in ('', 'POST') then
    raise sqlstate 'PT405' using message = 'Company spending reports require a JSON request body';
  end if;
  return query select * from private.company_monthly_spending_window(p_organisation_id, p_as_of);
end;
$$;

revoke all on function private.company_monthly_spending_window(uuid,timestamptz),
  public.company_monthly_spending_window(uuid,timestamptz) from public, anon, authenticated, service_role;
grant execute on function private.company_monthly_spending_window(uuid,timestamptz),
  public.company_monthly_spending_window(uuid,timestamptz) to authenticated;

notify pgrst, 'reload schema';
commit;
