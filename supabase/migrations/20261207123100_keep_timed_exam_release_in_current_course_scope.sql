begin;

-- Keep retained draft grades from a withdrawn enrolment without allowing an
-- otherwise empty release to close the course's remaining grading workflow.
do $migration$
declare
  definition text := pg_catalog.pg_get_functiondef(
    'private.save_course_exam_grades(uuid,jsonb,integer,boolean)'::regprocedure
  );
  anchor constant text := $old$select 1 from private.course_exam_results where run_id=p_run_id and score is not null$old$;
begin
  if cardinality(string_to_array(definition, anchor)) <> 2 then
    raise exception 'Expected the active timed-exam publication check';
  end if;
  execute replace(definition, anchor, $new$select 1
    from private.course_exam_results retained
    join public.course_enrolments enrolment
      on enrolment.course_run_id = retained.run_id
      and enrolment.user_id = retained.participant_id
      and enrolment.status in ('enrolled','completed')
    where retained.run_id = p_run_id and retained.score is not null$new$);
end;
$migration$;

commit;
