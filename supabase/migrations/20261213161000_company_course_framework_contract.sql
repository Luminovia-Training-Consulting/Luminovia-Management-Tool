begin;

-- Keep decisions separate from the immutable, version-bound PDF. A company
-- submission is pending unless explicitly approved. Existing staff filings
-- remain valid until revoked or given an end date.
create table private.organisation_contract_reviews (
  document_id uuid primary key references private.organisation_contract_files(document_id) on delete cascade,
  approved boolean not null,
  valid_until date check (valid_until is null or (approved and isfinite(valid_until)))
);
alter table private.organisation_contract_reviews enable row level security;
revoke all on private.organisation_contract_reviews from public, anon, authenticated, service_role;

create view private.organisation_contract_states as
  select agreement.*, coalesce(review.approved, not agreement.shared_with_company) as approved,
    review.valid_until,
    coalesce(review.approved, not agreement.shared_with_company)
      and (review.valid_until is null or review.valid_until >=
        (statement_timestamp() at time zone org.time_zone)::date) as active
  from private.ready_organisation_contracts agreement
  join public.organisations org on org.id = agreement.organisation_id
  left join private.organisation_contract_reviews review on review.document_id = agreement.id
  where not private.deletion_document_fenced(agreement.id);
revoke all on private.organisation_contract_states from public, anon, authenticated, service_role;

create function private.can_review_organisation_contract()
returns boolean language sql stable set search_path = '' as $$
  select private.has_role(array['admin','management'])
    and private.has_permission('organisations.manage') and private.has_permission('contracts.manage');
$$;
revoke all on function private.can_review_organisation_contract() from public, anon, authenticated, service_role;

create function private.review_organisation_contract(
  p_organisation_id uuid, p_document_id uuid, p_approved boolean, p_valid_until date default null
) returns void language plpgsql security definer set search_path = '' as $$
begin
  perform private.require_organisation_contract_access(p_organisation_id);
  if not private.can_review_organisation_contract() then raise insufficient_privilege; end if;
  if p_approved is null or (p_valid_until is not null and (not p_approved or not isfinite(p_valid_until))) then
    raise exception 'Invalid framework contract decision' using errcode = '22023';
  end if;
  perform pg_advisory_xact_lock_shared(hashtextextended('permanent-deletion', 0));
  perform from public.organisations where id = p_organisation_id and archived_at is null for update;
  if not found or not exists (
    select from private.organisation_contract_states agreement
    where agreement.organisation_id = p_organisation_id and agreement.id = p_document_id
  ) then raise insufficient_privilege; end if;
  insert into private.organisation_contract_reviews(document_id, approved, valid_until)
    values (p_document_id,p_approved,p_valid_until)
    on conflict (document_id) do update set approved = excluded.approved, valid_until = excluded.valid_until
      where (organisation_contract_reviews.approved, organisation_contract_reviews.valid_until)
        is distinct from (excluded.approved, excluded.valid_until);
  if found then
    insert into public.audit_events(actor_id,action,resource_id,details)
      values (auth.uid(),'organisation.contract_reviewed',p_document_id,
        jsonb_build_object('organisation_id',p_organisation_id,'approved',p_approved,'valid_until',p_valid_until));
  end if;
end;
$$;
create function public.review_organisation_contract(
  p_organisation_id uuid, p_document_id uuid, p_approved boolean, p_valid_until date default null
) returns void language sql security invoker set search_path = '' as $$
  select private.review_organisation_contract(p_organisation_id,p_document_id,p_approved,p_valid_until);
$$;
revoke all on function private.review_organisation_contract(uuid,uuid,boolean,date),
  public.review_organisation_contract(uuid,uuid,boolean,date) from public, anon, authenticated, service_role;
grant execute on function private.review_organisation_contract(uuid,uuid,boolean,date),
  public.review_organisation_contract(uuid,uuid,boolean,date) to authenticated;

