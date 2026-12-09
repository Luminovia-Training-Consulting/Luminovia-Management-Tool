begin;

create table private.course_json_import_receipts (
  actor_id uuid not null references public.profiles(id) on delete cascade,
  request_id uuid not null,
  request_digest bytea not null check (octet_length(request_digest) = 32),
  template_id uuid,
  course_run_id uuid,
  job_id uuid,
  published boolean not null,
  primary key (actor_id,request_id)
);
alter table private.course_json_import_receipts enable row level security;
revoke all on private.course_json_import_receipts from public,anon,authenticated,service_role;

-- Keep receipts until account deletion so retrying an old package cannot
-- recreate an intentionally deleted course or offer.
alter function private.deletion_scope(text,uuid) rename to deletion_scope_before_portable_course_json;
create function private.deletion_scope(p_kind text,p_id uuid) returns jsonb
language plpgsql stable security definer set search_path = '' as $$
declare
  scope jsonb := private.deletion_scope_before_portable_course_json(p_kind,p_id);
begin
  if p_kind = 'account' then
    scope := private.deletion_add_scope(scope,'private.course_json_import_receipts',
      format('x.actor_id=%L::uuid',p_id));
  end if;
  return scope;
end;
$$;
revoke all on function private.deletion_scope(text,uuid),
  private.deletion_scope_before_portable_course_json(text,uuid) from public,anon,authenticated,service_role;
create trigger permanent_deletion_fence before insert or update or delete
  on private.course_json_import_receipts for each row execute function private.guard_permanent_deletion();

create function private.require_course_json_management() returns void
language plpgsql stable security invoker set search_path = '' as $$
begin
  if (select edition from private.installation_identity) is distinct from 'internal'
      or not private.has_role(array['admin','management'])
      or not private.has_permission('courses.manage') then
    raise insufficient_privilege using message = 'Course exchange requires Internal management access';
  end if;
end;
$$;
revoke all on function private.require_course_json_management() from public,anon,authenticated,service_role;

create function private.course_json_topic_ids(p_topics jsonb) returns uuid[]
language plpgsql volatile security invoker set search_path = '' as $$
declare
  topic jsonb;
  resolved uuid[] := array[]::uuid[];
  matches uuid[];
begin
  if jsonb_typeof(p_topics) is distinct from 'array' or jsonb_array_length(p_topics) > 50 then
    raise invalid_parameter_value using message = 'Too many course topics or invalid topic list';
  end if;
  for topic in select value from jsonb_array_elements(p_topics)
    order by value->>'kind',value->>'label_de',value->>'label_en'
  loop
    if jsonb_typeof(topic) is distinct from 'object'
        or (topic - array['kind','label_de','label_en']) <> '{}'::jsonb
        or jsonb_typeof(topic->'kind') is distinct from 'string'
        or jsonb_typeof(topic->'label_de') is distinct from 'string'
        or jsonb_typeof(topic->'label_en') is distinct from 'string'
        or length(trim(topic->>'kind')) not between 1 and 80
        or length(trim(topic->>'label_de')) not between 1 and 200
        or length(trim(topic->>'label_en')) not between 1 and 200 then
      raise invalid_parameter_value using message = 'Invalid course topic';
    end if;
    select array(select t.id from public.topics t where t.archived_at is null
      and t.kind collate "C" = trim(topic->>'kind') collate "C"
      and t.label_de collate "C" = trim(topic->>'label_de') collate "C"
      and t.label_en collate "C" = trim(topic->>'label_en') collate "C"
      order by t.id limit 2 for share) into matches;
    if cardinality(matches) <> 1 or matches[1] = any(resolved) then
      raise invalid_parameter_value using message = 'Course topics must each match one active destination topic';
    end if;
    resolved := array_append(resolved,matches[1]);
  end loop;
  return resolved;
end;
$$;

