begin;

-- Keep the existing fee and currency rules while letting PostgreSQL prune the
-- detailed commission projection. The view stays private; the invoker RPC
-- delegates only this branch and the helper rechecks current gross authority.
create function private.dashboard_platform_financial_summary()
returns table (currency text, amount numeric, accepted_gross numeric)
language plpgsql stable security definer set search_path = '' as $$
begin
  if not private.has_permission('finance.gross.read') then
    raise exception 'Gross finance permission required' using errcode = '42501';
  end if;
  return query
  select report.currency,
    coalesce(sum(round(report.platform_total_amount, 2)) filter (where confirmed.has_known_fee), 0),
    coalesce(sum(round(report.gross_total_amount, 2)) filter (where confirmed.has_known_fee), 0)
  from private.commission_report_rows report
  cross join lateral (
    select report.claim_id is not null
      and report.gross_total_amount is not null
      and report.platform_total_amount is not null as has_known_fee
  ) confirmed
  group by report.currency;
end;
$$;

revoke all on function private.dashboard_platform_financial_summary()
  from public, anon, authenticated, service_role;
grant execute on function private.dashboard_platform_financial_summary() to authenticated;

create or replace function public.dashboard_financial_summary()
returns table (
  kind text,
  currency text,
  amount numeric,
  accepted_gross numeric,
  organisation_id uuid,
  organisation_name text
)
language plpgsql stable security invoker set search_path = ''
as $$
declare
  access jsonb := public.commission_access();
begin
  if (access->>'can_manage_gross')::boolean then
    return query
    select 'platform'::text, report.currency, report.amount, report.accepted_gross,
      null::uuid, null::text
    from private.dashboard_platform_financial_summary() report
    order by report.currency;
  elsif (access->>'can_request')::boolean then
    return query
    select 'client'::text, spend.currency, spend.gross_assigned_amount,
      null::numeric, spend.organisation_id, spend.organisation_name
    from public.client_spend_summary() spend
    order by spend.organisation_name, spend.currency, spend.organisation_id;
  elsif (public.commercial_access()->>'can_submit_invoice')::boolean then
    return query
    select 'lecturer'::text, earnings.currency,
      coalesce(sum(round(earnings.total_amount, 2)) filter (
        where earnings.stage in ('expected', 'completed', 'invoiced', 'paid')
      ), 0), null::numeric, null::uuid, null::text
    from public.finance_earnings(false) earnings
    group by earnings.currency
    order by earnings.currency;
  end if;
end;
$$;

-- Match the existing active-assignment GiST expression for the overall period.
-- The per-month teaching counts and clipped durations retain their old rules.
create or replace function private.staff_lecturer_finance_report(p_lecturer_id uuid, p_from date, p_until date
) returns jsonb language plpgsql stable security definer set search_path = '' as $$
declare
  lecturer_name text;
  zone text;
  begins timestamptz;
  ends timestamptz;
  as_of constant timestamptz := statement_timestamp();
  can_gross boolean;
  result jsonb;
