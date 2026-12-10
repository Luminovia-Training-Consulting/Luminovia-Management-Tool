begin;

-- Batch review matches existing destination records without collecting whole
-- catalogues or exposing prices, participants, meeting links or course text.
create index course_templates_batch_review_title on public.course_templates (lower(btrim(title)));
create index jobs_batch_review_title on public.jobs (lower(btrim(title)));

create function private.course_import_schedule_key(p_sessions jsonb) returns tstzrange[]
language sql stable security invoker set search_path = '' as $$
  select array(select tstzrange(starts_at,ends_at,'[)')
    from jsonb_to_recordset(p_sessions) as slot(starts_at timestamptz,ends_at timestamptz)
    order by starts_at,ends_at)
$$;

create function private.course_json_batch_existing(p_items jsonb) returns jsonb
language plpgsql stable security definer set search_path = '' set timezone = 'UTC' as $$
declare
  item jsonb;
  target_kind text;
  target_title text;
  target_company uuid;
  target_schedule tstzrange[];
  matches jsonb;
  reply jsonb := '{}'::jsonb;
  staff boolean := private.has_role(array['admin','management']) and private.has_permission('courses.manage');
  job_manager boolean := staff and private.has_permission('jobs.manage');
  company boolean;
  instant_pattern constant text := '^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}(:[0-9]{2}([.][0-9]+)?)?(Z|[+-][0-9]{2}:[0-9]{2})$';
begin
  if (select edition from private.installation_identity where singleton) is distinct from 'internal'
    or not (staff or private.has_role(array['client'])) then
    raise insufficient_privilege;
  end if;
  if jsonb_typeof(p_items) is distinct from 'array' or jsonb_array_length(p_items) > 240
    or octet_length(p_items::text) > 2097152 then
    raise invalid_parameter_value using message = 'Invalid course batch preview';
  end if;
  for item in select value from jsonb_array_elements(p_items) loop
    target_kind := item->>'kind';
    target_title := lower(btrim(item->>'title'));
    if jsonb_typeof(item) is distinct from 'object'
      or item - array['key','organisation_id','kind','title','sessions'] <> '{}'::jsonb
      or coalesce(item->>'key','') !~ '^[a-zA-Z0-9:_-]{1,120}$' or reply ? (item->>'key')
      or coalesce(target_kind,'') not in ('course_template','course_run','job')
      or coalesce(char_length(target_title),0) not between 1 and 200
      or jsonb_typeof(item->'sessions') is distinct from 'array'
      or jsonb_array_length(item->'sessions') not between 0 and 60
      or ((target_kind = 'course_template') <> (jsonb_array_length(item->'sessions') = 0))
      or not (item ? 'organisation_id') then
      raise invalid_parameter_value using message = 'Invalid course batch candidate';
    end if;
    target_company := (item->>'organisation_id')::uuid;
    company := target_company is not null and private.client_has_organisation(target_company);
    if not (staff or company) or (target_kind = 'job' and not (job_manager or company)) then
      raise insufficient_privilege;
    end if;
    if exists(select from jsonb_array_elements(item->'sessions') slot where
      jsonb_typeof(slot) is distinct from 'object' or slot - array['starts_at','ends_at'] <> '{}'::jsonb
      or coalesce(slot->>'starts_at','') !~ instant_pattern or coalesce(slot->>'ends_at','') !~ instant_pattern) then
      raise invalid_parameter_value using message = 'Course batch sessions require explicit time offsets';
    end if;
    target_schedule := private.course_import_schedule_key(item->'sessions');
    if exists (select from unnest(target_schedule) slot where isempty(slot)) then
      raise invalid_parameter_value using message = 'Course batch sessions must have positive duration';
    end if;

    -- Narrow by exact title and company before comparing the complete schedule.
    -- Potentially parallel groups stay individually visible for review.
    select coalesce(jsonb_agg(to_jsonb(matched) order by matched.kind,matched.id),'[]'::jsonb) into matches
    from (
      select * from (
        select source.id,source.title as label,'course_template'::text as kind
        from public.course_templates source
        where target_kind = 'course_template' and lower(btrim(source.title)) = target_title
          and source.owner_organisation_id is not distinct from target_company
        union all
        select run.id,source.title,'course_run'
        from public.course_templates source join public.course_runs run on run.template_id = source.id
        where target_kind = 'course_run' and lower(btrim(source.title)) = target_title
          and run.organisation_id is not distinct from target_company
          and array(select tstzrange(slot.starts_at,slot.ends_at,'[)') from public.course_sessions slot
            where slot.course_run_id = run.id order by slot.starts_at,slot.ends_at) = target_schedule
        union all
        select job.id,job.title,'job'
        from public.jobs job
        left join public.course_runs run on run.id=job.course_run_id
        left join private.job_commission_offers price on price.job_id=job.id
        left join private.client_course_requests request on request.job_id=job.id
        where target_kind = 'job' and target_company is not null and lower(btrim(job.title)) = target_title
          and (job_manager or private.can_read_job(job.id))
          and coalesce(run.organisation_id,price.organisation_id,request.organisation_id) = target_company
          and (run.organisation_id is null or run.organisation_id = target_company)
          and (price.organisation_id is null or price.organisation_id = target_company)
          and (request.organisation_id is null or request.organisation_id = target_company)
          and array(select tstzrange(slot.starts_at,slot.ends_at,'[)') from public.job_sessions slot
            where slot.job_id = job.id order by slot.starts_at,slot.ends_at) = target_schedule
        union all
        select request.id,(request.payload->>'title'),'client_request'
        from private.client_course_requests request
        where target_kind = 'job' and company and request.organisation_id = target_company
          and request.status = 'submitted' and request.job_id is null
          and lower(btrim(request.payload->>'title')) = target_title
          and private.course_import_schedule_key(request.payload->'sessions') = target_schedule
      ) candidates order by kind,id limit 8
    ) matched;
    reply := reply || jsonb_build_object(item->>'key',matches);
  end loop;
  return reply;
