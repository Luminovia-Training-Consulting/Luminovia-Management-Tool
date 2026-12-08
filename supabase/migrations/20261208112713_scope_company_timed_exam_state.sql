begin;

-- The timed exam embeds a company-facing copy of released marks. Scope it
-- like the separate results RPC while retaining the grader's existing roster.
do $migration$
declare
  definition text := pg_catalog.pg_get_functiondef('private.course_exam_state(uuid)'::regprocedure);
  anchor constant text := 'and (grader or (published and r.score is not null));';
begin
  if cardinality(string_to_array(definition, anchor)) <> 2 then
    raise exception 'Expected the company timed exam result projection';
  end if;
  execute replace(definition, anchor, $new$and (grader or (published and r.score is not null
        and private.current_course_company_participant(p_run_id, e.user_id)));$new$);
end;
$migration$;

commit;
