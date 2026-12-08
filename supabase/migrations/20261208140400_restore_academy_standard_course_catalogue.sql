begin;

-- Course visibility is available in both LMS packages. Keep the Premium-only
-- predicate on the returned lms_enabled flag and leave relationship checks in place.
do $migration$
declare
  definition text := pg_get_functiondef('private.my_course_workspaces()'::regprocedure);
  premium_filter constant text := $filter$and (edition = 'internal' or private.course_lms_read_enabled(run.organisation_id))$filter$;
  standard_filter constant text := $filter$and (edition = 'internal' or private.standard_lms_read_enabled(run.organisation_id))$filter$;
begin
  if cardinality(string_to_array(definition, premium_filter)) <> 2 then
    raise exception 'Expected the current Academy course catalogue filter';
  end if;
  execute replace(definition, premium_filter, standard_filter);
end;
$migration$;

commit;
