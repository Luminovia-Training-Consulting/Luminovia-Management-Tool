begin;

-- Keep a current instructor's paginated review list and precise attempt read
-- on the same roster. Managers keep scoped retained evaluations, and the
-- learner's own submission projection retains its existing access rule.
do $migration$
declare
  definition text := pg_catalog.pg_get_functiondef('private.course_text_exam(uuid,integer,uuid,integer)'::regprocedure);
  page_anchor constant text := 'and candidate.submitted_at is not null and candidate.learner_id <> who';
  detail_anchor constant text := 'and candidate.learner_id = selected_learner and (not staff or candidate.submitted_at is not null)';
begin
  if cardinality(string_to_array(definition, page_anchor)) <> 2
     or cardinality(string_to_array(definition, detail_anchor)) <> 2 then
    raise exception 'Expected both text exam submission projections';
  end if;
  definition := replace(definition, page_anchor, page_anchor || $new$
          and ((context->>'manager')::boolean or private.course_has_current_learner(p_run_id, candidate.learner_id))$new$);
  execute replace(definition, detail_anchor, $new$and candidate.learner_id = selected_learner and (not staff or (
          candidate.submitted_at is not null
          and ((context->>'manager')::boolean or private.course_has_current_learner(p_run_id, selected_learner))
        ))$new$);
end;
$migration$;

commit;
