begin;

-- Keep entitlement flags separate from the public profile and company projections.
create table private.lecturer_takeover_exemptions (
  lecturer_id uuid primary key references public.profiles(id) on delete cascade
);
create table private.organisation_takeover_exemptions (
  organisation_id uuid primary key references public.organisations(id) on delete cascade
);
create table private.staff_assignment_requirement_overrides (
  claim_id uuid primary key references public.job_claims(id) on delete cascade,
  recorded_at timestamptz not null default clock_timestamp()
);
alter table private.lecturer_takeover_exemptions enable row level security;
alter table private.organisation_takeover_exemptions enable row level security;
alter table private.staff_assignment_requirement_overrides enable row level security;
revoke all on private.lecturer_takeover_exemptions, private.organisation_takeover_exemptions,
  private.staff_assignment_requirement_overrides from public, anon, authenticated, service_role;

create function private.lecturer_takeover_exempt(p_lecturer uuid) returns boolean
language sql stable security definer set search_path = '' as $$
  select exists (select 1 from private.lecturer_takeover_exemptions where lecturer_id = p_lecturer)
$$;

-- Admins read and update flags independently of ordinary profile editing. Writes
-- lock the same target parent as allocation so stale settings cannot race claims.
create function private.takeover_exemption(p_kind text, p_id uuid) returns boolean
language plpgsql stable security definer set search_path = '' as $$
begin
  if not private.has_role(array['owner','admin']) then raise insufficient_privilege; end if;
  if p_id is null or p_kind is null or p_kind not in ('lecturer','organisation') then
    raise invalid_parameter_value;
  end if;
  if p_kind = 'lecturer' then
    if not private.lecturer_user(p_id) then raise insufficient_privilege; end if;
    return private.lecturer_takeover_exempt(p_id);
  end if;
  if not exists (select 1 from public.organisations where id = p_id and archived_at is null) then
    raise insufficient_privilege;
  end if;
  return exists (select 1 from private.organisation_takeover_exemptions where organisation_id = p_id);
end
$$;

create function private.set_takeover_exemption(
  p_kind text, p_id uuid, p_exempt boolean, p_expected boolean
) returns boolean
language plpgsql security definer set search_path = '' as $$
declare current_exemption boolean;
begin
  perform 1 from public.profiles where id = auth.uid() and active for share;
  if not found or not private.has_role(array['owner','admin']) then raise insufficient_privilege; end if;
  if p_id is null or p_kind is null or p_kind not in ('lecturer','organisation')
    or p_exempt is null or p_expected is null then raise invalid_parameter_value; end if;
  if p_kind = 'lecturer' then
    perform 1 from public.profiles where id = p_id and active for no key update;
  else
    perform 1 from public.organisations where id = p_id and archived_at is null for no key update;
  end if;
  if not found then raise insufficient_privilege; end if;

  current_exemption := private.takeover_exemption(p_kind, p_id);
  if current_exemption = p_exempt then return p_exempt; end if;
  if current_exemption is distinct from p_expected then raise serialization_failure; end if;
  if p_kind = 'lecturer' then
    if p_exempt then
      insert into private.lecturer_takeover_exemptions values (p_id);
    else
      delete from private.lecturer_takeover_exemptions where lecturer_id = p_id;
    end if;
  elsif p_exempt then
    insert into private.organisation_takeover_exemptions values (p_id);
  else
    delete from private.organisation_takeover_exemptions where organisation_id = p_id;
  end if;
  insert into public.audit_events(actor_id, action, resource_id, details)
  values (auth.uid(), 'assignment.takeover_exemption_changed', p_id,
    jsonb_build_object('kind', p_kind, 'exempt', p_exempt));
  return p_exempt;
end
$$;

create function public.takeover_exemption(p_kind text, p_id uuid) returns boolean
language sql stable security invoker set search_path = '' as $$
  select private.takeover_exemption(p_kind, p_id)
