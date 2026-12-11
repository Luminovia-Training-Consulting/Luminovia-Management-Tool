begin;

-- A corporate course price is independent of the lecturer's accepted zero fee.
-- Do not create a payable claim, invoice or cash entry from an agreed price.
create table private.internal_course_revenue (
  job_id uuid primary key references public.jobs(id) on delete cascade,
  amount numeric(12,2) not null check (amount > 0),
  updated_at timestamptz not null default now()
);
alter table private.internal_course_revenue enable row level security;
revoke all on private.internal_course_revenue from public,anon,authenticated,service_role;

create function private.internal_course_price(p_job_id uuid) returns jsonb
language plpgsql stable security definer set search_path = '' as $$
declare result jsonb;
begin
  if not private.has_permission('finance.manage') or not private.has_permission('finance.gross.read')
    or not private.can_read_job(p_job_id) then raise insufficient_privilege; end if;
  select jsonb_build_object('amount',price.amount,'currency',job.currency) into result
  from public.jobs job
  left join private.internal_course_revenue price on price.job_id = job.id
  where job.id = p_job_id and job.company_internal;
  return result;
end;
$$;

create function private.save_internal_course_prices(p_prices jsonb) returns integer
language plpgsql security definer set search_path = '' as $$
declare item jsonb; target uuid; proposed numeric; expected numeric; existing numeric; changed integer := 0;
begin
  if not private.has_permission('finance.manage') or not private.has_permission('finance.gross.read')
    then raise insufficient_privilege; end if;
  if jsonb_typeof(p_prices) is distinct from 'array' or jsonb_array_length(p_prices) not between 1 and 120
    or (select count(distinct value->>'job_id') from jsonb_array_elements(p_prices)) <> jsonb_array_length(p_prices)
    then raise invalid_parameter_value; end if;
  for item in select value from jsonb_array_elements(p_prices) order by value->>'job_id'
  loop
    if jsonb_typeof(item) is distinct from 'object' or item - array['job_id','amount','expected'] <> '{}'::jsonb
      or not pg_input_is_valid(item->>'job_id','uuid') or jsonb_typeof(item->'amount') is distinct from 'number'
      or coalesce(jsonb_typeof(item->'expected'),'missing') not in ('null','number') then raise invalid_parameter_value; end if;
    target := (item->>'job_id')::uuid;
    proposed := (item->>'amount')::numeric;
    expected := (item->>'expected')::numeric;
    if proposed not between 0.01 and 1000000 or proposed <> round(proposed,2) then raise invalid_parameter_value; end if;
    if not private.can_read_job(target) then raise insufficient_privilege; end if;
    perform 1 from public.jobs job where job.id = target and job.company_internal
      and exists (select from public.job_claims claim where claim.job_id = job.id and claim.status = 'confirmed')
      for update;
    if not found then raise invalid_parameter_value; end if;
    select amount into existing from private.internal_course_revenue where job_id = target;
    if existing is not distinct from proposed then continue; end if;
    if existing is distinct from expected then raise sqlstate 'PT409' using message = 'internal_course_price_conflict'; end if;
    insert into private.internal_course_revenue(job_id,amount) values(target,proposed)
      on conflict (job_id) do update set amount = excluded.amount,updated_at = now();
    insert into public.audit_events(actor_id,action,resource_id,details)
      values(auth.uid(),'finance.internal_course_price_saved',target,'{}'::jsonb);
    changed := changed + 1;
  end loop;
  return changed;
end;
$$;

create function public.internal_course_price(p_job_id uuid) returns jsonb
language sql stable security invoker set search_path = '' as $$
  select private.internal_course_price(p_job_id);
$$;
create function public.save_internal_course_prices(p_prices jsonb) returns integer
language sql security invoker set search_path = '' as $$
  select private.save_internal_course_prices(p_prices);
$$;

revoke all on function private.internal_course_price(uuid),public.internal_course_price(uuid),
  private.save_internal_course_prices(jsonb),public.save_internal_course_prices(jsonb) from public,anon,authenticated,service_role;
grant execute on function private.internal_course_price(uuid),public.internal_course_price(uuid),
  private.save_internal_course_prices(jsonb),public.save_internal_course_prices(jsonb) to authenticated;

