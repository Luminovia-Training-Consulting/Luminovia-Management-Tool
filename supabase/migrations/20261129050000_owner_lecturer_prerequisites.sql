begin;

-- Owner accounts inherit platform administration permissions but must satisfy
-- the lecturer qualification, CV and contract requirements when teaching.
create or replace function private.takeover_admin_exempt(p_lecturer uuid)
returns boolean language sql stable set search_path = '' as $$
  select exists (
    select 1 from public.user_roles
    where user_id = p_lecturer and role = 'admin'
  );
$$;

commit;
