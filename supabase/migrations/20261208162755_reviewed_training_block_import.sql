begin;

-- Source planning and review are private. Public jobs, their linked courses and
-- their native sessions carry only the fields needed by existing workflows.
create table private.training_block_imports (
  job_id uuid primary key references public.jobs(id) on delete cascade,
  course_run_id uuid not null unique references public.course_runs(id) on delete cascade,
  organisation_id uuid not null references public.organisations(id),
  source_key text not null,
  source_version text not null,
  external_id text not null,
  module_key text not null,
  source jsonb not null,
  provisional boolean not null,
  reviewed jsonb not null default '{}'::jsonb,
  version integer not null default 1,
  authorized_publication boolean not null default false,
  unique (organisation_id, source_key, external_id)
);
create index training_import_module on private.training_block_imports (organisation_id, module_key, job_id);

create table private.training_block_internal_schedule (
  organisation_id uuid not null references public.organisations(id),
  source_key text not null,
  external_id text not null,
  source_version text not null,
  source jsonb not null,
  primary key (organisation_id, source_key, external_id)
);

-- Internal planning uses the same content-addressed uploads as jobs but never
-- delegates the manifest or bytes to a lecturer solely from planning access.
create table private.training_block_internal_documents (
  organisation_id uuid not null,
  source_key text not null,
  external_id text not null,
  sha256 text not null check (sha256 ~ '^[0-9a-f]{64}$'),
  document_version_id uuid not null references public.document_versions(id) on delete cascade,
  primary key (organisation_id, source_key, external_id, sha256),
  foreign key (organisation_id, source_key, external_id)
    references private.training_block_internal_schedule on delete cascade
);
create index training_internal_document_versions on private.training_block_internal_documents(document_version_id);
alter table private.training_block_internal_documents enable row level security;
revoke all on private.training_block_internal_documents from public, anon, authenticated, service_role;


create table private.training_module_qualifications (
  organisation_id uuid not null references public.organisations(id),
  module_key text not null,
  lecturer_id uuid not null references public.profiles(id),
  state text not null check (state in ('qualified', 'completed', 'revoked')),
  primary key (organisation_id, module_key, lecturer_id)
);

create table private.training_block_responses (
  job_id uuid not null references private.training_block_imports(job_id) on delete cascade,
  lecturer_id uuid not null references public.profiles(id),
  response text not null check (response in ('interested','reserved')),
  changed_at timestamptz not null default clock_timestamp(),
  primary key (job_id, lecturer_id)
);

create table private.training_block_assignment_approvals (
  job_id uuid not null references private.training_block_imports(job_id) on delete cascade,
  lecturer_id uuid not null references public.profiles(id),
  request_id uuid not null,
  approved_by uuid not null references public.profiles(id),
  reason text not null,
  primary key (job_id, lecturer_id, request_id)
);

create table private.training_block_document_links (
  job_id uuid not null references private.training_block_imports(job_id) on delete cascade,
  sha256 text not null check (sha256 ~ '^[0-9a-f]{64}$'),
  document_version_id uuid not null references public.document_versions(id) on delete cascade,
  release_to_lecturers boolean not null default false,
  primary key (job_id, sha256)
);
create index training_document_version_links on private.training_block_document_links (document_version_id);

alter table private.training_block_imports enable row level security;
alter table private.training_block_internal_schedule enable row level security;
alter table private.training_module_qualifications enable row level security;
alter table private.training_block_responses enable row level security;
alter table private.training_block_assignment_approvals enable row level security;
alter table private.training_block_document_links enable row level security;

revoke all on private.training_block_imports, private.training_block_internal_schedule,
  private.training_module_qualifications, private.training_block_responses,
  private.training_block_assignment_approvals, private.training_block_document_links
from public, anon, authenticated, service_role;

-- These operations belong to internal job and course administrators. Keep the
-- administrator's finance/permission roles independent of ordinary lecturers.
create function private.training_block_manager()
returns boolean language sql stable security definer set search_path = '' as $$
  select private.has_permission('jobs.manage') and private.has_permission('courses.manage')
    and exists (select 1 from private.installation_identity where edition = 'internal')
$$;

-- Offsets must represent the specified Berlin wall time on each individual
-- date. Do not generate any sessions, shift requested times, or infer breaks.
create function private.validate_training_block_sessions(p_sessions jsonb)
returns void language plpgsql stable security invoker set search_path = '' as $$
declare
  item jsonb;
  starts_text text;
  ends_text text;
  starts timestamptz;
  ends timestamptz;
  previous_end timestamptz;
begin
  if jsonb_typeof(p_sessions) is distinct from 'array' then raise invalid_parameter_value; end if;
  if jsonb_array_length(p_sessions) not between 1 and 60 then raise invalid_parameter_value; end if;
  for item in select value from jsonb_array_elements(p_sessions) order by value->>'starts_at' loop
    starts_text := item->>'starts_at';
    ends_text := item->>'ends_at';
    if jsonb_typeof(item) is distinct from 'object' or starts_text is null or ends_text is null
       or starts_text !~ '^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}(:[0-9]{2})?[+]0[12]:00$'
       or ends_text !~ '^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}(:[0-9]{2})?[+]0[12]:00$'
       or (item - 'starts_at' - 'ends_at') <> '{}'::jsonb then
      raise exception 'training_block_invalid_session' using errcode = '22023';
    end if;
    starts := starts_text::timestamptz;
    ends := ends_text::timestamptz;
    if ends <= starts or starts < previous_end
       or (starts at time zone 'Europe/Berlin') <> left(starts_text, -6)::timestamp
       or (ends at time zone 'Europe/Berlin') <> left(ends_text, -6)::timestamp
       or (starts at time zone 'Europe/Berlin')::date <> (ends at time zone 'Europe/Berlin')::date then
      raise exception 'training_block_invalid_session' using errcode = '22023';
    end if;
    previous_end := ends;
  end loop;
exception when datetime_field_overflow or invalid_datetime_format then
  raise exception 'training_block_invalid_session' using errcode = '22023';
end;
$$;

-- Names and path bindings remain private. Equality is verified against the
-- clean native file version when a manager attaches bytes, not on import.
create function private.validate_training_block_documents(p_documents jsonb)
returns void language plpgsql immutable security invoker set search_path = '' as $$
declare
  item jsonb;
begin
  if jsonb_typeof(p_documents) is distinct from 'array' then raise invalid_parameter_value; end if;
  if jsonb_array_length(p_documents) > 24 then raise invalid_parameter_value; end if;
  for item in select value from jsonb_array_elements(p_documents) loop
    if jsonb_typeof(item) is distinct from 'object'
      or coalesce(item->>'name', '') !~ '^[^/\\[:cntrl:]]{1,200}$'
      or coalesce(item->>'path', '') !~ '^[^\\[:cntrl:]]+$'
      or length(item->>'path') > 420
      or item->>'path' ~ '(^/|(^|/)\.\.?(/|$)|:)'
      or right(item->>'path', length(item->>'name') + 1) <> '/' || (item->>'name')
      or coalesce(item->>'sha256', '') !~ '^[0-9a-f]{64}$'
      or jsonb_typeof(item->'bytes') is distinct from 'number'
      or coalesce(item->>'bytes', '') !~ '^[0-9]{1,8}$'
      or (item->>'bytes')::numeric not between 1 and 10485760 then
      raise exception 'training_block_invalid_document' using errcode = '22023';
    end if;
  end loop;
  if exists (select 1 from jsonb_array_elements(p_documents) e group by e->>'sha256' having count(*) > 1) then
    raise exception 'training_block_duplicate_document' using errcode = '22023';
  end if;
end;
$$;

-- The two input collections have separate identity domains. A repeated display
-- title, overlapping block, or a planning copy of an external key is valid.
create function private.validate_training_block_package(p_package jsonb)
returns void language plpgsql stable security invoker set search_path = '' as $$
declare
  jobs jsonb := p_package->'jobs';
  planning jsonb := coalesce(p_package->'internal_schedule', '[]'::jsonb);
  item jsonb;
  field text;
