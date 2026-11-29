begin;

-- Bind company staffing to the same unambiguous organisation used for company
-- order decisions. Membership in a different company never supplies a contract.
create function private.takeover_company(p_job uuid, p_lecturer uuid)
returns uuid language sql stable set search_path = '' as $$
  select member.organisation_id
  from private.company_lecturers member
  where member.lecturer_id = p_lecturer
    and member.organisation_id = private.customer_order_job_organisation(p_job);
$$;

-- Resolve requirements from server-owned offer and course records. Broad
-- teaching areas still support discovery, while each required topic is
-- checked against the lecturer's declared expertise at acceptance.
create function private.takeover_topics_selected(p_job uuid, p_lecturer uuid)
returns boolean language sql stable set search_path = '' as $$
  select not exists (
    select 1 from (
      select topic_id from public.job_requirements where job_id = p_job
      union
      select topic.topic_id from public.jobs job
      join public.course_runs run on run.id = job.course_run_id
      join public.course_template_topics topic on topic.template_id = run.template_id
      where job.id = p_job
    ) required
    where not exists (
      select 1 from public.lecturer_topics selected
      join public.topics topic on topic.id = selected.topic_id and topic.archived_at is null
      where selected.user_id = p_lecturer and selected.topic_id = required.topic_id
    )
  );
$$;

-- Return the existing eligibility vocabulary and an optional personal
-- contract snapshot. The company file may satisfy the gate without exposing
-- its metadata or masquerading as the lecturer's own contract.
create function private.takeover_requirements(
  p_job uuid, p_lecturer uuid, p_starts timestamptz, p_ends timestamptz
) returns table(status text, contract_id uuid)
language plpgsql stable set search_path = '' as $$
declare
  company uuid;
  personal_contract uuid;
begin
  if not private.takeover_topics_selected(p_job, p_lecturer) then
    return query select 'not_eligible'::text, null::uuid;
    return;
  end if;

  if not exists (
    select 1 from public.documents cv
    join public.document_versions version on version.id = cv.current_version_id
      and version.document_id = cv.id and version.status = 'clean'
    where cv.owner_id = p_lecturer and cv.scope = 'personal' and cv.kind = 'cv'
      and cv.deleted_at is null and cv.status = 'clean'
  ) then
    return query select 'prerequisite_missing'::text, null::uuid;
    return;
  end if;

  company := private.takeover_company(p_job, p_lecturer);
  if company is null then
    personal_contract := private.current_contract_for_interval(p_lecturer, p_starts, p_ends);
    if personal_contract is null then
      return query select 'prerequisite_missing'::text, null::uuid;
      return;
    end if;
  elsif not exists (
    select 1 from private.ready_organisation_contracts agreement
    join public.organisations organisation on organisation.id = agreement.organisation_id
      and organisation.archived_at is null
    where agreement.organisation_id = company
  ) then
    return query select 'prerequisite_missing'::text, null::uuid;
    return;
  end if;

  return query select 'eligible'::text, personal_contract;
end;
$$;

revoke all on function private.takeover_company(uuid,uuid),
  private.takeover_topics_selected(uuid,uuid),
  private.takeover_requirements(uuid,uuid,timestamptz,timestamptz)
  from public, anon, authenticated, service_role;

-- Patch the current composed allocation functions at exact anchors. Existing
-- authority, pricing, lock ordering, idempotency and schedule checks stay
-- in those functions. Do not apply commercial gates to Academy scheduling.
do $migration$
declare
  rule record;
  definition text;
begin
  for rule in select * from (values
    ('private.claim_job_base(uuid,uuid,integer)',
      $old$v_contract uuid;$old$,
      $new$v_contract uuid; takeover_status text;$new$),
    ('private.claim_job_base(uuid,uuid,integer)',
      $old$ if j.requires_contract then
  v_contract=private.current_contract_for_interval(actor,(select min(starts_at) from public.job_sessions where job_id=j.id),(select max(ends_at) from public.job_sessions where job_id=j.id));
  if v_contract is null then return jsonb_build_object('status','prerequisite_missing'); end if;
 end if;$old$,
      $new$ select gate.status, gate.contract_id into takeover_status, v_contract
 from private.takeover_requirements(j.id, actor,
   (select min(starts_at) from public.job_sessions where job_id=j.id),
   (select max(ends_at) from public.job_sessions where job_id=j.id)) gate;
 if takeover_status <> 'eligible' then return jsonb_build_object('status',takeover_status); end if;$new$),
    ('private.replacement_eligibility_before_company_rejection_guard(uuid,uuid,uuid)',
      $old$intervals jsonb;$old$,
      $new$intervals jsonb; takeover_status text;$new$),
    ('private.replacement_eligibility_before_company_rejection_guard(uuid,uuid,uuid)',
      $old$ if j.requires_contract and private.current_contract_for_interval(p_user,starts,ends) is null then return 'prerequisite_missing';end if;$old$,
      $new$ select gate.status into takeover_status from private.takeover_requirements(j.id,p_user,starts,ends) gate;
 if takeover_status <> 'eligible' then return takeover_status; end if;$new$),
    ('private.marketplace_eligibility_before_company_rejection_guard(uuid,uuid)',
      $old$and (not j.requires_contract or private.current_contract_for_interval(p_user,
  (select min(starts_at) from public.job_sessions where job_id=j.id),
  (select max(ends_at) from public.job_sessions where job_id=j.id)) is not null)$old$,
      $new$and (select gate.status from private.takeover_requirements(j.id,p_user,
  (select min(starts_at) from public.job_sessions where job_id=j.id),
  (select max(ends_at) from public.job_sessions where job_id=j.id)) gate) = 'eligible'$new$),
    ('private.confirm_staff_job_assignment(uuid,uuid,integer,integer,uuid,boolean)',
      $old$ if j.requires_contract then contract=private.current_contract_for_interval(p_lecturer_id,(select min(starts_at) from public.job_sessions where job_id=j.id),(select max(ends_at) from public.job_sessions where job_id=j.id));end if;$old$,
      $new$ select gate.status, gate.contract_id into eligibility, contract
 from private.takeover_requirements(j.id,p_lecturer_id,
   (select min(starts_at) from public.job_sessions where job_id=j.id),
   (select max(ends_at) from public.job_sessions where job_id=j.id)) gate;
 if eligibility <> 'eligible' then return jsonb_build_object('status',eligibility); end if;$new$),
    ('private.respond_job_substitution(uuid,text,text,uuid,boolean)',
      $old$ if j.requires_contract then contract=private.current_contract_for_interval(actor,(select min(starts_at) from public.assignment_sessions where claim_id=original.id),(select max(ends_at) from public.assignment_sessions where claim_id=original.id));end if;$old$,
      $new$ select gate.status, gate.contract_id into status, contract
 from private.takeover_requirements(j.id,actor,
   (select min(starts_at) from public.assignment_sessions where claim_id=original.id and released_at is null),
   (select max(ends_at) from public.assignment_sessions where claim_id=original.id and released_at is null)) gate;
 if status <> 'eligible' then return jsonb_build_object('status',status); end if;$new$)
  ) as rules(signature, anchor, replacement)
  loop
    definition := pg_catalog.pg_get_functiondef(rule.signature::regprocedure);
    if cardinality(string_to_array(definition, rule.anchor)) <> 2 then
      raise exception 'Expected exactly one takeover gate anchor in %', rule.signature;
    end if;
    execute replace(definition, rule.anchor, rule.replacement);
  end loop;
end
$migration$;

commit;