create function pg_temp.update_finance_projection(definition text, anchor text, replacement text)
returns text language plpgsql as $$
begin
  if cardinality(string_to_array(definition,anchor)) <> 2 then
    raise exception 'Unexpected finance projection: %',left(anchor,110);
  end if;
  return replace(definition,anchor,replacement);
end;
$$;

do $migration$
declare d text;
begin
  d := pg_get_functiondef('private.finance_forecast(date,date,text,numeric)'::regprocedure);
  d := pg_temp.update_finance_projection(d,$a$      l.gross_total_amount AS gross
    FROM public.job_claims c$a$,$b$      coalesce(l.gross_total_amount,internal.amount) AS gross, job.company_internal
    FROM public.job_claims c
    JOIN public.jobs job ON job.id = c.job_id
    LEFT JOIN private.internal_course_revenue internal ON can_gross AND internal.job_id = job.id
      AND c.id = (SELECT assigned.id FROM public.job_claims assigned
        WHERE assigned.job_id = job.id AND assigned.status = 'confirmed' ORDER BY assigned.id LIMIT 1)$b$);
  d := pg_temp.update_finance_projection(d,'count(*) FILTER (WHERE gross IS NULL) AS unknown_gross',
    'count(*) FILTER (WHERE gross IS NULL AND NOT company_internal) AS unknown_gross,
      count(*) AS confirmed_count, count(*) FILTER (WHERE company_internal) AS internal_count,
      count(*) FILTER (WHERE company_internal AND gross IS NULL) AS unpriced_internal_count');
  execute pg_temp.update_finance_projection(d,$a$    'accepted_lecturer_cost', coalesce(a.cost, 0),$a$,$b$    'accepted_lecturer_cost', coalesce(a.cost, 0),
    'confirmed_count', coalesce(a.confirmed_count, 0), 'internal_count', coalesce(a.internal_count, 0),
    'unpriced_internal_count', CASE WHEN can_gross THEN coalesce(a.unpriced_internal_count, 0) END,$b$);

  d := pg_get_functiondef('private.staff_lecturer_finance_assignments(uuid,date,date,timestamptz,uuid)'::regprocedure);
  d := pg_temp.update_finance_projection(d,$a$      revenue.gross_total_amount as gross,
      coalesce(amended.platform_total_amount,revenue.platform_total_amount) as platform$a$,$b$      coalesce(revenue.gross_total_amount,internal.amount) as gross,
      coalesce(amended.platform_total_amount,revenue.platform_total_amount,internal.amount) as platform$b$);
  execute pg_temp.update_finance_projection(d,'      and revenue.currency = n.currency','      and revenue.currency = n.currency
    left join private.internal_course_revenue internal on can_gross and internal.job_id = j.id
      and n.claim_id = (select assigned.id from public.job_claims assigned where assigned.job_id = j.id
        and assigned.status = ''confirmed'' order by assigned.id limit 1)');

  d := pg_get_functiondef('private.staff_lecturer_finance_report(uuid,date,date)'::regprocedure);
  d := pg_temp.update_finance_projection(d,$a$      sum(gross.gross_total_amount) as gross,
      sum(gross.platform_total_amount) as platform,
      count(*) filter (where gross.claim_id is null) as missing_gross$a$,$b$      sum(coalesce(gross.gross_total_amount,internal.amount)) as gross,
      sum(coalesce(gross.platform_total_amount,internal.amount)) as platform,
      count(*) filter (where gross.claim_id is null and internal.job_id is null) as missing_gross$b$);
  execute pg_temp.update_finance_projection(d,'    left join private.claim_revenue_ledger gross on can_gross and gross.claim_id = c.id',
    '    left join private.claim_revenue_ledger gross on can_gross and gross.claim_id = c.id
    left join private.internal_course_revenue internal on can_gross and internal.job_id = c.job_id
      and c.id = (select assigned.id from public.job_claims assigned where assigned.job_id = c.job_id
        and assigned.status = ''confirmed'' order by assigned.id limit 1)');
end;
$migration$;

notify pgrst, 'reload schema';
commit;
