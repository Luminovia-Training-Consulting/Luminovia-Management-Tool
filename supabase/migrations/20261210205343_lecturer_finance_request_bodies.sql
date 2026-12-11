begin;

-- Keep sensitive name filters and finance selections in request bodies, as
-- documented in OpenAPI. Direct SQL calls have no HTTP request method.
create or replace function public.staff_lecturer_finance_accounts(p_search text default '')
returns jsonb language plpgsql stable security invoker set search_path = '' as $$
begin
  if coalesce(current_setting('request.method', true), '') not in ('', 'POST') then
    raise sqlstate 'PT405' using message = 'Lecturer account searches require a JSON request body';
  end if;
  return private.staff_lecturer_finance_accounts(p_search);
end;
$$;

create or replace function public.staff_lecturer_finance_report(
  p_lecturer_id uuid, p_from date, p_until date
) returns jsonb language plpgsql stable security invoker set search_path = '' as $$
begin
  if coalesce(current_setting('request.method', true), '') not in ('', 'POST') then
    raise sqlstate 'PT405' using message = 'Lecturer finance reports require a JSON request body';
  end if;
  return private.staff_lecturer_finance_report(p_lecturer_id, p_from, p_until);
end;
$$;

-- Report current gross access even on later pages and empty results. A null
-- amount alone cannot distinguish withheld prices from unrecorded prices.
create or replace function public.staff_lecturer_finance_assignments(
  p_lecturer_id uuid, p_from date, p_until date,
  p_after_at timestamptz default null, p_after_claim_id uuid default null
) returns jsonb language plpgsql stable security invoker set search_path = '' as $$
declare
  page jsonb;
begin
  if coalesce(current_setting('request.method', true), '') not in ('', 'POST') then
    raise sqlstate 'PT405' using message = 'Lecturer finance assignments require a JSON request body';
  end if;
  page := private.staff_lecturer_finance_assignments(p_lecturer_id, p_from, p_until, p_after_at, p_after_claim_id);
  return page || jsonb_build_object('can_gross', private.has_permission('finance.gross.read'));
end;
$$;

commit;
