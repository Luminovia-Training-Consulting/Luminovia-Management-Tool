begin;

-- Match the company picker order, including claims accepted at the same instant.
create index claim_revenue_company_invoice_intake_cursor
  on private.claim_revenue_ledger (organisation_id, accepted_at desc, claim_id);

create function private.require_company_invoice_intake_candidate_access(p_organisation_id uuid)
returns void language plpgsql stable security invoker set search_path = '' as $$
begin
  if p_organisation_id is null or not private.company_invoice_intake_internal()
    or not private.client_has_organisation(p_organisation_id) then
    raise insufficient_privilege;
  end if;
end;
$$;

-- All three reads use the same eligibility and financial wire fields. This
-- ungranted helper is called only after the current company access check.
create function private.company_invoice_intake_candidate_rows(
  p_organisation_id uuid, p_query text, p_before_at timestamptz,
  p_before_id uuid, p_claim_ids uuid[], p_limit integer
) returns table (claim_id uuid, accepted_at timestamptz, item jsonb)
language plpgsql stable security invoker set search_path = ''
set plan_cache_mode = 'force_custom_plan' as $$
begin
  return query
  select ledger.claim_id, ledger.accepted_at, jsonb_build_object(
    'claim_id', ledger.claim_id, 'job_id', ledger.job_id, 'title', job.title,
    'currency', ledger.currency, 'accepted_charge', ledger.gross_total_amount::text
  )
  from private.claim_revenue_ledger ledger
  join public.jobs job on job.id = ledger.job_id
  where ledger.organisation_id = p_organisation_id
    and (p_claim_ids is null or ledger.claim_id = any(p_claim_ids))
    and (p_query = '' or strpos(lower(job.title), p_query) > 0)
    and (p_before_at is null or (
      ledger.accepted_at <= p_before_at
      and (ledger.accepted_at < p_before_at or ledger.claim_id > p_before_id)
    ))
    and not exists (select 1 from private.accounting_customer_items item where item.claim_id = ledger.claim_id)
    and not exists (select 1 from private.company_invoice_intake_claims item where item.claim_id = ledger.claim_id)
    and ledger.gross_total_amount > coalesce((
      select sum(released_gross) from private.emergency_assignment_days where source_claim_id = ledger.claim_id
    ), -1)
    and not private.customer_invoice_staffing_conflict(ledger.claim_id, '{}'::uuid[])
  order by ledger.accepted_at desc, ledger.claim_id
  limit p_limit;
end;
$$;

-- Retain the existing array and size for published one-argument clients.
create or replace function private.company_invoice_intake_candidates(p_organisation_id uuid)
returns jsonb language plpgsql stable security definer set search_path = '' as $$
begin
  perform private.require_company_invoice_intake_candidate_access(p_organisation_id);
  return (
    select coalesce(jsonb_agg(candidate.item order by candidate.accepted_at desc, candidate.claim_id), '[]'::jsonb)
    from private.company_invoice_intake_candidate_rows(p_organisation_id, '', null, null, null, 200) candidate
  );
end;
$$;

create function private.company_invoice_intake_candidates_page(
  p_organisation_id uuid, p_search text, p_before_at timestamptz, p_before_id uuid, p_selected_ids uuid[]
) returns jsonb language plpgsql stable security definer set search_path = '' as $$
declare
  page_size constant integer := 25;
  needle text;
begin
  perform private.require_company_invoice_intake_candidate_access(p_organisation_id);
  if p_search is null or length(p_search) > 100
    or (p_before_at is null) <> (p_before_id is null)
    or (p_before_at is not null and not isfinite(p_before_at))
    or p_selected_ids is null or cardinality(p_selected_ids) > 50
    or coalesce(array_ndims(p_selected_ids), 1) > 1 then
    raise invalid_parameter_value;
  end if;
  if array_position(p_selected_ids, null) is not null then
    raise invalid_parameter_value;
  end if;
  needle := lower(btrim(p_search));

  return (
    with matching as materialized (
      select * from private.company_invoice_intake_candidate_rows(
        p_organisation_id, needle, p_before_at, p_before_id, null, page_size + 1
      )
    ), shown as materialized (
      select * from matching order by accepted_at desc, claim_id limit page_size
    )
    select jsonb_build_object(
      'items', coalesce((
        select jsonb_agg(s.item order by s.accepted_at desc, s.claim_id) from shown s
      ), '[]'::jsonb),
      'next_cursor', case when (select count(*) from matching) > page_size then (
        select jsonb_build_object('accepted_at', s.accepted_at, 'claim_id', s.claim_id)
        from shown s order by s.accepted_at, s.claim_id desc limit 1
      ) end,
      'selected', case when cardinality(p_selected_ids) = 0 then '[]'::jsonb else coalesce((
        select jsonb_agg(candidate.item order by candidate.accepted_at desc, candidate.claim_id)
        from private.company_invoice_intake_candidate_rows(
          p_organisation_id, '', null, null, p_selected_ids, 50
        ) candidate
      ), '[]'::jsonb) end
    )
  );
end;
$$;

create function public.company_invoice_intake_candidates_page(
  p_organisation_id uuid, p_search text, p_before_at timestamptz, p_before_id uuid, p_selected_ids uuid[]
) returns jsonb language plpgsql stable security invoker set search_path = '' as $$
begin
  if coalesce(current_setting('request.method', true), '') not in ('', 'POST') then
    raise sqlstate 'PT405' using message = 'Company agreement search requires a JSON request body';
  end if;
  return private.company_invoice_intake_candidates_page(
    p_organisation_id, p_search, p_before_at, p_before_id, p_selected_ids
  );
end;
$$;

revoke all on function private.require_company_invoice_intake_candidate_access(uuid),
  private.company_invoice_intake_candidate_rows(uuid, text, timestamptz, uuid, uuid[], integer),
  private.company_invoice_intake_candidates_page(uuid, text, timestamptz, uuid, uuid[]),
  public.company_invoice_intake_candidates_page(uuid, text, timestamptz, uuid, uuid[])
  from public, anon, authenticated, service_role;
grant execute on function private.company_invoice_intake_candidates_page(uuid, text, timestamptz, uuid, uuid[]),
  public.company_invoice_intake_candidates_page(uuid, text, timestamptz, uuid, uuid[])
  to authenticated;

notify pgrst, 'reload schema';
commit;
