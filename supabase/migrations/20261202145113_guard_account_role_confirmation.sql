begin;

-- Validate the reviewed role set after checking current authority and taking the
-- same transaction lock as activation and role writes. Older entry points keep
-- their existing absolute-replacement contract through the three-argument shim.
create function private.apply_account_roles(
  p_user_id uuid, p_roles text[], p_organisation_id uuid, p_expected_roles text[]
)
returns jsonb language plpgsql security definer set search_path = '' as $$
declare
  before_roles text[];
  normalized text[];
  target_active boolean;
  own_account boolean := p_user_id = auth.uid();
  internal_portal boolean;
  own_editable constant text[] := array['admin','management','lecturer','participant','client'];
begin
  perform pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended('portal-user-activation', 0));
  if not private.has_permission('users.roles.manage') then
    raise exception 'Role assignment permission required' using errcode = '42501';
  end if;
  if p_roles is null or cardinality(p_roles) not between 1 and 8
     or array_position(p_roles, null) is not null
     or exists(select 1 from unnest(p_roles) as requested(role)
       where role not in ('owner','admin','management','senior_lecturer','lecturer','client','participant','guest')) then
    raise exception 'Invalid roles' using errcode = '22023';
  end if;
  if not own_account and (
    not private.account_role_target_manageable(p_user_id)
    or exists(select 1 from unnest(p_roles) as requested(role)
      where not private.account_assignable_role(role, auth.uid()))
  ) then
    raise exception 'Only subordinate accounts and roles may be assigned' using errcode = '42501';
  end if;
  select array_agg(distinct role order by role) into normalized from unnest(p_roles) as requested(role);
  select active into target_active from public.profiles where id = p_user_id for update;
  if not found then raise exception 'Account not found' using errcode = '22023'; end if;
  select coalesce(array_agg(role order by role), '{}'::text[]) into before_roles
    from public.user_roles where user_id = p_user_id;
  internal_portal := coalesce((select edition = 'internal' from private.installation_identity), false);
  if own_account then
    if not internal_portal or not (before_roles && array['admin','owner'])
       or (select array_agg(role order by role) from unnest(before_roles) as prior(role) where role <> all(own_editable))
          is distinct from
          (select array_agg(role order by role) from unnest(normalized) as proposed(role) where role <> all(own_editable)) then
      raise exception 'Self administrative role changes denied' using errcode = '42501';
    end if;
    if 'lecturer' = any(before_roles) and not (normalized && array['lecturer','senior_lecturer'])
       and exists (
         select 1 from public.job_claims claim
         join public.assignment_sessions slot on slot.claim_id = claim.id
         where claim.lecturer_id = p_user_id and claim.status = 'confirmed'
           and slot.released_at is null and slot.ends_at > clock_timestamp()
       ) then
      raise exception 'Complete or transfer active teaching assignments first' using errcode = '22023';
    end if;
  end if;
  if before_roles && array['admin','owner'] and not normalized && array['admin','owner']
     and not exists (
       select 1 from public.user_roles role
       join public.profiles profile on profile.id = role.user_id
       where role.role in ('admin','owner') and profile.active and profile.id <> p_user_id
     ) then
    raise exception 'Last active administrator protected' using errcode = '22023';
  end if;
  if p_organisation_id is not null then
    if not ('client' = any(normalized)) or not target_active then
      raise exception 'Active client and valid organisation required' using errcode = '22023';
    end if;
    if not private.can_manage_account_client_memberships()
       or (not own_account and not private.account_target_manageable(p_user_id)) then
      raise exception 'Client membership management required' using errcode = '42501';
    end if;
  end if;

  if p_expected_roles is not null then
    if cardinality(p_expected_roles) > 8 or array_position(p_expected_roles, null) is not null
       or exists (select 1 from unnest(p_expected_roles) as expected(role)
         where role not in ('owner','admin','management','senior_lecturer','lecturer','client','participant','guest')) then
      raise exception 'Invalid expected roles' using errcode = '22023';
    end if;
    if before_roles is distinct from
      array(select distinct role from unnest(p_expected_roles) as expected(role) order by role) then
      raise exception 'Account roles changed since review' using errcode = 'PT409';
    end if;
  end if;

  if p_organisation_id is not null then
    perform private.write_account_client_membership(p_user_id, p_organisation_id, false);
  elsif internal_portal and 'client' = any(normalized) and not ('client' = any(before_roles)) then
    perform 1 from public.client_organisation_memberships membership
      join public.organisations organisation on organisation.id = membership.organisation_id
      where membership.user_id = p_user_id and membership.removed_at is null and organisation.archived_at is null
      for share of membership, organisation;
    if not found then raise exception 'Client organisation required' using errcode = '22023'; end if;
  end if;

  delete from public.user_roles where user_id = p_user_id and not role = any(normalized);
  insert into public.user_roles(user_id, role)
    select p_user_id, role from unnest(normalized) as requested(role) on conflict do nothing;
  if before_roles is distinct from normalized then
    insert into public.audit_events(actor_id, action, resource_id, details)
      values(auth.uid(), 'account.roles_changed', p_user_id, jsonb_build_object('before', before_roles, 'after', normalized));
  end if;
  return jsonb_build_object('id', p_user_id, 'roles', to_jsonb(normalized));
end;
$$;

revoke all on function private.apply_account_roles(uuid,text[],uuid,text[]) from public, anon, authenticated, service_role;

create or replace function private.apply_account_roles(p_user_id uuid, p_roles text[], p_organisation_id uuid)
returns jsonb language sql security definer set search_path = '' as $$
  select private.apply_account_roles(p_user_id, p_roles, p_organisation_id, null);
$$;

create function private.set_account_roles_checked(
  p_user_id uuid,
  p_roles text[],
  p_expected_roles text[],
  p_organisation_id uuid,
  p_participant_organisation_id uuid,
  p_participant_class_id uuid
) returns jsonb language plpgsql security definer set search_path = '' as $$
declare
  receipt jsonb;
begin
  if p_expected_roles is null
     or (p_participant_class_id is not null and p_participant_organisation_id is null) then
    raise invalid_parameter_value;
  end if;
  if p_participant_organisation_id is not null then
    if p_user_id = auth.uid() or not private.has_permission('courses.manage') then
      raise insufficient_privilege;
    end if;
    if not coalesce('participant' = any(p_roles), false) then
      raise invalid_parameter_value;
    end if;
  end if;

  receipt := private.apply_account_roles(p_user_id, p_roles, p_organisation_id, p_expected_roles);
  if p_participant_organisation_id is not null then
    perform private.place_managed_participant(
      auth.uid(), p_user_id, p_participant_organisation_id, p_participant_class_id
    );
  end if;
  return receipt;
end;
$$;

create function public.set_account_roles_checked(
  p_user_id uuid,
  p_roles text[],
  p_expected_roles text[],
  p_organisation_id uuid default null,
  p_participant_organisation_id uuid default null,
  p_participant_class_id uuid default null
) returns jsonb language sql security invoker set search_path = '' as $$
  select private.set_account_roles_checked($1, $2, $3, $4, $5, $6);
$$;

revoke all on function private.set_account_roles_checked(uuid,text[],text[],uuid,uuid,uuid),
  public.set_account_roles_checked(uuid,text[],text[],uuid,uuid,uuid)
  from public, anon, authenticated, service_role;
grant execute on function private.set_account_roles_checked(uuid,text[],text[],uuid,uuid,uuid),
  public.set_account_roles_checked(uuid,text[],text[],uuid,uuid,uuid)
  to authenticated;

commit;
