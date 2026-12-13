begin;

-- Keep the agreed total as the finance snapshot. Store how it was calculated
-- alongside it so editing a rate never treats an old total as a unit price.
alter table private.internal_course_revenue add column calculation jsonb;

create or replace function private.internal_course_price(p_job_id uuid) returns jsonb
language plpgsql stable security definer set search_path = '' as $$
declare result jsonb;
begin
  if not private.has_permission('finance.manage') or not private.has_permission('finance.gross.read')
    or not private.can_read_job(p_job_id) then raise insufficient_privilege; end if;
  select jsonb_build_object('amount',price.amount,'currency',job.currency,'calculation',price.calculation) into result
  from public.jobs job
  left join private.internal_course_revenue price on price.job_id = job.id
  where job.id = p_job_id and job.company_internal;
  return result;
end;
$$;

create or replace function private.save_internal_course_prices(p_prices jsonb) returns integer
language plpgsql security definer set search_path = '' as $$
declare item jsonb; target uuid; proposed numeric; expected numeric; existing numeric; changed integer := 0;
  basis jsonb; previous jsonb; rate numeric; units numeric; pause integer;
  days integer; minutes numeric; shortest numeric; quantity numeric;
begin
  if not private.has_permission('finance.manage') or not private.has_permission('finance.gross.read')
    then raise insufficient_privilege; end if;
  if jsonb_typeof(p_prices) is distinct from 'array' or jsonb_array_length(p_prices) not between 1 and 120
    or (select count(distinct value->>'job_id') from jsonb_array_elements(p_prices)) <> jsonb_array_length(p_prices)
    then raise invalid_parameter_value; end if;
  for item in select value from jsonb_array_elements(p_prices) order by value->>'job_id'
  loop
    if jsonb_typeof(item) is distinct from 'object' or item - array['job_id','amount','expected','calculation'] <> '{}'::jsonb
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
    select amount, calculation into existing, previous from private.internal_course_revenue where job_id = target;
    basis := item->'calculation';
    -- A period import of an identical total must not overwrite a negotiated rate.
    if existing is not distinct from proposed and (basis is not distinct from previous or expected is null) then continue; end if;
    if basis is not null then
      if jsonb_typeof(basis) <> 'object' or basis - array['mode','rate','units','pause'] <> '{}'::jsonb
         or coalesce(basis->>'mode','') not in ('per_day','per_teaching_unit')
         or jsonb_typeof(basis->'rate') is distinct from 'number'
         or (basis ? 'units' and jsonb_typeof(basis->'units') <> 'number')
         or (basis ? 'pause' and jsonb_typeof(basis->'pause') <> 'number')
         or (basis->>'mode' = 'per_day' and basis ?| array['units','pause'])
      then raise invalid_parameter_value; end if;
      rate := (basis->>'rate')::numeric;
      units := (basis->>'units')::numeric;
      pause := coalesce((basis->>'pause')::integer,0);
      if rate not between 0.01 and 1000000 or rate <> round(rate,2)
         or units <= 0 or units > 32 or units <> round(units,2) or pause not between 0 and 1439
      then raise invalid_parameter_value; end if;
      -- Use local calendar days, counting an exact midnight end only once.
      select count(distinct day::date) into days
      from public.job_sessions s join public.jobs j on j.id=s.job_id
      cross join lateral generate_series((s.starts_at at time zone j.time_zone)::date::timestamp,
        ((s.ends_at - interval '1 microsecond') at time zone j.time_zone)::date::timestamp, interval '1 day') day
      where s.job_id=target;
      select sum(extract(epoch from ends_at-starts_at)/60), min(extract(epoch from ends_at-starts_at)/60)
        into minutes, shortest from public.job_sessions where job_id=target;
      if days=0 or pause >= shortest then raise invalid_parameter_value; end if;
      quantity := case when basis->>'mode'='per_day' then days
        when units is not null then days * units
        else (minutes - pause * (select count(*) from public.job_sessions where job_id=target))/45 end;
      if proposed <> round(rate * quantity,2) then raise invalid_parameter_value; end if;
    end if;
    if existing is distinct from expected then raise sqlstate 'PT409' using message = 'internal_course_price_conflict'; end if;
    insert into private.internal_course_revenue(job_id,amount,calculation) values(target,proposed,basis)
      on conflict (job_id) do update set amount = excluded.amount,calculation = excluded.calculation,updated_at = now();
    insert into public.audit_events(actor_id,action,resource_id,details)
      values(auth.uid(),'finance.internal_course_price_saved',target,'{}'::jsonb);
    changed := changed + 1;
  end loop;
  return changed;
end;
$$;

commit;
