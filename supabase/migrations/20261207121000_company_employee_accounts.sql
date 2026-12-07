begin;

-- Company employee administration is a purpose-bound view of the existing
-- account and membership model. Linking an organisation never delegates account administration.
create function private.company_employee_accounts(
  p_organisation_id uuid, p_before_at timestamptz, p_before_id uuid, p_limit integer
) returns jsonb
language plpgsql stable security definer set search_path = ''
as $$
declare
  entries jsonb;
  page_size integer;
begin
  if not (private.has_permission('organisations.manage')
    and private.has_permission('users.manage')
    and private.has_permission('users.roles.manage')
    and private.can_manage_account_client_memberships()) then
    raise insufficient_privilege using message = 'Company account administration required';
  end if;
  if p_limit is null or p_limit not between 1 and 50
    or ((p_before_at is null) <> (p_before_id is null))
    or (p_before_at is not null and not isfinite(p_before_at)) then
    raise exception 'Invalid company employee page' using errcode = '22023';
  end if;
  if not exists (select 1 from public.organisations where id = p_organisation_id) then
    raise insufficient_privilege using message = 'Company unavailable';
  end if;

  select coalesce(jsonb_agg(to_jsonb(entry) order by entry.added_at desc, entry.id desc), '[]'::jsonb), count(*)
  into entries, page_size
  from (
    select member.user_id as id, profile.display_name, account.email, profile.active,
      member.created_at as added_at, private.account_target_manageable(member.user_id) as can_manage
    from public.client_organisation_memberships member
    join public.profiles profile on profile.id = member.user_id
    join auth.users account on account.id = member.user_id
    where member.organisation_id = p_organisation_id and member.removed_at is null
      and exists (select 1 from public.user_roles role where role.user_id = member.user_id and role.role = 'client')
      and (p_before_at is null or (member.created_at, member.user_id) < (p_before_at, p_before_id))
    order by member.created_at desc, member.user_id desc
    limit p_limit + 1
  ) entry;
  return jsonb_build_object('items', case when page_size > p_limit then entries - p_limit else entries end,
    'has_more', page_size > p_limit);
end;
$$;

create function public.company_employee_accounts(
  p_organisation_id uuid, p_before_at timestamptz default null, p_before_id uuid default null,
  p_limit integer default 25
) returns jsonb
language sql stable security invoker set search_path = ''
as $$ select private.company_employee_accounts(p_organisation_id, p_before_at, p_before_id, p_limit); $$;

revoke all on function private.company_employee_accounts(uuid,timestamptz,uuid,integer),
  public.company_employee_accounts(uuid,timestamptz,uuid,integer) from public, anon, authenticated, service_role;
grant execute on function private.company_employee_accounts(uuid,timestamptz,uuid,integer),
  public.company_employee_accounts(uuid,timestamptz,uuid,integer) to authenticated;

notify pgrst, 'reload schema';
commit;