-- Matches the browser's UTF-8 transfer identity. Scope is part of the key so
-- attaching one copy to an offer never changes another share of the same bytes.
create function private.course_json_upload_key(
  p_request_id uuid,p_audience text,p_name text,p_mime text,p_sha256 text
) returns uuid language sql immutable strict security invoker set search_path = '' as $$
  with key_digest as (
    select extensions.digest(convert_to('course-json-material-v1','UTF8')
      || decode('00','hex') || convert_to(p_request_id::text,'UTF8')
      || decode('00','hex') || convert_to(p_audience,'UTF8')
      || decode('00','hex') || convert_to(p_name,'UTF8')
      || decode('00','hex') || convert_to(p_mime,'UTF8')
      || decode('00','hex') || convert_to(p_sha256,'UTF8'),'sha256') bytes
  )
  select (substr(encode(bytes,'hex'),1,12) || '8' || substr(encode(bytes,'hex'),14,3)
    || to_hex(((get_byte(bytes,8) >> 4) & 3) | 8) || substr(encode(bytes,'hex'),18,15))::uuid
  from key_digest;
$$;
revoke all on function private.course_json_topic_ids(jsonb),
  private.course_json_upload_key(uuid,text,text,text,text) from public,anon,authenticated,service_role;

create function private.course_json_export(
  p_template_id uuid,p_run_id uuid,p_job_id uuid,p_include_budget boolean,p_include_materials boolean,
  p_include_assignee boolean
) returns jsonb
language plpgsql stable security definer set search_path = '' set timezone = 'UTC' as $$
declare
  source_template public.course_templates%rowtype;
  source_run public.course_runs%rowtype;
  source_job public.jobs%rowtype;
  course jsonb;
  run jsonb;
  offer jsonb;
  sessions jsonb;
  topics jsonb;
  planning_budget jsonb;
  delivery jsonb;
  materials jsonb := '[]'::jsonb;
  job_materials jsonb := '[]'::jsonb;
  organisation_name text;
  linked_course boolean;
