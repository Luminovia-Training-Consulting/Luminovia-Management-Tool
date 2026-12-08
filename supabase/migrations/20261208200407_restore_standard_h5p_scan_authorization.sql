-- Authorize scanning H5P packages through the same course context as their reservation.
begin;

do $migration$
declare
  definition text := pg_catalog.pg_get_functiondef(
    'private.learning_upload_scan(uuid,uuid,text,uuid,text,text)'::regprocedure
  );
  previous constant text := 'private.lock_course_package_actor(target_run, file_kind = ''scorm_package'')';
begin
  if cardinality(string_to_array(definition, previous)) <> 2 then
    raise exception 'Unexpected learning upload scan authorization';
  end if;

  -- Both archive kinds use the Standard course-package context when reserved.
  -- The worker still checks the current uploader, course staff and exact reservation.
  execute replace(definition, previous, 'private.lock_course_package_actor(target_run, true)');
end;
$migration$;

commit;
