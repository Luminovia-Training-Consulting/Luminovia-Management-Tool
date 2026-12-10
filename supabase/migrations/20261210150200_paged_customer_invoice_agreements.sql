begin;

-- Read the newest eligible entries directly in cursor order when the dialog
-- first opens. Keep unwritten eligibility, including restaffing and emergency
-- releases, shared by the legacy list and the new bounded portal read.
create index claim_revenue_invoice_candidate_order
  on private.claim_revenue_ledger (accepted_at desc, claim_id desc);

create function private.customer_invoice_claim_candidates(
  p_pattern text, p_before_at timestamptz, p_before_id uuid, p_limit integer
)
returns table(
  claim_id uuid, job_id uuid, title text, organisation_id uuid,
  organisation_name text, currency text, accepted_charge text, accepted_at timestamptz
)
language sql stable security invoker set search_path = '' as $$
  select ledger.claim_id, ledger.job_id, job.title, ledger.organisation_id,
    organisation.name, ledger.currency, ledger.gross_total_amount::text, ledger.accepted_at
  from private.claim_revenue_ledger ledger
  join public.jobs job on job.id = ledger.job_id
  join public.organisations organisation on organisation.id = ledger.organisation_id
  where (p_before_at is null or (ledger.accepted_at, ledger.claim_id) < (p_before_at, p_before_id))
    and (p_pattern is null or lower(job.title) like p_pattern escape '!'
      or lower(organisation.name) like p_pattern escape '!')
    and not exists (
      select 1 from private.accounting_customer_items item where item.claim_id = ledger.claim_id
    )
    and ledger.gross_total_amount > coalesce((
      select sum(entry.released_gross)
      from private.emergency_assignment_days entry where entry.source_claim_id = ledger.claim_id
    ), -1)
    and not private.customer_invoice_staffing_conflict(ledger.claim_id, '{}'::uuid[])
  order by ledger.accepted_at desc, ledger.claim_id desc
  limit p_limit;
$$;

revoke all on function private.customer_invoice_claim_candidates(text,timestamptz,uuid,integer)
  from public, anon, authenticated, service_role;

-- The no-argument RPC remains available and retains its exact legacy shape
-- and ascending UUID tie order for existing integrations.
create or replace function private.accounting_customer_claims()
returns jsonb language plpgsql stable security definer set search_path = '' as $$
begin
  if not private.has_permission('finance.gross.read') then
    raise exception 'Customer finance permission required' using errcode = '42501';
  end if;
  return (
    select coalesce(jsonb_agg(to_jsonb(candidate) - 'accepted_at'
      order by candidate.accepted_at desc, candidate.claim_id), '[]'::jsonb)
    from private.customer_invoice_claim_candidates(null, null, null, null) candidate
  );
end;
$$;

create function private.accounting_customer_claims_page(
  p_search text, p_before_at timestamptz, p_before_id uuid, p_limit integer
)
returns jsonb language plpgsql stable security definer set search_path = '' as $$
declare
  pattern text;
  page jsonb;
begin
  if not private.has_permission('finance.gross.read') then
    raise exception 'Customer finance permission required' using errcode = '42501';
  end if;
  if p_limit is null or p_limit not between 1 and 80 or p_search is null
    or length(trim(p_search)) > 100 or
    (p_before_at is null) <> (p_before_id is null) or not coalesce(isfinite(p_before_at), true) then
    raise exception 'Invalid customer agreement page' using errcode = '22023';
  end if;
  pattern := nullif(lower(trim(p_search)), '');
  if pattern is not null then
    -- Escape the pattern operators so invoice searches handle authored text
    -- such as percentage signs or underscores literally.
    pattern := '%' || replace(replace(replace(pattern, '!', '!!'), '%', '!%'), '_', '!_') || '%';
  end if;
  select coalesce(jsonb_agg(to_jsonb(candidate)
    order by candidate.accepted_at desc, candidate.claim_id desc), '[]'::jsonb)
  into page
  from private.customer_invoice_claim_candidates(pattern, p_before_at, p_before_id, p_limit + 1) candidate;
  return jsonb_build_object(
    'items', case when jsonb_array_length(page) > p_limit then page - p_limit else page end,
    'has_more', jsonb_array_length(page) > p_limit
  );
end;
$$;

create function public.accounting_customer_claims_page(
  p_search text default '', p_before_at timestamptz default null,
  p_before_id uuid default null, p_limit integer default 40
)
returns jsonb language sql stable security invoker set search_path = '' as $$
  select private.accounting_customer_claims_page(p_search, p_before_at, p_before_id, p_limit);
$$;

revoke all on function private.accounting_customer_claims_page(text,timestamptz,uuid,integer),
  public.accounting_customer_claims_page(text,timestamptz,uuid,integer)
  from public, anon, authenticated, service_role;
grant execute on function private.accounting_customer_claims_page(text,timestamptz,uuid,integer),
  public.accounting_customer_claims_page(text,timestamptz,uuid,integer)
  to authenticated;

commit;
