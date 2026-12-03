begin;

-- Company courses may be planned before the teaching content is known.
-- Accept reusable course content or an exact, currently clean material
-- version available to the teaching staff before advertising a new offer.
create function private.company_course_offer_content_ready(
  p_run_id uuid, p_job_id uuid, p_description text
) returns boolean
language sql stable security invoker set search_path = '' as $$
  select not exists (
    select 1
    from public.course_runs run
    join public.course_templates template on template.id = run.template_id
    where run.id = p_run_id
      and run.creation_origin = 'company'
      and (select edition from private.installation_identity) = 'internal'
      and coalesce(p_description, '') !~ '[^[:space:]]'
      and coalesce(template.description, '') !~ '[^[:space:]]'
      and coalesce(template.syllabus, '') !~ '[^[:space:]]'
      and template.building_block_id is null
      and template.building_block_source_id is null
      and not exists (
        select 1 from private.course_resources resource
        join public.document_versions version on version.id = resource.version_id
        join public.documents document on document.id = version.document_id
        where resource.run_id = run.id and resource.removed_at is null
          and resource.audience in ('staff', 'all') and resource.category = 'material'
          and version.status = 'clean' and version.sha256 ~ '^[0-9a-f]{64}$'
          and document.deleted_at is null and document.kind = 'material'
      )
      and not exists (
        select 1 from public.documents document
        join public.document_versions version on version.id = document.current_version_id
        where document.job_id = p_job_id and document.scope = 'job_before'
          and document.deleted_at is null and document.kind = 'material' and document.status = 'clean'
          and version.status = 'clean' and version.sha256 ~ '^[0-9a-f]{64}$'
      )
  );
$$;

-- Check both immediate publishing and publishing a saved draft, without
-- changing existing assignments when a position becomes filled or reopens.
create function private.guard_company_course_offer_content()
returns trigger
language plpgsql security definer set search_path = '' as $$
begin
  if new.course_run_id is null or new.status is distinct from 'published' then return new; end if;
  -- Existing accepted/cancelled claims keep their audited reopening path.
  -- The server also creates urgent replacements from existing assignments.
  if new.urgent_reopened_at is not null then return new; end if;
  if tg_op = 'UPDATE' then
    if old.status = 'published' or exists (
      select 1 from public.job_claims claim where claim.job_id = new.id
    ) then return new; end if;
  end if;
  if not private.company_course_offer_content_ready(new.course_run_id, new.id, new.description) then
    raise exception 'company_offer_content_required' using errcode = '22023';
  end if;
  return new;
end;
$$;

create trigger company_course_offer_content_guard
before insert or update of status on public.jobs
for each row execute function private.guard_company_course_offer_content();

-- Use the same content predicate for initial submission and publication.
-- Material-only requests need a brief containing an exact clean version.
create function private.client_request_teaching_content_ready(p_request_id uuid, p_description text)
returns boolean
language sql stable security invoker set search_path = '' as $$
  select
    coalesce(p_description, '') ~ '[^[:space:]]'
    or exists (
      select 1 from private.client_request_briefs brief
      where brief.request_id = p_request_id and (
        coalesce(brief.content->>'instructions','') ~ '[^[:space:]]'
        or jsonb_array_length(brief.content->'required_documents') > 0
        or exists (
          select 1 from jsonb_array_elements(brief.content->'documents') reference
          join public.document_versions version on version.id = (reference->>'version_id')::uuid
          join public.documents document on document.id = version.document_id
          where reference->>'category' = 'material'
            and version.status = 'clean' and version.sha256 ~ '^[0-9a-f]{64}$'
            and document.deleted_at is null and document.kind = 'material' and document.scope = 'personal'
        )
      )
    );
$$;

-- Run after the request and its optional brief have been recorded. Failure
-- rolls the whole submission back. Internal draft/repeat flows still use the
-- existing private routines and receive the publication check when ready.
create function private.submit_client_request(
  p_organisation_id uuid, p_payload jsonb, p_client_id uuid, p_brief jsonb
) returns uuid
language plpgsql security definer set search_path = '' as $$
declare
  actor_id uuid := auth.uid();
  previous_id uuid;
  request_id uuid;
