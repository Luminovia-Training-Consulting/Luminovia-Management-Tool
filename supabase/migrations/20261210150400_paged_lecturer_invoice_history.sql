begin;

-- Keep the existing invoice records and exact receipt operations intact. The
-- history response opens with one page and reads documents and linked claims
-- only for the selected invoices. A null day selects stable chronological
-- export order, which does not move when an invoice is paid or reviewed.
create function private.invoice_history(
  p_all boolean, p_today date, p_filters jsonb, p_cursor jsonb, p_limit integer
)
returns jsonb language plpgsql stable security definer set search_path = '' as $$
declare
  viewer uuid := auth.uid();
  needle text;
  requested_status text;
  requested_currency text;
  requested_label text;
  cursor_rank integer;
  cursor_due date;
  cursor_at timestamptz;
  cursor_id uuid;
  page jsonb;
  next_cursor jsonb;
begin
  if not private.actor_active() or (p_all and not private.has_permission('finance.manage')) then
    raise exception 'Current invoice history access required' using errcode = '42501';
  end if;
  if p_all is null or p_limit is null or p_limit not between 1 and 80
    or (p_today is not null and p_today not between date '0001-01-01' and date '9999-12-31')
    or jsonb_typeof(p_filters) is distinct from 'object' then
    raise exception 'Invalid invoice history page' using errcode = '22023';
  end if;
  if exists (
    select 1 from jsonb_each(p_filters) filter
    where filter.key not in ('search','status','currency','label')
      or jsonb_typeof(filter.value) <> 'string'
  ) then
    raise exception 'Invalid invoice history filter' using errcode = '22023';
  end if;
  needle := nullif(lower(btrim(p_filters->>'search')), '');
  requested_status := nullif(p_filters->>'status', '');
  requested_currency := nullif(p_filters->>'currency', '');
  requested_label := nullif(p_filters->>'label', '');
  if length(needle) > 160 or length(requested_label) > 50
    or requested_status not in ('submitted','approved','paid','rejected','cancelled')
    or requested_currency not in ('EUR','AUD','USD','CHF') then
    raise exception 'Invalid invoice history filter' using errcode = '22023';
  end if;

  if p_cursor is not null then
    if jsonb_typeof(p_cursor) <> 'object'
      or not (p_cursor ?& array['rank','due','created_at','id']) then
      raise exception 'Invalid invoice history cursor' using errcode = '22023';
    end if;
    cursor_rank := (p_cursor->>'rank')::integer;
    cursor_due := (p_cursor->>'due')::date;
    cursor_at := (p_cursor->>'created_at')::timestamptz;
    cursor_id := (p_cursor->>'id')::uuid;
    if cursor_rank is null or cursor_rank not between 0 and 5
      or cursor_due is null or cursor_at is null or cursor_id is null
      or (p_today is null and (cursor_rank <> 0 or cursor_due <> date '0001-01-01')) then
      raise exception 'Invalid invoice history cursor' using errcode = '22023';
    end if;
  end if;

  with ranked as (
    select invoice.*, profile.display_name as user_name,
      case
        when p_today is null then 0
        when invoice.status in ('rejected','cancelled') then 5
        when invoice.status = 'paid' or (invoice.total_amount > 0 and invoice.total_amount <= (
          select sum(payment.amount) from public.payment_records payment
          where payment.invoice_id = invoice.id and payment.voided_at is null
        )) then 4
        when invoice.issued_on not between date '0001-01-01' and date '9999-12-31'
          or invoice.due_on not between date '0001-01-01' and date '9999-12-31' then 5
        when invoice.due_on < p_today then 0
        when invoice.due_on - p_today <= 7 then 1
        when invoice.due_on > invoice.issued_on
          and (p_today - invoice.issued_on) * 2 >= invoice.due_on - invoice.issued_on then 2
        else 3
      end rank,
      case when p_today is null then date '0001-01-01' else invoice.due_on end sort_due
    from public.invoices invoice
    join public.profiles profile on profile.id = invoice.user_id
    where (p_all or invoice.user_id = viewer)
      and (requested_status is null or invoice.status = requested_status)
      and (requested_currency is null or invoice.currency = requested_currency)
      and (requested_label is null or requested_label = any(invoice.labels))
      and (needle is null or position(needle in lower(
        invoice.number || ' ' || profile.display_name || ' ' || coalesce(invoice.note, '')
      )) > 0)
      and (p_today is not null or p_cursor is null or invoice.created_at < cursor_at
        or (invoice.created_at = cursor_at and invoice.id > cursor_id))
  ), selected as materialized (
    select * from ranked invoice
    where p_cursor is null
      or (invoice.rank, invoice.sort_due) > (cursor_rank, cursor_due)
      or ((invoice.rank, invoice.sort_due) = (cursor_rank, cursor_due)
        and (invoice.created_at < cursor_at
          or (invoice.created_at = cursor_at and invoice.id > cursor_id)))
    order by invoice.rank, invoice.sort_due, invoice.created_at desc, invoice.id
    limit p_limit + 1
  ), records as (
    select invoice.id, invoice.user_id, invoice.user_name, invoice.number,
      invoice.issued_on, invoice.due_on, invoice.currency, invoice.total_amount,
      coalesce(payment.total,0) as paid_amount, invoice.status, version.document_id,
      invoice.document_version_id, coalesce((
        select array_agg(item.claim_id order by item.claim_id)
        from public.invoice_items item where item.invoice_id = invoice.id
      ), '{}'::uuid[]) as claim_ids, invoice.created_at, invoice.note,
      payment.paid_at, invoice.labels, invoice.rank, invoice.sort_due
    from selected invoice
    join public.document_versions version on version.id = invoice.document_version_id
    cross join lateral (
      select sum(entry.amount) total, max(entry.paid_at) paid_at
      from public.payment_records entry
      where entry.invoice_id = invoice.id and entry.voided_at is null
    ) payment
  )
  select coalesce(jsonb_agg(to_jsonb(record)
    order by record.rank, record.sort_due, record.created_at desc, record.id), '[]'::jsonb)
  into page from records record;

  if jsonb_array_length(page) > p_limit then
    next_cursor := jsonb_build_object(
      'rank', page->(p_limit-1)->'rank', 'due', page->(p_limit-1)->'sort_due',
      'created_at', page->(p_limit-1)->'created_at', 'id', page->(p_limit-1)->'id'
    );
    page := page - p_limit;
  end if;

  return jsonb_build_object('items', (
    select coalesce(jsonb_agg(item.value - array['rank','sort_due'] order by item.ordinality), '[]'::jsonb)
    from jsonb_array_elements(page) with ordinality item
  ), 'next_cursor', next_cursor);
