begin;

-- Confirmation starts the deletion fence before the worker removes the link.
-- The exact shared resource stops being readable or reusable during that
-- interval. The independently owned source document remains available.
do $migration$
declare
  patch record;
  definition text;
begin
  for patch in select * from (values
    ('private.course_resource_allowed(uuid)'::regprocedure,
      '  if not found then return false; end if;',
      $new$  if not found or private.deletion_row_fenced('private.course_resources', to_jsonb(resource_row))
    then return false; end if;$new$),
    ('private.can_manage_hidden_company_course_material(private.course_resources)'::regprocedure,
      '    and (p_resource).removed_at is null',
      $new$    and (p_resource).removed_at is null
    and not private.deletion_row_fenced('private.course_resources', to_jsonb(p_resource))$new$),
    ('private.course_material_reuse_source(uuid)'::regprocedure,
      '  where resource.id = p_resource_id and resource.removed_at is null',
      $new$  where resource.id = p_resource_id and resource.removed_at is null
    and not private.deletion_row_fenced('private.course_resources', to_jsonb(resource))$new$),
    ('private.course_material_reuse_targets(uuid,text)'::regprocedure,
      '      where run.organisation_id = source_company and run.id <> source.run_id and run.archived_at is null',
      $new$      where run.organisation_id = source_company and run.id <> source.run_id and run.archived_at is null
        and not private.deletion_row_fenced('public.course_runs', to_jsonb(run))$new$),
    ('private.reuse_course_material(uuid,uuid,boolean)'::regprocedure,
      $old$  select organisation_id into target_company from public.course_runs
  where id = p_target_run_id and archived_at is null;$old$,
      $new$  select run.organisation_id into target_company from public.course_runs run
  where run.id = p_target_run_id and run.archived_at is null
    and not private.deletion_row_fenced('public.course_runs', to_jsonb(run));$new$)
  ) as patches(signature, previous, replacement)
  loop
    definition := pg_catalog.pg_get_functiondef(patch.signature);
    if cardinality(string_to_array(definition, patch.previous)) <> 2 then
      raise exception 'Expected one course material deletion boundary in %', patch.signature;
    end if;
    execute replace(definition, patch.previous, patch.replacement);
  end loop;
end;
$migration$;

commit;
