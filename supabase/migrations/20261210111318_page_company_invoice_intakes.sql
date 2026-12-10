begin;

-- Apply the current role and company filters before the ordered cursor. Only
-- the returned page pays for the review row's document and agreement joins.
create function private.company_invoice_intakes_page(
  p_organisation_id uuid, p_status text, p_before_submitted_at timestamptz, p_before_id uuid, p_page_size integer
) returns jsonb language plpgsql stable security definer set search_path = ''
set plan_cache_mode = 'force_custom_plan' as $$
declare
  reviewer boolean := private.company_invoice_intake_review_allowed();
begin
  if not private.company_invoice_intake_internal()
     or (not reviewer and (p_organisation_id is null or not private.client_has_organisation(p_organisation_id))) then
    raise insufficient_privilege;
  end if;
  if (p_status is not null and p_status not in ('pending','approved','rejected'))
     or (p_before_submitted_at is null) <> (p_before_id is null)
     or (p_before_submitted_at is not null and not isfinite(p_before_submitted_at)) then
    raise invalid_parameter_value;
  end if;
  return (
    with candidates as materialized (
      select id, submitted_at from private.company_invoice_intakes
      where (p_organisation_id is null or organisation_id = p_organisation_id)
        and (p_status is null or status = p_status) and status <> 'approving'
        and (p_before_id is null or (submitted_at, id) < (p_before_submitted_at, p_before_id))
      order by submitted_at desc, id desc
      limit p_page_size + 1
    ), page as materialized (
      select id, submitted_at from candidates order by submitted_at desc, id desc limit p_page_size
    )
    select jsonb_build_object(
      'items', coalesce(jsonb_agg(private.company_invoice_intake_row(id) order by submitted_at desc, id desc), '[]'::jsonb),
      'next_cursor', case when (select count(*) from candidates) > p_page_size then (
        select jsonb_build_object('submitted_at', submitted_at, 'id', id)
        from page order by submitted_at, id limit 1
      ) end
    ) from page
  );
end;
$$;

-- Preserve the existing array and limit for callers of the legacy overload.
create or replace function private.company_invoice_intakes(p_organisation_id uuid, p_status text)
returns jsonb language sql stable security definer set search_path = '' as $$
  select private.company_invoice_intakes_page(p_organisation_id, p_status, null, null, 100)->'items';
$$;

create function private.company_invoice_intakes(
  p_organisation_id uuid, p_status text, p_before_submitted_at timestamptz, p_before_id uuid
) returns jsonb language sql stable security definer set search_path = '' as $$
  select private.company_invoice_intakes_page(p_organisation_id, p_status, p_before_submitted_at, p_before_id, 25);
$$;

create function public.company_invoice_intakes(
  p_organisation_id uuid, p_status text, p_before_submitted_at timestamptz, p_before_id uuid
) returns jsonb language sql stable security invoker set search_path = '' as $$
  select private.company_invoice_intakes(p_organisation_id, p_status, p_before_submitted_at, p_before_id);
$$;

revoke all on function private.company_invoice_intakes_page(uuid,text,timestamptz,uuid,integer),
  private.company_invoice_intakes(uuid,text,timestamptz,uuid), public.company_invoice_intakes(uuid,text,timestamptz,uuid)
  from public, anon, authenticated, service_role;
grant execute on function private.company_invoice_intakes(uuid,text,timestamptz,uuid),
  public.company_invoice_intakes(uuid,text,timestamptz,uuid) to authenticated;

notify pgrst, 'reload schema';
commit;
