begin;

create function private.course_json_offer_export(p_job_id uuid)
returns jsonb language plpgsql stable set search_path = '' as $$
declare
  job public.jobs;
  ledger private.job_commission_offers;
  linked_course boolean;
  company_only boolean;
  pricing jsonb := 'null'::jsonb;
  assignee text;
  offer_topics jsonb;
begin
  if not private.actor_active() or not private.has_role(array['owner','admin','management'])
    or not private.has_permission('jobs.manage') then
    raise insufficient_privilege;
  end if;
  select * into job from public.jobs where id = p_job_id;
  if not found then raise insufficient_privilege; end if;

  linked_course := job.course_run_id is not null
    and not exists (
      select 1 from private.job_lifecycle_requests receipt
      where receipt.result = job.id and receipt.payload->>'action' = 'create_capacity_job'
    )
    and not exists (
      select 1 from public.audit_events event
      where event.resource_id = job.id and event.action in ('job.created.draft','job.created.published')
    );
  company_only := job.company_internal or exists (
    select 1 from public.course_runs run where run.id = job.course_run_id and run.own_lecturers_only
  );

  if linked_course then
    -- A historical shared course can have separate blocks for different jobs.
    -- The portable linked format represents one complete schedule.
    if exists (
      (select starts_at,ends_at from public.course_sessions where course_run_id = job.course_run_id
        except all
       select starts_at,ends_at from public.job_sessions where job_id = job.id)
      union all
      (select starts_at,ends_at from public.job_sessions where job_id = job.id
        except all
       select starts_at,ends_at from public.course_sessions where course_run_id = job.course_run_id)
    ) then
      raise exception 'course_json_offer_split_schedule_unsupported' using errcode = '22023';
    end if;
    if exists (
      select 1 from public.course_runs run
      where run.id = job.course_run_id and exists (
        (select topic_id from public.course_template_topics where template_id = run.template_id
          except
         select topic_id from public.job_requirements where job_id = job.id)
        union all
        (select topic_id from public.job_requirements where job_id = job.id
          except
         select topic_id from public.course_template_topics where template_id = run.template_id)
      )
    ) then
      select coalesce(jsonb_agg(jsonb_build_object('kind',topic.kind,
        'label_de',topic.label_de,'label_en',topic.label_en) order by topic.kind,topic.label_de,topic.label_en),'[]'::jsonb)
      into offer_topics
      from public.job_requirements requirement
      join public.topics topic on topic.id = requirement.topic_id
      where requirement.job_id = job.id;
    end if;
  end if;
  if company_only and not job.company_internal then
    raise exception 'course_json_offer_company_pricing_unsupported' using errcode = '22023';
  end if;

  if not job.company_internal then
    select * into ledger from private.job_commission_offers where job_id = job.id;
    if found then
      if not private.has_permission('finance.gross.read') then
        -- Reuse the board's limited explicit override disclosure for the creator.
        if private.commission_offer_policy(job.id) is null then raise insufficient_privilege; end if;
      end if;
      pricing := jsonb_build_object(
        'basis', 'gross', 'amount', ledger.gross_amount, 'total_amount', ledger.gross_total_amount,
        'currency', ledger.currency, 'rate_unit', job.rate_unit
      ) || case
        when ledger.pricing_mode = 'role_split' and ledger.platform_percent_override is null then '{}'::jsonb
        else jsonb_build_object('platform_percent',coalesce(ledger.platform_percent_override,ledger.platform_percent))
      end;
    else
      pricing := jsonb_build_object(
        'basis', 'net', 'amount', job.amount, 'total_amount', job.total_amount,
        'currency', job.currency, 'rate_unit', job.rate_unit
      );
    end if;
  end if;

  -- Carry only an unambiguous active lecturer holding the entire assignment.
  -- Earlier partial reassignments and historical multiple allocations remain local.
  select profile.display_name into assignee
  from public.job_claims claim
  join public.profiles profile on profile.id = claim.lecturer_id
  where claim.job_id = job.id and claim.status = 'confirmed'
    and (select count(*) from public.job_claims other where other.job_id = job.id and other.status = 'confirmed') = 1
    and profile.active and private.lecturer_user(profile.id)
    and length(btrim(profile.display_name)) between 1 and 200
    and not exists (
      (select starts_at,ends_at from public.job_sessions where job_id = job.id
        except all
       select starts_at,ends_at from public.assignment_sessions where claim_id = claim.id and released_at is null)
      union all
      (select starts_at,ends_at from public.assignment_sessions where claim_id = claim.id and released_at is null
        except all
       select starts_at,ends_at from public.job_sessions where job_id = job.id)
    );

  return jsonb_build_object(
    'linked_course',linked_course,'title',job.title,'description',job.description,
    'audience',case when company_only then 'company' else 'marketplace' end,
    'publication',case when job.status in ('published','filled') then 'published' else 'draft' end,
    'terms',job.terms,'requires_contract',job.requires_contract,'claim_deadline',job.claim_deadline,
    'pricing',pricing
  ) || case when assignee is null then '{}'::jsonb
    else jsonb_build_object('assignee',jsonb_build_object('display_name',btrim(assignee)))
  end || case when offer_topics is null then '{}'::jsonb
    else jsonb_build_object('topics',offer_topics)
  end;