end;
$$;

create function public.course_json_batch_existing(p_items jsonb) returns jsonb
language sql stable security invoker set search_path = '' as $$
  select private.course_json_batch_existing(p_items)
$$;

-- Batch decisions are also checked in the write transaction. Lock matching
-- identities in a common order across users so parallel imports cannot both
-- create the same course. The native receipt still owns retries and replay.
create function private.require_fresh_course_json_batch_item(
  p_request_id uuid,p_organisation_id uuid,p_payload jsonb,p_create_copy boolean
) returns void language plpgsql security definer set search_path = '' set timezone = 'UTC' as $$
declare
  run jsonb := nullif(p_payload->'run','null'::jsonb);
  offer jsonb := nullif(p_payload->'offer','null'::jsonb);
  course_title text := p_payload->'course'->>'title';
  sessions jsonb := coalesce(run->'sessions','[]'::jsonb);
  items jsonb := '[]'::jsonb;
  matched jsonb;
  lock_key bigint;
begin
  if auth.uid() is null or not private.actor_active() then raise insufficient_privilege; end if;
  if p_request_id is null or p_create_copy is null or jsonb_typeof(p_payload) is distinct from 'object'
    or octet_length(p_payload::text) > 196608 then raise invalid_parameter_value; end if;
  if run is null and offer is null then
    items := jsonb_build_array(jsonb_build_object('key','template','kind','course_template',
      'organisation_id',p_organisation_id,'title',course_title,'sessions','[]'::jsonb));
  elsif offer is null or offer->'linked_course' = 'true'::jsonb then
    items := jsonb_build_array(jsonb_build_object('key','run','kind','course_run',
      'organisation_id',p_organisation_id,'title',course_title,'sessions',sessions));
  end if;
  if offer is not null then
    items := items || jsonb_build_array(jsonb_build_object('key','job','kind','job',
      'organisation_id',p_organisation_id,'title',coalesce(offer->>'title',course_title),'sessions',sessions));
  end if;
  -- Validate candidate shape and current authority before allocating locks.
  perform private.course_json_batch_existing(items);
  for lock_key in select distinct pg_catalog.hashtextextended('course-json-batch:' || jsonb_build_array(
    candidate->'organisation_id',candidate->'kind',lower(btrim(candidate->>'title')),
    private.course_import_schedule_key(candidate->'sessions'))::text,0) as key
    from jsonb_array_elements(items) candidate order by key loop
    perform pg_advisory_xact_lock(lock_key);
  end loop;
  if p_create_copy or exists(select from private.course_json_import_receipts
      where actor_id = auth.uid() and request_id = p_request_id) then return; end if;
  matched := private.course_json_batch_existing(items);
  if exists(select from jsonb_each(matched) entry where jsonb_array_length(entry.value) > 0) then
    raise sqlstate 'PT409' using message = 'course_json_existing_match';
  end if;
end;
$$;

create function public.import_course_json_batch_item(
  p_request_id uuid,p_organisation_id uuid,p_payload jsonb,p_publish boolean,p_create_copy boolean
) returns jsonb language plpgsql security invoker set search_path = '' as $$
begin
  perform private.require_fresh_course_json_batch_item(p_request_id,p_organisation_id,p_payload,p_create_copy);
  return public.import_course_json(p_request_id,p_organisation_id,p_payload,p_publish);
end;
$$;

create function public.company_import_course_json_batch_item(
  p_request_id uuid,p_organisation_id uuid,p_payload jsonb,p_create_copy boolean
) returns jsonb language plpgsql security invoker set search_path = '' as $$
begin
  perform private.require_fresh_course_json_batch_item(p_request_id,p_organisation_id,p_payload,p_create_copy);
  return public.company_import_course_json(p_request_id,p_organisation_id,p_payload);
end;
$$;

revoke all on function private.course_import_schedule_key(jsonb), private.course_json_batch_existing(jsonb),
  public.course_json_batch_existing(jsonb) from public, anon, authenticated, service_role;
grant execute on function private.course_json_batch_existing(jsonb), public.course_json_batch_existing(jsonb) to authenticated;
revoke all on function private.require_fresh_course_json_batch_item(uuid,uuid,jsonb,boolean),
  public.import_course_json_batch_item(uuid,uuid,jsonb,boolean,boolean),
  public.company_import_course_json_batch_item(uuid,uuid,jsonb,boolean) from public, anon, authenticated, service_role;
grant execute on function private.require_fresh_course_json_batch_item(uuid,uuid,jsonb,boolean),
  public.import_course_json_batch_item(uuid,uuid,jsonb,boolean,boolean),
  public.company_import_course_json_batch_item(uuid,uuid,jsonb,boolean) to authenticated;
notify pgrst, 'reload schema';
commit;
