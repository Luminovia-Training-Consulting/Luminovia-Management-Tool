begin;

-- Internal learners read released text exams in Exam results. Academy learners
-- open the same exam from Activities.
do $migration$
declare
  definition text := pg_catalog.pg_get_functiondef(
    'private.lms_grade_notification_target(text,uuid)'::regprocedure);
  anchor constant text := $old$section := 'course-learning';$old$;
begin
  if cardinality(string_to_array(definition, anchor)) <> 2 then
    raise exception 'Expected one text exam notification destination';
  end if;
  execute replace(definition, anchor, $new$section := case
      when (select edition from private.installation_identity) = 'internal' then 'course-exam-results'
      else 'course-learning'
    end;$new$);
end;
$migration$;

commit;
