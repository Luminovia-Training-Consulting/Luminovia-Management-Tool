begin;

-- A priced import must serialize against unpriced batches as well. Share
-- their exact title, organisation and full schedule keys, in the same order.
create function private.lock_course_json_candidates(items jsonb) returns void
language plpgsql security invoker set search_path = '' set timezone = 'UTC' as $$
declare lock_key bigint;
begin
  perform private.course_json_batch_existing(items);
  for lock_key in select distinct pg_catalog.hashtextextended('course-json-batch:' || jsonb_build_array(
    candidate->'organisation_id',candidate->'kind',lower(btrim(candidate->>'title')),
    private.course_import_schedule_key(candidate->'sessions'))::text,0) as key
    from jsonb_array_elements(items) candidate order by key loop
    perform pg_advisory_xact_lock(lock_key);
  end loop;
end;
$$;
revoke all on function private.lock_course_json_candidates(jsonb) from public, anon, authenticated, service_role;

-- Resolve only a single unchanged internal assignment. Never move a claim,
-- import replacement files, repair a partial schedule or touch a parallel group.
create function private.course_json_price_target(items jsonb, assignee jsonb)
returns uuid language plpgsql security invoker set search_path = '' as $$
declare
  matches jsonb := private.course_json_batch_existing(items);
  target uuid;
  lecturer uuid;
  schedule tstzrange[] := private.course_import_schedule_key(items->0->'sessions');
