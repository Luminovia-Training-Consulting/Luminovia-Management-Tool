begin;

-- Reconcile already-validated intervals under the existing course lock. The
-- series editor uses the same exact-instant matching. Only genuinely removed
-- sessions go through the existing foreign keys and deletion rules.
do $migration$
declare
  definition text := pg_catalog.pg_get_functiondef('private.save_course_run(uuid,jsonb)'::regprocedure);
  session_shape_guard constant text := $guard$if jsonb_typeof(p_payload) <> 'object' or jsonb_typeof(p_payload->'sessions') <> 'array'$guard$;
  previous constant text := $old$
  if p_id is null or exists (
    with current_slots as (
      select tstzrange(starts_at, ends_at, '[)') as times
      from public.course_sessions where course_run_id = target
    ), proposed_slots as (
      select unnest(session_ranges) as times
    )
    (select times from current_slots except all select times from proposed_slots)
    union all
    (select times from proposed_slots except all select times from current_slots)
  ) then
    if p_id is not null then
      delete from public.course_sessions where course_run_id = target;
    end if;
    insert into public.course_sessions(course_run_id, starts_at, ends_at)
    select target, lower(times), upper(times) from unnest(session_ranges) as proposed(times);
  end if;
$old$;
  replacement constant text := $new$
  if p_id is not null then
    delete from public.course_sessions as existing
    where existing.course_run_id = target
      and not (tstzrange(existing.starts_at, existing.ends_at, '[)') = any(session_ranges));
  end if;
  insert into public.course_sessions(course_run_id, starts_at, ends_at)
  select target, lower(proposed.times), upper(proposed.times)
  from unnest(session_ranges) as proposed(times)
  where not exists (
    select 1 from public.course_sessions as existing
    where existing.course_run_id = target
      and existing.starts_at = lower(proposed.times)
      and existing.ends_at = upper(proposed.times)
  );
$new$;
begin
  if cardinality(string_to_array(definition, previous)) <> 2
    or cardinality(string_to_array(definition, session_shape_guard)) <> 2 then
    raise exception 'Expected standalone course session validation and replacement';
  end if;
  definition := replace(definition, session_shape_guard, $guard$if jsonb_typeof(p_payload) is distinct from 'object'
    or jsonb_typeof(p_payload->'sessions') is distinct from 'array'$guard$);
  execute replace(definition, previous, replacement);
end;
$migration$;

commit;
