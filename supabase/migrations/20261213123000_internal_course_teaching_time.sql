begin;

-- Keep the existing RPC, grants, audit trail and optimistic price checks.
-- Recompute the snapshot from the server-side schedule, using local clock
-- times only to locate breaks. Duration and rounding use elapsed seconds.
create or replace function private.save_internal_course_prices(p_prices jsonb) returns integer
language plpgsql security definer set search_path = '' as $$
declare item jsonb; target uuid; proposed numeric; expected numeric; existing numeric; changed integer := 0;
  basis jsonb; previous jsonb; rate numeric; units numeric; pause integer;
  days integer; max_units numeric; teaching_seconds numeric; day_seconds numeric; total_seconds numeric;
  zone text; slot record; day_key date; windows jsonb; window_item jsonb;
  matched integer; slot_count integer; last_stop timestamptz;
  local_begin timestamp; local_stop timestamp; pause_begin timestamptz; pause_stop timestamptz;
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
    select job.time_zone into zone from public.jobs job where job.id = target and job.company_internal
      and exists (select from public.job_claims claim where claim.job_id = job.id and claim.status = 'confirmed')
      for update;
    if not found then raise invalid_parameter_value; end if;
    select amount, calculation into existing, previous from private.internal_course_revenue where job_id = target;
    basis := item->'calculation';
    -- A period import of an identical total must not overwrite a negotiated rate.
    if existing is not distinct from proposed
       and (basis is not distinct from previous or (expected is null and basis is null))
    then continue; end if;
    if basis is not null then
      if jsonb_typeof(basis) <> 'object'
         or basis - array['mode','rate','units','max_units','pause','breaks'] <> '{}'::jsonb
         or coalesce(basis->>'mode','') not in ('per_day','per_hour','per_teaching_unit')
         or jsonb_typeof(basis->'rate') is distinct from 'number'
         or (basis ? 'units' and jsonb_typeof(basis->'units') <> 'number')
         or (basis ? 'max_units' and jsonb_typeof(basis->'max_units') <> 'number')
         or (basis ? 'pause' and (jsonb_typeof(basis->'pause') <> 'number' or basis->>'pause' !~ '^[0-9]{1,4}$'))
         or (basis ? 'breaks' and (jsonb_typeof(basis->'breaks') <> 'array' or basis ?| array['pause','units']))
         or (basis->>'mode' <> 'per_teaching_unit' and basis ?| array['units','max_units'])
         or (basis->>'mode' = 'per_day' and basis ?| array['pause','breaks'])
      then raise invalid_parameter_value; end if;
      rate := (basis->>'rate')::numeric;
      units := (basis->>'units')::numeric;
      max_units := (basis->>'max_units')::numeric;
      pause := coalesce((basis->>'pause')::integer,0);
      windows := coalesce(basis->'breaks','[]'::jsonb);
      if rate not between 0.01 and 1000000 or rate <> round(rate,2)
         or units <= 0 or units > 32 or units <> round(units,2) or pause > 1439
         or (basis ? 'breaks' and jsonb_array_length(windows) = 0)
         or max_units <= 0 or max_units > 32 or max_units <> round(max_units,2)
      then raise invalid_parameter_value; end if;

      if basis->>'mode'='per_day' or units is not null then
        -- Explicit units are already net per day. Keep legacy minute notes
        -- valid without deducting them a second time.
        select count(distinct day::date) into days
        from public.job_sessions s
        cross join lateral generate_series((s.starts_at at time zone zone)::date::timestamp,
          ((s.ends_at - interval '1 microsecond') at time zone zone)::date::timestamp, interval '1 day') day
        where s.job_id=target;
        if days=0 or exists (select from public.job_sessions where job_id=target
            and extract(epoch from ends_at-starts_at) <= pause*60)
          or proposed <> round(rate * days * coalesce(least(units,max_units),1),2)
        then raise invalid_parameter_value; end if;
      else
        -- A zero-based index addresses a session in chronological order.
        -- Reject unknown indices by accounting for every supplied window.
        matched := 0;
        day_key := null;
        day_seconds := 0;
        total_seconds := 0;
        for slot in
          select starts_at, ends_at, (starts_at at time zone zone)::date as local_day,
            row_number() over (order by starts_at,id)-1 as idx
          from public.job_sessions where job_id=target order by starts_at,id
        loop
          -- A duration cap needs separate sessions for each local date.
          -- A half-open interval ending exactly at midnight remains one day.
          if max_units is not null and
             ((slot.ends_at - interval '1 microsecond') at time zone zone)::date <> slot.local_day
          then raise invalid_parameter_value; end if;
          if day_key is distinct from slot.local_day then
            total_seconds := total_seconds + least(day_seconds, max_units * 2700);
            day_seconds := 0;
            day_key := slot.local_day;
          end if;
          teaching_seconds := extract(epoch from slot.ends_at-slot.starts_at) - pause*60;
          last_stop := slot.starts_at;
          slot_count := 0;
          for window_item in select value from jsonb_array_elements(windows)
              where value->'index' = to_jsonb(slot.idx) order by value->>'start'
          loop
            slot_count := slot_count + 1;
            matched := matched + 1;
            if slot_count > 12 or window_item - array['index','start','end'] <> '{}'::jsonb
              or coalesce(window_item->>'start','') !~ '^([01][0-9]|2[0-3]):[0-5][0-9]$'
              or coalesce(window_item->>'end','') !~ '^([01][0-9]|2[0-3]):[0-5][0-9]$'
              or ((slot.ends_at - interval '1 microsecond') at time zone zone)::date <> day_key
            then raise invalid_parameter_value; end if;
            local_begin := day_key + (window_item->>'start')::time;
            local_stop := day_key + (window_item->>'end')::time;
            pause_begin := local_begin at time zone zone;
            pause_stop := local_stop at time zone zone;
            -- Round-trip each endpoint under the offsets on either side of
            -- the teaching day. Reject gaps, folds and offset-crossing breaks.
            if pause_begin < last_stop or pause_stop > slot.ends_at or pause_begin >= pause_stop
               or pause_stop-pause_begin <> local_stop-local_begin
               or (pause_begin at time zone zone) <> local_begin or (pause_stop at time zone zone) <> local_stop
               or exists (
                 select from (values (local_begin,pause_begin),(local_stop,pause_stop)) p(wall,instant)
                 cross join (values (interval '-24 hours'),(interval '24 hours')) d(delta)
                 cross join lateral (select ((p.wall+d.delta) at time zone zone)-d.delta as alternative) a
                 where a.alternative <> p.instant and (a.alternative at time zone zone) = p.wall
               )
            then raise invalid_parameter_value; end if;
            teaching_seconds := teaching_seconds - extract(epoch from pause_stop-pause_begin);
            last_stop := pause_stop;
          end loop;
          if teaching_seconds <= 0 then raise invalid_parameter_value; end if;
          day_seconds := day_seconds + teaching_seconds;
        end loop;
        total_seconds := total_seconds + least(day_seconds, max_units * 2700);
        if matched <> jsonb_array_length(windows) or proposed <> round(rate * total_seconds /
             (case when basis->>'mode'='per_hour' then 3600 else 2700 end),2)
        then raise invalid_parameter_value; end if;
      end if;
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