create or replace function private.organisation_contracts(
  p_organisation_id uuid, p_before_at timestamptz, p_before_id uuid
) returns jsonb language plpgsql stable security definer set search_path = '' as $$
declare
  page_size constant integer := 30;
  items jsonb;
begin
  perform private.require_organisation_contract_access(p_organisation_id);
  if (p_before_at is null) <> (p_before_id is null) then
    raise exception 'Invalid contract cursor' using errcode = '22023';
  end if;
  select coalesce(jsonb_agg(to_jsonb(page) order by page.created_at desc, page.id desc), '[]'::jsonb)
  into items
  from (
    select r.id, r.original_name as file_name, r.created_at, r.approved, r.valid_until, r.active
    from private.organisation_contract_states r
    where r.organisation_id = p_organisation_id
      and (r.shared_with_company or not private.has_role(array['client']))
      and (p_before_at is null or (r.created_at, r.id) < (p_before_at, p_before_id))
    order by r.created_at desc, r.id desc limit page_size + 1
  ) page;
  return jsonb_build_object('items', case when jsonb_array_length(items) > page_size
    then items - page_size else items end, 'has_more', jsonb_array_length(items) > page_size,
    'can_review', private.can_review_organisation_contract());
end;
$$;

-- Only the dedicated organisation agreement register qualifies. In particular,
-- an ordinary employee's personal contract or an unverified upload cannot
-- unlock course planning. Internal staff filings count even if the PDF itself
-- is not shared with company members.
create function private.company_framework_contract_ready(p_organisation_id uuid)
returns boolean language sql stable set search_path = '' as $$
  select exists (
    select from private.organisation_contract_states agreement
    where agreement.organisation_id = p_organisation_id and agreement.active
  );
$$;
revoke all on function private.company_framework_contract_ready(uuid)
  from public, anon, authenticated, service_role;

-- All company authoring paths (templates, creator, JSON, runs and series)
-- acquire this same membership lock. Keep reads and staff planning separate.
create or replace function private.lock_company_course_author(p_organisation_id uuid)
returns void language plpgsql set search_path = '' as $$
begin
  if (select edition from private.installation_identity) is distinct from 'internal'
     or not private.client_has_organisation(p_organisation_id) then
    raise exception 'Company course planning permission required' using errcode = '42501';
  end if;

  perform 1
  from public.client_organisation_memberships membership
  join public.organisations org on org.id = membership.organisation_id
  join public.profiles profile on profile.id = membership.user_id
  join public.user_roles account_role on account_role.user_id = profile.id
  where membership.user_id = auth.uid()
    and membership.organisation_id = p_organisation_id
    and membership.removed_at is null and org.archived_at is null
    and profile.active and account_role.role = 'client'
  for share of profile, account_role, membership, org;
  if not found then
    raise exception 'Company course planning permission required' using errcode = '42501';
  end if;
  if not private.company_framework_contract_ready(p_organisation_id) then
    raise exception 'Company framework contract required' using errcode = 'PT403';
  end if;
end;
$$;

-- Extend the table result while preserving organisation scope and execute grants.
drop function public.client_organisations();
drop function private.client_organisations();

create function private.client_organisations()
returns table(id uuid, name text, has_framework_contract boolean)
language sql stable security definer set search_path = '' as $$
  select o.id, o.name, private.company_framework_contract_ready(o.id)
  from public.organisations o where o.archived_at is null
    and (private.has_permission('finance.gross.read') or private.client_has_organisation(o.id))
  order by o.name, o.id;
$$;
create function public.client_organisations()
returns table(id uuid, name text, has_framework_contract boolean)
language sql stable security invoker set search_path = '' as $$
  select * from private.client_organisations();
$$;
revoke all on function private.client_organisations(), public.client_organisations()
  from public, anon, authenticated, service_role;
grant execute on function private.client_organisations(), public.client_organisations() to authenticated;

commit;