end;
$$;

-- Totals include all authorized dated invoices, independent of filters and
-- loaded pages. Voided payments never count. Rejected/cancelled invoices can
-- contribute cash already received, while their face value is excluded.
create function private.invoice_history_overview(p_all boolean)
returns jsonb language plpgsql stable security definer set search_path = '' as $$
declare
  viewer uuid := auth.uid();
begin
  if not private.actor_active() or (p_all and not private.has_permission('finance.manage')) then
    raise exception 'Current invoice history access required' using errcode = '42501';
  end if;
  return (
    with scoped as materialized (
      select invoice.id, invoice.issued_on, invoice.currency,
        invoice.total_amount, invoice.status, invoice.labels
      from public.invoices invoice where p_all or invoice.user_id = viewer
    ), payments as (
      select payment.invoice_id, sum(payment.amount) paid
      from public.payment_records payment
      join scoped invoice on invoice.id = payment.invoice_id
      where payment.voided_at is null
      group by payment.invoice_id
    ), monthly as materialized (
      select invoice.currency, to_char(invoice.issued_on,'YYYY-MM') as report_month,
        coalesce(sum(invoice.total_amount)
          filter (where invoice.status not in ('rejected','cancelled')),0) invoiced,
        coalesce(sum(payment.paid),0) paid,
        coalesce(sum(greatest(invoice.total_amount - coalesce(payment.paid,0),0))
          filter (where invoice.status not in ('rejected','cancelled')),0) outstanding
      from scoped invoice left join payments payment on payment.invoice_id = invoice.id
      where invoice.issued_on between date '0001-01-01' and date '9999-12-31'
      group by invoice.currency, to_char(invoice.issued_on,'YYYY-MM')
    ), totals as (
      select currency, sum(invoiced) invoiced, sum(paid) paid, sum(outstanding) outstanding
      from monthly group by currency
    ), recent as (
      select monthly.*, row_number() over (partition by currency order by report_month desc) as month_position
      from monthly
    )
    select jsonb_build_object(
      'labels', (select coalesce(jsonb_agg(distinct label order by label), '[]'::jsonb)
        from scoped invoice cross join lateral unnest(invoice.labels) label),
      'totals', (select coalesce(jsonb_agg(jsonb_build_object(
        'currency', currency, 'invoiced', invoiced::text,
        'paid', paid::text, 'outstanding', outstanding::text
      ) order by currency), '[]'::jsonb) from totals),
      'months', (select coalesce(jsonb_agg(jsonb_build_object(
        'currency', currency, 'month', report_month, 'invoiced', invoiced::text,
        'paid', paid::text, 'outstanding', outstanding::text
      ) order by currency,report_month), '[]'::jsonb) from recent where month_position <= 12)
    )
  );
end;
$$;

create function public.invoice_history(
  p_all boolean default false, p_today date default null,
  p_filters jsonb default '{}'::jsonb, p_cursor jsonb default null, p_limit integer default 40
)
returns jsonb language sql stable security invoker set search_path = '' as $$
  select private.invoice_history(p_all,p_today,p_filters,p_cursor,p_limit);
$$;

create function public.invoice_history_overview(p_all boolean default false)
returns jsonb language sql stable security invoker set search_path = '' as $$
  select private.invoice_history_overview(coalesce(p_all,false));
$$;

revoke all on function private.invoice_history(boolean,date,jsonb,jsonb,integer),
  private.invoice_history_overview(boolean), public.invoice_history(boolean,date,jsonb,jsonb,integer),
  public.invoice_history_overview(boolean) from public, anon, authenticated, service_role;
grant execute on function private.invoice_history(boolean,date,jsonb,jsonb,integer),
  private.invoice_history_overview(boolean), public.invoice_history(boolean,date,jsonb,jsonb,integer),
  public.invoice_history_overview(boolean) to authenticated;

notify pgrst, 'reload schema';
commit;
