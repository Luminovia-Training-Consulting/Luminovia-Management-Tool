begin;

-- The internal company register includes current attendance, evidence and
-- editable row versions. Staff alone receive the correction audit's actor,
-- private reason and prior notes. Preserve the dedicated register contract.
do $migration$
declare
  definition text := pg_catalog.pg_get_functiondef('private.course_session_register(uuid,uuid)'::regprocedure);
  anchor constant text := '      where audit.session_id=session_row.id';
begin
  if cardinality(string_to_array(definition, anchor)) <> 2 then
    raise exception 'Expected the course attendance correction history projection';
  end if;
  execute replace(definition, anchor, anchor || $new$
        and ((context->>'staff')::boolean or
          (select edition from private.installation_identity) is distinct from 'internal')$new$);
end;
$migration$;

commit;
