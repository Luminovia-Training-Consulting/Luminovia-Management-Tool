begin;

-- The outer course join can otherwise re-run the inlined attendance aggregate
-- for each course when the planner underestimates the selected date range.
do $migration$
declare
  definition text := pg_catalog.pg_get_functiondef(
    'private.learning_analytics_report(text,date,date,uuid,text,text,integer)'::regprocedure
  );
  aggregate_marker constant text := '), attendance as (';
begin
  if cardinality(string_to_array(definition, aggregate_marker)) <> 2 then
    raise exception 'Unexpected learning analytics attendance aggregate';
  end if;
  execute replace(definition, aggregate_marker, '), attendance as materialized (');
end;
$migration$;

commit;
