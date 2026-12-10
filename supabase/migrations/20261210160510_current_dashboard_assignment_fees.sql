begin;

-- Attach effective net fees only after selecting the bounded own-session
-- preview. Each selected claim resolves its accepted revision once.
do $migration$
declare
  definition text := pg_catalog.pg_get_functiondef('private.job_dashboard()'::regprocedure);
  slot constant text := 'select s.id, s.starts_at, s.ends_at, c.job_id';
  rank constant text := $old$    select id, starts_at, ends_at, job_id,
      row_number() over (partition by job_id order by starts_at, id) as job_position$old$;
  page constant text := $old$    select id, starts_at, ends_at, job_id
    from ranked_sessions
    order by job_position, starts_at, id
    limit 5
  )$old$;
  projection constant text := $old$        'id', s.id, 'starts_at', s.starts_at, 'ends_at', s.ends_at,
        'job', jsonb_build_object($old$;
  source constant text := 'from next_sessions s join public.jobs j on j.id = s.job_id';
begin
  if cardinality(string_to_array(definition, slot)) <> 2
    or cardinality(string_to_array(definition, rank)) <> 2
    or cardinality(string_to_array(definition, page)) <> 2
    or cardinality(string_to_array(definition, projection)) <> 2
    or cardinality(string_to_array(definition, source)) <> 2 then
    raise exception 'Expected the bounded own-session dashboard projection';
  end if;

  definition := replace(definition, slot, slot || ', c.id as claim_id');
  definition := replace(definition, rank, replace(rank, 'ends_at, job_id,', 'ends_at, job_id, claim_id,'));
  definition := replace(definition, page, $new$    select id, starts_at, ends_at, job_id, claim_id
    from ranked_sessions
    order by job_position, starts_at, id
    limit 5
  ), selected_fees as materialized (
    select selected.claim_id, private.effective_assignment(selected.claim_id) as fee
    from (select distinct claim_id, job_id from next_sessions) selected
    join public.jobs job on job.id = selected.job_id and not job.company_internal
  )$new$);
  definition := replace(definition, projection, $new$        'id', s.id, 'starts_at', s.starts_at, 'ends_at', s.ends_at,
        'accepted_fee', case when fee.fee is not null then jsonb_build_object(
          'total_amount', fee.fee->'total_amount', 'currency', fee.fee->'currency') end,
        'job', jsonb_build_object($new$);
  execute replace(definition, source, source || E'\n      left join selected_fees fee on fee.claim_id = s.claim_id');
end;
$migration$;

-- Reuse the Standard and Premium read capabilities once per course in the
-- existing teaching-day aggregate. The exact material gateway still checks
-- the current caller and audience for every document.
do $migration$
declare
  definition text := pg_catalog.pg_get_functiondef('private.teaching_day()'::regprocedure);
  capability constant text := 'select course.course_run_id, material.items, material.total,';
  source constant text := 'from (select distinct course_run_id from own_slots where course_run_id is not null) course';
  projection constant text := '''shared_preparation'', course.preparation,';
begin
  if cardinality(string_to_array(definition, capability)) <> 2
    or cardinality(string_to_array(definition, source)) <> 2
    or cardinality(string_to_array(definition, projection)) <> 2 then
    raise exception 'Expected the batched teaching-day course projection';
  end if;

  definition := replace(definition, capability, capability || $new$
      (private.standard_lms_read_enabled(run.organisation_id)
        or private.course_lms_read_enabled(run.organisation_id)) as materials_available,$new$);
  definition := replace(definition, source, source || E'\n    join public.course_runs run on run.id = course.course_run_id');
  execute replace(definition, projection, projection || E'\n    ''course_materials_available'', coalesce(course.materials_available, false),');
end;
$migration$;

notify pgrst, 'reload schema';
commit;