$$;
create function public.set_takeover_exemption(
  p_kind text, p_id uuid, p_exempt boolean, p_expected boolean
) returns boolean
language sql security invoker set search_path = '' as $$
  select private.set_takeover_exemption(p_kind, p_id, p_exempt, p_expected)
$$;

-- Select the personal contract whenever one exists, even for an exempt lecturer.
-- An exempt company can satisfy the company agreement gate only for its staff;
-- company flags do not replace a lecturer's own profile or CV requirements.
create function private.takeover_requirements_with_exception(
  p_job uuid, p_lecturer uuid, p_starts timestamptz, p_ends timestamptz, p_assignment_exception boolean
) returns table(status text, contract_id uuid)
language plpgsql stable set search_path = '' as $$
declare
  company uuid := private.takeover_company(p_job, p_lecturer);
  exempt boolean := p_assignment_exception or private.lecturer_takeover_exempt(p_lecturer);
  personal_contract uuid;
begin
  if not exempt and not private.takeover_topics_selected(p_job, p_lecturer) then
    return query select 'not_eligible'::text, null::uuid;
    return;
  end if;
  if not exempt and not exists (
    select 1 from public.documents cv
    join public.document_versions version on version.id = cv.current_version_id
      and version.document_id = cv.id and version.status = 'clean'
    where cv.owner_id = p_lecturer and cv.scope = 'personal' and cv.kind = 'cv'
      and cv.deleted_at is null and cv.status = 'clean'
  ) then
    return query select 'prerequisite_missing'::text, null::uuid;
    return;
  end if;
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

create or replace function private.takeover_requirements(
  p_job uuid, p_lecturer uuid, p_starts timestamptz, p_ends timestamptz
) returns table(status text, contract_id uuid)
language sql stable set search_path = '' as $$
  select * from private.takeover_requirements_with_exception(p_job, p_lecturer, p_starts, p_ends, false)
$$;

-- Derive the staff path from the latest eligibility function, including schedule,
-- audience and overlap checks. A per-order exception affects only requirements.
do $migration$
declare
  definition text;
  subject_guard constant text := 'not private.job_subject_matches(p_job, p_user)';
  requirement_gate constant text := 'private.takeover_requirements(j.id,p_user,starts,ends)';
  profile_return constant text := 'select private.teaching_language_matches((';
begin
  definition := pg_get_functiondef('private.job_required_profile_matches(uuid,uuid)'::regprocedure);
  if cardinality(string_to_array(definition, profile_return)) <> 2 then
    raise exception 'Expected the qualification match projection';
  end if;
  execute replace(definition, profile_return, 'select private.lecturer_takeover_exempt(p_lecturer) or private.teaching_language_matches((');
  definition := pg_get_functiondef('private.job_subject_matches(uuid,uuid)'::regprocedure);
  if cardinality(string_to_array(definition, 'select private.teaching_subject_matches(')) <> 2 then
    raise exception 'Expected the teaching subject match projection';
  end if;
  execute replace(definition, 'select private.teaching_subject_matches(',
    'select private.lecturer_takeover_exempt(p_lecturer) or private.teaching_subject_matches(');

  definition := pg_get_functiondef('private.replacement_eligibility_before_company_rejection_guard(uuid,uuid,uuid)'::regprocedure);
  if cardinality(string_to_array(definition, subject_guard)) <> 2
    or cardinality(string_to_array(definition, requirement_gate)) <> 2 then
    raise exception 'Expected the current assignment requirement checks';
  end if;
  definition := replace(definition, 'CREATE OR REPLACE FUNCTION private.replacement_eligibility_before_company_rejection_guard(',
    'CREATE FUNCTION private.staff_assignment_eligibility_base(');
  definition := replace(definition, 'p_claim uuid DEFAULT NULL::uuid)', 'p_claim uuid, p_exception boolean)');
  definition := replace(definition, subject_guard, 'not p_exception and ' || subject_guard);
  execute replace(definition, requirement_gate,
    'private.takeover_requirements_with_exception(j.id,p_user,starts,ends,p_exception)');
end
$migration$;

