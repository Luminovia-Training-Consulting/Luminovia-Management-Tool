begin;

-- Booking uses the covering agreement. Declared expertise, teaching languages
-- and evidence remain available for recommendations and readiness review.
create or replace function private.takeover_requirements_with_exception(
  p_job uuid, p_lecturer uuid, p_starts timestamptz, p_ends timestamptz, p_assignment_exception boolean
) returns table(status text, contract_id uuid)
language plpgsql stable set search_path = '' as $$
declare
  company uuid := private.takeover_company(p_job, p_lecturer);
  exempt boolean := p_assignment_exception or private.lecturer_takeover_exempt(p_lecturer);
  personal_contract uuid;
begin
  if company is null then
    personal_contract := private.current_contract_for_interval(p_lecturer, p_starts, p_ends);
    if not exempt and personal_contract is null then
      return query select 'prerequisite_missing'::text, null::uuid;
      return;
    end if;
  elsif not exempt and not exists (
    select 1 from private.organisation_takeover_exemptions where organisation_id = company
  ) and not exists (
    select 1 from private.ready_organisation_contracts agreement
    join public.organisations organisation on organisation.id = agreement.organisation_id
      and organisation.archived_at is null
    where agreement.organisation_id = company
  ) then
    return query select 'prerequisite_missing'::text, null::uuid;
    return;
  end if;
  return query select 'eligible'::text, personal_contract;
end
$$;

-- An agreement override uses the same audience and company restrictions as
-- ordinary staffing when listing candidates and when creating the allocation.
create or replace function private.staff_assignment_eligibility(p_job uuid, p_lecturer uuid, p_exception boolean)
returns text language plpgsql stable set search_path = '' as $$
begin
  if private.job_lecturer_blocked(p_job, p_lecturer)
    or private.company_rejected_lecturer(p_job, p_lecturer) then
    return 'not_eligible';
  end if;
  return private.staff_assignment_eligibility_base(p_job, p_lecturer, null, p_exception);
end
$$;

-- Keep the existing transaction owners and the discovery page's bounded quote
-- evaluation. Remove only matching predicates, preserving audience, role,
-- scheduling, consent, live agreement, and historical receipt checks.
do $migration$
declare
  rule record;
  definition text;
begin
  for rule in select * from (values
    ('private.can_read_job(uuid)',
      $old$(job.status = 'published' and (
    (job.urgent_reopened_at is not null and private.teaching_language_matches((
      select run.teaching_language from public.course_runs run where run.id = job.course_run_id
    ), auth.uid())) or private.job_subject_matches(job.id, auth.uid())
))$old$,
      $new$job.status = 'published'$new$),
    ('private.job_discovery_candidates(jsonb)',
      $old$(job.status = 'published' and (
              (job.urgent_reopened_at is not null and private.teaching_language_matches((
                select run.teaching_language from public.course_runs run
                where run.id = job.course_run_id
              ), options.actor))
              or private.job_subject_matches(job.id, options.actor)
            ))$old$,
      $new$job.status = 'published'$new$),
    ('private.claim_job_base(uuid,uuid,integer)',
      $old$  perform private.lock_verified_job_topics(j.id, actor);
  if (j.urgent_reopened_at is not null and not private.job_required_profile_matches(j.id, actor))
     or (j.urgent_reopened_at is null and not private.job_subject_matches(j.id, actor)) then return jsonb_build_object('status','not_eligible'); end if;
$old$, ''),
    ('private.replacement_eligibility_before_company_rejection_guard(uuid,uuid,uuid)',
      $old$ if not private.job_subject_matches(p_job, p_user) then return 'not_eligible';end if;
$old$, ''),
    ('private.staff_assignment_eligibility_base(uuid,uuid,uuid,boolean)',
      $old$ if not p_exception and not private.job_subject_matches(p_job, p_user) then return 'not_eligible';end if;
$old$, ''),
    ('private.confirm_staff_job_assignment_with_exception(uuid,uuid,integer,integer,uuid,boolean,boolean)',
      'perform private.lock_verified_job_topics(j.id, p_lecturer_id); ', ''),
    ('private.marketplace_eligibility_before_company_rejection_guard(uuid,uuid)',
      $old$ and private.job_subject_matches(j.id, p_user)
$old$, E'\n'),
    ('private.manual_assignment_candidates(uuid,text)',
      'private.lecturer_match_reasons(j, profile.id) reasons',
      $new$private.lecturer_match_reasons(j, profile.id) reasons,
            (private.job_subject_matches(j.id, profile.id)
              and private.takeover_topics_selected(j.id, profile.id)) as matches_guidance$new$),
    ('private.manual_assignment_candidates(uuid,text)',
      $old$order by (candidate.status = 'eligible') desc,
$old$, $new$order by (candidate.status = 'eligible') desc,
        (candidate.status = 'eligible' and candidate.matches_guidance) desc,
$new$),
    ('private.manual_assignment_candidates(uuid,text)',
      $old$order by (ranked.status = 'eligible') desc,
$old$, $new$order by (ranked.status = 'eligible') desc,
        (ranked.status = 'eligible' and ranked.matches_guidance) desc,
$new$),
    ('private.record_course_json_staffing(uuid,uuid,jsonb,uuid[],uuid,boolean)',
      $old$      not private.job_subject_matches(recorded_job_id,lecturer)
      or not exists ($old$, $new$      not exists ($new$)
  ) as rules(signature, anchor, replacement)
  loop
    definition := pg_catalog.pg_get_functiondef(rule.signature::regprocedure);
    if cardinality(string_to_array(definition, rule.anchor)) <> 2 then
      raise exception 'Unexpected assignment qualification guard in %', rule.signature;
    end if;
    execute replace(definition, rule.anchor, rule.replacement);
  end loop;
end
$migration$;

commit;
