begin;

-- Internal company contacts can manage their company's own ordinary course
-- links even when the recipient audience excludes the company. Reports retain
-- their Premium requirement. Dedicated files never enter this projection.
create function private.can_manage_hidden_company_course_material(p_resource private.course_resources)
returns boolean language sql stable security invoker set search_path = '' as $$
  select (select edition from private.installation_identity) = 'internal'
    and (p_resource).ownership_kind = 'company'
    and (p_resource).removed_at is null
    and (p_resource).audience in ('staff', 'participants')
    and ((p_resource).category = 'material' or (
      (p_resource).category = 'report' and private.course_company_premium_enabled((p_resource).run_id)
    ))
    and private.standard_course_material_version((p_resource).version_id)
    and not exists (
      select 1 from private.course_attendance_evidence evidence
      where evidence.resource_id = (p_resource).id
    )
    and exists (
      select 1 from public.course_runs run
      join public.document_versions version on version.id = (p_resource).version_id
      where run.id = (p_resource).run_id and run.archived_at is null
        and private.client_has_organisation(run.organisation_id)
        and version.sha256 is not null
        and not private.deletion_document_fenced(version.document_id)
    );
$$;

-- Add management metadata only to the course workspace. A user who can
-- already read a share gets the ordinary row without a second copy.
create function private.hidden_company_course_materials(p_run_id uuid)
returns jsonb language sql stable security invoker set search_path = '' as $$
  select coalesce(jsonb_agg(jsonb_build_object(
    'id', resource.id, 'name', version.original_name,
    'version_id', null, 'sha256', null, 'version', version.version,
    'category', resource.category, 'audience', resource.audience,
    'acknowledged', false, 'ownership_kind', resource.ownership_kind,
    'can_download', false, 'can_remove', true
  ) order by resource.created_at, resource.id), '[]'::jsonb)
  from private.course_resources resource
  join public.document_versions version on version.id = resource.version_id
  where resource.run_id = p_run_id and resource.removed_at is null
    and resource.ownership_kind = 'company' and resource.audience in ('staff', 'participants')
    and private.can_manage_hidden_company_course_material(resource)
    and not coalesce(private.course_resource_allowed(resource.id), false);
$$;

revoke all on function private.can_manage_hidden_company_course_material(private.course_resources),
  private.hidden_company_course_materials(uuid) from public, anon, authenticated, service_role;

do $migration$
declare
  item record;
  definition text;
begin
  for item in select * from (values
    ('private.can_remove_course_resource(private.course_resources,jsonb)',
      $old$  return (p_context->>'client')::boolean$old$,
      $new$  if (p_context->>'client')::boolean
    and private.can_manage_hidden_company_course_material(p_resource) then
    return true;
  end if;

  return (p_context->>'client')::boolean$new$),
    ('private.course_resource_command(uuid,text,jsonb)',
      $old$    if not found then raise exception 'Course resource unavailable' using errcode = '42501'; end if;$old$,
      $new$    if not found then raise exception 'Course resource unavailable' using errcode = '42501'; end if;
    -- Check both the current role and company membership again under row locks.
    if resource_row.ownership_kind = 'company' and resource_row.audience in ('staff', 'participants')
      and (select edition from private.installation_identity) = 'internal' then
      perform 1 from public.user_roles where user_id = actor_id and role = 'client' for share;
      perform 1 from public.client_organisation_memberships membership
      join public.course_runs run on run.organisation_id = membership.organisation_id
      where run.id = p_run_id and membership.user_id = actor_id and membership.removed_at is null
      for share of membership;
    end if;$new$),
    ('private.course_workspace_with_meeting_link(uuid)',
      $old$  return workspace;$old$,
      $new$  if (workspace#>>'{access,client}')::boolean is true
    and (select edition from private.installation_identity) = 'internal' then
    workspace := jsonb_set(workspace, '{resources}',
      (workspace->'resources') || private.hidden_company_course_materials(p_run_id));
  end if;
  return workspace;$new$)
  ) as patches(signature, previous, replacement)
  loop
    definition := pg_catalog.pg_get_functiondef(item.signature::regprocedure);
    if cardinality(string_to_array(definition, item.previous)) <> 2 then
      raise exception 'Unexpected course material authority in %', item.signature;
    end if;
    execute replace(definition, item.previous, item.replacement);
  end loop;
end;
$migration$;

commit;
