begin;

-- Keep the existing attempt, review and learner checks. The destination
-- identifies only the published assignment, never an attempt or a review.
do $migration$
declare
  target regprocedure;
  change record;
  definition text;
  academy_target constant regprocedure := 'private.academy_notification_target(text,uuid)'::regprocedure;
begin
  foreach target in array array['private.course_notification_target(text,uuid)'::regprocedure, academy_target]
  loop
    definition := pg_catalog.pg_get_functiondef(target);
    for change in select * from (values
      ($old$run_id uuid;$old$, $new$run_id uuid;
  feedback_assignment_id uuid;$new$),
      ($old$select assignment.run_id into run_id$old$,
        $new$select assignment.run_id, assignment.id into run_id, feedback_assignment_id$new$),
      ($old$join private.course_assignments assignment on assignment.id = attempt.assignment_id$old$,
        $new$join private.course_assignments assignment on assignment.id = attempt.assignment_id
          and assignment.published_version is not null$new$),
      (case when target = academy_target then $old$section := '#course-submissions';$old$
        else $old$'href', '/courses/' || run_id || '/workspace'$old$ end,
       case when target = academy_target then
          $new$section := '?assignment=' || feedback_assignment_id || '#course-submissions';$new$
        else $new$'href', '/courses/' || run_id || '/workspace' ||
      case when feedback_assignment_id is not null then
        '?assignment=' || feedback_assignment_id || '#course-submissions'
      else '' end$new$ end)
    ) changes(anchor, replacement) loop
      if cardinality(string_to_array(definition, change.anchor)) <> 2 then
        raise exception 'Expected one assignment feedback destination boundary in %', target;
      end if;
      definition := replace(definition, change.anchor, change.replacement);
    end loop;
    execute definition;
  end loop;
end;
$migration$;

commit;
