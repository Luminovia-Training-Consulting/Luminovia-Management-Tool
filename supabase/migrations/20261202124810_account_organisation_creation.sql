begin;

create table private.account_organisation_creations (
  actor_id uuid not null references auth.users(id) on delete cascade,
  request_id uuid not null,
  name_fingerprint bytea not null,
  organisation_id uuid references public.organisations(id) on delete set null,
  primary key (actor_id, request_id)
);
create index account_organisation_creations_organisation_id
  on private.account_organisation_creations (organisation_id);
alter table private.account_organisation_creations enable row level security;
revoke all on private.account_organisation_creations from public, anon, authenticated, service_role;

create function private.create_account_organisation(p_request_id uuid, p_name text)
returns uuid
language plpgsql
security definer
set search_path = ''
as $$
declare
  actor uuid := auth.uid();
  organisation_name text := regexp_replace(p_name, '^[[:space:]]+|[[:space:]]+$', '', 'g');
  fingerprint bytea;
  previous private.account_organisation_creations%rowtype;
  created_organisation uuid;
begin
  if actor is null or not private.has_permission('organisations.manage') then
    raise exception 'organisations.manage required' using errcode = '42501';
  end if;
  if p_request_id is null or organisation_name is null
      or length(organisation_name) not between 1 and 200 then
    raise exception 'Valid request and organisation name required' using errcode = '22023';
  end if;
  fingerprint := pg_catalog.sha256(pg_catalog.convert_to(organisation_name, 'UTF8'));

  -- Serialize duplicate requests so the standard save and receipt commit together.
  perform pg_catalog.pg_advisory_xact_lock(
    pg_catalog.hashtextextended('account-organisation-create:' || actor::text || ':' || p_request_id::text, 0)
  );
  select receipt.* into previous
  from private.account_organisation_creations receipt
  where receipt.actor_id = actor and receipt.request_id = p_request_id;
  if found then
    if previous.name_fingerprint <> fingerprint then
      raise exception 'Organisation creation request ID conflict' using errcode = '22023';
    end if;
    if previous.organisation_id is null then
      raise exception 'Created organisation was deleted' using errcode = '22023';
    end if;
    return previous.organisation_id;
  end if;

  created_organisation := private.save_organisation(null, jsonb_build_object('name', organisation_name));
  insert into private.account_organisation_creations (actor_id, request_id, name_fingerprint, organisation_id)
  values (actor, p_request_id, fingerprint, created_organisation);
  return created_organisation;
end;
$$;
revoke all on function private.create_account_organisation(uuid, text) from public, anon, authenticated, service_role;
grant execute on function private.create_account_organisation(uuid, text) to authenticated;

create function public.create_account_organisation(p_request_id uuid, p_name text)
returns uuid
language sql
security invoker
set search_path = ''
as $$
  select private.create_account_organisation(p_request_id, p_name);
$$;
revoke all on function public.create_account_organisation(uuid, text) from public, anon, authenticated, service_role;
grant execute on function public.create_account_organisation(uuid, text) to authenticated;

commit;