begin
  perform private.require_staff_lecturer_finance();
  if p_from is null or p_until is null or not isfinite(p_from) or not isfinite(p_until)
    or p_from < date '1900-01-01' or p_until > date '2200-01-01'
    or p_until < p_from or p_until - p_from > 730 then
    raise exception 'A valid lecturer finance period of up to 731 days is required' using errcode = '22023';
  end if;
  select p.display_name into lecturer_name from public.profiles p
  where p.id = p_lecturer_id and private.staff_lecturer_finance_subject(p.id);
  if not found then
    raise exception 'An account eligible for the lecturer finance report is required' using errcode = '22023';
  end if;
  select p.time_zone into zone from public.profiles p where p.id = auth.uid();
  begins := p_from::timestamp at time zone zone;
  ends := (p_until + 1)::timestamp at time zone zone;
  can_gross := private.has_permission('finance.gross.read');

  -- The fee is counted once, at the first active session of the confirmed
  -- assignment. Teaching time is clipped across the requested local dates.
  with months as (
    select month::date,
      greatest(begins,month at time zone zone) as starts_at,
      least(ends,(month + interval '1 month') at time zone zone) as ends_at
    from generate_series(date_trunc('month',p_from::timestamp),
      date_trunc('month',p_until::timestamp),interval '1 month') as period(month)
  ), commitments as materialized (
    select m.month,c.currency,count(*) as assignments,
      sum(private.forecast_assignment_total(c.id)) as confirmed_fee,
      sum(gross.gross_total_amount) as gross,
      sum(gross.platform_total_amount) as platform,
      count(*) filter (where gross.claim_id is null) as missing_gross
    from public.job_claims c
    cross join lateral (
      select min(s.starts_at) as starts_at from public.assignment_sessions s
      where s.claim_id = c.id and s.released_at is null
    ) first_session
    join months m on first_session.starts_at >= m.starts_at and first_session.starts_at < m.ends_at
    left join private.claim_revenue_ledger gross on can_gross and gross.claim_id = c.id
    where c.lecturer_id = p_lecturer_id and c.status = 'confirmed'
    group by m.month,c.currency
  ), assignment_counts as (
    select month,sum(assignments) as assignments from commitments group by month
  ), teaching as (
    select m.month,
      count(*) filter (where s.starts_at >= m.starts_at and s.starts_at < m.ends_at) as sessions,
      sum(extract(epoch from (least(s.ends_at,m.ends_at) - greatest(s.starts_at,m.starts_at)))) as seconds
    from months m join public.assignment_sessions s on s.starts_at < m.ends_at and s.ends_at > m.starts_at
    join public.job_claims c on c.id = s.claim_id and c.status = 'confirmed'
    where c.lecturer_id = p_lecturer_id and s.lecturer_id = p_lecturer_id and s.released_at is null
      and tstzrange(s.starts_at,s.ends_at,'[)') && tstzrange(begins,ends,'[)')
    group by m.month
  ), issued as (
    -- Use the invoice's actual settlement amount. A final invoice already
    -- deducts its credited interim payments, so those amounts are counted once.
    select date_trunc('month',i.issued_on::timestamp)::date as month,i.currency,
      count(*) as invoice_count,sum(i.total_amount) as invoiced,
      sum(greatest(0,i.total_amount - coalesce(paid.amount,0))) as outstanding
    from public.invoices i
    left join lateral (
      select sum(p.amount) as amount from public.payment_records p
      where p.invoice_id = i.id and p.currency = i.currency
        and p.voided_at is null and p.paid_at <= as_of
    ) paid on true
    where i.user_id = p_lecturer_id and i.issued_on between p_from and p_until
      and i.status in ('submitted','approved','paid')
    group by 1,2
  ), cash_entries as (
    -- The cash date is independent of the invoice's issue date. Include actual
    -- net cash and the existing, separately recorded repayments only once.
    select date_trunc('month',p.paid_at at time zone zone)::date as month,p.currency,p.amount
    from public.payment_records p join public.invoices i on i.id = p.invoice_id
    where i.user_id = p_lecturer_id and p.currency = i.currency and p.voided_at is null
      and p.paid_at >= begins and p.paid_at < ends and p.paid_at <= as_of
    union all
    select date_trunc('month',r.received_on::timestamp)::date,correction.currency,-r.amount
    from private.invoice_series_repayments r
    join private.invoice_series_corrections correction on correction.id = r.correction_id
    join public.job_claims c on c.id = correction.claim_id
    where c.lecturer_id = p_lecturer_id and r.voided_at is null
      and r.received_on between p_from and p_until
      and (r.received_on::timestamp at time zone zone) <= as_of
  ), cash as (
    select month,currency,sum(amount) as paid from cash_entries group by month,currency
  ), money_rows(month,currency,confirmed_fee,invoiced,outstanding,paid,gross,platform,missing_gross,invoice_count) as (
    select month,currency,confirmed_fee,null::numeric,null::numeric,null::numeric,gross,platform,missing_gross,null::bigint
      from commitments
    union all
    select month,currency,null,invoiced,outstanding,null,null,null,null,invoice_count
      from issued
    union all
    select month,currency,null,null,null,paid,null,null,null,null
      from cash
  ), money_grouped as (
    -- Currency totals are aggregated by the database without combining euros,
    -- dollars or francs. A null month denotes the requested period total.
    select month,currency,jsonb_build_object(
      'currency',currency,
      'confirmed_fee',coalesce(sum(confirmed_fee),0)::text,
      'invoiced',coalesce(sum(invoiced),0)::text,
      'outstanding',coalesce(sum(outstanding),0)::text,
      'paid',coalesce(sum(paid),0)::text,
      'gross',case when can_gross then sum(gross)::text end,
      'platform',case when can_gross then sum(platform)::text end,
      'missing_gross',case when can_gross then coalesce(sum(missing_gross),0) end,
      'invoice_count',coalesce(sum(invoice_count),0)
    ) as summary
    from money_rows group by grouping sets ((month,currency),(currency))
  ), money as (
    select month,jsonb_agg(summary order by currency) as currencies
    from money_grouped group by month
  ), monthly as (
    select m.month,coalesce(a.assignments,0) as assignments,
      coalesce(t.sessions,0) as sessions,coalesce(t.seconds,0) as seconds,
      coalesce(c.currencies,'[]'::jsonb) as currencies
    from months m
    left join assignment_counts a on a.month = m.month
    left join teaching t on t.month = m.month
    left join money c on c.month = m.month
  )
  select jsonb_build_object(
    'lecturer',jsonb_build_object('id',p_lecturer_id,'display_name',lecturer_name),
    'time_zone',zone,
    'can_gross',can_gross,
    'totals',jsonb_build_object(
      'assignments',sum(assignments),'sessions',sum(sessions),'teaching_minutes',round(sum(seconds)/60,4),
      'currencies',coalesce((select c.currencies from money c where c.month is null),'[]'::jsonb)
    ),
    'months',jsonb_agg(jsonb_build_object(
      'month',month,'assignments',assignments,'sessions',sessions,
      'teaching_minutes',round(seconds/60,4),'currencies',currencies
    ) order by month)
  ) into result from monthly;
  return result;