begin
  if jsonb_typeof(p_package) is distinct from 'object' or octet_length(p_package::text) > 2000000
    or p_package->'schema_version' is distinct from '2'::jsonb
    or coalesce(p_package->>'source_key', '') !~ '^[a-z0-9_-]{1,80}$'
    or coalesce(p_package->>'source_version', '') !~ '^[^[:cntrl:]]{1,120}$'
    or jsonb_typeof(jobs) is distinct from 'array' or jsonb_typeof(planning) is distinct from 'array' then
    raise exception 'training_block_invalid_package' using errcode = '22023';
  end if;
  if jsonb_array_length(jobs) not between 1 and 250 or jsonb_array_length(planning) > 500 then
    raise invalid_parameter_value;
  end if;
  if exists (select 1 from jsonb_array_elements(jobs) j group by j->>'external_id' having count(*) > 1)
    or exists (select 1 from jsonb_array_elements(planning) j group by j->>'external_id' having count(*) > 1) then
    raise exception 'training_block_duplicate_key' using errcode = '22023';
  end if;
  for item in select value from jsonb_array_elements(jobs) loop
    if jsonb_typeof(item) is distinct from 'object'
      or coalesce(item->>'external_id', '') !~ '^[^[:cntrl:]]{1,160}$'
      or coalesce(item->>'module_key', '') !~ '^[^[:cntrl:]]{1,100}$'
      or length(btrim(coalesce(item->>'title', ''))) not between 1 and 200
      or coalesce(item->>'department', '') !~ '^[a-z0-9_]{1,48}$'
      or jsonb_typeof(item->'provisional') is distinct from 'boolean'
      or coalesce(item->>'document_status', '') !~ '^[a-zA-Z0-9_-]{1,80}$'
      or length(coalesce(item->>'description', '')) > 12000
      or length(coalesce(item->>'code', '')) > 80 or length(coalesce(item->>'provisional_code', '')) > 80
      or (item ? 'source_notes' and (jsonb_typeof(item->'source_notes') is distinct from 'object'
          or octet_length((item->'source_notes')::text) > 12000))
      or (item ? 'review_flags' and jsonb_typeof(item->'review_flags') is distinct from 'array') then
      raise exception 'training_block_invalid_job' using errcode = '22023';
    end if;
    if exists (select 1 from jsonb_array_elements(coalesce(item->'review_flags', '[]'::jsonb)) f
      where jsonb_typeof(f) <> 'string' or length(f #>> '{}') > 300)
      or jsonb_array_length(coalesce(item->'review_flags', '[]'::jsonb)) > 60 then
      raise invalid_parameter_value;
    end if;
    foreach field in array array['customer_fee_cents','target_margin_cents','lecturer_budget_cents','standard_fee_cents'] loop
      if item->>field is not null and (jsonb_typeof(item->field) <> 'number'
        or item->>field !~ '^[0-9]{1,12}$') then raise invalid_parameter_value; end if;
    end loop;
    perform private.validate_training_block_sessions(item->'sessions');
    perform private.validate_training_block_documents(coalesce(item->'documents', '[]'::jsonb));
  end loop;
  for item in select value from jsonb_array_elements(planning) loop
    if jsonb_typeof(item) is distinct from 'object'
      or coalesce(item->>'external_id', '') !~ '^[^[:cntrl:]]{1,160}$'
      or length(btrim(coalesce(item->>'title', ''))) not between 1 and 200
      or coalesce(item->>'role', '') !~ '^[^[:cntrl:]]{1,80}$'
      or coalesce(item->>'first_date', '') !~ '^[0-9]{4}-[0-9]{2}-[0-9]{2}$'
      or coalesce(item->>'last_date', '') !~ '^[0-9]{4}-[0-9]{2}-[0-9]{2}$' then
      raise exception 'training_block_invalid_internal_schedule' using errcode = '22023';
    end if;
    perform private.validate_training_block_sessions(item->'sessions');
    if item->>'first_date' <> (select min(left(s->>'starts_at', 10)) from jsonb_array_elements(item->'sessions') s)
      or item->>'last_date' <> (select max(left(s->>'starts_at', 10)) from jsonb_array_elements(item->'sessions') s) then
      raise invalid_parameter_value;
    end if;
    perform private.validate_training_block_documents(coalesce(item->'documents', '[]'::jsonb));
  end loop;
end;
$$;

-- Compare complete timestamp sets, never date spans or names alone. Native
-- courses with another title on the same schedule are parallel candidates;
-- they do not prove a duplicate source identity.
create function private.training_block_native_candidates(p_organisation_id uuid,p_item jsonb)
returns table (candidate_count bigint, title_matches bigint)
language sql stable security definer set search_path = '' as $$
  with desired as (
    select array_agg(tstzrange((slot->>'starts_at')::timestamptz, (slot->>'ends_at')::timestamptz, '[)')
      order by (slot->>'starts_at')::timestamptz) as slots,
      lower(regexp_replace(btrim(p_item->>'title'), '[[:space:]]+', ' ', 'g')) as title
    from jsonb_array_elements(p_item->'sessions') slot
  ), candidates as (
    select d.title = lower(regexp_replace(btrim(coalesce(j.title,t.title)), '[[:space:]]+', ' ', 'g'))
      or d.title = lower(regexp_replace(btrim(t.title), '[[:space:]]+', ' ', 'g')) as matches
    from public.course_runs run
    join public.course_templates t on t.id = run.template_id
    left join public.jobs j on j.course_run_id = run.id
    cross join desired d
    cross join lateral (
      select array_agg(tstzrange(s.starts_at,s.ends_at,'[)') order by s.starts_at,s.ends_at) as slots
      from (
        select starts_at,ends_at from public.job_sessions where job_id = j.id
        union all
        select starts_at,ends_at from public.course_sessions where course_run_id = run.id and j.id is null
      ) s
    ) native
    where run.organisation_id = p_organisation_id
      and not exists (select 1 from private.training_block_imports b where b.course_run_id = run.id)
      and native.slots = d.slots
  ) select count(*),count(*) filter (where matches) from candidates
$$;


-- Preview fingerprints the proposed package and the relevant saved source
-- decisions. Manual review fields are deliberately never overwritten.
create function private.preview_training_block_import(p_organisation_id uuid, p_package jsonb)
returns jsonb language plpgsql stable security definer set search_path = '' as $$
declare
  blocks jsonb;
  planning jsonb;
begin
  if not private.training_block_manager() then raise insufficient_privilege; end if;
  if not exists (select 1 from public.organisations where id = p_organisation_id and archived_at is null) then
    raise invalid_parameter_value;
  end if;
  perform private.validate_training_block_package(p_package);
  select jsonb_agg(jsonb_build_object(
    'external_id', item->>'external_id', 'job_id', prev.job_id,
    'decision', case when prev.job_id is not null then case when prev.source = item then 'unchanged' else 'changed' end
      when matches.title_matches > 0 then 'review_existing' else 'new' end,
    'candidate_count', coalesce(matches.candidate_count, 0),
    'review_warning', case when matches.title_matches > 0 then 'existing_title_and_sessions'
      when matches.candidate_count > 0 then 'parallel_candidates' end,
    'session_count', jsonb_array_length(item->'sessions'), 'provisional', (item->>'provisional')::boolean,
    'changed_fields', case when prev.source is null or prev.source = item then '[]'::jsonb else
      (select coalesce(jsonb_agg(key order by key), '[]'::jsonb) from jsonb_object_keys(item || prev.source) key
       where item->key is distinct from prev.source->key) end
  ) order by item->>'external_id') into blocks
  from jsonb_array_elements(p_package->'jobs') item
  left join private.training_block_imports prev on prev.organisation_id = p_organisation_id
    and prev.source_key = p_package->>'source_key' and prev.external_id = item->>'external_id'
  left join lateral private.training_block_native_candidates(p_organisation_id,item) matches on prev.job_id is null;

  select coalesce(jsonb_agg(jsonb_build_object(
    'external_id', item->>'external_id',
    'decision', case when prev.external_id is null then 'new' when prev.source = item then 'unchanged' else 'changed' end
  ) order by item->>'external_id'), '[]'::jsonb) into planning
  from jsonb_array_elements(coalesce(p_package->'internal_schedule', '[]'::jsonb)) item
  left join private.training_block_internal_schedule prev on prev.organisation_id = p_organisation_id
    and prev.source_key = p_package->>'source_key' and prev.external_id = item->>'external_id';

  return jsonb_build_object('review_token', encode(sha256(convert_to(
    jsonb_build_array(p_organisation_id, p_package, blocks, planning)::text, 'UTF8')), 'hex'),
    'blocks', blocks, 'internal_rows', jsonb_array_length(planning), 'internal_changes', planning);
end;
$$;

-- Each accepted input row creates one native template, run, draft and exactly
-- the provided sessions in one transaction. This path does not invoke any
-- publication, assignment, invitation, billing, or delivery routines.
create function private.import_training_blocks(p_organisation_id uuid, p_package jsonb, p_review_token text)
returns jsonb language plpgsql security definer set search_path = '' as $$
declare
  preview jsonb;
  v_item jsonb;
  v_template_id uuid;
  v_run_id uuid;
  v_job_id uuid;
  imported integer := 0;
begin
  if not private.training_block_manager() then raise insufficient_privilege; end if;
  if coalesce(p_review_token, '') !~ '^[0-9a-f]{64}$' then raise invalid_parameter_value; end if;
  perform pg_advisory_xact_lock(hashtextextended('training-block-import:' || p_organisation_id::text, 0));
  perform 1 from public.organisations where id = p_organisation_id and archived_at is null for share;
  if not found then raise invalid_parameter_value; end if;
  preview := private.preview_training_block_import(p_organisation_id, p_package);
  if preview->>'review_token' <> p_review_token and (
    exists (select 1 from jsonb_array_elements(preview->'blocks') e where e->>'decision' in ('new','changed'))
    or exists (select 1 from jsonb_array_elements(preview->'internal_changes') e where e->>'decision' <> 'unchanged')
  ) then raise exception 'training_block_preview_changed' using errcode = '40001'; end if;

  for v_item in select value from jsonb_array_elements(p_package->'jobs') loop
    if not exists (select 1 from jsonb_array_elements(preview->'blocks') b where
      b->>'external_id' = v_item->>'external_id' and b->>'decision' = 'new') then continue; end if;
    insert into public.course_templates(title, owner_organisation_id)
    values (btrim(v_item->>'title'), p_organisation_id) returning id into v_template_id;
    insert into public.course_runs(template_id, organisation_id, time_zone, creation_origin)
    values (v_template_id, p_organisation_id, 'Europe/Berlin', 'staff') returning id into v_run_id;
    insert into public.course_sessions(course_run_id, starts_at, ends_at)
    select v_run_id, (slot->>'starts_at')::timestamptz, (slot->>'ends_at')::timestamptz
    from jsonb_array_elements(v_item->'sessions') slot;
    insert into public.jobs(course_run_id, title, description, customer_name, delivery_type,
      time_zone, status, amount, total_amount, currency, rate_unit, terms, requires_contract, created_by)
    values (v_run_id, btrim(v_item->>'title'), '', 'Luminovia Management', 'online',
      'Europe/Berlin', 'draft', 0, 0, 'EUR', 'fixed_total', '', true, auth.uid()) returning id into v_job_id;
    insert into public.job_sessions(job_id, course_session_id, starts_at, ends_at)
    select v_job_id, s.id, s.starts_at, s.ends_at from public.course_sessions s where s.course_run_id = v_run_id;
    insert into private.training_block_imports(job_id, course_run_id, organisation_id, source_key,
      source_version, external_id, module_key, source, provisional)
    values (v_job_id, v_run_id, p_organisation_id, p_package->>'source_key', p_package->>'source_version',
      v_item->>'external_id', v_item->>'module_key', v_item, (v_item->>'provisional')::boolean);
    insert into public.audit_events(actor_id, action, resource_id, details)
    values (auth.uid(), 'training_block.imported', v_job_id, jsonb_build_object('source_version', p_package->>'source_version'));
    imported := imported + 1;
  end loop;

  insert into private.training_block_internal_schedule(organisation_id,source_key,external_id,source_version,source)
  select p_organisation_id, p_package->>'source_key', item->>'external_id', p_package->>'source_version', item
  from jsonb_array_elements(coalesce(p_package->'internal_schedule','[]'::jsonb)) item
  on conflict (organisation_id, source_key, external_id) do nothing;
  return private.preview_training_block_import(p_organisation_id, p_package) || jsonb_build_object('imported', imported);
end;
$$;


-- Native document and exact version policies supplement the original file
-- rules only for authorized import attachments. The normal file gateway
-- rechecks both policies immediately before delivering validated bytes.
create function private.training_block_attachment_access(p_document_id uuid, p_version_id uuid)
returns boolean language sql stable security definer set search_path = '' as $$
  select private.actor_active() and exists (
    select 1
    from public.document_versions v
    join public.documents d on d.id = v.document_id
    where d.id = p_document_id and (p_version_id is null or v.id = p_version_id)
      and d.current_version_id = v.id and d.deleted_at is null
      and d.scope = 'personal' and d.kind = 'material' and d.status = 'clean'
      and v.status = 'clean'
      and (
        (private.training_block_manager() and exists (
          select 1 from private.training_block_internal_documents note
          where note.document_version_id = v.id and note.sha256 = v.sha256
        ))
        or exists (
          select 1 from private.training_block_document_links link
          where v.id = link.document_version_id and v.sha256 = link.sha256 and (
            private.training_block_manager()
            or (link.release_to_lecturers and private.lecturer_actor() and private.can_read_job(link.job_id)
              and exists (select 1 from public.job_claims claim where claim.job_id = link.job_id
                and claim.lecturer_id = auth.uid() and claim.status = 'confirmed'))
          )
        )
      )
  )
$$;

-- Keep one permissive SELECT policy per role and resource. The existing
-- restrictive deletion policies continue to constrain both access paths.
alter policy documents_read on public.documents using (
  private.can_access_document(id) or private.training_block_attachment_access(id, null)
);
alter policy versions_read on public.document_versions using (
  private.can_access_document(document_id) or private.training_block_attachment_access(document_id, id)
);

create function private.training_block_eligibility(p_job_id uuid, p_lecturer_id uuid)
returns text language sql stable security definer set search_path = '' as $$
  select coalesce((
    select case
      when job.status <> 'published' or block.provisional or not block.authorized_publication
        or (job.claim_deadline is not null and job.claim_deadline <= statement_timestamp())
        or exists (select 1 from public.job_sessions s where s.job_id = job.id and s.starts_at <= statement_timestamp())
        or private.job_lecturer_blocked(job.id, p_lecturer_id) then 'unavailable'
      when qualification.state = 'completed' then 'self_claim'
      when qualification.state = 'qualified' then 'reserve'
      else 'interest'
    end
    from private.training_block_imports block
    join public.jobs job on job.id = block.job_id
    left join private.training_module_qualifications qualification on qualification.organisation_id = block.organisation_id
      and qualification.module_key = block.module_key and qualification.lecturer_id = p_lecturer_id
    where block.job_id = p_job_id
  ), 'unavailable')
$$;

-- These reviewed fields are the only source of native commercial terms. A
-- future session and the native required contract still govern assignment.
create function private.training_block_publication_ready(p_block private.training_block_imports)
returns boolean language sql stable security invoker set search_path = '' as $$
  select not p_block.provisional
    and nullif(btrim(p_block.reviewed->>'title'), '') is not null
    and nullif(btrim(p_block.reviewed->>'description'), '') is not null
    and nullif(btrim(p_block.reviewed->>'terms'), '') is not null
    and coalesce((p_block.reviewed->>'lecturer_fee_cents')::bigint, 0) > 0
    and coalesce(p_block.reviewed->>'delivery_type', '') in ('online','onsite')
    and (nullif(btrim(p_block.reviewed->>'code'), '') is not null
      or coalesce((p_block.reviewed->>'code_reviewed_unknown')::boolean,false))
    and exists (select 1 from public.job_sessions s where s.job_id = p_block.job_id)
    and not exists (select 1 from public.job_sessions s where s.job_id = p_block.job_id
      and s.starts_at <= statement_timestamp())
$$;

create function private.training_block_review(p_job_id uuid)
returns jsonb language plpgsql stable security definer set search_path = '' as $$
declare
  block private.training_block_imports;
  job public.jobs;
  manager boolean := private.training_block_manager();
  actor uuid := auth.uid();
  result jsonb;
  docs jsonb;
begin
  if not private.actor_active() then return null; end if;
  select * into block from private.training_block_imports b where b.job_id = p_job_id;
  if not found or (not manager and (not private.lecturer_actor() or not private.can_read_job(p_job_id))) then
    return null;
  end if;
  select * into job from public.jobs where id = p_job_id;
  if not manager and job.status not in ('published','filled') and not exists (
    select 1 from public.job_claims c where c.job_id = job.id and c.lecturer_id = actor and c.status = 'confirmed'
  ) then return null; end if;
  if manager then
    select coalesce(jsonb_agg(item || jsonb_build_object(
      'document_id', v.document_id, 'document_version_id', v.id,
      'release_to_lecturers', coalesce(link.release_to_lecturers, false)
    ) order by item->>'name'), '[]'::jsonb) into docs
    from jsonb_array_elements(coalesce(block.source->'documents', '[]'::jsonb)) item
    left join private.training_block_document_links link on link.job_id = job.id and link.sha256 = item->>'sha256'
    left join public.document_versions v on v.id = link.document_version_id;
  else
    select coalesce(jsonb_agg(jsonb_build_object('name', v.original_name, 'document_id', v.document_id,
      'document_version_id', v.id) order by v.original_name), '[]'::jsonb) into docs
    from private.training_block_document_links link
    join public.document_versions v on v.id = link.document_version_id
    where link.job_id = job.id and private.training_block_attachment_access(v.document_id, v.id);
  end if;
  select jsonb_build_object(
    'job_id', job.id, 'version', block.version, 'status', job.status,
    'title', case when manager then coalesce(block.reviewed->>'title', job.title) else job.title end,
    'code', case when manager then coalesce(block.reviewed->>'code',block.source->>'code') else nullif(block.reviewed->>'code','') end,
    'department', block.source->>'department',
    'description', case when manager then coalesce(block.reviewed->>'description',block.source->>'description','') else job.description end,
    'terms', case when manager then block.reviewed->>'terms' else job.terms end,
    'provisional', block.provisional,
    'document_status', case when manager then block.source->>'document_status'
      when jsonb_array_length(docs) > 0 then 'released' else 'unavailable' end,
    'documents', docs,
    'sessions', coalesce(jsonb_agg(jsonb_build_object('starts_at', s.starts_at, 'ends_at', s.ends_at)
      order by s.starts_at) filter (where s.id is not null),'[]'::jsonb),
    'scheduled_minutes', coalesce(sum(extract(epoch from s.ends_at - s.starts_at))/60,0),
    'lecturer_fee_cents', case when manager then (block.reviewed->>'lecturer_fee_cents')::bigint
      else (job.total_amount * 100)::bigint end,
    'currency', job.currency, 'rate_unit', job.rate_unit, 'contact', 'Luminovia Management', 'course_assistance', null,
    'response', coalesce((select response from private.training_block_responses where job_id = job.id and lecturer_id = actor),'none'),
    'eligibility', private.training_block_eligibility(job.id, actor), 'management', manager,
    'delivery_type', case when manager then block.reviewed->>'delivery_type' else job.delivery_type end,
    'location', case when manager then block.reviewed->>'location' else job.location end
  ) into result
  from public.job_sessions s where s.job_id = job.id;
  if manager then
    result := result || jsonb_build_object(
      'external_id', block.external_id, 'source_version',block.source_version, 'module_key', block.module_key,
      'provisional_code', block.source->>'provisional_code',
      'code_reviewed_unknown',coalesce((block.reviewed->>'code_reviewed_unknown')::boolean,false),
      'review_flags', coalesce(block.source->'review_flags', '[]'::jsonb),
      'source_notes', coalesce(block.source->'source_notes', '{}'::jsonb),
      'customer_fee_cents',block.source->'customer_fee_cents', 'target_margin_cents',block.source->'target_margin_cents',
      'lecturer_budget_cents',block.source->'lecturer_budget_cents', 'standard_fee_cents',block.source->'standard_fee_cents',
      'publication_ready', private.training_block_publication_ready(block),
      'responses', coalesce((
        select jsonb_agg(jsonb_build_object('lecturer_id', r.lecturer_id,
          'name', p.display_name, 'response', r.response) order by r.changed_at, r.lecturer_id)
        from private.training_block_responses r join public.profiles p on p.id = r.lecturer_id
        where r.job_id = job.id
      ),'[]'::jsonb)
    );
  end if;
  return result;
end;
$$;

create function private.list_training_block_imports(p_organisation_id uuid)
returns jsonb language plpgsql stable security definer set search_path = '' as $$
begin
  if not private.training_block_manager() then raise insufficient_privilege; end if;
  return coalesce((
    select jsonb_agg(jsonb_build_object(
      'job_id', b.job_id, 'external_id', b.external_id, 'title', coalesce(b.reviewed->>'title', j.title),
      'code', coalesce(b.reviewed->>'code', b.source->>'code'), 'department', b.source->>'department', 'status', j.status, 'provisional', b.provisional,
      'session_count', times.session_count, 'scheduled_minutes', times.scheduled_minutes,
      'starts_at', times.starts_at, 'ends_at', times.ends_at
    ) order by times.starts_at, b.external_id)
    from private.training_block_imports b join public.jobs j on j.id = b.job_id
    cross join lateral (
      select count(*) as session_count, coalesce(sum(extract(epoch from ends_at-starts_at))/60,0) as scheduled_minutes,
        min(starts_at) as starts_at,max(ends_at) as ends_at from public.job_sessions where job_id = j.id
    ) times
    where b.organisation_id = p_organisation_id
  ),'[]'::jsonb);
end;
$$;

-- Enrich a visible page of native offers in one bounded lookup. Drafts,
-- source IDs, import files and internal planning never appear in this result.
create function private.list_training_block_offers(p_job_ids uuid[])
returns jsonb language plpgsql stable security definer set search_path = '' as $$
begin
  if not private.actor_active() then raise insufficient_privilege; end if;
  if p_job_ids is null or cardinality(p_job_ids) > 100 then raise invalid_parameter_value; end if;
  return coalesce((
    select jsonb_agg(jsonb_build_object(
      'job_id', b.job_id, 'code', nullif(b.reviewed->>'code',''), 'department', b.source->>'department',
      'status', j.status, 'provisional', b.provisional, 'session_count', times.session_count,
      'scheduled_minutes', times.scheduled_minutes, 'starts_at', times.starts_at, 'ends_at', times.ends_at
    ) order by times.starts_at,b.job_id)
    from private.training_block_imports b join public.jobs j on j.id = b.job_id
    cross join lateral (
      select count(*) as session_count, coalesce(sum(extract(epoch from ends_at-starts_at))/60,0) as scheduled_minutes,
        min(starts_at) as starts_at,max(ends_at) as ends_at from public.job_sessions where job_id = j.id
    ) times
    where b.job_id = any(p_job_ids) and j.status in ('published','filled') and private.can_read_job(j.id)
  ),'[]'::jsonb);
end;
$$;


create function private.training_block_internal_schedule(p_organisation_id uuid)
returns jsonb language plpgsql stable security definer set search_path = '' as $$
begin
  if not private.training_block_manager() then raise insufficient_privilege; end if;
  return coalesce((
    select jsonb_agg(p.source || jsonb_build_object('documents', coalesce((
      select jsonb_agg(item || jsonb_build_object(
        'document_id',v.document_id,'document_version_id',v.id
      ) order by item->>'name')
      from jsonb_array_elements(coalesce(p.source->'documents','[]'::jsonb)) item
      left join private.training_block_internal_documents link on link.organisation_id = p.organisation_id
        and link.source_key = p.source_key and link.external_id = p.external_id and link.sha256 = item->>'sha256'
      left join public.document_versions v on v.id = link.document_version_id
    ),'[]'::jsonb)) order by p.source->>'first_date',p.external_id)
    from private.training_block_internal_schedule p where p.organisation_id = p_organisation_id
  ),'[]'::jsonb);
end;
$$;


-- Associate an already scanned, exact version to an administrative planning
-- row, with the same hash and size verification as job-linked uploads.
create function private.bind_training_block_internal_documents(p_organisation_id uuid,p_links jsonb)
returns jsonb language plpgsql security definer set search_path = '' as $$
declare
  link jsonb;
  plan private.training_block_internal_schedule;
  matched public.document_versions;
begin
  if not private.training_block_manager() then raise insufficient_privilege; end if;
  if jsonb_typeof(p_links) is distinct from 'array' then raise invalid_parameter_value; end if;
  if jsonb_array_length(p_links) > 500 or octet_length(p_links::text) > 200000 then raise invalid_parameter_value; end if;
  for link in select value from jsonb_array_elements(p_links) loop
    if coalesce(link->>'sha256','') !~ '^[0-9a-f]{64}$'
      or coalesce(link->>'external_id','') !~ '^[^[:cntrl:]]{1,160}$'
      or (link - 'sha256' - 'external_id' - 'document_version_id') <> '{}'::jsonb then
      raise invalid_parameter_value;
    end if;
    select * into strict plan from private.training_block_internal_schedule p
    where p.organisation_id = p_organisation_id and p.external_id = link->>'external_id' for share;
    select v.* into matched
    from public.document_versions v join public.documents d on d.id = v.document_id
    cross join lateral jsonb_array_elements(coalesce(plan.source->'documents', '[]'::jsonb)) file
    where v.id = (link->>'document_version_id')::uuid and d.current_version_id = v.id
      and d.deleted_at is null and d.status = 'clean' and v.status = 'clean'
      and d.scope = 'personal' and d.kind = 'material' and v.mime_type = 'application/pdf'
      and v.sha256 = file->>'sha256' and v.sha256 = link->>'sha256'
      and v.size_bytes = (file->>'bytes')::bigint
      and (d.owner_id = auth.uid() or private.training_block_attachment_access(d.id, v.id))
    for share of d, v;
    if not found then raise exception 'training_block_document_not_verified' using errcode = '22023'; end if;
    insert into private.training_block_internal_documents(organisation_id,source_key,external_id,sha256,document_version_id)
    values (plan.organisation_id,plan.source_key,plan.external_id,link->>'sha256',matched.id)
    on conflict (organisation_id,source_key,external_id,sha256) do update
      set document_version_id=excluded.document_version_id;
  end loop;
  insert into public.audit_events(actor_id,action,resource_id,details)
  values (auth.uid(),'training_block.internal_documents',p_organisation_id,jsonb_build_object('count',jsonb_array_length(p_links)));
  return private.training_block_internal_schedule(p_organisation_id);
exception when no_data_found or too_many_rows then
  raise exception 'training_block_internal_row_not_unique' using errcode = '22023';
end;
$$;


-- Detect alternate native entry points for the same run and protect the
-- exact reviewed terms from a generic publication or pricing edit.
create function private.guard_training_block_offer()
returns trigger language plpgsql security definer set search_path = '' as $$
declare
  block private.training_block_imports;
begin
  if tg_op = 'UPDATE' then
    select * into block from private.training_block_imports where job_id = old.id;
    if found and new.course_run_id is distinct from block.course_run_id then
      raise exception 'training_block_course_immutable' using errcode = '22023';
    end if;
  end if;
  select * into block from private.training_block_imports where course_run_id = new.course_run_id;
  if not found then return new; end if;
  if new.id <> block.job_id then raise exception 'training_block_offer_exists' using errcode = '22023'; end if;
  if new.status in ('published','filled') then
    if not block.authorized_publication or block.provisional
      or new.title is distinct from block.reviewed->>'title'
      or new.description is distinct from block.reviewed->>'description'
      or new.terms is distinct from block.reviewed->>'terms'
      or new.amount is distinct from (block.reviewed->>'lecturer_fee_cents')::numeric / 100
      or new.total_amount is distinct from new.amount or new.rate_unit <> 'fixed_total' or new.currency <> 'EUR' then
      raise exception 'training_block_review_required' using errcode = '22023';
    end if;
  end if;
  if tg_op = 'UPDATE' and old.status in ('published','filled') and new.status not in ('published','filled') then
    update private.training_block_imports set authorized_publication = false where job_id = block.job_id;
  end if;
  return new;
end;
$$;
create trigger training_block_offer_guard before insert or update on public.jobs
for each row execute function private.guard_training_block_offer();

-- Keep customer price planning away from native commission or invoice
-- calculation paths. The accepted lecturer snapshot is owned by jobs.
create function private.guard_training_block_commission()
returns trigger language plpgsql security definer set search_path = '' as $$
begin
  if exists (select 1 from private.training_block_imports where job_id = new.job_id) then
    raise exception 'training_block_has_fixed_reviewed_fee' using errcode = '22023';
  end if;
  return new;
end;
$$;
create trigger training_block_commission_guard before insert or update on private.job_commission_offers
for each row execute function private.guard_training_block_commission();

-- Attached uploads stay owned by the native file subsystem. Each approved
-- binding is limited to the exact clean version, byte count and hash.
create function private.bind_training_block_documents(p_job_id uuid, p_links jsonb)
returns void language plpgsql security definer set search_path = '' as $$
declare
  link jsonb;
  matched public.document_versions;
begin
  if jsonb_typeof(p_links) is distinct from 'array' then raise invalid_parameter_value; end if;
  if jsonb_array_length(p_links) > 24 or exists (
    select 1 from jsonb_array_elements(p_links) e group by e->>'sha256' having count(*) > 1
  ) then raise invalid_parameter_value; end if;
  for link in select value from jsonb_array_elements(p_links) loop
    if coalesce(link->>'sha256','') !~ '^[0-9a-f]{64}$'
      or jsonb_typeof(link->'release_to_lecturers') is distinct from 'boolean'
      or (link ? 'confirm_current_version' and jsonb_typeof(link->'confirm_current_version') is distinct from 'boolean')
      or (link - 'sha256' - 'document_version_id' - 'release_to_lecturers' - 'confirm_current_version') <> '{}'::jsonb then
      raise invalid_parameter_value;
    end if;
    select v.* into matched
    from public.document_versions v join public.documents d on d.id = v.document_id
    join private.training_block_imports b on b.job_id = p_job_id
    cross join lateral jsonb_array_elements(coalesce(b.source->'documents', '[]'::jsonb)) file
    where v.id = (link->>'document_version_id')::uuid and d.current_version_id = v.id
      and d.deleted_at is null and d.status = 'clean' and v.status = 'clean'
      and d.scope = 'personal' and d.kind = 'material' and v.mime_type = 'application/pdf'
      and v.sha256 = file->>'sha256' and v.sha256 = link->>'sha256'
      and v.size_bytes = (file->>'bytes')::bigint
      and (d.owner_id = auth.uid() or private.training_block_attachment_access(d.id, v.id))
    for share of d, v;
    if not found then raise exception 'training_block_document_not_verified' using errcode = '22023'; end if;
    if (link->>'release_to_lecturers')::boolean and not coalesce((link->>'confirm_current_version')::boolean,false)
      and not exists (select 1 from private.training_block_document_links previous
        where previous.job_id=p_job_id and previous.sha256=link->>'sha256'
          and previous.document_version_id=matched.id and previous.release_to_lecturers) then
      raise exception 'training_block_confirm_document_version' using errcode = '22023';
    end if;
    insert into private.training_block_document_links(job_id,sha256,document_version_id,release_to_lecturers)
    values (p_job_id,link->>'sha256',matched.id,(link->>'release_to_lecturers')::boolean)
    on conflict (job_id,sha256) do update set document_version_id=excluded.document_version_id,
      release_to_lecturers=excluded.release_to_lecturers;
  end loop;
end;
$$;


-- Native operations may duplicate a run using its template. These particular
-- templates are owned by the imported block and must pass source review again
-- before becoming the basis of another offer.
create function private.guard_training_block_template_reuse()
returns trigger language plpgsql security definer set search_path = '' as $$
begin
  if exists (
    select 1 from private.training_block_imports b join public.course_runs existing on existing.id = b.course_run_id
    where existing.template_id = new.template_id and existing.id <> new.id
  ) then raise exception 'training_block_template_is_source_bound' using errcode = '22023'; end if;
  return new;
end;
$$;
create trigger training_block_template_reuse_guard before insert or update of template_id on public.course_runs
for each row execute function private.guard_training_block_template_reuse();

-- Review is versioned independently of the original immutable import. The
-- caller must explicitly supply approved publishable text and a concrete fee.
create function private.review_training_block(
  p_job_id uuid, p_expected_version integer, p_action text, p_details jsonb
) returns jsonb language plpgsql security definer set search_path = '' as $$
<<reviewed_training>>
declare
  block private.training_block_imports;
  job public.jobs;
  reviewed jsonb;
  provisional boolean;
  details_key text;
  reason text := btrim(coalesce(p_details->>'reason',''));
  field_limit integer;
begin
  if not private.training_block_manager() then raise insufficient_privilege; end if;
  if p_action is null or p_action not in ('review','publish','withdraw')
    or jsonb_typeof(p_details) is distinct from 'object' or octet_length(p_details::text) > 40000
    or length(reason) > 1000 then raise invalid_parameter_value; end if;
  -- Match the assignment path's job-before-block lock ordering.
  select * into job from public.jobs where id = p_job_id for update;
  select * into block from private.training_block_imports where job_id = p_job_id for update;
  if not found then raise invalid_parameter_value; end if;
  if block.version is distinct from p_expected_version then
    raise exception 'training_block_review_changed' using errcode = '40001';
  end if;
  if p_action = 'withdraw' then
    if job.status <> 'published' or length(reason) < 5
      or (p_details - 'reason') <> '{}'::jsonb then raise invalid_parameter_value; end if;
    perform private.manage_job_offer(job.id,'draft', job.lifecycle_version, gen_random_uuid(), jsonb_build_object('reason',reason));
  else
    reviewed := block.reviewed;
    provisional := block.provisional;
    for details_key in select jsonb_object_keys(p_details) loop
      if details_key not in ('title','code','description','terms','lecturer_fee_cents',
        'clear_provisional','reason','document_links','delivery_type','location','code_reviewed_unknown')
        or (job.status <> 'draft' and details_key not in ('document_links','reason')) then
        raise invalid_parameter_value;
      end if;
      field_limit := case details_key when 'title' then 200 when 'code' then 80
        when 'description' then 12000 when 'terms' then 12000 when 'location' then 500 end;
      if field_limit is not null then
        if jsonb_typeof(p_details->details_key) <> 'string'
          or length(p_details->>details_key) > field_limit
          or (details_key in ('title','description','terms') and btrim(p_details->>details_key) = '') then
          raise invalid_parameter_value;
        end if;
        reviewed := reviewed || jsonb_build_object(details_key, btrim(p_details->>details_key));
      elsif details_key = 'lecturer_fee_cents' then
        if jsonb_typeof(p_details->details_key) is distinct from 'number'
          or coalesce(p_details->>details_key,'') !~ '^[1-9][0-9]{0,11}$' then raise invalid_parameter_value; end if;
        reviewed := reviewed || jsonb_build_object(details_key, p_details->details_key);
      elsif details_key = 'delivery_type' then
        if jsonb_typeof(p_details->details_key) is distinct from 'string'
          or p_details->>details_key not in ('online','onsite') then raise invalid_parameter_value; end if;
        reviewed := reviewed || jsonb_build_object(details_key,p_details->details_key);
      elsif details_key = 'code_reviewed_unknown' then
        if jsonb_typeof(p_details->details_key) is distinct from 'boolean' then raise invalid_parameter_value; end if;
        reviewed := reviewed || jsonb_build_object(details_key,p_details->details_key);
      elsif details_key = 'clear_provisional' then
        if jsonb_typeof(p_details->details_key) is distinct from 'boolean' then raise invalid_parameter_value; end if;
        if (p_details->>details_key)::boolean then
          if length(reason) < 5 then raise invalid_parameter_value; end if;
          provisional := false;
        end if;
      elsif details_key = 'document_links' then
        perform private.bind_training_block_documents(job.id,p_details->details_key);
      end if;
    end loop;
    update private.training_block_imports set reviewed = reviewed_training.reviewed,
      provisional = reviewed_training.provisional where job_id = job.id
    returning * into block;
    if p_action = 'publish' then
      if job.status <> 'draft' or not private.training_block_publication_ready(block) then
        raise exception 'training_block_publication_incomplete' using errcode = '22023';
      end if;
      update private.training_block_imports set authorized_publication = true where job_id = job.id;
      update public.jobs set title = block.reviewed->>'title', description = block.reviewed->>'description',
        terms = block.reviewed->>'terms', amount = (block.reviewed->>'lecturer_fee_cents')::numeric / 100,
        total_amount = (block.reviewed->>'lecturer_fee_cents')::numeric / 100,
        delivery_type = coalesce(block.reviewed->>'delivery_type', job.delivery_type),
        location = coalesce(block.reviewed->>'location', job.location)
      where id = job.id returning * into job;
      update public.course_templates set title = job.title, description = job.description
      where id = (select template_id from public.course_runs where id = block.course_run_id);
      update public.course_runs set delivery_type = job.delivery_type, venue = job.location where id = block.course_run_id;
      perform private.manage_job_offer(job.id,'published', job.lifecycle_version, gen_random_uuid(), '{}'::jsonb);
    end if;
  end if;
  update private.training_block_imports set version = version + 1 where job_id = job.id;
  insert into public.audit_events(actor_id,action,resource_id,details)
  values (auth.uid(),'training_block.' || p_action,job.id,jsonb_build_object(
    'previous_version',block.version,'reason',reason,'lecturer_fee_cents',block.reviewed->'lecturer_fee_cents',
    'provisional',block.provisional));
  return private.training_block_review(job.id);
end;
$$;

-- One first-assignment review per module can be pending at a time. An
-- expired/withdrawn offer or released assignment does not block a fresh try.
create function private.training_first_block_in_progress(p_job_id uuid,p_lecturer_id uuid,p_include_response boolean)
returns boolean language sql stable security definer set search_path = '' as $$
  select exists (
    select 1
    from private.training_block_imports current_block
    join private.training_block_imports prior on prior.organisation_id = current_block.organisation_id
      and prior.module_key = current_block.module_key and prior.job_id <> current_block.job_id
    join public.jobs job on job.id = prior.job_id
    where current_block.job_id = p_job_id and (
      (p_include_response and job.status = 'published' and prior.authorized_publication
        and (job.claim_deadline is null or job.claim_deadline > statement_timestamp())
        and exists (
          select 1 from private.training_block_responses response where response.job_id = prior.job_id
            and response.lecturer_id = p_lecturer_id and response.response = 'reserved'
        )
        and exists (select 1 from public.job_sessions s where s.job_id = prior.job_id and s.starts_at > statement_timestamp()))
      or exists (
        select 1 from public.job_claims claim join public.assignment_sessions s on s.claim_id = claim.id
        where claim.job_id = prior.job_id and claim.lecturer_id = p_lecturer_id and claim.status = 'confirmed'
          and s.released_at is null and s.ends_at > statement_timestamp()
      )
    )
  )
$$;


-- An expression of interest never writes a claim. A first-session request
-- requires current module qualification, and remains nonbinding until reviewed.
create function private.respond_to_training_block(p_job_id uuid,p_action text)
returns jsonb language plpgsql security definer set search_path = '' as $$
declare
  actor uuid := auth.uid();
  eligibility text;
  desired_response text;
begin
  if not private.lecturer_actor() or not private.can_read_job(p_job_id) then raise insufficient_privilege; end if;
  if p_action is null or p_action not in ('interest','reserve') then raise invalid_parameter_value; end if;
  perform pg_advisory_xact_lock(hashtextextended(actor::text,0));
  perform 1 from public.jobs where id = p_job_id for update;
  eligibility := private.training_block_eligibility(p_job_id, actor);
  if eligibility = 'unavailable' or (p_action = 'reserve' and eligibility <> 'reserve') then raise insufficient_privilege; end if;
  if p_action = 'reserve' and private.training_first_block_in_progress(p_job_id,actor,true) then
    raise exception 'training_block_first_review_in_progress' using errcode = '22023';
  end if;
  desired_response := case when p_action = 'reserve' then 'reserved' else 'interested' end;
  insert into private.training_block_responses(job_id,lecturer_id,response)
  values (p_job_id,actor,desired_response)
  on conflict (job_id,lecturer_id) do update set response = excluded.response, changed_at = clock_timestamp()
  where training_block_responses.response is distinct from excluded.response;
  if found then
    insert into public.audit_events(actor_id,action,resource_id,details)
    values (actor,'training_block.' || desired_response,p_job_id,'{}'::jsonb);
  end if;
  return private.training_block_review(p_job_id);
end;
$$;

-- The same actor lock is held by native claims and staff assignment, so a
-- module revocation cannot race a commit. Completion records an explicit
-- manager assessment and requires a prior completed teaching block.
create function private.set_training_module_qualification(
  p_job_id uuid, p_lecturer_id uuid, p_state text, p_reason text
) returns jsonb language plpgsql security definer set search_path = '' as $$
declare
  block private.training_block_imports;
  reason text := btrim(coalesce(p_reason,''));
  previous_state text;
begin
  if not private.training_block_manager() or not private.has_permission('qualifications.verify') then
    raise insufficient_privilege;
  end if;
  if p_lecturer_id is null or p_state is null or p_state not in ('qualified','completed','revoked')
    or length(reason) not between 5 and 1000 then raise invalid_parameter_value; end if;
  perform pg_advisory_xact_lock(hashtextextended(p_lecturer_id::text,0));
  select * into block from private.training_block_imports where job_id = p_job_id;
  if not found then raise invalid_parameter_value; end if;
  if not private.lecturer_user(p_lecturer_id) and p_state <> 'revoked' then raise insufficient_privilege; end if;
  select state into previous_state from private.training_module_qualifications
  where organisation_id = block.organisation_id and module_key = block.module_key and lecturer_id = p_lecturer_id;
  if p_state = 'completed' and (
    previous_state is null or previous_state = 'revoked' or not exists (
      select 1 from private.training_block_imports b join public.job_claims claim on claim.job_id = b.job_id
      where b.organisation_id = block.organisation_id and b.module_key = block.module_key
        and claim.lecturer_id = p_lecturer_id and claim.status = 'confirmed'
        and exists (select 1 from public.assignment_sessions s where s.claim_id = claim.id and s.released_at is null)
        and not exists (select 1 from public.assignment_sessions s where s.claim_id = claim.id
          and s.released_at is null and s.ends_at > statement_timestamp())
    )
  ) then raise exception 'training_block_completed_assignment_required' using errcode = '22023'; end if;
  insert into private.training_module_qualifications(organisation_id,module_key,lecturer_id,state)
  values (block.organisation_id,block.module_key,p_lecturer_id,p_state)
  on conflict (organisation_id,module_key,lecturer_id) do update set state = excluded.state;
  if previous_state is distinct from p_state then
    insert into public.audit_events(actor_id,action,resource_id,details)
    values (auth.uid(),'training_block.module_qualification',p_job_id,jsonb_build_object(
      'lecturer_id',p_lecturer_id,'previous_state',previous_state,'state',p_state,'reason',reason));
  end if;
  return jsonb_build_object('state',p_state);
end;
$$;

-- Every native route that confirms a lecturer reaches this trigger. An exact
-- reviewed manual request is a prerequisite for the first block; it does not
-- waive the native contract, status, fee snapshot, or schedule rules.
create function private.guard_training_block_claim()
returns trigger language plpgsql security definer set search_path = '' as $$
declare
  block private.training_block_imports;
  eligibility text;
begin
  if new.status <> 'confirmed' then return new; end if;
  if tg_op = 'UPDATE' then
    if old.status = 'confirmed' and old.job_id = new.job_id and old.lecturer_id = new.lecturer_id then return new; end if;
  end if;
  select * into block from private.training_block_imports where job_id = new.job_id;
  if not found then return new; end if;
  eligibility := private.training_block_eligibility(new.job_id,new.lecturer_id);
  if new.lecturer_id = auth.uid() and private.lecturer_actor() and eligibility = 'self_claim' then
    return new;
  end if;
  if not private.training_block_manager() or eligibility not in ('reserve','self_claim')
    or (eligibility = 'reserve' and private.training_first_block_in_progress(new.job_id,new.lecturer_id,false))
    or not exists (select 1 from private.training_block_assignment_approvals approval
      where approval.job_id = new.job_id and approval.lecturer_id = new.lecturer_id
        and approval.approved_by = auth.uid() and approval.request_id = new.idempotency_key) then
    raise exception 'training_block_assignment_review_required' using errcode = '42501';
  end if;
  return new;
end;
$$;
create trigger training_block_claim_guard before insert or update of status,job_id,lecturer_id on public.job_claims
for each row execute function private.guard_training_block_claim();

create function private.confirm_training_block_assignment(
  p_job_id uuid,p_lecturer_id uuid,p_version integer,p_request_id uuid,p_reason text
) returns jsonb language plpgsql security definer set search_path = '' as $$
declare
  job public.jobs;
  block private.training_block_imports;
  existing public.job_claims;
  auth_reason text := btrim(coalesce(p_reason,''));
  eligibility text;
  result jsonb;
begin
  if not private.training_block_manager() then raise insufficient_privilege; end if;
  if p_lecturer_id is null or p_request_id is null or length(auth_reason) not between 5 and 1000 then
    raise invalid_parameter_value;
  end if;
  perform pg_advisory_xact_lock(hashtextextended(p_lecturer_id::text,0));
  select * into existing from public.job_claims where lecturer_id=p_lecturer_id and idempotency_key=p_request_id;
  if found then
    if existing.job_id <> p_job_id then return jsonb_build_object('status','idempotency_conflict'); end if;
    if not exists (select 1 from private.training_block_assignment_approvals a where a.job_id = p_job_id
      and a.lecturer_id = p_lecturer_id and a.request_id = p_request_id) then raise insufficient_privilege; end if;
    return jsonb_build_object('status',existing.status,'claim_id',existing.id);
  end if;
  select * into job from public.jobs where id = p_job_id for update;
  select * into block from private.training_block_imports where job_id = p_job_id for share;
  if not found then raise invalid_parameter_value; end if;
  if block.version is distinct from p_version then
    raise exception 'training_block_review_changed' using errcode = '40001';
  end if;
  eligibility := private.training_block_eligibility(p_job_id,p_lecturer_id);
  if eligibility not in ('reserve','self_claim') or (eligibility = 'reserve' and not exists (
    select 1 from private.training_block_responses r where r.job_id = p_job_id
      and r.lecturer_id = p_lecturer_id and r.response = 'reserved'
  )) then raise insufficient_privilege; end if;
  insert into private.training_block_assignment_approvals(job_id,lecturer_id,request_id,approved_by,reason)
  values (p_job_id,p_lecturer_id,p_request_id,auth.uid(),auth_reason);
  result := private.manual_assign_job(p_job_id,p_lecturer_id,job.terms_version,job.lifecycle_version,p_request_id);
  if result->>'status' = 'confirmed' then
    insert into public.audit_events(actor_id,action,resource_id,details)
    values (auth.uid(),'training_block.assignment_confirmed',p_job_id,jsonb_build_object(
      'lecturer_id',p_lecturer_id,'claim_id',result->'claim_id','reason',auth_reason));
  else
    delete from private.training_block_assignment_approvals
    where job_id=p_job_id and lecturer_id=p_lecturer_id and request_id=p_request_id;
  end if;
  return result;
end;
$$;


-- The exposed API uses security-invoker wrappers. Privileged implementations
-- check policy before accessing private state and cannot be called by anon.
-- Keep the private package body off URLs and access logs. PostgREST exposes
-- this VOLATILE wrapper by POST while the validation itself remains read-only.
create function public.preview_training_block_import(p_organisation_id uuid,p_package jsonb)
returns jsonb language sql volatile security invoker set search_path = '' as $$
  select private.preview_training_block_import(p_organisation_id,p_package)
$$;
create function public.import_training_blocks(p_organisation_id uuid,p_package jsonb,p_review_token text)
returns jsonb language sql security invoker set search_path = '' as $$
  select private.import_training_blocks(p_organisation_id,p_package,p_review_token)
$$;
create function public.training_block_review(p_job_id uuid)
returns jsonb language sql stable security invoker set search_path = '' as $$
  select private.training_block_review(p_job_id)
$$;
create function public.list_training_block_imports(p_organisation_id uuid)
returns jsonb language sql stable security invoker set search_path = '' as $$
  select private.list_training_block_imports(p_organisation_id)
$$;
create function public.training_block_internal_schedule(p_organisation_id uuid)
returns jsonb language sql stable security invoker set search_path = '' as $$
  select private.training_block_internal_schedule(p_organisation_id)
$$;
create function public.review_training_block(p_job_id uuid,p_expected_version integer,p_action text,p_details jsonb)
returns jsonb language sql security invoker set search_path = '' as $$
  select private.review_training_block(p_job_id,p_expected_version,p_action,p_details)
$$;
create function public.respond_to_training_block(p_job_id uuid,p_action text)
returns jsonb language sql security invoker set search_path = '' as $$
  select private.respond_to_training_block(p_job_id,p_action)
$$;
create function public.set_training_module_qualification(p_job_id uuid,p_lecturer_id uuid,p_state text,p_reason text)
returns jsonb language sql security invoker set search_path = '' as $$
  select private.set_training_module_qualification(p_job_id,p_lecturer_id,p_state,p_reason)
$$;
create function public.confirm_training_block_assignment(
  p_job_id uuid,p_lecturer_id uuid,p_version integer,p_request_id uuid,p_reason text
) returns jsonb language sql security invoker set search_path = '' as $$
  select private.confirm_training_block_assignment(p_job_id,p_lecturer_id,p_version,p_request_id,p_reason)
$$;

revoke all on function private.training_block_manager(), private.validate_training_block_sessions(jsonb),
  private.validate_training_block_documents(jsonb), private.validate_training_block_package(jsonb),
  private.training_block_native_candidates(uuid,jsonb), private.training_block_eligibility(uuid,uuid), private.training_block_publication_ready(private.training_block_imports),
  private.guard_training_block_offer(), private.guard_training_block_commission(),
  private.guard_training_block_template_reuse(), private.bind_training_block_documents(uuid,jsonb),
  private.guard_training_block_claim(), private.training_first_block_in_progress(uuid,uuid,boolean),
  private.training_block_attachment_access(uuid,uuid),
  private.preview_training_block_import(uuid,jsonb), public.preview_training_block_import(uuid,jsonb),
  private.import_training_blocks(uuid,jsonb,text), public.import_training_blocks(uuid,jsonb,text),
  private.training_block_review(uuid), public.training_block_review(uuid),
  private.list_training_block_imports(uuid), public.list_training_block_imports(uuid),
  private.training_block_internal_schedule(uuid), public.training_block_internal_schedule(uuid),
  private.review_training_block(uuid,integer,text,jsonb), public.review_training_block(uuid,integer,text,jsonb),
  private.respond_to_training_block(uuid,text), public.respond_to_training_block(uuid,text),
  private.set_training_module_qualification(uuid,uuid,text,text), public.set_training_module_qualification(uuid,uuid,text,text),
  private.confirm_training_block_assignment(uuid,uuid,integer,uuid,text),
  public.confirm_training_block_assignment(uuid,uuid,integer,uuid,text)
from public, anon, authenticated, service_role;
grant execute on function private.training_block_attachment_access(uuid,uuid),
  private.preview_training_block_import(uuid,jsonb), public.preview_training_block_import(uuid,jsonb),
  private.import_training_blocks(uuid,jsonb,text), public.import_training_blocks(uuid,jsonb,text),
  private.training_block_review(uuid), public.training_block_review(uuid),
  private.list_training_block_imports(uuid), public.list_training_block_imports(uuid),
  private.training_block_internal_schedule(uuid), public.training_block_internal_schedule(uuid),
  private.review_training_block(uuid,integer,text,jsonb), public.review_training_block(uuid,integer,text,jsonb),
  private.respond_to_training_block(uuid,text), public.respond_to_training_block(uuid,text),
  private.set_training_module_qualification(uuid,uuid,text,text), public.set_training_module_qualification(uuid,uuid,text,text),
  private.confirm_training_block_assignment(uuid,uuid,integer,uuid,text),
  public.confirm_training_block_assignment(uuid,uuid,integer,uuid,text)
to authenticated;

create function public.bind_training_block_internal_documents(p_organisation_id uuid,p_links jsonb)
returns jsonb language sql security invoker set search_path = '' as $$
  select private.bind_training_block_internal_documents(p_organisation_id,p_links)
$$;
revoke all on function private.bind_training_block_internal_documents(uuid,jsonb),
  public.bind_training_block_internal_documents(uuid,jsonb) from public, anon, authenticated, service_role;
grant execute on function private.bind_training_block_internal_documents(uuid,jsonb),
  public.bind_training_block_internal_documents(uuid,jsonb) to authenticated;


create function public.list_training_block_offers(p_job_ids uuid[])
returns jsonb language sql stable security invoker set search_path = '' as $$
  select private.list_training_block_offers(p_job_ids)
$$;
revoke all on function private.list_training_block_offers(uuid[]), public.list_training_block_offers(uuid[])
from public, anon, authenticated, service_role;
grant execute on function private.list_training_block_offers(uuid[]), public.list_training_block_offers(uuid[]) to authenticated;


notify pgrst, 'reload schema';
commit;
