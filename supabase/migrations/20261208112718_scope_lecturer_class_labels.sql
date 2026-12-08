begin;

-- Keep the school class's identifying label under the same customer
-- disclosure rule as course analytics. An instructor can still evaluate the
-- exact attached class using a generic label when the identity is withheld.
do $migration$
declare
  class_options text := pg_catalog.pg_get_functiondef('private.course_class_options(uuid)'::regprocedure);
  subjects text := pg_catalog.pg_get_functiondef('private.course_evaluation_subjects(uuid)'::regprocedure);
  options_anchor constant text := '''current'', case when current_class.id is not null';
  subjects_anchor constant text := $old$  select 'class', class.id, class.name from course
  join private.course_class_assignments link$old$;
begin
  if cardinality(string_to_array(class_options, options_anchor)) <> 2
     or cardinality(string_to_array(subjects, subjects_anchor)) <> 2 then
    raise exception 'Expected both current course class identity projections';
  end if;
  execute replace(class_options, options_anchor, options_anchor || $new$
      and (manager or (context->>'learner')::boolean or private.can_read_course_customer(p_course_id))$new$);
  execute replace(subjects, subjects_anchor, $new$  select 'class', class.id, case
    when (caller.context->>'manager')::boolean or (caller.context->>'client')::boolean
      or (caller.context->>'learner')::boolean or private.can_read_course_customer(p_run_id)
    then class.name else '' end
  from course cross join caller
  join private.course_class_assignments link$new$);
end;
$migration$;

commit;