begin
  perform private.require_course_json_management();
  if num_nonnulls(p_template_id,p_run_id,p_job_id) <> 1
      or p_include_budget is null or p_include_materials is null or p_include_assignee is null then
    raise invalid_parameter_value using message = 'Choose a single course or offer to export';
  end if;

  if p_job_id is not null then
    offer := private.course_json_offer_export(p_job_id);
    if not p_include_assignee then offer := offer - 'assignee'; end if;
    select * into source_job from public.jobs where id = p_job_id;
    if not found or offer is null then
      raise insufficient_privilege using message = 'Offer unavailable for exchange';
    end if;
    linked_course := (offer->>'linked_course')::boolean;
    p_run_id := source_job.course_run_id;
  end if;

  if p_run_id is not null then
    select * into source_run from public.course_runs where id = p_run_id;
    if not found or not private.can_read_course_run(p_run_id) then
      raise insufficient_privilege using message = 'Course unavailable for exchange';
    end if;
    p_template_id := source_run.template_id;
  end if;

  if p_job_id is not null and linked_course is false then
    course := jsonb_build_object('title',source_job.title,'description',source_job.description);
    select organisation.name into organisation_name from public.organisations organisation
    where organisation.id = source_run.organisation_id;
    if organisation_name is null and length(btrim(source_job.customer_name)) between 1 and 200 then
      organisation_name := btrim(source_job.customer_name);
    end if;
    select coalesce(jsonb_agg(jsonb_build_object('starts_at',slot.starts_at,'ends_at',slot.ends_at)
      order by slot.starts_at,slot.id),'[]'::jsonb) into sessions
    from (select id,starts_at,ends_at from public.job_sessions where job_id = p_job_id
      order by starts_at,id limit 61) slot;
    run := jsonb_build_object('time_zone',source_job.time_zone,'delivery_type',source_job.delivery_type,
      'sessions',sessions);
    if source_job.delivery_type = 'onsite' and nullif(btrim(source_job.location),'') is not null
        and length(source_job.location) <= 500 and source_job.location !~* '([[:alpha:]][[:alnum:]+.-]*://|www\.)' then
      run := run || jsonb_build_object('venue',source_job.location);
    end if;
  else
    select * into source_template from public.course_templates where id = p_template_id;
    if not found or not private.can_read_course_template(p_template_id) then
      raise insufficient_privilege using message = 'Course template unavailable for exchange';
    end if;
    select organisation.name into organisation_name from public.organisations organisation
    where organisation.id = case when p_run_id is null then source_template.owner_organisation_id
                       else source_run.organisation_id end;
    course := jsonb_build_object('title',source_template.title,'description',source_template.description,
      'syllabus',source_template.syllabus,'prerequisites',source_template.prerequisites,
      'exam_required',source_template.exam_required);
    if p_include_budget then
      planning_budget := private.course_template_planning_budget(p_template_id);
      if planning_budget is not null then
        course := course || jsonb_build_object('planning_budget',planning_budget);
      end if;
    end if;
    if p_run_id is not null then
      select coalesce(jsonb_agg(jsonb_build_object('starts_at',slot.starts_at,'ends_at',slot.ends_at)
        order by slot.starts_at,slot.id),'[]'::jsonb) into sessions
      from (select id,starts_at,ends_at from public.course_sessions where course_run_id = p_run_id
        order by starts_at,id limit 61) slot;
      -- Carry plain onsite locations. Old online venue fields may contain
      -- access links or codes, which stay in the source installation.
      run := jsonb_build_object('time_zone',source_run.time_zone,'delivery_type',source_run.delivery_type,
        'teaching_language',source_run.teaching_language,'exam_required',coalesce((
          select settings.required from private.course_exam_settings settings where settings.run_id = p_run_id
        ),false),'sessions',sessions);
      if source_run.delivery_type = 'onsite' and nullif(btrim(source_run.venue),'') is not null
          and length(source_run.venue) <= 500 and source_run.venue !~* '([[:alpha:]][[:alnum:]+.-]*://|www\.)' then
        run := run || jsonb_build_object('venue',source_run.venue);
      end if;
      delivery := private.course_json_delivery_export(p_run_id);
      if delivery is not null then run := run || jsonb_build_object('delivery',delivery); end if;
    end if;
  end if;

  if run is not null and jsonb_array_length(sessions) not between 1 and 60 then
    raise invalid_parameter_value using message = 'Course exchange requires between 1 and 60 dated sessions';
  end if;

  select coalesce(jsonb_agg(jsonb_build_object('kind',topic.kind,'label_de',topic.label_de,
    'label_en',topic.label_en) order by topic.kind,topic.label_de,topic.label_en),'[]'::jsonb)
    into topics
  from public.topics topic
  join (
    select topic_id from public.course_template_topics where template_id = p_template_id
      and (p_job_id is null or linked_course)
    union
    select topic_id from public.job_requirements where job_id = p_job_id and not linked_course
  ) selected on selected.topic_id = topic.id;
  if jsonb_array_length(topics) > 50 then
    raise invalid_parameter_value using message = 'Course exchange allows at most 50 topics';
  end if;
  course := course || jsonb_build_object('topics',topics);

  if p_include_materials and p_run_id is not null and (p_job_id is null or linked_course) then
    select coalesce(jsonb_agg(jsonb_build_object('id',attached.id,'name',attached.original_name,
      'sha256',attached.sha256,'size_bytes',attached.size_bytes,'audience',attached.audience,
      'category',attached.category) order by attached.id),'[]'::jsonb) into materials
    from (
      select resource.id,resource.audience,resource.category,file.original_name,file.sha256,file.size_bytes
      from private.course_resources resource
      join public.document_versions file on file.id = resource.version_id
      where resource.run_id = p_run_id and resource.removed_at is null
        and resource.category in ('material','report')
        and not private.deletion_document_fenced(file.document_id)
        and private.standard_course_material_version(resource.version_id)
        and not exists (select 1 from private.course_attendance_evidence evidence where evidence.resource_id = resource.id)
        and private.course_resource_allowed(resource.id)
      order by resource.id limit 11
    ) attached;
  end if;
  if p_include_materials and p_job_id is not null then
    select coalesce(jsonb_agg(jsonb_build_object('id',attached.id,'version_id',attached.version_id,
      'name',attached.original_name,'sha256',attached.sha256,'size_bytes',attached.size_bytes,
      'audience',attached.scope,'category','material') order by attached.id),'[]'::jsonb) into job_materials
    from (
      select document.id,file.id as version_id,file.original_name,file.sha256,file.size_bytes,document.scope
      from public.documents document
      join public.document_versions file on file.id = document.current_version_id and file.document_id = document.id
      where document.job_id = p_job_id and document.scope in ('job_before','job_after')
        and not private.deletion_document_fenced(document.id)
        and private.standard_course_material_version(file.id)
        and private.can_access_document(document.id)
      order by document.id limit 11
    ) attached;
    materials := materials || job_materials;
  end if;
  if p_include_materials then
    if jsonb_array_length(materials) > 10 or exists (
      select from jsonb_array_elements(materials) item
      where (item->>'size_bytes')::bigint not between 1 and 10485760
        or length(item->>'name') not between 1 and 160
        or (item->>'name') ~ '[/\\[:cntrl:]]'
        or coalesce(item->>'sha256','') !~ '^[0-9a-f]{64}$'
    ) or (select sum((item->>'size_bytes')::bigint) from jsonb_array_elements(materials) item) > 25165824 then
      raise invalid_parameter_value using message = 'Selected files exceed the course exchange limits';
    end if;
  end if;

  return jsonb_build_object('format','luminovia.course','version',1,'course',course,'run',run,
    'offer',offer,'materials',materials)
    || case when organisation_name is null then '{}'::jsonb
       else jsonb_build_object('organisation_name',organisation_name) end;
