-- Use the existing Standard-capable course context for delivery details.
-- This keeps the enrolment and lecturer session checks in the existing function.
do $migration$
declare
  source text := pg_catalog.pg_get_functiondef('private.training_delivery_view(uuid)'::regprocedure);
  previous constant text := 'private.course_workspace_context(p_course_run_id)';
  updated constant text := 'private.course_workspace_context_for_package(p_course_run_id, true)';
begin
  if cardinality(string_to_array(source, previous)) <> 2 then
    raise exception 'Unexpected course context in training_delivery_view';
  end if;
  execute replace(source, previous, updated);
end;
$migration$;
