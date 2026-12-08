begin;

-- Offer the course link only when the actor can read the operational record.
-- Standalone and restricted assignments retain their existing job link.
do $migration$
declare
  definition text := pg_catalog.pg_get_functiondef('private.assignment_calendar_metadata(uuid[])'::regprocedure);
  anchor constant text := $anchor$'id',j.id,'title',j.title,$anchor$;
begin
  if cardinality(string_to_array(definition, anchor)) <> 2 then
    raise exception 'Unexpected assignment calendar metadata shape';
  end if;
  execute replace(definition, anchor, anchor || $field$
  'course_run_id',case when private.can_read_course_run(r.id)
    and private.can_read_course_customer(r.id) then r.id end,$field$);
end;
$migration$;

commit;
