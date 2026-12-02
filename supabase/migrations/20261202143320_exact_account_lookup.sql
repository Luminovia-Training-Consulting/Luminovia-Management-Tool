begin;

-- Keep the existing administrative boundary and resolve displayed references
-- and Auth UUIDs exactly before falling back to a name or email search.
create or replace function private.account_users(
  p_search text default '', p_limit integer default 50, p_offset integer default 0
) returns jsonb
language plpgsql
stable
security definer
set search_path = ''
as $$
declare
  v_search text;
  v_user_id uuid;
  v_reference text;
begin
  if not private.has_permission('users.manage') then
    raise exception 'users.manage required' using errcode = '42501';
  end if;
  if p_search is null or length(p_search) > 120 or p_limit is null or
     p_offset is null or p_limit not between 1 and 100 or
     p_offset not between 0 and 100000 then
    raise exception 'Invalid pagination' using errcode = '22023';
  end if;
  v_search := btrim(p_search);
  if v_search ~* '^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$' then
    v_user_id := v_search::uuid;
  elsif v_search ~* '^LV(-[0-9a-f]{4}){5}$' then
    v_reference := upper(v_search);
  end if;

  return jsonb_build_object(
    'items', coalesce((
      select jsonb_agg(to_jsonb(record_data))
      from (
        select p.id, p.luminovia_user_id, p.display_name, p.active,
          p.locale, p.time_zone, p.created_at, u.email,
          private.account_role_target_manageable(p.id) can_assign_roles,
          private.account_role_target_manageable(p.id) can_change_active,
          coalesce((
            select jsonb_agg(ur.role order by ur.role)
            from public.user_roles ur where ur.user_id = p.id
          ), '[]'::jsonb) roles
        from public.profiles p
        join auth.users u on u.id = p.id
        where p.id = v_user_id or p.luminovia_user_id = v_reference or (
          v_user_id is null and v_reference is null and (
            position(lower(v_search) in lower(p.display_name)) > 0 or
            position(lower(v_search) in lower(coalesce(u.email, ''))) > 0
          )
        )
        order by p.display_name, p.id
        limit p_limit offset p_offset
      ) record_data
    ), '[]'::jsonb),
    'total', (
      select count(*)
      from public.profiles p
      join auth.users u on u.id = p.id
      where p.id = v_user_id or p.luminovia_user_id = v_reference or (
        v_user_id is null and v_reference is null and (
          position(lower(v_search) in lower(p.display_name)) > 0 or
          position(lower(v_search) in lower(coalesce(u.email, ''))) > 0
        )
      )
    ),
    'limit', p_limit,
    'offset', p_offset
  );
end;
$$;

commit;
