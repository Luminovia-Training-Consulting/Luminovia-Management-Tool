begin;

-- Keep the purchased/granted entitlement separate from its delegated use.
alter table private.company_premium_settings
  add column self_service boolean not null default false,
  add column activation boolean not null default true;

create or replace function private.company_premium_enabled(p_organisation_id uuid)
returns boolean language sql stable security definer set search_path = '' as $$
  select exists (
    select 1 from private.company_premium_settings s
    join public.organisations o on o.id = s.organisation_id
    where o.id = p_organisation_id and o.archived_at is null
      and s.enabled and s.activation
  )
$$;

create or replace function private.lock_company_premium(p_organisation_id uuid)
returns void language plpgsql security definer set search_path = '' as $$
begin
  perform 1 from public.organisations where id = p_organisation_id and archived_at is null for share;
  if not found then raise insufficient_privilege using message = 'Company Premium LMS is OFF'; end if;
  perform 1 from private.company_premium_settings
    where organisation_id = p_organisation_id and enabled and activation for share;
  if not found then raise insufficient_privilege using message = 'Company Premium LMS is OFF'; end if;
end
$$;

create or replace function private.company_course_webhook_premium_current(p_company uuid,p_version integer)
returns boolean language sql stable set search_path = '' as $$
  select p_version is null or exists (
    select 1 from private.company_premium_settings s
    where s.organisation_id = p_company and s.enabled and s.activation and s.version = p_version
  )
$$;

create function private.company_lms_activation_staff()
returns boolean language sql stable security definer set search_path = '' as $$
  select private.has_permission('organisations.manage') and exists (
    select 1 from public.user_roles where user_id = auth.uid() and role in ('admin','management')
  )
$$;

create function private.company_lms_activation(p_organisation_id uuid)
returns jsonb language plpgsql stable security definer set search_path = '' as $$
declare staff boolean := private.company_lms_activation_staff();
begin
  if not private.actor_active() or not exists (select 1 from private.installation_identity where edition = 'internal')
     or not (staff or private.client_has_organisation(p_organisation_id))
     or not exists (select 1 from public.organisations where id = p_organisation_id and archived_at is null)
  then raise insufficient_privilege; end if;
  return (select jsonb_build_object(
    'entitled', coalesce(s.enabled,false), 'active', coalesce(s.enabled and s.activation,false),
    'delegated', coalesce(s.self_service,false), 'version',coalesce(s.version,0),
    'can_delegate',staff
  ) from (values (p_organisation_id)) o(id)
  left join private.company_premium_settings s on s.organisation_id = o.id);
end
$$;

create function private.set_company_lms_activation(p_organisation_id uuid,p_field text,p_enabled boolean,p_expected_version integer)
returns jsonb language plpgsql security definer set search_path = '' as $$
declare current_state jsonb;
begin
  if p_field is null or p_field not in ('delegation','activation') or p_enabled is null or p_expected_version is null or p_expected_version < 0
    then raise invalid_parameter_value; end if;
  perform private.company_lms_activation(p_organisation_id);
  perform 1 from public.organisations where id = p_organisation_id and archived_at is null for update;
  if not found then raise insufficient_privilege; end if;
  if not private.company_lms_activation_staff() then
    perform 1 from public.client_organisation_memberships where user_id = auth.uid()
      and organisation_id = p_organisation_id and removed_at is null for share;
    if not found then raise insufficient_privilege; end if;
  end if;
  current_state := private.company_lms_activation(p_organisation_id);
  if p_field = 'delegation' and not (current_state->>'can_delegate')::boolean then raise insufficient_privilege; end if;
  if p_field = 'activation' and (not (current_state->>'entitled')::boolean or
     not ((current_state->>'can_delegate')::boolean or (current_state->>'delegated')::boolean))
    then raise insufficient_privilege; end if;
  if (current_state->>'version')::integer <> p_expected_version then raise serialization_failure using message = 'LMS settings changed'; end if;
  if (current_state->>case when p_field = 'delegation' then 'delegated' else 'active' end)::boolean = p_enabled then return current_state; end if;
  insert into private.company_premium_settings(organisation_id) values (p_organisation_id) on conflict do nothing;
  update private.company_premium_settings set
    self_service = case when p_field = 'delegation' then p_enabled else self_service end,
    activation = case when p_field = 'activation' then p_enabled else activation end,
    version = version + 1, updated_by = auth.uid(), updated_at = clock_timestamp()
    where organisation_id = p_organisation_id;
  insert into public.audit_events(actor_id,action,resource_id,details)
    values (auth.uid(),'company.lms_' || p_field,p_organisation_id,jsonb_build_object('enabled',p_enabled,'version',p_expected_version+1));
  return private.company_lms_activation(p_organisation_id);
end
$$;

create function public.company_lms_activation(p_organisation_id uuid)
returns jsonb language sql stable security invoker set search_path = '' as $$
  select private.company_lms_activation(p_organisation_id)
$$;
create function public.set_company_lms_activation(p_organisation_id uuid,p_field text,p_enabled boolean,p_expected_version integer)
returns jsonb language sql security invoker set search_path = '' as $$
  select private.set_company_lms_activation(p_organisation_id,p_field,p_enabled,p_expected_version)
$$;
revoke all on function private.company_lms_activation_staff() from public, anon, authenticated, service_role;
revoke all on function private.company_lms_activation(uuid), private.set_company_lms_activation(uuid,text,boolean,integer),
  public.company_lms_activation(uuid), public.set_company_lms_activation(uuid,text,boolean,integer) from public, anon, authenticated, service_role;
grant execute on function private.company_lms_activation(uuid), private.set_company_lms_activation(uuid,text,boolean,integer),
  public.company_lms_activation(uuid), public.set_company_lms_activation(uuid,text,boolean,integer) to authenticated;
commit;
