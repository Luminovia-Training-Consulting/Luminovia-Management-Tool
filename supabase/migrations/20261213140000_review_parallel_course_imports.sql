begin;

-- Keep the existing response shape. A finance operator comparing otherwise
-- identical internal orders can distinguish the currently confirmed lecturer.
-- Company clients still see only the title they are allowed to read.
do $migration$
declare
  definition text := pg_get_functiondef('private.course_json_batch_existing(jsonb)'::regprocedure);
  original constant text := $src$select job.id,job.title,'job'$src$;
begin
  if cardinality(string_to_array(definition,original)) <> 2 then
    raise exception 'Unexpected course JSON match projection';
  end if;
  execute replace(definition,original,$src$select job.id,case when job_manager and job.company_internal
          and private.has_permission('finance.manage') and private.has_permission('finance.gross.read')
          and private.can_read_job(job.id) then
          job.title || coalesce((select ' · ' || min(nullif(btrim(profile.display_name),''))
            from public.job_claims claim join public.profiles profile on profile.id = claim.lecturer_id
            where claim.job_id = job.id and claim.status = 'confirmed' having count(*) = 1),'')
          else job.title end,'job'$src$);
end;
$migration$;

-- Existing work is recognised by the whole schedule and the confirmed
-- lecturer. An explicit choice also allows an open internal order to be
-- staffed through the regular assignment checks. Never replace a claim.
create function private.review_course_json_price_target(
  items jsonb, offer jsonb, request_id uuid
) returns uuid language plpgsql security invoker set search_path = '' as $$
declare
  matches jsonb := private.course_json_batch_existing(items);
  chosen uuid := (offer->>'existing_job_id')::uuid;
  lecturer uuid;
  target public.jobs;
  assignment jsonb;
  schedule tstzrange[] := private.course_import_schedule_key(items->0->'sessions');
begin
  if chosen is null and matches = '{"run":[],"job":[]}'::jsonb then return null; end if;
  lecturer := private.course_json_assignee_id(offer->'assignee',true);
  perform pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended(lecturer::text,0));
  -- Never treat a missing, stale or cross-company selection as a new order.
  -- With no explicit selection there must be exactly one matching claim.
  begin
    select job.* into strict target from public.jobs job
    join public.course_runs run on run.id = job.course_run_id
    join public.course_templates template on template.id = run.template_id
    where job.company_internal and job.currency = 'EUR' and job.status in ('filled','published')
      and run.organisation_id = (items->0->>'organisation_id')::uuid and run.archived_at is null
      and lower(btrim(template.title)) = lower(btrim(items->0->>'title'))
      and lower(btrim(job.title)) = lower(btrim(items->1->>'title'))
      and private.can_read_job(job.id)
      and matches->'job' @> jsonb_build_array(jsonb_build_object('id',job.id,'kind','job'))
      and matches->'run' @> jsonb_build_array(jsonb_build_object('id',run.id,'kind','course_run'))
      and (job.id = chosen or (chosen is null and exists (
        select from public.job_claims claim where claim.job_id = job.id
          and claim.status = 'confirmed' and claim.lecturer_id = lecturer)))
    for update of job for share of run, template;
  exception when no_data_found or too_many_rows then
    raise sqlstate 'PT409' using message = 'course_json_existing_match';
  end;

  if private.course_json_batch_existing(items) is distinct from matches then
    raise sqlstate 'PT409' using message = 'course_json_existing_match';
  end if;
  if target.status = 'published' then
    if chosen is null or target.capacity <> 1 or target.total_amount is distinct from 0
      or offer->>'publication' <> 'published' or not (offer->'assignee' ? 'account_id')
      or exists(select from public.job_claims where job_id = target.id and status = 'confirmed')
      or exists(select from public.job_sessions where job_id = target.id and starts_at <= clock_timestamp()) then
      raise sqlstate 'PT409' using message = 'course_json_existing_match';
    end if;
    insert into private.course_json_staffing_context values (pg_catalog.pg_current_xact_id(),target.course_run_id,lecturer);
    assignment := private.manual_assign_job(target.id,lecturer,target.terms_version,target.lifecycle_version,
      md5('course-json-existing-assignment:' || request_id::text)::uuid);
    delete from private.course_json_staffing_context context
      where context.transaction_id = pg_catalog.pg_current_xact_id_if_assigned()
        and context.course_run_id = target.course_run_id;
    if assignment->>'status' is distinct from 'confirmed' then
      raise exception 'course_json_assignee_ineligible' using errcode = '22023',
        detail = coalesce(assignment->>'status','not_eligible');
    end if;
  end if;

  perform 1 from public.job_claims claim
  where claim.job_id = target.id and claim.status = 'confirmed'
    and claim.lecturer_id = lecturer and claim.total_amount = 0
    and not exists (select from public.job_claims other
      where other.job_id = target.id and other.status = 'confirmed' and other.id <> claim.id)
    and array(select tstzrange(slot.starts_at,slot.ends_at,'[)') from public.assignment_sessions slot
      where slot.claim_id = claim.id and slot.released_at is null order by slot.starts_at,slot.ends_at) = schedule
  for share of claim;
  if not found then raise sqlstate 'PT409' using message = 'course_json_existing_match'; end if;
  return target.id;