begin
  if actor_id is null then raise insufficient_privilege; end if;
  -- Use the insert routine's existing lock so concurrent retries can observe
  -- the first committed request before deciding whether validation is new.
  perform pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended('client-request:' || actor_id::text, 0));
  select id into previous_id from private.client_course_requests
  where requested_by = actor_id and client_id = p_client_id;
  if p_brief is null then
    request_id := private.create_client_request(p_organisation_id, p_payload, p_client_id);
  else
    request_id := private.create_client_request_with_brief(p_organisation_id, p_payload, p_client_id, p_brief);
  end if;
  if previous_id is null and (select edition from private.installation_identity) = 'internal'
     and not private.client_request_teaching_content_ready(request_id, p_payload->>'description') then
    raise exception 'company_offer_content_required' using errcode = '22023';
  end if;
  return request_id;
end;
$$;

create or replace function public.create_client_request(p_organisation_id uuid,p_payload jsonb,p_client_id uuid)
returns uuid language sql security invoker set search_path = '' as $$
  select private.submit_client_request(p_organisation_id, p_payload, p_client_id, null);
$$;

create or replace function public.create_client_request_with_brief(p_organisation_id uuid,p_payload jsonb,p_client_id uuid,p_brief jsonb)
returns uuid language sql security invoker set search_path = '' as $$
  select private.submit_client_request(p_organisation_id, p_payload, p_client_id, coalesce(p_brief, 'null'::jsonb));
$$;

revoke all on function private.company_course_offer_content_ready(uuid, uuid, text),
  private.guard_company_course_offer_content(),
  private.client_request_teaching_content_ready(uuid, text),
  private.submit_client_request(uuid, jsonb, uuid, jsonb) from public, anon, authenticated, service_role;
grant execute on function private.submit_client_request(uuid, jsonb, uuid, jsonb) to authenticated;

do $migration$
declare
  definition text;
  readiness_anchor constant text := $sql$'ready', run.archived_at is null$sql$;
  preview_anchor constant text := $sql$  ) into result
  from public.jobs job join public.course_runs run on run.id = job.course_run_id$sql$;
  request_anchor constant text := $sql$ select * into org from public.organisations where id=r.organisation_id and archived_at is null for share;$sql$;
begin
  definition := pg_get_functiondef('private.course_offer_publication_preview(uuid)'::regprocedure);
  if cardinality(string_to_array(definition, readiness_anchor)) <> 2
     or cardinality(string_to_array(definition, preview_anchor)) <> 2 then
    raise exception 'Unexpected course offer publication preview definition';
  end if;
  definition := replace(definition, readiness_anchor, $sql$'ready', content.ready and run.archived_at is null$sql$);
  execute replace(definition, preview_anchor, $sql$  )
    || case when content.ready then '{}'::jsonb else '{"content_ready":false}'::jsonb end
  into result
  from public.jobs job join public.course_runs run on run.id = job.course_run_id
  cross join lateral (
    select private.company_course_offer_content_ready(run.id, job.id, job.description) as ready
  ) content$sql$);

  -- The request is still an editable enquiry at submission. Check its exact
  -- current brief under the existing request row lock at first publication.
  -- Staff-originated commission jobs have explicit creation options.
  definition := pg_get_functiondef('private.publish_client_request(uuid,numeric,text,boolean,timestamptz)'::regprocedure);
  if cardinality(string_to_array(definition, request_anchor)) <> 2 then
    raise exception 'Unexpected client request publication definition';
  end if;
  execute replace(definition, request_anchor, $sql$
 if r.creation_options is null
    and (select edition from private.installation_identity) = 'internal'
    and not private.client_request_teaching_content_ready(r.id, r.payload->>'description') then
   raise exception 'company_offer_content_required' using errcode='22023';
 end if;
 select * into org from public.organisations where id=r.organisation_id and archived_at is null for share;$sql$);
end;
$migration$;

commit;