end;
$$;

create function private.import_course_json(
  p_request_id uuid,p_organisation_id uuid,p_payload jsonb,p_publish boolean
) returns jsonb
language plpgsql volatile security definer set search_path = '' set timezone = 'UTC' as $$
declare
  actor uuid := auth.uid();
  receipt private.course_json_import_receipts%rowtype;
  request_digest bytea;
  course jsonb := p_payload->'course';
  run jsonb := nullif(p_payload->'run','null'::jsonb);
  offer jsonb := nullif(p_payload->'offer','null'::jsonb);
  materials jsonb := coalesce(p_payload->'materials','[]'::jsonb);
  topic_ids uuid[] := array[]::uuid[];
  offer_topic_ids uuid[];
  material jsonb;
  file_version public.document_versions%rowtype;
  upload_key uuid;
  job_material_ids uuid[] := array[]::uuid[];
  job_material_scopes text[] := array[]::text[];
  combined_bytes bigint := 0;
  target_template_id uuid;
  target_run_id uuid;
  target_job_id uuid;
  linked_course boolean := true;
  instant_pattern constant text := '^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}(:[0-9]{2}([.][0-9]+)?)?(Z|[+-][0-9]{2}:[0-9]{2})$';
begin
  perform private.require_course_json_management();
  if p_request_id is null or p_publish is null or p_payload is null
      or octet_length(p_payload::text) > 196608 then
    raise invalid_parameter_value using message = 'Invalid course exchange request or package too large';
  end if;
  if jsonb_typeof(p_payload) is distinct from 'object'
      or (p_payload - array['format','version','organisation_name','course','run','offer','materials']) <> '{}'::jsonb
      or p_payload->'format' is distinct from '"luminovia.course"'::jsonb
      or p_payload->'version' is distinct from '1'::jsonb
      or (p_payload ? 'organisation_name' and p_payload->'organisation_name' <> 'null'::jsonb
        and (jsonb_typeof(p_payload->'organisation_name') is distinct from 'string'
        or length(trim(p_payload->>'organisation_name')) not between 1 and 200))
      or jsonb_typeof(course) is distinct from 'object'
      or (course - array['title','description','syllabus','prerequisites','exam_required','topics','planning_budget']) <> '{}'::jsonb
      or jsonb_typeof(course->'title') is distinct from 'string'
      or length(trim(course->>'title')) not between 1 and 200
      or (course ? 'description' and (jsonb_typeof(course->'description') is distinct from 'string'
        or length(course->>'description') > 12000))
      or (course ? 'syllabus' and (jsonb_typeof(course->'syllabus') is distinct from 'string'
        or length(course->>'syllabus') > 30000))
      or (course ? 'prerequisites' and (jsonb_typeof(course->'prerequisites') is distinct from 'string'
        or length(course->>'prerequisites') > 8000))
      or (course ? 'exam_required' and jsonb_typeof(course->'exam_required') is distinct from 'boolean')
      or (course ? 'topics' and jsonb_typeof(course->'topics') is distinct from 'array')
      or jsonb_typeof(materials) is distinct from 'array' then
    raise invalid_parameter_value using message = 'Invalid version 1 course exchange package';
  end if;
  if jsonb_array_length(course->'topics') > 50 or jsonb_array_length(materials) > 10 then
    raise invalid_parameter_value using message = 'Too many course topics or files';
  end if;
  if offer is not null then
    if not private.has_permission('jobs.manage') then raise insufficient_privilege; end if;
    if jsonb_typeof(offer) is distinct from 'object'
        or jsonb_typeof(offer->'linked_course') is distinct from 'boolean'
        or run is null or p_organisation_id is null then
      raise invalid_parameter_value using message = 'An offer requires a selected company and a schedule';
    end if;
    linked_course := (offer->>'linked_course')::boolean;
    if not linked_course and (nullif(btrim(course->>'syllabus'),'') is not null
        or nullif(btrim(course->>'prerequisites'),'') is not null
        or course->'exam_required' = 'true'::jsonb or run->'exam_required' = 'true'::jsonb
        or nullif(course->'planning_budget','null'::jsonb) is not null
        or nullif(run->'teaching_language','null'::jsonb) is not null
        or nullif(run->'delivery','null'::jsonb) is not null) then
      raise invalid_parameter_value using message = 'Standalone offers cannot contain course-specific settings';
    end if;
  elsif p_publish then
    raise invalid_parameter_value using message = 'Publication requires a complete offer';
  end if;
  if run is not null then
    if jsonb_typeof(run) is distinct from 'object'
        or (run - array['time_zone','delivery_type','venue','teaching_language','exam_required','sessions','delivery']) <> '{}'::jsonb
        or jsonb_typeof(run->'time_zone') is distinct from 'string'
        or not exists (select from pg_catalog.pg_timezone_names where name = run->>'time_zone')
        or coalesce(run->>'delivery_type','') not in ('online','onsite')
        or (run ? 'venue' and (jsonb_typeof(run->'venue') is distinct from 'string'
          or length(run->>'venue') > 500 or (run->>'venue') ~* '([[:alpha:]][[:alnum:]+.-]*://|www\.)'))
        or (run ? 'teaching_language' and run->'teaching_language' not in ('null'::jsonb,'"de"'::jsonb,'"en"'::jsonb))
        or (run ? 'exam_required' and jsonb_typeof(run->'exam_required') is distinct from 'boolean')
        or (run ? 'delivery' and run->'delivery' <> 'null'::jsonb
          and (not linked_course or jsonb_typeof(run->'delivery') is distinct from 'object'))
        or jsonb_typeof(run->'sessions') is distinct from 'array' then
      raise invalid_parameter_value using message = 'Invalid course schedule';
    end if;
    if jsonb_array_length(run->'sessions') not between 1 and 60 or exists (
      select from jsonb_array_elements(run->'sessions') slot
      where jsonb_typeof(slot) is distinct from 'object'
        or (slot - array['starts_at','ends_at']) <> '{}'::jsonb
        or coalesce(slot->>'starts_at','') !~ instant_pattern
        or coalesce(slot->>'ends_at','') !~ instant_pattern
    ) then
      raise invalid_parameter_value using message = 'Course dates require explicit UTC offsets';
    end if;
  end if;

  perform 1 from public.profiles p where p.id = actor and p.active for share;
  if not found then raise insufficient_privilege; end if;
  perform 1 from public.user_roles r where r.user_id = actor order by r.role for share;
  perform private.require_course_json_management();
  perform pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended(
    'course-json:' || actor || ':' || p_request_id,0));
  request_digest := extensions.digest(convert_to(jsonb_build_array(p_organisation_id,p_publish,p_payload)::text,'UTF8'),'sha256');
  select * into receipt from private.course_json_import_receipts saved
  where saved.actor_id = actor and saved.request_id = p_request_id;
  if found then
    if receipt.request_digest <> request_digest
        or (receipt.template_id is not null and not exists (select from public.course_templates where id = receipt.template_id))
        or (receipt.course_run_id is not null and not exists (select from public.course_runs where id = receipt.course_run_id))
        or (receipt.job_id is not null and (not private.has_permission('jobs.manage')
          or not exists (select from public.jobs where id = receipt.job_id))) then
      raise exception 'Course exchange request changed or is no longer available' using errcode = 'PT409';
    end if;
    return jsonb_build_object('template_id',receipt.template_id,'course_run_id',receipt.course_run_id,
      'job_id',receipt.job_id,'published',receipt.published);
  end if;
  if p_organisation_id is not null then
    perform private.lock_job_company(p_organisation_id);
  end if;

  topic_ids := private.course_json_topic_ids(coalesce(course->'topics','[]'::jsonb));
  offer_topic_ids := case when offer ? 'topics' then private.course_json_topic_ids(offer->'topics')
    else topic_ids end;

  if linked_course then
    target_template_id := private.save_course_template(null,(course - 'topics') || jsonb_build_object(
      'topic_ids',to_jsonb(topic_ids),'owner_organisation_id',p_organisation_id));
    if run is not null then
      target_run_id := private.save_course_run(null,(run - 'delivery') || jsonb_build_object('template_id',target_template_id,
        'organisation_id',p_organisation_id,'published',false));
      if jsonb_typeof(run->'delivery') = 'object' then
        perform private.import_course_json_delivery(target_run_id,run->'delivery');
      end if;
    end if;
  end if;

  if (select count(distinct (item->>'version_id',item->>'audience')) from jsonb_array_elements(materials) item)
      <> jsonb_array_length(materials) then
    raise invalid_parameter_value using message = 'Course files must be unique for each audience';
  end if;
  for material in select item from jsonb_array_elements(materials) item order by item->>'version_id'
  loop
    if jsonb_typeof(material) is distinct from 'object'
        or (material - array['version_id','sha256','audience','category']) <> '{}'::jsonb
        or coalesce(material->>'version_id','') !~* '^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$'
        or coalesce(material->>'sha256','') !~ '^[0-9a-f]{64}$'
        or coalesce(material->>'audience','') not in ('staff','client','participants','all','job_before','job_after')
        or coalesce(material->>'category','') not in ('material','report') then
      raise invalid_parameter_value using message = 'Invalid course file selection';
    end if;
    if material->>'audience' in ('job_before','job_after') then
      if offer is null or material->>'category' <> 'material' then
        raise invalid_parameter_value using message = 'Offer files require a complete offer';
      end if;
      if not private.has_permission('jobs.manage') then raise insufficient_privilege; end if;
    elsif target_run_id is null then
      raise invalid_parameter_value using message = 'Course files require a linked course';
    end if;
    select file.* into file_version from public.document_versions file
    join public.documents document on document.id = file.document_id
    where file.id = (material->>'version_id')::uuid and file.uploaded_by = actor
      and file.sha256 = material->>'sha256' and file.status = 'clean'
      and file.size_bytes between 1 and 10485760 and document.owner_id = actor
      and document.current_version_id = file.id and document.scope = 'personal'
      and document.deleted_at is null and document.kind = 'material' and document.status = 'clean'
      and not private.deletion_document_fenced(document.id)
      and private.standard_course_material_version(file.id)
    for update of document for share of file;
    if not found then raise insufficient_privilege using message = 'Reviewed course file unavailable'; end if;
    combined_bytes := combined_bytes + file_version.size_bytes;
    if combined_bytes > 25165824 then
      raise invalid_parameter_value using message = 'Course file limit is 24 MiB';
    end if;
    if material->>'audience' in ('job_before','job_after') then
      upload_key := private.course_json_upload_key(p_request_id,material->>'audience',
        file_version.original_name,file_version.mime_type,file_version.sha256);
      if file_version.client_id <> upload_key or file_version.version <> 1
          or file_version.document_id = any(job_material_ids)
          or not exists (select from public.documents document where document.id = file_version.document_id
            and document.client_id = upload_key and document.uploaded_by = actor)
          or exists (select from public.document_versions other where other.document_id = file_version.document_id
            and other.id <> file_version.id)
          or exists (select from private.course_resources resource where resource.version_id = file_version.id) then
        raise insufficient_privilege using message = 'Offer files require a new reviewed upload for this exchange';
      end if;
      job_material_ids := array_append(job_material_ids,file_version.document_id);
      job_material_scopes := array_append(job_material_scopes,material->>'audience');
    else
      perform private.course_workspace_action(target_run_id,'resource_share',material - 'sha256',0);
    end if;
  end loop;

  if offer is not null then
    target_job_id := private.create_course_json_offer(p_organisation_id,target_run_id,offer,
      run || jsonb_build_object('title',course->>'title','description',coalesce(course->>'description','')),
      offer_topic_ids,p_request_id,p_publish);
    -- The same ordinary job document scopes used by the Files gateway become
    -- visible together with the new offer. Locked staging documents retain their bytes.
    update public.documents document set scope = staged.scope,job_id = target_job_id
    from unnest(job_material_ids,job_material_scopes) staged(document_id,scope)
    where document.id = staged.document_id;
  end if;
  insert into private.course_json_import_receipts(actor_id,request_id,request_digest,
    template_id,course_run_id,job_id,published)
  values (actor,p_request_id,request_digest,target_template_id,target_run_id,target_job_id,p_publish);
  insert into public.audit_events(actor_id,action,resource_id,details)
  values (actor,'course.json.imported',coalesce(target_job_id,target_run_id,target_template_id),jsonb_build_object(
    'template_id',target_template_id,'course_run_id',target_run_id,'job_id',target_job_id,'published',p_publish,
    'file_count',jsonb_array_length(materials)));
  return jsonb_build_object('template_id',target_template_id,'course_run_id',target_run_id,
    'job_id',target_job_id,'published',p_publish);