create function private.staff_assignment_eligibility(p_job uuid, p_lecturer uuid, p_exception boolean)
returns text language plpgsql stable set search_path = '' as $$
begin
  if private.company_rejected_lecturer(p_job, p_lecturer) then return 'not_eligible'; end if;
  return private.staff_assignment_eligibility_base(p_job, p_lecturer, null, p_exception);
end
$$;

-- Retain the established transaction, receipts, capacity, financial snapshots
-- and rechecks. Only initial staff assignment can opt into a per-order exception.
do $migration$
declare
  definition text := pg_get_functiondef('private.confirm_staff_job_assignment(uuid,uuid,integer,integer,uuid,boolean)'::regprocedure);
  eligibility_check constant text := 'eligibility=private.assignment_replacement_eligibility(j.id,p_lecturer_id,null);';
  requirement_check constant text := 'private.takeover_requirements(j.id,p_lecturer_id,';
  insert_point constant text := 'insert into public.assignment_sessions(claim_id,lecturer_id,starts_at,ends_at)';
  role_check constant text := $anchor$if not private.has_permission('jobs.manage')$anchor$;
  status_guard constant text := $anchor$j.status<>'published'$anchor$;
  status_write constant text := 'update public.jobs set status=case when(select count(*)';
  retry_guard constant text := 'if c.job_id<>p_job_id then';
