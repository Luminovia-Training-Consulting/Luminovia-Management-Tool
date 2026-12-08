begin;

-- Keep the existing checklist and visibility rules. All readers of the same
-- snapshot can reuse the resolved teaching days, access keys and customer check.
do $migration$
declare
  definition text := pg_catalog.pg_get_functiondef('private.readiness_snapshot_for_start(uuid,boolean)'::regprocedure);
  settings_marker constant text := 'company_only boolean;';
  day_declaration constant text := 'company_platform boolean; prepared_days jsonb;';
  staffing_marker constant text := ' select * into staffing from private.course_readiness_staffing(r.id);';
  day_relation constant text := 'from private.course_preparation_days(r.id) day';
  own_day_relation constant text := 'from private.course_preparation_days(r.id) d' || chr(10);
  access_reader constant text := $old$ select coalesce(bool_and(receipt.access_key = review.access_key and receipt.access_key is not null), false),
   coalesce(jsonb_agg(jsonb_build_object('id', lecturer.id, 'display_name', lecturer.display_name,
     'access_key', review.access_key, 'prepared', coalesce(receipt.access_key = review.access_key, false))
     order by lecturer.display_name, lecturer.id)
     filter (where not p_background and (management or lecturer.id = auth.uid())), '[]'::jsonb)
 into access_ok, access_checks
 from (select distinct lecturer_id from private.course_preparation_days(r.id)) assigned_lecturer
 join public.profiles lecturer on lecturer.id = assigned_lecturer.lecturer_id
 cross join lateral (select private.course_lecturer_access_key(r.id, lecturer.id, access_details) as access_key) review
 left join private.course_access_preparation receipt on receipt.course_run_id = r.id and receipt.lecturer_id = lecturer.id;$old$;
  earlier text;
  later text;
begin
  if cardinality(string_to_array(definition, settings_marker)) <> 2
    or cardinality(string_to_array(definition, day_declaration)) <> 2
    or cardinality(string_to_array(definition, staffing_marker)) <> 2
    or cardinality(string_to_array(definition, access_reader)) <> 2
    or cardinality(string_to_array(definition, day_relation)) <> 4
    or cardinality(string_to_array(definition, own_day_relation)) <> 2 then
    raise exception 'Unexpected readiness snapshot definition';
  end if;
  definition := replace(definition, settings_marker, settings_marker || ' customer_visible boolean;');
  definition := replace(definition, day_declaration, day_declaration || ' day_snapshot jsonb;');
  definition := replace(definition, access_reader, $new$ with keys as materialized (
   select lecturer.id, lecturer.display_name, private.course_lecturer_access_key(r.id, lecturer.id, access_details) as access_key
   from (select distinct lecturer_id from private.course_preparation_days(r.id) day) assigned_lecturer
   join public.profiles lecturer on lecturer.id = assigned_lecturer.lecturer_id
 )
 select coalesce(bool_and(receipt.access_key = lecturer.access_key and receipt.access_key is not null), false),
   coalesce(jsonb_agg(jsonb_build_object('id', lecturer.id, 'display_name', lecturer.display_name,
     'access_key', lecturer.access_key, 'prepared', coalesce(receipt.access_key = lecturer.access_key, false))
     order by lecturer.display_name, lecturer.id)
     filter (where not p_background and (management or lecturer.id = auth.uid())), '[]'::jsonb)
 into access_ok, access_checks
 from keys lecturer left join private.course_access_preparation receipt
   on receipt.course_run_id = r.id and receipt.lecturer_id = lecturer.id;$new$);
  earlier := split_part(definition, staffing_marker, 1);
  later := split_part(definition, staffing_marker, 2);
  if cardinality(string_to_array(later, 'private.can_read_course_customer(r.id)')) <> 5 then
    raise exception 'Unexpected readiness customer projection';
  end if;
  later := replace(later, 'private.can_read_course_customer(r.id)', 'customer_visible');
  later := replace(later, day_relation,
    'from jsonb_to_recordset(day_snapshot) day(lecturer_id uuid, teaching_day date, schedule_key text)');
  later := replace(later, own_day_relation,
    'from jsonb_to_recordset(day_snapshot) d(lecturer_id uuid, teaching_day date, schedule_key text)' || chr(10));
  execute earlier || $snapshot$ customer_visible := private.can_read_course_customer(r.id);
 select coalesce(jsonb_agg(to_jsonb(day)), '[]'::jsonb) into day_snapshot
 from private.course_preparation_days(r.id) day;
$snapshot$ || staffing_marker || later;
end;
$migration$;

commit;
