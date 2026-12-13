begin;

-- Keep routine account writes on the same target boundary as role changes.
-- This excludes self-management and keeps Management below Administration.
create or replace function private.account_target_manageable(p_user_id uuid)
returns boolean language sql stable security definer set search_path = '' as $$
  select private.account_role_target_manageable(p_user_id);
$$;

-- A deletion receipt remembers the target's rank even after the profile and
-- roles are removed. Restore an authorised peer's ability to finish that same
-- operation while keeping the original confirmation, dependencies and permit.
do $migration$
declare
  definition text := pg_get_functiondef('private.deletion_operation_authorized(uuid,uuid)'::regprocedure);
  previous constant text := 'rank>o.target_rank';
begin
  if cardinality(string_to_array(definition, previous)) <> 3 then
    raise exception 'Unexpected account deletion authority checks';
  end if;
  execute replace(definition, previous, '(rank > o.target_rank or (rank = 3 and o.target_rank = 3))');
end;
$migration$;

-- The company licence is an operational entitlement. Reuse the current
-- organisation and internal staff checks used for its activation controls.
create function private.can_manage_company_premium_entitlement()
returns boolean language sql stable security definer set search_path = '' as $$
  select private.company_lms_activation_staff()
    and exists (select 1 from private.installation_identity where edition = 'internal');
$$;
revoke all on function private.can_manage_company_premium_entitlement()
  from public, anon, authenticated, service_role;

do $migration$
declare
  entry record;
  definition text;
begin
  for entry in select * from (values
    ('private.set_company_premium(uuid,boolean,integer,uuid)'::regprocedure,
      $old$not private.is_company_premium_admin() then
    raise exception 'Active admin role required'$old$,
      $new$not private.can_manage_company_premium_entitlement() then
    raise exception 'Company licence management required'$new$),
    ('private.save_organisation_with_premium(jsonb,uuid)'::regprocedure,
      $old$not private.is_company_premium_admin() or not private.has_permission('organisations.manage') then
    raise exception 'Active admin with organisations.manage required'$old$,
      $new$not private.can_manage_company_premium_entitlement() then
    raise exception 'Company licence management required'$new$),
    ('private.course_catalogue_json_read(text,uuid)'::regprocedure,
      $old$private.is_company_premium_admin()$old$,
      $new$private.can_manage_company_premium_entitlement()$new$)
  ) as patches(signature, original, revised)
  loop
    definition := pg_get_functiondef(entry.signature);
    if cardinality(string_to_array(definition, entry.original)) <> 2 then
      raise exception 'Unexpected company licence authority for %', entry.signature;
    end if;
    execute replace(definition, entry.original, entry.revised);
  end loop;
end;
$migration$;

commit;
