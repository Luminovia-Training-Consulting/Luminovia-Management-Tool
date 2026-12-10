begin;

-- List the confirmed work that intersects the reporting dates separately from
-- the monthly accounts. A course can appear in both adjacent reports, while
-- the existing monthly report attributes its agreement to its first session.
create function private.staff_lecturer_finance_assignments(
  p_lecturer_id uuid, p_from date, p_until date,
  p_after_at timestamptz default null, p_after_claim_id uuid default null
) returns jsonb language plpgsql stable security definer set search_path = '' set timezone = 'UTC' as $$
declare
  zone text;
  begins timestamptz;
  ends timestamptz;
  as_of constant timestamptz := statement_timestamp();
  page_size constant integer := 60;
  can_gross boolean;
  result jsonb;
begin
  perform private.require_staff_lecturer_finance();
  if p_from is null or p_until is null or not isfinite(p_from) or not isfinite(p_until)
    or p_from < date '1900-01-01' or p_until > date '2200-01-01'
    or p_until < p_from or p_until - p_from > 730 then
    raise exception 'A valid lecturer finance period of up to 731 days is required' using errcode = '22023';
  end if;
  if not exists (select from public.profiles p where p.id = p_lecturer_id
    and private.staff_lecturer_finance_subject(p.id)) then
    raise exception 'An account eligible for the lecturer finance report is required' using errcode = '22023';
  end if;
  select p.time_zone into zone from public.profiles p where p.id = auth.uid();
  begins := p_from::timestamp at time zone zone;
  ends := (p_until + 1)::timestamp at time zone zone;
  if (p_after_at is null) <> (p_after_claim_id is null)
    or (p_after_at is not null and (not isfinite(p_after_at) or p_after_at < begins or p_after_at >= ends)) then
    raise exception 'A valid lecturer finance assignment cursor is required' using errcode = '22023';
  end if;
  can_gross := private.has_permission('finance.gross.read');

  with overlapping_claims as (
    -- This uses the same range and active-row predicate as the GiST exclusion
    -- constraint. Each claim has one cursor even with several matching dates.
    select s.claim_id, min(greatest(s.starts_at,begins)) as first_overlap_at, count(*) as sessions,
      round(sum(extract(epoch from (least(s.ends_at,ends) - greatest(s.starts_at,begins)))) / 60,4) as teaching_minutes
    from public.assignment_sessions s
    where s.lecturer_id = p_lecturer_id and s.released_at is null
      and tstzrange(s.starts_at,s.ends_at,'[)') && tstzrange(begins,ends,'[)')
    group by s.claim_id
  ), scoped as materialized (
    select o.*,c.job_id,c.currency from overlapping_claims o
    join public.job_claims c on c.id = o.claim_id and c.lecturer_id = p_lecturer_id and c.status = 'confirmed'
  ), page as materialized (
    select s.* from scoped s
    where p_after_at is null or (s.first_overlap_at,s.claim_id) > (p_after_at,p_after_claim_id)
    order by s.first_overlap_at,s.claim_id limit (page_size + 1)
  ), shown as materialized (
    select p.* from page p order by p.first_overlap_at,p.claim_id limit page_size
  ), needed as (
    -- Only the first page must evaluate the whole range for its summary.
    select s.* from scoped s where p_after_at is null
    union all
    select s.* from shown s where p_after_at is not null
  ), details as materialized (
    select n.*,j.title,j.company_internal,active.starts_at,active.ends_at,
      case when active.ends_at <= as_of then 'completed'
        when active.starts_at > as_of then 'upcoming' else 'in_progress' end as state,
      private.forecast_assignment_total(n.claim_id) as confirmed_fee,
      revenue.gross_total_amount as gross,revenue.platform_total_amount as platform
    from needed n
    join public.jobs j on j.id = n.job_id
    cross join lateral (
      select min(s.starts_at) as starts_at,max(s.ends_at) as ends_at from public.assignment_sessions s
      where s.claim_id = n.claim_id and s.lecturer_id = p_lecturer_id and s.released_at is null
    ) active
    left join private.claim_revenue_ledger revenue on can_gross and revenue.claim_id = n.claim_id
      and revenue.currency = n.currency
  ), money as (
    select d.currency,jsonb_build_object(
      'currency',d.currency,'confirmed_fee',sum(d.confirmed_fee)::text,
      'gross',sum(d.gross)::text,'platform',sum(d.platform)::text,
      'missing_gross',case when can_gross then count(*) filter (where not d.company_internal and d.gross is null) end
    ) as amounts
    from details d where p_after_at is null group by d.currency
  )
  select jsonb_build_object(
    'items',coalesce((select jsonb_agg(jsonb_build_object(
      'claim_id',d.claim_id,'job_id',case when private.can_read_job(d.job_id) then d.job_id end,
      'title',d.title,'starts_at',d.starts_at,'ends_at',d.ends_at,
      'sessions',d.sessions,'teaching_minutes',d.teaching_minutes,'state',d.state,
      'currency',d.currency,'confirmed_fee',d.confirmed_fee::text,
      'gross',d.gross::text,'platform',d.platform::text,'company_internal',d.company_internal,
      'fee_in_period',d.starts_at >= begins and d.starts_at < ends
    ) order by d.first_overlap_at,d.claim_id) from shown s join details d using (claim_id)),'[]'::jsonb),
    'next_cursor',case when (select count(*) from page) > page_size then (
      select jsonb_build_object('at',s.first_overlap_at,'claim_id',s.claim_id)
      from shown s order by s.first_overlap_at desc,s.claim_id desc limit 1
    ) end,
    'summary',case when p_after_at is null then (
      select jsonb_build_object(
        'assignments',count(*),'upcoming',count(*) filter (where d.state = 'upcoming'),
        'in_progress',count(*) filter (where d.state = 'in_progress'),
        'completed',count(*) filter (where d.state = 'completed'),
        'currencies',coalesce((select jsonb_agg(m.amounts order by m.currency) from money m),'[]'::jsonb)
      ) from details d
    ) end
  ) into result;
  return result;
end;
$$;

create function public.staff_lecturer_finance_assignments(
  p_lecturer_id uuid, p_from date, p_until date,
  p_after_at timestamptz default null, p_after_claim_id uuid default null
) returns jsonb language plpgsql stable security invoker set search_path = '' as $$
begin
  -- Keep individual account and finance filters out of HTTP query strings.
  if coalesce(current_setting('request.method',true),'') not in ('','POST') then
    raise sqlstate 'PT405' using message = 'Lecturer finance assignments require a JSON request body';
  end if;
  return private.staff_lecturer_finance_assignments(p_lecturer_id,p_from,p_until,p_after_at,p_after_claim_id);
end;
$$;

revoke all on function private.staff_lecturer_finance_assignments(uuid,date,date,timestamptz,uuid),
  public.staff_lecturer_finance_assignments(uuid,date,date,timestamptz,uuid)
  from public, anon, authenticated, service_role;
grant execute on function private.staff_lecturer_finance_assignments(uuid,date,date,timestamptz,uuid),
  public.staff_lecturer_finance_assignments(uuid,date,date,timestamptz,uuid)
  to authenticated;

notify pgrst, 'reload schema';
commit;
