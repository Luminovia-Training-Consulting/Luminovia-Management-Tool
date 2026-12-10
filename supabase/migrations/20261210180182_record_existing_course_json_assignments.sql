begin;

-- Record existing internal staffing separately from advertising or accepting a new offer.
-- The portable importer owns the surrounding transaction and its idempotent receipt.
create function private.record_course_json_staffing(
  p_organisation_id uuid, p_run_id uuid, p_offer jsonb, p_topic_ids uuid[],
  p_request_id uuid, p_confirm boolean
) returns uuid
language plpgsql set search_path = '' as $$
declare
  run public.course_runs;
  company public.organisations;
  template public.course_templates;
  selected uuid[];
  lecturer uuid;
  recorded_job_id uuid;
  recorded_claim_id uuid;
  remaining_start timestamptz;
  remaining_end timestamptz;
  title text := btrim(p_offer->>'title');
  recorded_terms text := btrim(p_offer->>'terms');
begin
  perform private.require_course_json_management();
  if not private.has_permission('jobs.manage') then raise insufficient_privilege; end if;
  if p_confirm is distinct from true or p_request_id is null or p_run_id is null
    or p_organisation_id is null or jsonb_typeof(p_offer) is distinct from 'object'
    or (p_offer - array['linked_course','title','description','audience','publication',
                        'terms','assignee','topics']) <> '{}'::jsonb
    or p_offer->'linked_course' is distinct from 'true'::jsonb
    or p_offer->>'audience' is distinct from 'company'
    or jsonb_typeof(p_offer->'assignee') is distinct from 'object'
    or ((p_offer->'assignee') - 'display_name') <> '{}'::jsonb
    or jsonb_typeof(p_offer->'assignee'->'display_name') is distinct from 'string'
    or length(btrim(p_offer->'assignee'->>'display_name')) not between 1 and 200
    or (p_offer ? 'title' and (jsonb_typeof(p_offer->'title') <> 'string' or length(title) not between 1 and 200))
    or (p_offer ? 'description' and (jsonb_typeof(p_offer->'description') <> 'string' or length(p_offer->>'description') > 12000))
    or jsonb_typeof(p_offer->'terms') is distinct from 'string' or length(recorded_terms) not between 1 and 12000 then
    raise exception 'course_json_recorded_terms_invalid' using errcode = '22023';
  end if;

  select * into run from public.course_runs
    where id = p_run_id and organisation_id = p_organisation_id and archived_at is null for update;
  if not found then raise invalid_parameter_value; end if;
  select * into strict template from public.course_templates where id = run.template_id for share;
  select * into company from public.organisations where id = p_organisation_id and archived_at is null for share;
  if not found then raise invalid_parameter_value; end if;
  if not exists (select from public.course_sessions where course_run_id = run.id and starts_at <= clock_timestamp())
    or exists (select from public.course_sessions where course_run_id = run.id
      and (not isfinite(starts_at) or not isfinite(ends_at) or ends_at <= starts_at)) then
    raise exception 'course_json_recorded_schedule_invalid' using errcode = '22023';
  end if;
  select min(greatest(slot.starts_at,statement_timestamp())),max(slot.ends_at)
    into remaining_start,remaining_end from public.course_sessions slot
    where slot.course_run_id = run.id and slot.ends_at > statement_timestamp();

  select array_agg(candidate.id) into selected from (
    select profile.id from public.profiles profile
    where profile.active and private.lecturer_user(profile.id)
      and btrim(profile.display_name) = btrim(p_offer->'assignee'->>'display_name')
    order by profile.id limit 2 for share
  ) candidate;
  if coalesce(cardinality(selected),0) <> 1 then
    raise exception 'course_json_assignee_unresolved' using errcode = '22023';
  end if;
  lecturer := selected[1];
  if not exists (select from private.active_company_lecturers(company.id) member where member.id = lecturer) then
    raise exception 'course_json_assignee_ineligible' using errcode = '22023';
  end if;
  perform pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended(lecturer::text,0));

  -- A filled internal assignment never enters the board or the billing workflow.
  -- Takeover requirements still apply to the unfinished portion of a started block.
  insert into public.jobs(course_run_id,title,description,customer_name,delivery_type,location,time_zone,
    status,amount,currency,rate_unit,total_amount,terms,requires_contract,created_by,company_internal)
    values(run.id,coalesce(title,template.title),coalesce(p_offer->>'description',template.description,''),
      company.name,run.delivery_type,run.venue,run.time_zone,'filled',0,'EUR','fixed_total',0,
      recorded_terms,false,auth.uid(),true) returning id into recorded_job_id;
  insert into public.job_sessions(job_id,course_session_id,starts_at,ends_at)
    select recorded_job_id,id,starts_at,ends_at from public.course_sessions where course_run_id = run.id;
  insert into public.job_requirements(job_id,topic_id)
    select recorded_job_id,topic from unnest(coalesce(p_topic_ids,array[]::uuid[])) topic;
  if private.job_lecturer_blocked(recorded_job_id,lecturer)
    or private.company_rejected_lecturer(recorded_job_id,lecturer)
    or (remaining_start is not null and (
      not private.job_subject_matches(recorded_job_id,lecturer)
      or not exists (
        select from private.takeover_requirements(recorded_job_id,lecturer,remaining_start,remaining_end) gate
        where gate.status = 'eligible'
      )
      or exists (
        select from public.course_sessions slot join public.personal_events event on event.user_id = lecturer
        where slot.course_run_id = run.id and slot.ends_at > statement_timestamp()
          and tstzrange(greatest(slot.starts_at,statement_timestamp()),slot.ends_at,'[)')
            && tstzrange(event.starts_at,event.ends_at,'[)')
      )
    )) then
    raise exception 'course_json_assignee_ineligible' using errcode = '22023';
  end if;
  insert into public.job_claims(job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version)
    select id,lecturer,md5('recorded-course-json:'||p_request_id::text)::uuid,0,0,'EUR','fixed_total',recorded_terms,terms_version
    from public.jobs where id = recorded_job_id returning id into recorded_claim_id;
  insert into public.assignment_sessions(claim_id,lecturer_id,starts_at,ends_at)
    select recorded_claim_id,lecturer,starts_at,ends_at from public.job_sessions slot where slot.job_id = recorded_job_id;
  update public.course_runs set published = true where id = run.id;
  insert into public.audit_events(actor_id,action,resource_id,details)
    values(auth.uid(),'course.json.staffing_recorded',recorded_claim_id,
      jsonb_build_object('job_id',recorded_job_id,'course_run_id',run.id,'lecturer_id',lecturer));
  return recorded_job_id;
