begin;

-- Company-created planning content may be edited only before any offer or
-- enrolment history exists. Staff-owned and shared source templates stay out
-- of this scope, even when a company can view them in its catalogue.
create function private.company_course_draft_uncommitted(p_run_id uuid,p_organisation_id uuid) returns boolean
language sql stable security invoker set search_path = '' as $$
  select (select edition from private.installation_identity) = 'internal' and exists (
    select from public.course_runs run join public.course_templates template on template.id = run.template_id
    where run.id = p_run_id and run.organisation_id = p_organisation_id and run.creation_origin = 'company'
      and not run.published and template.owner_organisation_id = p_organisation_id
      and template.building_block_id is null and template.building_block_source_id is null
      and not exists (select from public.jobs where course_run_id = run.id)
      and not exists (select from public.course_enrolments where course_run_id = run.id)
  );
$$;
create function private.company_course_draft_access(p_organisation_id uuid,p_run_id uuid) returns boolean
language sql stable security definer set search_path = '' as $$
  select private.client_has_organisation(p_organisation_id)
    and private.company_course_draft_uncommitted(p_run_id,p_organisation_id)
    and exists (select from public.course_runs run join public.course_templates template on template.id = run.template_id
      where run.id = p_run_id and template.archived_at is null);
$$;
create function public.company_course_draft_access(p_organisation_id uuid,p_run_id uuid) returns boolean
language sql stable security invoker set search_path = '' as $$
  select private.company_course_draft_access(p_organisation_id,p_run_id);
$$;
revoke all on function private.company_course_draft_uncommitted(uuid,uuid),private.company_course_draft_access(uuid,uuid),
  public.company_course_draft_access(uuid,uuid) from public,anon,authenticated,service_role;
grant execute on function private.company_course_draft_access(uuid,uuid),public.company_course_draft_access(uuid,uuid) to authenticated;

-- Build editable values and their fingerprint from a single database view.
-- The same fingerprint is recalculated only after locking the draft on save.
create function private.company_course_draft_state(p_run_id uuid) returns jsonb
language sql stable security invoker set search_path = '' set timezone = 'UTC' as $$
  select jsonb_build_object('run',snapshot.value,'revision',
    encode(extensions.digest(convert_to(snapshot.value::text,'UTF8'),'sha256'),'hex'))
  from public.course_runs run
  cross join lateral (
    select jsonb_build_object('id',run.id,'template_id',run.template_id,'organisation_id',run.organisation_id,
      'time_zone',run.time_zone,'delivery_type',run.delivery_type,'venue',run.venue,'teaching_language',run.teaching_language,
      'published',run.published,'archived_at',run.archived_at,'creation_origin',run.creation_origin,
      'course_sessions',coalesce((select jsonb_agg(jsonb_build_object('id',slot.id,'starts_at',slot.starts_at,'ends_at',slot.ends_at)
        order by slot.starts_at,slot.id) from public.course_sessions slot where slot.course_run_id = run.id),'[]'::jsonb)) value
  ) snapshot
  where run.id = p_run_id;
$$;
create function private.company_course_draft_snapshot(p_organisation_id uuid,p_run_id uuid) returns jsonb
language plpgsql stable security definer set search_path = '' as $$
begin
  if private.company_course_draft_access(p_organisation_id,p_run_id) is not true then raise insufficient_privilege; end if;
  return private.company_course_draft_state(p_run_id);
end;
$$;
create function public.company_course_draft_snapshot(p_organisation_id uuid,p_run_id uuid) returns jsonb
language sql stable security invoker set search_path = '' as $$
  select private.company_course_draft_snapshot(p_organisation_id,p_run_id);
$$;
revoke all on function private.company_course_draft_state(uuid),private.company_course_draft_snapshot(uuid,uuid),
  public.company_course_draft_snapshot(uuid,uuid) from public,anon,authenticated,service_role;
grant execute on function private.company_course_draft_snapshot(uuid,uuid),public.company_course_draft_snapshot(uuid,uuid) to authenticated;

do $migration$
declare
  definition text := pg_get_functiondef('private.save_course_run(uuid,jsonb)'::regprocedure);
  declaration constant text := '  target uuid := coalesce(p_id, gen_random_uuid());';
  create_only constant text := $old$    if p_id is not null then
      raise exception 'Company accounts can only create course drafts' using errcode = '42501';
    end if;$old$;
  archival constant text := $old$       or coalesce(p_payload->'archived','false'::jsonb) <> 'false'::jsonb then$old$;
  membership constant text := $old$    perform private.lock_company_course_author(nullif(p_payload->>'organisation_id','')::uuid);$old$;
