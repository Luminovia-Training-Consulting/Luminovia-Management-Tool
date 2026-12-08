begin;

do $migration$
declare
  definition text := pg_catalog.pg_get_functiondef(
    'private.course_assignment_publication_target(uuid)'::regprocedure);
  destination constant text := $anchor$'/courses/' || run_id || '/workspace#course-submissions'$anchor$;
begin
  if cardinality(string_to_array(definition, destination)) <> 2 then
    raise exception 'Expected one published course assignment destination';
  end if;
  execute replace(definition, destination,
    $link$'/courses/' || run_id || '/workspace?assignment=' || p_assignment_id || '#course-submissions'$link$);
end;
$migration$;

commit;
