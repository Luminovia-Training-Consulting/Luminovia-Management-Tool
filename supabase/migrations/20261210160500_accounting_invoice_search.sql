begin;

-- Page only identities within the current invoice scope. Reading balances,
-- linked assignments and document evidence is reserved for the returned page.
create function private.accounting_invoice_search(
  p_source text, p_search text default '', p_before_at timestamptz default null,
  p_before_id uuid default null, p_limit integer default 40
)
returns jsonb language plpgsql stable security definer set search_path = '' as $$
declare
  search_text text;
  result jsonb;
begin
  if not private.actor_active()
    or (p_source = 'lecturer_all' and not private.has_permission('finance.manage')) then
    raise exception 'Accounting access required' using errcode = '42501';
  end if;
  if p_source is null or p_source not in ('own', 'lecturer_all', 'customer', 'company')
    or p_search is null or length(btrim(p_search)) > 100
    or p_limit is null or p_limit not between 1 and 100
    or (p_before_at is null) <> (p_before_id is null)
    or not coalesce(isfinite(p_before_at), true) then
    raise exception 'Invalid accounting page' using errcode = '22023';
  end if;
  -- A substring does not interpret punctuation such as % or _ as patterns.
  search_text := lower(btrim(p_search));

  with candidates as materialized (
    select i.id, i.created_at
    from public.invoices i
    where p_source in ('own', 'lecturer_all')
      and (p_source = 'lecturer_all' or i.user_id = auth.uid())
      and (p_before_at is null or (i.created_at, i.id) < (p_before_at, p_before_id))
      and (search_text = '' or strpos(lower(i.number), search_text) > 0)
    union all
    select i.id, i.created_at
    from private.accounting_customer_invoices i
    where p_source in ('customer', 'company')
      and private.can_read_accounting_customer_invoice(p_source, i.id)
      and (p_before_at is null or (i.created_at, i.id) < (p_before_at, p_before_id))
      and (search_text = '' or strpos(lower(i.number), search_text) > 0 or exists (
        select 1 from public.organisations organisation
        where organisation.id = i.organisation_id
          and strpos(lower(organisation.name), search_text) > 0
      ))
    order by created_at desc, id desc
    limit p_limit + 1
  ), page as materialized (
    -- The extra row signals another page. Its commercial evidence is not read.
    select id, created_at from candidates
    order by created_at desc, id desc
    limit p_limit
  )
  select jsonb_build_object(
    'items', coalesce(jsonb_agg(
      private.accounting_record(p_source, page.id)
        || jsonb_build_object('created_at', page.created_at)
      order by page.created_at desc, page.id desc
    ), '[]'::jsonb),
    'has_more', (select count(*) > p_limit from candidates)
  )
  into result
  from page;
  return result;
end;
$$;

create function public.accounting_invoice_search(
  p_source text, p_search text default '', p_before_at timestamptz default null,
  p_before_id uuid default null, p_limit integer default 40
)
returns jsonb language sql stable security invoker set search_path = '' as $$
  select private.accounting_invoice_search(p_source, p_search, p_before_at, p_before_id, p_limit);
$$;

-- Keep both the existing public wrapper and its private entry point compatible.
create or replace function private.accounting_invoices(
  p_source text default 'own', p_before_at timestamptz default null,
  p_before_id uuid default null, p_limit integer default 40
)
returns jsonb language sql stable security definer set search_path = '' as $$
  select private.accounting_invoice_search(p_source, '', p_before_at, p_before_id, p_limit);
$$;

revoke all on function private.accounting_invoice_search(text,text,timestamptz,uuid,integer),
  public.accounting_invoice_search(text,text,timestamptz,uuid,integer)
  from public, anon, authenticated, service_role;
grant execute on function private.accounting_invoice_search(text,text,timestamptz,uuid,integer),
  public.accounting_invoice_search(text,text,timestamptz,uuid,integer)
  to authenticated;

notify pgrst, 'reload schema';
commit;