begin
  if cardinality(string_to_array(definition,declaration)) <> 2
    or cardinality(string_to_array(definition,create_only)) <> 2
    or cardinality(string_to_array(definition,archival)) <> 2
    or cardinality(string_to_array(definition,membership)) <> 2 then
    raise exception 'Expected the company draft course writer';
  end if;
  definition := replace(definition,declaration,declaration || E'\n  company_expected_revision text;');
  definition := replace(definition,create_only,$revision$    if p_id is not null then
      company_expected_revision := p_payload->>'expected_revision';
      if jsonb_typeof(p_payload->'expected_revision') is distinct from 'string'
        or company_expected_revision !~ '^[0-9a-f]{64}$' then
        raise invalid_parameter_value using message = 'A reviewed company course draft revision is required';
      end if;
      p_payload := p_payload - 'expected_revision';
    end if;$revision$);
  definition := replace(definition,archival,$new$       or (p_payload ? 'archived' and jsonb_typeof(p_payload->'archived') is distinct from 'boolean')
       or (p_id is null and coalesce(p_payload->'archived','false'::jsonb) <> 'false'::jsonb) then$new$);
  execute replace(definition,membership,membership || $scope$
    if p_id is not null then
      -- Lock the exact current company/template binding before checking for
      -- concurrent offer insertion, enrolment or publication.
      perform 1 from public.course_runs draft
      where draft.id = p_id and draft.organisation_id = (p_payload->>'organisation_id')::uuid
        and draft.template_id = (p_payload->>'template_id')::uuid
      for update;
      if not found or p_payload ? 'exam_required'
        or not private.company_course_draft_uncommitted(p_id,(p_payload->>'organisation_id')::uuid) then
        raise insufficient_privilege using message = 'Unpublished company course draft required';
      end if;
      if (private.company_course_draft_state(p_id)->>'revision') is distinct from company_expected_revision then
        raise exception 'Company course draft changed; review its current schedule' using errcode = 'PT409';
      end if;
    end if;$scope$);
end;
$migration$;

-- Reuse reviewed native deletion only for an uncommitted company course or
-- an unused owned template. Do not extend deletion of published or staffed
-- jobs, and record the actual company in the worker's existing permit scope.
create function private.company_course_deletion_organisation(p_kind text,p_id uuid) returns uuid
language sql stable security invoker set search_path = '' as $$
  select case p_kind
    when 'course_run' then (
      select run.organisation_id from public.course_runs run where run.id = p_id
        and private.company_course_draft_uncommitted(run.id,run.organisation_id)
        and private.standalone_course_company_reassignable(run)
        -- Even settings that carry no joining details can be authored work.
        and not exists (
          select from private.course_readiness_settings where course_run_id = run.id
          union all select from private.course_readiness_tasks where course_run_id = run.id
          union all select from private.course_preparation_items where run_id = run.id
          union all select from private.course_workspace_settings where run_id = run.id
        )
    )
    when 'course_template' then (
      select template.owner_organisation_id from public.course_templates template where template.id = p_id
        and template.owner_organisation_id is not null
        and template.building_block_id is null and template.building_block_source_id is null
        and not exists (select from public.course_runs where template_id = template.id)
    ) end
  where (select edition from private.installation_identity) = 'internal';
$$;
revoke all on function private.company_course_deletion_organisation(text,uuid) from public,anon,authenticated,service_role;

do $migration$
declare
  patch record;
  definition text;