begin
  if cardinality(string_to_array(definition, eligibility_check)) <> 2
    or cardinality(string_to_array(definition, requirement_check)) <> 2
    or cardinality(string_to_array(definition, insert_point)) <> 2
    or cardinality(string_to_array(definition, role_check)) <> 2
    or cardinality(string_to_array(definition, status_guard)) <> 2
    or cardinality(string_to_array(definition, status_write)) <> 2
    or cardinality(string_to_array(definition, retry_guard)) <> 2 then
    raise exception 'Expected the current staff allocation transaction';
  end if;
  definition := replace(definition, 'CREATE OR REPLACE FUNCTION private.confirm_staff_job_assignment(',
    'CREATE FUNCTION private.confirm_staff_job_assignment_with_exception(');
  definition := replace(definition, 'p_replacement boolean)', 'p_replacement boolean, p_exception boolean)');
  definition := replace(definition, role_check, 'if p_exception is null or (p_replacement and p_exception) then
    raise invalid_parameter_value; end if; ' || role_check);
  definition := replace(definition, eligibility_check, 'perform 1 from public.organisations
    where id = private.takeover_company(j.id,p_lecturer_id) for share;
    eligibility=case when p_exception then private.staff_assignment_eligibility(j.id,p_lecturer_id,true)
      else private.assignment_replacement_eligibility(j.id,p_lecturer_id,null) end;');
  -- A course order may receive a confirmed allocation while its offer remains
  -- a draft. The marketplace can only be opened by the existing publish flow.
  definition := replace(definition, status_guard, $new$
    (j.status<>'published' and not (j.status='draft' and j.course_run_id is not null and not p_replacement))
  $new$);
  definition := replace(definition, status_write,
    $new$update public.jobs set status=case when j.status='draft' then 'draft' when(select count(*)$new$);
  definition := replace(definition, retry_guard, $new$
    if c.job_id<>p_job_id or p_exception is distinct from exists(
      select 1 from private.staff_assignment_requirement_overrides where claim_id=c.id) then
  $new$);
  definition := replace(definition, requirement_check, 'private.takeover_requirements_with_exception(j.id,p_lecturer_id,');
  definition := replace(definition,
    '(select max(ends_at) from public.job_sessions where job_id=j.id)) gate;',
    '(select max(ends_at) from public.job_sessions where job_id=j.id),p_exception) gate;');
  execute replace(definition, insert_point, 'if p_exception then
    insert into private.staff_assignment_requirement_overrides(claim_id) values (target);
  end if; ' || insert_point);
end
$migration$;

create or replace function private.confirm_staff_job_assignment(
  p_job_id uuid, p_lecturer_id uuid, p_terms_version integer, p_expected_job_version integer,
  p_request_id uuid, p_replacement boolean
) returns jsonb language sql security definer set search_path = '' as $$
  select private.confirm_staff_job_assignment_with_exception(p_job_id, p_lecturer_id,
    p_terms_version, p_expected_job_version, p_request_id, p_replacement, false)
$$;

create function private.manual_assign_job_with_exception(
  p_job_id uuid, p_lecturer_id uuid, p_terms_version integer, p_expected_job_version integer, p_request_id uuid
) returns jsonb language sql security definer set search_path = '' as $$
  select private.confirm_staff_job_assignment_with_exception(p_job_id, p_lecturer_id,
    p_terms_version, p_expected_job_version, p_request_id, false, true)
$$;
create function public.manual_assign_job_with_exception(
  p_job_id uuid, p_lecturer_id uuid, p_terms_version integer, p_expected_job_version integer, p_request_id uuid
) returns jsonb language sql security invoker set search_path = '' as $$
  select private.manual_assign_job_with_exception(p_job_id, p_lecturer_id,
    p_terms_version, p_expected_job_version, p_request_id)
$$;

-- Advertise the exception only if removing requirement checks really allows the
-- assignment. A schedule conflict is still returned even with missing evidence.
do $migration$
declare
  definition text := pg_get_functiondef('private.manual_assignment_candidates(uuid,text)'::regprocedure);
  marker constant text := 'when matched.eligibility <> ''eligible'' then matched.eligibility';
  draft_gate constant text := $anchor$when j.status <> 'published' then 'unavailable'$anchor$;
  capability constant text := $anchor$'can_edit_course_details',manager$anchor$;
begin
  if cardinality(string_to_array(definition, marker)) <> 2
    or cardinality(string_to_array(definition, draft_gate)) <> 2 then
    raise exception 'Expected the staff candidate eligibility projection';
  end if;
  definition := replace(definition, draft_gate,
    $new$when j.status <> 'published' and not (j.status='draft' and j.course_run_id is not null) then 'unavailable'$new$);
  execute replace(definition, marker, $new$
    when matched.eligibility in ('not_eligible','prerequisite_missing') and matched.quote is not null then
      case private.staff_assignment_eligibility(j.id,matched.id,true)
        when 'eligible' then 'exception_available'
        when 'conflict' then 'conflict'
        else matched.eligibility end
    $new$ || marker);
  definition := pg_get_functiondef('private.job_lifecycle(uuid)'::regprocedure);
  if cardinality(string_to_array(definition, capability)) <> 2 then
    raise exception 'Expected the staff lifecycle capability projection';
  end if;
  execute replace(definition, capability, $new$
    'can_assign_unpublished',manager and j.status='draft' and j.course_run_id is not null,
  $new$ || capability);
end
$migration$;

revoke all on function private.lecturer_takeover_exempt(uuid),
  private.takeover_requirements_with_exception(uuid,uuid,timestamptz,timestamptz,boolean),
  private.staff_assignment_eligibility_base(uuid,uuid,uuid,boolean),
  private.staff_assignment_eligibility(uuid,uuid,boolean),
  private.confirm_staff_job_assignment_with_exception(uuid,uuid,integer,integer,uuid,boolean,boolean),
  private.takeover_exemption(text,uuid), public.takeover_exemption(text,uuid),
  private.set_takeover_exemption(text,uuid,boolean,boolean), public.set_takeover_exemption(text,uuid,boolean,boolean),
  private.manual_assign_job_with_exception(uuid,uuid,integer,integer,uuid),
  public.manual_assign_job_with_exception(uuid,uuid,integer,integer,uuid)
from public, anon, authenticated, service_role;

grant execute on function private.takeover_exemption(text,uuid), public.takeover_exemption(text,uuid),
  private.set_takeover_exemption(text,uuid,boolean,boolean), public.set_takeover_exemption(text,uuid,boolean,boolean),
  private.manual_assign_job_with_exception(uuid,uuid,integer,integer,uuid),
  public.manual_assign_job_with_exception(uuid,uuid,integer,integer,uuid)
to authenticated;

commit;