end;
$$;

-- Use the same last-message timestamp for projection and sorting. Keep the
-- unread filter and leave the separately visible message preview to its caller.
create or replace function private.chat_rooms_list()
returns table (id uuid, kind text, title text, job_id uuid, owner_id uuid,
  unread_count bigint, last_message_at timestamptz, muted boolean)
language sql stable security definer set search_path = '' as $$
  select r.id, r.kind, case when r.kind = 'dm' then coalesce((
    select p.display_name from public.chat_members other
    join public.profiles p on p.id = other.user_id
    where other.room_id = r.id and other.user_id <> auth.uid() limit 1
  ), '') else coalesce(nullif(r.title, ''), j.title, '') end,
    r.job_id, r.owner_id,
    (select count(*) from public.messages msg
      where msg.room_id = r.id and msg.sender_id <> auth.uid() and msg.deleted_at is null
        and (msg.created_at, msg.id) > (me.last_read_at, me.last_read_message_id)
        and not exists (
          select 1 from private.chat_hidden_messages h
          where h.user_id = auth.uid() and h.message_id = msg.id
        )),
    last_message.created_at, me.muted
  from public.chat_rooms r
  join public.chat_members me on me.room_id = r.id and me.user_id = auth.uid() and me.removed_at is null
  left join public.jobs j on j.id = r.job_id
  left join lateral (
    select msg.created_at from public.messages msg where msg.room_id = r.id
    order by msg.created_at desc, msg.id desc limit 1
  ) last_message on true
  where private.can_access_chat_room(r.id)
  order by coalesce(last_message.created_at, r.created_at) desc, r.id;
$$;

commit;
