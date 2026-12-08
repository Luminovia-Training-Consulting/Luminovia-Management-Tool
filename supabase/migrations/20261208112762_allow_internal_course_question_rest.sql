begin;

-- Keep the participant REST allowlist in front of the same scoped question RPC.
-- The exact public read uses the independent course and Premium checks within
-- the function. Other schemas, methods and dedicated editions keep their gate.
do $migration$
declare
  definition text := pg_catalog.pg_get_functiondef('private.require_portal_access()'::regprocedure);
  anchor constant text := $old$current_setting('request.path', true) = '/rpc/course_workspace_navigation'$old$;
begin
  if cardinality(string_to_array(definition,anchor)) <> 2 then
    raise exception 'Expected the scoped participant REST read gate';
  end if;
  execute replace(definition,anchor,
    $new$(current_setting('request.path', true) = '/rpc/course_workspace_navigation'
          or (current_setting('request.path', true) = '/rpc/course_questions'
              and (select edition from private.installation_identity) = 'internal'))$new$);
end;
$migration$;

notify pgrst, 'reload schema';
commit;