end;
$$;
revoke all on function private.review_course_json_price_target(jsonb,jsonb,uuid) from public, anon, authenticated, service_role;

-- Extend the internal command without changing any public RPC signatures.
-- Keep earlier receipts byte-compatible. A deliberate priced copy has its
-- own digest, so a retry cannot switch from reuse to copy or vice versa.
do $migration$
declare
  definition text := pg_get_functiondef('private.import_course_json(uuid,uuid,jsonb,boolean)'::regprocedure);
  patch record;
begin
  for patch in select * from (values
    ($old$FUNCTION private.import_course_json(p_request_id uuid, p_organisation_id uuid, p_payload jsonb, p_publish boolean)$old$,
     $new$FUNCTION private.import_reviewed_course_json(p_request_id uuid, p_organisation_id uuid, p_payload jsonb, p_publish boolean, p_create_copy boolean)$new$),
    ($old$  if customer_price is not null then
    if not p_publish$old$,
     $new$  if p_create_copy is null or (p_create_copy and customer_price is null)
    or (offer ? 'existing_job_id' and (p_create_copy or customer_price is null
      or jsonb_typeof(offer->'existing_job_id') is distinct from 'string'
      or not pg_input_is_valid(offer->>'existing_job_id','uuid'))) then
    raise invalid_parameter_value using message = 'course_json_internal_price_invalid';
  end if;
  if customer_price is not null then
    if not p_publish$new$),
    ($old$jsonb_build_array(p_organisation_id,p_publish,p_payload)::text$old$,
     $new$(jsonb_build_array(p_organisation_id,p_publish,p_payload) ||
      case when p_create_copy then '[true]'::jsonb else '[]'::jsonb end)::text$new$),
    ($old$  if customer_price is not null then
    target_job_id := private.course_json_price_target(price_candidates,offer->'assignee');$old$,
     $new$  if customer_price is not null and not p_create_copy then
    target_job_id := private.review_course_json_price_target(price_candidates,offer,p_request_id);$new$)
  ) as patches(before,after)
  loop
    if cardinality(string_to_array(definition,patch.before)) <> 2 then
      raise exception 'Unexpected internal course JSON review boundary: %', patch.before;
    end if;
    definition := replace(definition,patch.before,patch.after);
  end loop;
  execute definition;
end;
$migration$;
revoke all on function private.import_reviewed_course_json(uuid,uuid,jsonb,boolean,boolean) from public, anon, authenticated, service_role;
grant execute on function private.import_reviewed_course_json(uuid,uuid,jsonb,boolean,boolean) to authenticated;

create or replace function private.import_course_json(
  p_request_id uuid,p_organisation_id uuid,p_payload jsonb,p_publish boolean
) returns jsonb language sql security invoker set search_path = '' as $$
  select private.import_reviewed_course_json(p_request_id,p_organisation_id,p_payload,p_publish,false)
$$;

create or replace function public.import_course_json_batch_item(
  p_request_id uuid,p_organisation_id uuid,p_payload jsonb,p_publish boolean,p_create_copy boolean
) returns jsonb language plpgsql security invoker set search_path = '' as $$
begin
  if p_payload->'offer' ? 'internal_customer_price' then
    return private.import_reviewed_course_json(p_request_id,p_organisation_id,p_payload,p_publish,p_create_copy);
  end if;
  perform private.require_fresh_course_json_batch_item(p_request_id,p_organisation_id,p_payload,p_create_copy);
  return public.import_course_json(p_request_id,p_organisation_id,p_payload,p_publish);
end;
$$;

-- The superseded private helper was callable only by the import owner.
drop function private.course_json_price_target(jsonb,jsonb);
commit;
