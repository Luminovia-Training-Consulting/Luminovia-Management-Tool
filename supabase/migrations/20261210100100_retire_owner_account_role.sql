begin;

-- Convert the existing top-level membership in place. The account ID,
-- activation status, Auth factors, and all other memberships stay attached.
select pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended('portal-user-activation', 0));
lock table public.user_roles, public.role_permissions, public.invitation_requests in share row exclusive mode;

insert into public.role_permissions (role, permission)
select 'admin', permission from public.role_permissions where role = 'owner'
on conflict do nothing;

-- A current Owner is already subject to the same authenticator policy as
-- Admin. Converting that existing grant does not require re-pairing a device.
-- This transaction locks the role table before replacing the grant trigger.
drop trigger portal_check_privileged_authenticator_role_grant on public.user_roles;
delete from public.user_roles legacy
using public.user_roles administrator
where legacy.role = 'owner' and administrator.role = 'admin'
  and legacy.user_id = administrator.user_id;

update public.user_roles set role = 'admin' where role = 'owner';

create trigger portal_check_privileged_authenticator_role_grant
before insert or update of user_id, role on public.user_roles
for each row when (new.role = 'admin')
execute function private.check_privileged_authenticator_role_grant();

alter table public.user_roles drop constraint user_roles_role_check;
alter table public.user_roles add constraint user_roles_role_check
  check (role in ('admin','management','senior_lecturer','lecturer','client','participant','guest'));

delete from public.role_permissions where role = 'owner';
alter table public.role_permissions add constraint role_permissions_retired_owner_check
  check (role <> 'owner');

-- The old role was already ineligible for invitation. Retain the record
-- without granting Admin or reserving its email against a fresh invitation.
update public.invitation_requests
set status = case when status = 'reserved' then 'failed' else status end,
    completed_at = case when status = 'reserved' then coalesce(completed_at, clock_timestamp()) else completed_at end,
    superseded_at = coalesce(superseded_at, clock_timestamp())
where requested_role = 'owner' and (superseded_at is null or status = 'reserved');

alter table public.invitation_requests add constraint invitation_requests_retired_owner_check
  check (requested_role <> 'owner' or (status <> 'reserved' and superseded_at is not null));

create or replace function private.account_role_rank(p_role text) returns integer
language sql immutable set search_path = '' as $$
  select case p_role
    when 'admin' then 3
    when 'management' then 2
    when 'senior_lecturer' then 1
    when 'lecturer' then 1
    when 'client' then 1
    when 'participant' then 1
    when 'guest' then 1
    else 0 end;
$$;

-- Admins may maintain another account's roles. The separate strict target
-- check for deletion, activation and general account editing stays in force.
create or replace function private.account_role_target_manageable(p_user_id uuid) returns boolean
language sql stable security definer set search_path = '' as $$
  select p_user_id <> auth.uid()
    and private.has_permission('users.roles.manage')
    and (private.account_authority(auth.uid()) = 3
      or private.account_authority(auth.uid()) > coalesce((
        select max(private.account_role_rank(role))
        from public.user_roles where user_id = p_user_id
      ), 0));
$$;

create or replace function private.has_role(p_roles text[]) returns boolean
language sql stable security definer set search_path = '' as $$
  select private.actor_active() and exists (
    select 1 from public.user_roles
    where user_id = auth.uid()
      and (role = any(p_roles) or (role = 'admin'
        and p_roles && array['admin', 'management', 'participant']))
  );
$$;

-- Adjust only the active writer contracts. Immutable announcement revisions
-- keep their original audience, and old Owner-only publications gain no new
-- recipients. Retry uses the same current hierarchy as a new invitation.
do $migration$
declare
  entry record;
  definition text;
begin
  for entry in select * from (values
    ('private.apply_account_roles(uuid,text[],uuid,text[])'::regprocedure,
      $old$role not in ('owner','admin','management','senior_lecturer','lecturer','client','participant','guest')$old$,
      $new$role not in ('admin','management','senior_lecturer','lecturer','client','participant','guest')$new$, 2),
    ('private.apply_account_roles(uuid,text[],uuid,text[])'::regprocedure,
      'cardinality(p_roles) not between 1 and 8', 'cardinality(p_roles) not between 1 and 7', 1),
    ('private.apply_account_roles(uuid,text[],uuid,text[])'::regprocedure,
      'cardinality(p_expected_roles) > 8', 'cardinality(p_expected_roles) > 7', 1),
    ('private.account_users(text,integer,integer)'::regprocedure,
      'private.account_role_target_manageable(p.id) can_change_active',
      'private.account_target_manageable(p.id) can_change_active', 1),
    ('private.manage_announcement(uuid,text,integer,uuid,jsonb)'::regprocedure,
      $old$not in('owner','admin','management','senior_lecturer','lecturer','participant','client')$old$,
      $new$not in('admin','management','senior_lecturer','lecturer','participant','client')$new$, 1),
    ('private.manage_announcement(uuid,text,integer,uuid,jsonb)'::regprocedure,
      $old$jsonb_array_length(p_payload->'audience_roles')>7$old$,
      $new$jsonb_array_length(p_payload->'audience_roles')>6$new$, 1),
    ('private.manage_announcement(uuid,text,integer,uuid,jsonb)'::regprocedure,
      $old$  if r.starts_at>clock_timestamp() then$old$,
      $new$  if 'owner' = any(r.audience_roles) then
    raise exception 'Select a current audience before publishing' using errcode = '22023';
  end if;
  if r.starts_at>clock_timestamp() then$new$, 1),
    ('private.set_authenticator_policy(text)'::regprocedure,
      'All active administrators and owners must pair an authenticator before enforcement',
      'All active administrators must pair an authenticator before enforcement', 1),
    ('private.reserve_invitation_delivery_retry(uuid,text,uuid)'::regprocedure,
      $old$or private.account_authority(actor) <= private.account_role_rank(source.requested_role)$old$,
      $new$or not private.account_assignable_role(source.requested_role, actor)$new$, 1),
    ('private.mail_delivery_failures()'::regprocedure,
      $old$and private.account_authority(auth.uid()) > private.account_role_rank(invitation.requested_role)$old$,
      $new$and private.account_assignable_role(invitation.requested_role, auth.uid())$new$, 1)
  ) as patches(signature, original, revised, occurrences)
  loop
    definition := pg_get_functiondef(entry.signature);
    if cardinality(string_to_array(definition, entry.original)) <> entry.occurrences + 1 then
      raise exception 'Unexpected role contract for %', entry.signature;
    end if;
    execute replace(definition, entry.original, entry.revised);
  end loop;
end;
$migration$;

commit;