end;
$$;

create function private.create_course_json_offer(
  p_organisation_id uuid,p_run_id uuid,p_offer jsonb,p_schedule jsonb,p_topic_ids uuid[],
  p_request_id uuid,p_publish boolean
)
returns uuid language plpgsql set search_path = '' as $$
declare
  linked_course boolean;
  company_only boolean;
  pricing jsonb := p_offer->'pricing';
  basis text;
  amount numeric;
  total numeric;
  platform_percent numeric;
  rate_unit text;
  currency text;
  title text;
  terms text;
  deadline timestamptz;
  first_session timestamptz;
  sessions jsonb;
  payload jsonb;
  edit_payload jsonb := '{}'::jsonb;
  job_id uuid;
  job public.jobs;
  selected_lecturers uuid[];
  lecturer_id uuid;
  terms_version integer;
  assignment jsonb;
begin
  if not private.actor_active() or not private.has_role(array['owner','admin','management'])
    or not private.has_permission('jobs.manage') then
    raise insufficient_privilege;
  end if;
  if jsonb_typeof(p_offer) is distinct from 'object' or p_request_id is null or p_publish is null
    or p_organisation_id is null then
    raise invalid_parameter_value;
  end if;
  if exists (
    select 1 from jsonb_object_keys(p_offer) as field
    where field not in ('linked_course','title','description','audience','publication','terms','requires_contract','claim_deadline','pricing','assignee','topics')
  ) or jsonb_typeof(p_offer->'linked_course') is distinct from 'boolean'
    or coalesce(p_offer->>'audience','') not in ('marketplace','company')
    or (p_offer ? 'publication' and coalesce(p_offer->>'publication','') not in ('draft','published'))
    or (p_offer ? 'topics' and (
      jsonb_typeof(p_offer->'topics') is distinct from 'array' or p_topic_ids is null
    ))
    or (p_offer ? 'title' and jsonb_typeof(p_offer->'title') is distinct from 'string')
    or (p_offer ? 'description' and jsonb_typeof(p_offer->'description') is distinct from 'string')
    or (p_offer ? 'terms' and jsonb_typeof(p_offer->'terms') is distinct from 'string')
    or (p_offer ? 'requires_contract' and jsonb_typeof(p_offer->'requires_contract') is distinct from 'boolean')
    or (p_offer ? 'claim_deadline' and jsonb_typeof(p_offer->'claim_deadline') not in ('null','string'))
    or length(coalesce(p_offer->>'description','')) > 12000 then
    raise invalid_parameter_value;
  end if;
  linked_course := (p_offer->>'linked_course')::boolean;
  company_only := p_offer->>'audience' = 'company';
  title := btrim(coalesce(p_offer->>'title',case when not linked_course then p_schedule->>'title' end));
  terms := coalesce(p_offer->>'terms','Accepted lecturer assignment terms.');
  if (title is not null and length(title) not between 1 and 200)
    or length(btrim(terms)) < 1 or length(terms) > 12000
    or (not company_only and not (p_offer ? 'terms'))
    or linked_course is distinct from (p_run_id is not null) then
    raise invalid_parameter_value;
  end if;

  if company_only then
    if not linked_course or coalesce(pricing,'null'::jsonb) <> 'null'::jsonb
      or p_offer->'requires_contract' = 'true'::jsonb then
      raise exception 'course_json_offer_company_pricing_unsupported' using errcode = '22023';
    end if;
  else
    if jsonb_typeof(pricing) is distinct from 'object' then raise invalid_parameter_value; end if;
    if exists (
      select 1 from jsonb_object_keys(pricing) as field
      where field not in ('basis','amount','total_amount','currency','rate_unit','platform_percent')
    ) or coalesce(pricing->>'basis','') not in ('gross','net')
      or coalesce(pricing->>'currency','') not in ('EUR','AUD','USD','CHF')
      or coalesce(pricing->>'rate_unit','') not in ('per_day','per_hour','per_teaching_unit','fixed_total')
      or jsonb_typeof(pricing->'amount') is distinct from 'number'
      or jsonb_typeof(pricing->'total_amount') is distinct from 'number'
      or (pricing ? 'platform_percent' and (
        pricing->>'basis' <> 'gross' or jsonb_typeof(pricing->'platform_percent') is distinct from 'number'
      )) then
      raise invalid_parameter_value;
    end if;
    basis := pricing->>'basis';
    amount := (pricing->>'amount')::numeric;
    total := (pricing->>'total_amount')::numeric;
    platform_percent := (pricing->>'platform_percent')::numeric;
    rate_unit := pricing->>'rate_unit';
    currency := pricing->>'currency';
    if amount not between 0.01 and 9999999999.99 or total not between 0.01 and 9999999999.99
      or amount <> round(amount,2) or total <> round(total,2) or (rate_unit = 'fixed_total' and amount <> total)
      or (platform_percent is not null and (platform_percent not between 0 and 100 or platform_percent <> round(platform_percent,2))) then
      raise invalid_parameter_value;
    end if;
    if basis = 'gross' and not private.has_permission('finance.gross.read')
      and not (private.can_price_owned_course_offers() and platform_percent is not null) then
      raise insufficient_privilege;
    end if;
  end if;

  if p_offer ? 'assignee' then
    if not p_publish or jsonb_typeof(p_offer->'assignee') is distinct from 'object' then
      raise exception 'course_json_assignee_publication_required' using errcode = '22023';
    end if;
    if (p_offer->'assignee') - 'display_name' <> '{}'::jsonb
      or jsonb_typeof(p_offer->'assignee'->'display_name') is distinct from 'string'
      or length(btrim(p_offer->'assignee'->>'display_name')) not between 1 and 200 then
      raise invalid_parameter_value;
    end if;
    select array_agg(candidate.id) into selected_lecturers
    from (
      select profile.id from public.profiles profile
      where profile.active and private.lecturer_user(profile.id)
        and btrim(profile.display_name) = btrim(p_offer->'assignee'->>'display_name')
      order by profile.id
      limit 2 for share
    ) candidate;
    if coalesce(cardinality(selected_lecturers),0) <> 1 then
      raise exception 'course_json_assignee_unresolved' using errcode = '22023';
    end if;
    lecturer_id := selected_lecturers[1];
  end if;

  if linked_course then
    perform 1 from public.course_runs
    where id = p_run_id and organisation_id = p_organisation_id and archived_at is null
    for share;
    if not found then raise invalid_parameter_value; end if;
    select min(starts_at) into first_session
    from public.course_sessions where course_run_id = p_run_id;
  else
    if title is null or jsonb_typeof(p_schedule) is distinct from 'object'
      or jsonb_typeof(p_schedule->'sessions') is distinct from 'array'
      or coalesce(p_schedule->>'delivery_type','') not in ('online','onsite')
      or not exists (select 1 from pg_catalog.pg_timezone_names where name = p_schedule->>'time_zone') then
      raise invalid_parameter_value;
    end if;
    if jsonb_array_length(p_schedule->'sessions') not between 1 and 60 then
      raise invalid_parameter_value;
    end if;
    select min((slot->>'starts_at')::timestamptz),
      jsonb_agg(jsonb_build_object('starts_at',slot->'starts_at','ends_at',slot->'ends_at') order by position)
    into first_session,sessions
    from jsonb_array_elements(p_schedule->'sessions') with ordinality as source(slot,position);
  end if;
  if p_offer->>'claim_deadline' is not null then
    if p_offer->>'claim_deadline' !~ 'T[0-9]{2}:[0-9]{2}.*(Z|[+-][0-9]{2}:[0-9]{2})$' then
      raise exception 'course_json_offer_deadline_invalid' using errcode = '22023';
    end if;
    deadline := (p_offer->>'claim_deadline')::timestamptz;
    if not isfinite(deadline) or deadline <= clock_timestamp() or deadline > first_session then
      raise exception 'course_json_offer_deadline_invalid' using errcode = '22023';
    end if;
  end if;
  if first_session is null or not isfinite(first_session) or first_session <= clock_timestamp() then
    raise exception 'course_json_offer_schedule_invalid' using errcode = '22023';
  end if;

  payload := jsonb_strip_nulls(jsonb_build_object(
    'status','draft','title',title,'description',p_offer->'description','terms',terms,'claim_deadline',deadline
  ));
  if company_only then
    payload := payload || '{"own_lecturers_only":true}'::jsonb;
  else
    payload := payload || jsonb_build_object(
      'requires_contract',coalesce((p_offer->>'requires_contract')::boolean,basis = 'gross'),
      'rate_unit',rate_unit,'currency',currency
    ) || case when basis = 'gross' then jsonb_build_object('gross_amount',amount,'gross_total_amount',total)
      else jsonb_build_object('amount',amount,'total_amount',total)
    end;
  end if;

  if linked_course then
    -- The initial linked wizard limits terms to 10,000 characters, while its
    -- versioned draft editor supports all 12,000 stored characters.
    if length(terms) > 10000 then
      payload := payload || jsonb_build_object('terms',left(btrim(terms),10000));
      edit_payload := edit_payload || jsonb_build_object('terms',terms);
    end if;
    if p_offer ? 'topics' then
      edit_payload := edit_payload || jsonb_build_object('topic_ids',p_topic_ids);
    end if;
    job_id := private.create_course_run_job(
      p_run_id,payload || jsonb_build_object('source_revision',private.course_run_job_defaults(p_run_id)->>'source_revision'),
      platform_percent,p_request_id
    );
    if edit_payload <> '{}'::jsonb then
      select * into strict job from public.jobs where id = job_id;
      perform private.manage_job_offer(job_id,'edit',job.lifecycle_version,
        md5('course-json-offer-edit:' || p_request_id::text)::uuid,edit_payload);
    end if;
  else
    payload := payload || jsonb_build_object(
      'description',coalesce(p_offer->>'description',p_schedule->>'description',''),'time_zone',p_schedule->>'time_zone',
      'delivery_type',p_schedule->>'delivery_type','location',coalesce(p_schedule->>'venue',''),'sessions',sessions,
      'topic_ids',coalesce(p_topic_ids,array[]::uuid[])
    );
    job_id := private.create_capacity_job(payload,1,p_request_id,p_organisation_id,platform_percent);
  end if;

  if p_publish then
    select * into strict job from public.jobs where id = job_id;
    if job.status = 'draft' then
      perform private.manage_job_offer(job_id,'published',job.lifecycle_version,
        md5('course-json-offer-publication:' || p_request_id::text)::uuid,'{}'::jsonb);
    end if;
    if lecturer_id is not null then
      select * into strict job from public.jobs where id = job_id;
      terms_version := case when exists (
        select 1 from private.job_commission_offers offer where offer.job_id = job.id and offer.pricing_mode = 'role_split'
      ) then private.role_quote_version(job.terms_version,lecturer_id) else job.terms_version end;
      assignment := private.manual_assign_job(job_id,lecturer_id,terms_version,job.lifecycle_version,
        md5('course-json-offer-assignment:' || p_request_id::text)::uuid);
      if assignment->>'status' is distinct from 'confirmed' then
        raise exception 'course_json_assignee_ineligible' using errcode = '22023';
      end if;
    end if;
  end if;
  return job_id;
end;
$$;

revoke all on function private.course_json_offer_export(uuid),
  private.create_course_json_offer(uuid,uuid,jsonb,jsonb,uuid[],uuid,boolean)
from public,anon,authenticated,service_role;

commit;
