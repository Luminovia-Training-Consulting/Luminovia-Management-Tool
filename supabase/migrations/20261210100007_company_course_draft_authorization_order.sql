begin;

-- Deny an unrelated account before reporting which fields a company draft
-- requires. Keep the existing membership and draft locks on an eligible edit.
do $migration$
declare
  definition text := pg_get_functiondef('private.save_course_run(uuid,jsonb)'::regprocedure);
  company_branch constant text := $anchor$  if not private.has_permission('courses.manage') then$anchor$;
  membership_lock constant text := $anchor$    perform private.lock_company_course_author(nullif(p_payload->>'organisation_id','')::uuid);$anchor$;
  revision_check constant text := $old$    if p_id is not null then
      company_expected_revision := p_payload->>'expected_revision';
      if jsonb_typeof(p_payload->'expected_revision') is distinct from 'string'
        or company_expected_revision !~ '^[0-9a-f]{64}$' then
        raise invalid_parameter_value using message = 'A reviewed company course draft revision is required';
      end if;
      p_payload := p_payload - 'expected_revision';
    end if;$old$;
  allowed_fields constant text := $anchor$       or (p_payload - array['template_id','organisation_id','time_zone','delivery_type','venue','sessions','published','archived','teaching_language','exam_required'])$anchor$;
  scope_checked constant text := $anchor$        raise insufficient_privilege using message = 'Unpublished company course draft required';
      end if;$anchor$;
begin
  if cardinality(string_to_array(definition,company_branch)) <> 2
    or cardinality(string_to_array(definition,membership_lock)) <> 2
    or cardinality(string_to_array(definition,revision_check)) <> 2
    or cardinality(string_to_array(definition,allowed_fields)) <> 2
    or cardinality(string_to_array(definition,scope_checked)) <> 2 then
    raise exception 'Expected the scoped company course draft writer';
  end if;

  definition := replace(definition, membership_lock || E'\n', '');
  definition := replace(definition, company_branch, company_branch || E'\n' || membership_lock);
  definition := replace(definition, revision_check || E'\n', '');
  -- The revision accompanies the edit only. An initial draft still uses the
  -- same input fields as before, and the token is stripped before saving.
  definition := replace(definition, allowed_fields,
    $new$       or (p_id is null and p_payload ? 'expected_revision')
       or (p_payload - array['template_id','organisation_id','time_zone','delivery_type','venue','sessions','published','archived','teaching_language','exam_required','expected_revision'])$new$);
  execute replace(definition, scope_checked, scope_checked || E'\n' ||
    $new$      company_expected_revision := p_payload->>'expected_revision';
      if jsonb_typeof(p_payload->'expected_revision') is distinct from 'string'
        or company_expected_revision !~ '^[0-9a-f]{64}$' then
        raise invalid_parameter_value using message = 'A reviewed company course draft revision is required';
      end if;
      p_payload := p_payload - 'expected_revision';$new$);
end;
$migration$;

commit;
