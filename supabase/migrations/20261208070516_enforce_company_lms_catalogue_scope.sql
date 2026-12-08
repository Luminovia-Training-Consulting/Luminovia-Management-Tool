begin;

-- Use the same company scope in the underlying catalogue and search as in the
-- LMS workspace. The remaining branches still decide staff, lecturer and
-- learner access, and the LMS helper retains the dedicated Academy rules.
do $migration$
declare
  guard record;
  definition text;
  previous text;
begin
  for guard in select * from (values
    ('private.can_read_course_run(uuid)', 'run.organisation_id'),
    ('private.can_read_course_template(uuid)', 'template.owner_organisation_id'),
    ('private.can_read_course_template(uuid)', 'own_run.organisation_id'),
    ('private.course_chat_protection(uuid)', 'company_id'),
    ('private.set_course_chat_protection(uuid,boolean,boolean,integer)', 'company_id')
  ) as guards(signature, organisation)
  loop
    -- Require the expected existing guard so migration replay fails atomically
    -- if its baseline has a different authority path.
    definition := pg_catalog.pg_get_functiondef(guard.signature::regprocedure);
    previous := 'private.client_has_organisation(' || guard.organisation || ')';
    if cardinality(string_to_array(definition, previous)) <> 2 then
      raise exception 'Unexpected company LMS guard in %', guard.signature;
    end if;
    execute replace(definition, previous, 'private.lms_client_has_organisation(' || guard.organisation || ')');
  end loop;
end;
$migration$;

commit;
