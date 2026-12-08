begin;

-- Dates are part of the Standard course workspace. Keep the existing current
-- participant, enrolment and resource checks for the shared-schedule receipt.
do $migration$
declare
  target constant regprocedure := 'private.notification_target_before_invoice_reviews(text,uuid)'::regprocedure;
  definition text := pg_catalog.pg_get_functiondef(target);
  old_gate constant text := 'private.company_premium_enabled(run.organisation_id)';
  old_path constant text := $old$'/courses/'||p_resource||'/workspace'$old$;
begin
  if cardinality(string_to_array(definition, old_gate)) <> 2
    or cardinality(string_to_array(definition, old_path)) <> 2 then
    raise exception 'Expected one shared course schedule notification target';
  end if;
  definition := replace(definition, old_gate, 'private.standard_lms_read_enabled(run.organisation_id)');
  execute replace(definition, old_path, $new$'/courses/'||p_resource||'/workspace#course-schedule'$new$);
end;
$migration$;

commit;