begin
  if matches = '{"run":[],"job":[]}'::jsonb then return null; end if;
  if jsonb_array_length(matches->'run') <> 1 or jsonb_array_length(matches->'job') <> 1
    or matches#>>'{job,0,kind}' <> 'job' then
    raise sqlstate 'PT409' using message = 'course_json_existing_match';
  end if;
  lecturer := private.course_json_assignee_id(assignee,true);
  select job.id into target from public.jobs job
  join public.course_runs run on run.id = job.course_run_id
  join public.course_templates template on template.id = run.template_id
  join public.job_claims claim on claim.job_id = job.id and claim.status = 'confirmed'
  where job.id = (matches#>>'{job,0,id}')::uuid and run.id = (matches#>>'{run,0,id}')::uuid
    and job.company_internal and job.currency = 'EUR' and job.status = 'filled'
    and run.organisation_id = (items->0->>'organisation_id')::uuid and run.archived_at is null
    and lower(btrim(template.title)) = lower(btrim(items->0->>'title'))
    and lower(btrim(job.title)) = lower(btrim(items->1->>'title'))
    and claim.lecturer_id = lecturer and claim.total_amount = 0
    and not exists (select from public.job_claims other
      where other.job_id = job.id and other.status = 'confirmed' and other.id <> claim.id)
    and array(select tstzrange(slot.starts_at,slot.ends_at,'[)') from public.assignment_sessions slot
      where slot.claim_id = claim.id and slot.released_at is null order by slot.starts_at,slot.ends_at) = schedule
  for update of job for share of run, template, claim;
  if target is null or private.course_json_batch_existing(items) is distinct from matches then
    raise sqlstate 'PT409' using message = 'course_json_existing_match';
  end if;
  return target;
end;
$$;
revoke all on function private.course_json_price_target(jsonb,jsonb) from public, anon, authenticated, service_role;

-- Both single and batch imports follow the same protected, receipt-aware
-- command. Priced imports never grant permission to create parallel copies.
create or replace function public.import_course_json_batch_item(
  p_request_id uuid,p_organisation_id uuid,p_payload jsonb,p_publish boolean,p_create_copy boolean
) returns jsonb language plpgsql security invoker set search_path = '' as $$
begin
  if p_payload->'offer' ? 'internal_customer_price' then
    if p_create_copy is distinct from false then raise invalid_parameter_value; end if;
  else
    perform private.require_fresh_course_json_batch_item(p_request_id,p_organisation_id,p_payload,p_create_copy);
  end if;
  return public.import_course_json(p_request_id,p_organisation_id,p_payload,p_publish);
end;
$$;

-- Keep the full input (including price) in the idempotency digest, but pass
-- only staffing fields to the existing company-only offer commands. Save
-- revenue with the standard finance checks and audit in this transaction.
do $migration$
declare
  patch record;
  definition text;
  current_signature text;
begin
  for patch in select * from (values
    ('private.require_fresh_course_json_batch_item(uuid,uuid,jsonb,boolean)',
      $old$  perform private.course_json_batch_existing(items);
  for lock_key in select distinct pg_catalog.hashtextextended('course-json-batch:' || jsonb_build_array(
    candidate->'organisation_id',candidate->'kind',lower(btrim(candidate->>'title')),
    private.course_import_schedule_key(candidate->'sessions'))::text,0) as key
    from jsonb_array_elements(items) candidate order by key loop
    perform pg_advisory_xact_lock(lock_key);
  end loop;$old$,
      $new$  perform private.lock_course_json_candidates(items);$new$),
    ('private.require_fresh_course_json_batch_item(uuid,uuid,jsonb,boolean)',
      $old$  lock_key bigint;$old$,
      $new$  -- Candidate locks are acquired by the common helper.$new$),
    ('private.import_course_json(uuid,uuid,jsonb,boolean)',
      $old$  target_job_id uuid;$old$,
      $new$  target_job_id uuid;
  price_candidates jsonb;
  customer_price jsonb := offer->'internal_customer_price';$new$),
    ('private.import_course_json(uuid,uuid,jsonb,boolean)',
      $old$  perform 1 from public.profiles p where p.id = actor and p.active for share;$old$,
      $new$  if customer_price is not null then
    if not p_publish or not linked_course or offer->>'audience' is distinct from 'company'
      or coalesce(offer->>'publication','') not in ('published','recorded')
      or jsonb_typeof(offer->'assignee') is distinct from 'object'
      or nullif(offer->'pricing','null'::jsonb) is not null
      or nullif(offer->'training_components','null'::jsonb) is not null
      or jsonb_typeof(customer_price) <> 'number' then
      raise invalid_parameter_value using message = 'course_json_internal_price_invalid';
    end if;
    if customer_price::numeric not between 0.01 and 1000000
      or customer_price::numeric <> round(customer_price::numeric,2) then
      raise invalid_parameter_value using message = 'course_json_internal_price_invalid';
    end if;
    if not private.has_permission('finance.manage') or not private.has_permission('finance.gross.read') then
      raise insufficient_privilege;
    end if;
    price_candidates := jsonb_build_array(
      jsonb_build_object('key','run','kind','course_run','organisation_id',p_organisation_id,
        'title',course->>'title','sessions',run->'sessions'),
      jsonb_build_object('key','job','kind','job','organisation_id',p_organisation_id,
        'title',coalesce(offer->>'title',course->>'title'),'sessions',run->'sessions'));
    perform private.lock_course_json_candidates(price_candidates);
    offer := offer - 'internal_customer_price';
  end if;
  perform 1 from public.profiles p where p.id = actor and p.active for share;$new$),
    ('private.import_course_json(uuid,uuid,jsonb,boolean)',
      $old$  topic_ids := private.course_json_topic_ids(coalesce(course->'topics','[]'::jsonb));$old$,
      $new$  if customer_price is not null then
    target_job_id := private.course_json_price_target(price_candidates,offer->'assignee');
  end if;
  if target_job_id is not null then
    if materials <> '[]'::jsonb then
      raise sqlstate 'PT409' using message = 'course_json_existing_match';
    end if;
    select r.template_id,r.id into strict target_template_id,target_run_id
      from public.jobs j join public.course_runs r on r.id = j.course_run_id where j.id = target_job_id;
  else
  topic_ids := private.course_json_topic_ids(coalesce(course->'topics','[]'::jsonb));$new$),
    ('private.import_course_json(uuid,uuid,jsonb,boolean)',
      $old$  insert into private.course_json_import_receipts(actor_id,request_id,request_digest,$old$,
      $new$  end if;
  if customer_price is not null then
    perform private.save_internal_course_prices(jsonb_build_array(jsonb_build_object(
      'job_id',target_job_id,'amount',customer_price,'expected',null)));
  end if;
  insert into private.course_json_import_receipts(actor_id,request_id,request_digest,$new$),
    ('private.course_json_export(uuid,uuid,uuid,boolean,boolean,boolean)',
      $old$    linked_course := (offer->>'linked_course')::boolean;$old$,
      $new$    linked_course := (offer->>'linked_course')::boolean;
    if linked_course and source_job.company_internal and source_job.currency = 'EUR'
      and offer ? 'assignee' and offer->>'publication' in ('published','recorded')
      and private.has_permission('finance.manage') and private.has_permission('finance.gross.read')
      and private.can_read_job(p_job_id) then
      offer := offer || jsonb_strip_nulls(jsonb_build_object('internal_customer_price',
        private.internal_course_price(p_job_id)->'amount'));
    end if;$new$)
  ) as patches(signature, before, after)
  loop
    if current_signature is distinct from patch.signature then
      if current_signature is not null then execute definition; end if;
      current_signature := patch.signature;
      definition := pg_get_functiondef(current_signature::regprocedure);
    end if;
    if cardinality(string_to_array(definition,patch.before)) <> 2 then
      raise exception 'Unexpected internal price import boundary: %',patch.signature;
    end if;
    definition := replace(definition,patch.before,patch.after);
  end loop;
  execute definition;
end;
$migration$;

commit;