begin
  for patch in select * from (values
    ('private.deletion_authorized(text,uuid)',
      $old$ if p_kind='course_run' then$old$,
      $new$ if p_kind in ('course_run','course_template')
   and private.client_has_organisation(private.company_course_deletion_organisation(p_kind,p_id)) then
  return true;
 end if;
 if p_kind='course_run' then$new$),
    ('private.deletion_access()',
      $old$  if private.has_permission('courses.manage')
     and (select edition from private.installation_identity) = 'internal' then
   kinds=kinds||'"course_run"'::jsonb;
  end if;$old$,
      $new$  if (select edition from private.installation_identity) = 'internal' then
   if private.has_permission('courses.manage') or private.has_role(array['client']) then
    kinds=kinds||'"course_run"'::jsonb;
   end if;
   if private.has_role(array['client']) then kinds=kinds||'"course_template"'::jsonb;end if;
  end if;$new$),
    ('private.deletion_confirm(uuid,uuid,text)',
      $old$ if plan.kind in('course_run','organisation_contact') and not private.deletion_admin(auth.uid()) then$old$,
      $new$ if plan.kind in ('course_run','course_template') and not private.deletion_admin(auth.uid())
     and (plan.kind = 'course_template' or not private.has_permission('courses.manage')) then
  org := private.company_course_deletion_organisation(plan.kind,plan.target_id);
  if org is null or not private.client_has_organisation(org) then raise insufficient_privilege;end if;
  mode='company';
 elsif plan.kind in('course_run','organisation_contact') and not private.deletion_admin(auth.uid()) then$new$),
    ('private.deletion_confirm(uuid,uuid,text)',
      $old$ if mode='company' then select coalesce(r.organisation_id,c.organisation_id,f.organisation_id)$old$,
      $new$ if mode='company' and plan.kind='job' then select coalesce(r.organisation_id,c.organisation_id,f.organisation_id)$new$),
    ('private.deletion_operation_authorized(uuid,uuid)',
      $old$ if o.actor_id<>p_actor then$old$,
      $new$ if o.authority='company' and o.kind in ('course_run','course_template') and not o.applied
   and private.company_course_deletion_organisation(o.kind,o.target_id) is distinct from o.organisation_id then
  return false;
 end if;
 if o.actor_id<>p_actor then$new$),
    ('private.deletion_operation_authorized(uuid,uuid)',
      $old$ if o.authority='company' and not o.applied and exists(select 1 from public.jobs where id=o.target_id) then$old$,
      $new$ if o.authority='company' and o.kind='job' and not o.applied and exists(select 1 from public.jobs where id=o.target_id) then$new$),
    ('private.deletion_require_permit(uuid,uuid)',
      $old$ if o.authority='company' and not o.applied then
  perform 1 from public.course_runs where id in(select course_run_id from public.jobs where id=o.target_id) for share;
 end if;$old$,
      $new$ if o.authority='company' and not o.applied then
  if o.kind='course_run' then
   perform 1 from public.course_runs where id=o.target_id and organisation_id=o.organisation_id for share;
  elsif o.kind='course_template' then
   perform 1 from public.course_templates where id=o.target_id and owner_organisation_id=o.organisation_id for share;
  elsif o.kind='job' then
   perform 1 from public.course_runs where id in(select course_run_id from public.jobs where id=o.target_id) for share;
  end if;
 end if;$new$)
  ) as patches(signature,old_body,new_body)
  loop
    definition := pg_get_functiondef(patch.signature::regprocedure);
    if cardinality(string_to_array(definition,patch.old_body)) <> 2 then
      raise exception 'Expected the native company course deletion integration point in %',patch.signature;
    end if;
    execute replace(definition,patch.old_body,patch.new_body);
  end loop;
end;
$migration$;

-- Keep any proposed terms separate from the commercial and publication
-- authority. Finance still sets the actual terms during the native approval.
alter table private.client_course_requests add column portable_offer jsonb;
alter table private.course_json_import_receipts add column company_organisation_id uuid,
  add column client_request_id uuid;

