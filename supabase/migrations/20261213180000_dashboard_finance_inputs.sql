begin;

-- Keep the existing no-argument contract and its authority precedence. Only
-- platform staff with gross access and lecturers reading their own earnings
-- can already read individual amounts. Company members retain totals only.
create function private.dashboard_financial_summary(p_projection text)
returns jsonb language plpgsql stable security definer set search_path = '' as $$
declare
  access jsonb := public.commission_access();
  result jsonb;
begin
  if p_projection is distinct from 'inputs' then
    raise exception 'Unsupported dashboard projection' using errcode='22023';
  end if;
  if (access->>'can_manage_gross')::boolean then
    if not private.has_permission('finance.gross.read') then raise insufficient_privilege; end if;
    select jsonb_agg(input order by input.currency) into result from (
      select 'platform'::text as kind, report.currency,
        case when complete then report.platform_total_amount else 0 end as amount,
        case when complete then report.gross_total_amount else 0 end as accepted_gross,
        null::uuid organisation_id, null::text organisation_name
      from private.commission_report_rows report
      cross join lateral (select report.claim_id is not null
        and report.gross_total_amount is not null and report.platform_total_amount is not null as complete) eligibility
      limit 513
    ) input;
  elsif (access->>'can_request')::boolean then
    select jsonb_agg(summary) into result from public.dashboard_financial_summary() summary;
    return coalesce(result, '[]'::jsonb);
  elsif (public.commercial_access()->>'can_submit_invoice')::boolean then
    select jsonb_agg(input order by input.currency) into result from (
      select 'lecturer'::text as kind, earnings.currency,
        case when earnings.stage in ('expected','completed','invoiced','paid')
          then coalesce(earnings.total_amount,0) else 0 end as amount,
        null::numeric accepted_gross, null::uuid organisation_id, null::text organisation_name
      from public.finance_earnings(false) earnings
      limit 513
    ) input;
  end if;
  -- Bound transfer size without exposing a partial sum or extra pagination.
  if jsonb_array_length(result)>512 then
    select jsonb_agg(summary) into result from public.dashboard_financial_summary() summary;
  end if;
  return coalesce(result,'[]'::jsonb);
end;
$$;
create function public.dashboard_financial_summary(p_projection text)
returns jsonb language sql stable security invoker set search_path = '' as $$
  select private.dashboard_financial_summary(p_projection);
$$;
revoke all on function private.dashboard_financial_summary(text),public.dashboard_financial_summary(text)
  from public,anon,authenticated,service_role;
grant execute on function private.dashboard_financial_summary(text),public.dashboard_financial_summary(text)
  to authenticated;
commit;