end;
$$;

create function public.course_json_export(
  p_template_id uuid default null,p_run_id uuid default null,p_job_id uuid default null,
  p_include_budget boolean default false,p_include_materials boolean default false,
  p_include_assignee boolean default false
) returns jsonb language sql stable security invoker set search_path = '' as $$
  select private.course_json_export(p_template_id,p_run_id,p_job_id,p_include_budget,p_include_materials,p_include_assignee);
$$;
create function public.import_course_json(
  p_request_id uuid,p_organisation_id uuid,p_payload jsonb,p_publish boolean
) returns jsonb language sql volatile security invoker set search_path = '' as $$
  select private.import_course_json(p_request_id,p_organisation_id,p_payload,p_publish);
$$;
revoke all on function private.course_json_export(uuid,uuid,uuid,boolean,boolean,boolean),
  public.course_json_export(uuid,uuid,uuid,boolean,boolean,boolean),private.import_course_json(uuid,uuid,jsonb,boolean),
  public.import_course_json(uuid,uuid,jsonb,boolean) from public,anon,authenticated,service_role;
grant execute on function private.course_json_export(uuid,uuid,uuid,boolean,boolean,boolean),
  public.course_json_export(uuid,uuid,uuid,boolean,boolean,boolean),private.import_course_json(uuid,uuid,jsonb,boolean),
  public.import_course_json(uuid,uuid,jsonb,boolean) to authenticated;

notify pgrst,'reload schema';
commit;