do $migration$
declare
  definition text := pg_get_functiondef('private.client_request_brief(uuid)'::regprocedure);
  anchor constant text := $old$ return jsonb_build_object('version',coalesce(b.version,0),$old$;
begin
  if cardinality(string_to_array(definition,anchor)) <> 2 then
    raise exception 'Expected the scoped customer request brief';
  end if;
  execute replace(definition,anchor,$new$ return
   (case when r.portable_offer is null then '{}'::jsonb else jsonb_build_object('portable_offer',r.portable_offer) end)
   || jsonb_build_object('version',coalesce(b.version,0),$new$);
end;
$migration$;

-- A company package stays inside the owned course catalogue or opens a
-- submitted private customer request. It cannot create a marketplace job,
-- publish, set a platform split, or move files into a job's scopes.
create function private.company_import_course_json(p_request_id uuid,p_organisation_id uuid,p_payload jsonb)
returns jsonb language plpgsql volatile security definer set search_path = '' set timezone = 'UTC' as $$
declare
  actor uuid := auth.uid();
  course jsonb := p_payload->'course';
  run jsonb := nullif(p_payload->'run','null'::jsonb);
  offer jsonb := nullif(p_payload->'offer','null'::jsonb);
  pricing jsonb := offer->'pricing';
  topic_ids uuid[];
  offered_topics uuid[];
  company_request_payload jsonb;
  receipt private.course_json_import_receipts%rowtype;
  digest_value bytea;
  target_template uuid;
  target_run uuid;
  target_request uuid;
  expected_deadline timestamptz;
  deadline_pattern constant text := '^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}(:[0-9]{2}([.][0-9]+)?)?(Z|[+-][0-9]{2}:[0-9]{2})$';
begin
  -- Same ordering as ordinary customer request creation. A later source
  -- membership check pins the exact organisational resource until commit.
  perform pg_advisory_xact_lock(hashtextextended('client-request:' || actor::text,0));
  perform private.lock_company_course_author(p_organisation_id);
  if p_request_id is null or jsonb_typeof(p_payload) is distinct from 'object'
    or octet_length(p_payload::text) > 196608
    or p_payload - array['format','version','organisation_name','course','run','offer','materials'] <> '{}'::jsonb
    or p_payload->'format' is distinct from '"luminovia.course"'::jsonb
    or p_payload->'version' is distinct from '1'::jsonb
    or (p_payload ? 'organisation_name' and jsonb_typeof(p_payload->'organisation_name') not in ('null','string'))
    or coalesce(p_payload->'materials','[]'::jsonb) <> '[]'::jsonb
    or jsonb_typeof(course) is distinct from 'object' or jsonb_typeof(course->'title') is distinct from 'string'
    or course - array['title','description','syllabus','prerequisites','exam_required','topics','planning_budget'] <> '{}'::jsonb then
    raise invalid_parameter_value using message = 'Invalid company package or unsupported file data';
  end if;
  perform pg_advisory_xact_lock(hashtextextended('course-json:' || actor || ':' || p_request_id,0));
  digest_value := extensions.digest(convert_to(jsonb_build_array('company-course-json-v1',p_organisation_id,p_payload)::text,'UTF8'),'sha256');
  select * into receipt from private.course_json_import_receipts saved
  where saved.actor_id = actor and saved.request_id = p_request_id;
  if found then
    if receipt.request_digest <> digest_value or receipt.company_organisation_id is distinct from p_organisation_id
      or (receipt.template_id is not null and not exists (select from public.course_templates where id = receipt.template_id
        and owner_organisation_id = p_organisation_id))
      or (receipt.course_run_id is not null and not exists (select from public.course_runs where id = receipt.course_run_id
        and organisation_id = p_organisation_id))
      or (receipt.client_request_id is not null and not exists (select from private.client_course_requests
        where id = receipt.client_request_id and organisation_id = p_organisation_id)) then
      raise exception 'Company import request changed or is no longer available' using errcode = 'PT409';
    end if;
    return jsonb_build_object('template_id',receipt.template_id,'course_run_id',receipt.course_run_id,
      'client_request_id',receipt.client_request_id,'job_id',null,'published',false);
  end if;

  perform private.validate_catalogue_json_patch(course - 'topics');
  topic_ids := private.course_json_topic_ids(coalesce(course->'topics','[]'::jsonb));
  if run is not null then
    if jsonb_typeof(run) is distinct from 'object'
      or run - array['time_zone','delivery_type','venue','teaching_language','exam_required','sessions'] <> '{}'::jsonb
      or not (run ?& array['time_zone','delivery_type','sessions'])
      or length(coalesce(run->>'venue','')) > 500
      or coalesce(run->>'venue','') ~* '([[:alpha:]][[:alnum:]+.-]*://|www\.)' then
      raise invalid_parameter_value using message = 'Invalid company schedule or unsupported structured delivery';
    end if;
    perform private.validate_catalogue_json_patch(run);
  end if;

  if offer is null then
    target_template := private.save_course_template(null,(course - 'topics') || jsonb_build_object(
      'topic_ids',to_jsonb(topic_ids),'owner_organisation_id',p_organisation_id));
    if run is not null then
      target_run := private.save_course_run(null,run || jsonb_build_object('template_id',target_template,
        'organisation_id',p_organisation_id,'published',false,'archived',false));
    end if;
  else
    if jsonb_typeof(offer) is distinct from 'object'
      or offer - array['linked_course','title','description','location','audience','publication','terms','requires_contract','claim_deadline','pricing','topics'] <> '{}'::jsonb
      or offer->'linked_course' is distinct from 'false'::jsonb or offer->>'audience' is distinct from 'marketplace'
      or run is null or course ?| array['syllabus','prerequisites','exam_required','planning_budget']
      or run ?| array['teaching_language','exam_required']
      or jsonb_typeof(pricing) is distinct from 'object'
      or pricing - array['basis','amount','total_amount','currency','rate_unit'] <> '{}'::jsonb
      or pricing->>'basis' is distinct from 'gross'
      or jsonb_typeof(pricing->'amount') is distinct from 'number'
      or jsonb_typeof(pricing->'total_amount') is distinct from 'number'
      or (offer ? 'title' and jsonb_typeof(offer->'title') is distinct from 'string')
      or (offer ? 'description' and jsonb_typeof(offer->'description') is distinct from 'string')
      or (offer ? 'publication' and coalesce(offer->>'publication','') not in ('draft','published'))
      or (offer ? 'terms' and (jsonb_typeof(offer->'terms') is distinct from 'string' or length(offer->>'terms') > 12000))
      or (offer ? 'location' and (jsonb_typeof(offer->'location') is distinct from 'string' or length(offer->>'location') > 500
        or (offer->>'location') ~* '([[:alpha:]][[:alnum:]+.-]*://|www\.)'))
      or (offer ? 'requires_contract' and jsonb_typeof(offer->'requires_contract') is distinct from 'boolean')
      or (offer ? 'claim_deadline' and offer->'claim_deadline' <> 'null'::jsonb and (
        jsonb_typeof(offer->'claim_deadline') is distinct from 'string' or (offer->>'claim_deadline') !~ deadline_pattern
        or not pg_input_is_valid(offer->>'claim_deadline','timestamp with time zone')
      )) then
      raise invalid_parameter_value using message = 'Company requests need a standalone gross offer without platform settings';
    end if;
    if offer->>'claim_deadline' is not null then expected_deadline := (offer->>'claim_deadline')::timestamptz; end if;
    offered_topics := case when offer ? 'topics' then private.course_json_topic_ids(offer->'topics') else topic_ids end;
    company_request_payload := jsonb_build_object('title',coalesce(offer->>'title',course->>'title'),
      'description',coalesce(offer->>'description',course->>'description',''),
      'time_zone',run->'time_zone','delivery_type',run->'delivery_type','sessions',run->'sessions',
      'location',coalesce(offer->>'location',run->>'venue',''),'topic_ids',to_jsonb(offered_topics),
      'gross_amount',pricing->'amount','gross_total_amount',pricing->'total_amount',
      'currency',pricing->'currency','rate_unit',pricing->'rate_unit');
    target_request := private.submit_client_request(p_organisation_id,company_request_payload,
      md5('company-json-customer-request:' || p_request_id::text)::uuid,null);
    update private.client_course_requests set portable_offer = jsonb_strip_nulls(jsonb_build_object(
      'terms',offer->'terms','claim_deadline',expected_deadline,'requires_contract',offer->'requires_contract'))
    where id = target_request and organisation_id = p_organisation_id and requested_by = actor
      and status = 'submitted' and job_id is null;
    if not found then raise insufficient_privilege; end if;
  end if;

  insert into private.course_json_import_receipts(actor_id,request_id,request_digest,company_organisation_id,
    template_id,course_run_id,client_request_id,published)
  values (actor,p_request_id,digest_value,p_organisation_id,target_template,target_run,target_request,false);
  insert into public.audit_events(actor_id,action,resource_id,details)
  values (actor,'course.json.company_imported',coalesce(target_request,target_run,target_template),
    jsonb_build_object('organisation_id',p_organisation_id,'client_request_id',target_request));
  return jsonb_build_object('template_id',target_template,'course_run_id',target_run,
    'client_request_id',target_request,'job_id',null,'published',false);
end;
$$;
create function public.company_import_course_json(p_request_id uuid,p_organisation_id uuid,p_payload jsonb)
returns jsonb language sql volatile security invoker set search_path = '' as $$
  select private.company_import_course_json(p_request_id,p_organisation_id,p_payload);
$$;
revoke all on function private.company_import_course_json(uuid,uuid,jsonb),public.company_import_course_json(uuid,uuid,jsonb)
  from public,anon,authenticated,service_role;
grant execute on function private.company_import_course_json(uuid,uuid,jsonb),public.company_import_course_json(uuid,uuid,jsonb) to authenticated;

notify pgrst,'reload schema';
commit;