exception when exclusion_violation then
  raise exception 'course_json_assignee_ineligible' using errcode = '22023';
end;
$$;

revoke all on function private.record_course_json_staffing(uuid,uuid,jsonb,uuid[],uuid,boolean)
from public, anon, authenticated, service_role;

-- Route the explicit transfer state before the normal future-offer checks.
do $migration$
declare
  definition text := pg_get_functiondef('private.create_course_json_offer(uuid,uuid,jsonb,jsonb,uuid[],uuid,boolean)'::regprocedure);
  anchor constant text := E'begin\n  if not private.actor_active()';
begin
  if cardinality(string_to_array(definition, anchor)) <> 2 then
    raise exception 'Unexpected portable course offer definition';
  end if;
  execute replace(definition, anchor, E'begin\n  if p_offer->>\'publication\' = \'recorded\' then\n    return private.record_course_json_staffing(p_organisation_id,p_run_id,p_offer,p_topic_ids,p_request_id,p_publish);\n  end if;\n  if not private.actor_active()');
end;
$migration$;

-- Preserve the transfer mode when the operator explicitly includes the assignee.
-- The ordinary export continues to omit lecturer identity by default.
do $migration$
declare
  definition text := pg_get_functiondef('private.course_json_export(uuid,uuid,uuid,boolean,boolean,boolean)'::regprocedure);
  anchor constant text := $anchor$    if not p_include_assignee then offer := offer - 'assignee'; end if;$anchor$;
begin
  if cardinality(string_to_array(definition, anchor)) <> 2 then
    raise exception 'Unexpected portable course export definition';
  end if;
  execute replace(definition, anchor, $addition$
    if not p_include_assignee then
      offer := offer - 'assignee';
    elsif offer ? 'assignee' and exists (
      select from public.job_claims claim join public.audit_events event on event.resource_id = claim.id
      where claim.job_id = p_job_id and claim.status = 'confirmed'
        and event.action = 'course.json.staffing_recorded'
    ) then
      offer := (offer - array['claim_deadline','requires_contract','pricing','location','training_components'])
        || jsonb_build_object('publication','recorded');
    end if;$addition$);
end;
$migration$;

notify pgrst, 'reload schema';
commit;
