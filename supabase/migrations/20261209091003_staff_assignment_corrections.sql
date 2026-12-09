-- Retire one erroneous future course slot through the existing versioned assignment history.
begin;

alter table private.assignment_amendments add column approval_mode text not null default 'consented'
  check (approval_mode in ('consented', 'staff_correction'));

-- Native staff issuance receipts remain historical. Customer-origin orders and
-- dependent course records need their respective correction workflows.
create function private.linked_retirement_target(p_claim uuid, p_session uuid)
returns table (course_run_id uuid, course_session_id uuid, starts_at timestamptz, ends_at timestamptz)
language sql stable set search_path = '' as $$
  select run.id, slot.id, allocation.starts_at, allocation.ends_at
  from public.job_claims claim
  join public.jobs job on job.id = claim.job_id
  join public.course_runs run on run.id = job.course_run_id
  join public.assignment_sessions allocation on allocation.claim_id = claim.id
  join public.job_sessions offer on offer.job_id = job.id
    and (offer.starts_at, offer.ends_at) = (allocation.starts_at, allocation.ends_at)
  join public.course_sessions slot on slot.id = offer.course_session_id and slot.course_run_id = run.id
    and (slot.starts_at, slot.ends_at) = (offer.starts_at, offer.ends_at)
  where claim.id = p_claim and claim.status = 'confirmed'
    and allocation.id = p_session and allocation.lecturer_id = claim.lecturer_id
    and allocation.released_at is null and allocation.starts_at > statement_timestamp()
    and job.capacity = 1 and job.status = 'filled' and run.archived_at is null
    and (select edition from private.installation_identity) = 'internal'
    and not private.course_schedule_requires_group(run.id)
    and (select count(*) from public.course_sessions s where s.course_run_id = run.id) >= 2
    and not exists (select 1 from public.course_sessions s where s.course_run_id = run.id
      and (s.starts_at <= statement_timestamp()
        or (select count(*) from public.job_sessions rel where rel.course_session_id = s.id) <> 1
        or not exists (select 1 from public.job_sessions rel where rel.course_session_id = s.id and rel.job_id = job.id
          and (rel.starts_at,rel.ends_at) = (s.starts_at,s.ends_at))))
    and (select count(*) from public.job_sessions rel where rel.job_id = job.id)
      = (select count(*) from public.course_sessions s where s.course_run_id = run.id)
    and not exists (select 1 from private.client_course_requests request where request.job_id = job.id
      and (request.creation_options->>'kind' is distinct from 'course_run_job'
        or request.creation_options->>'course_run_id' is distinct from run.id::text))
    and not exists (select 1 from public.course_enrolments enrolment where enrolment.course_run_id = run.id)
    and not exists (select 1 from private.course_completion_records completion where completion.run_id = run.id)
    and not exists (select 1 from private.course_readiness_settings readiness
      where readiness.course_run_id = run.id and readiness.confirmed_at is not null)
    and not exists (select 1 from private.course_attendance entry where entry.session_id = slot.id)
    and not exists (select 1 from private.course_attendance_audit entry where entry.session_id = slot.id)
    and not exists (select 1 from private.course_attendance_evidence entry where entry.session_id = slot.id)
    and not exists (select 1 from private.training_session_delivery entry where entry.course_session_id = slot.id)
    and not exists (select 1 from private.delivery_records entry where entry.session_id = allocation.id)
    and not exists (select 1 from private.teaching_timesheets entry where entry.session_id = allocation.id)
    and not exists (select 1 from private.course_lesson_log_versions entry where entry.session_id = allocation.id)
    and not exists (select 1 from public.invoice_items item where item.claim_id = claim.id)
    and not exists (select 1 from private.invoice_review_requests request where request.claim_id = claim.id)
    and not private.assignment_change_customer_invoiced(claim.id)
    and not private.invoice_series_reserved(claim.id)
$$;

-- Compute only the change in earned units at the agreed rate. This leaves an
-- existing negotiated total adjustment and the original accepted rate intact.
create function private.corrected_schedule_total(p_source jsonb, p_target jsonb)
returns numeric language plpgsql stable set search_path = '' as $$
declare
  unit text := p_source->>'rate_unit';
  rate numeric := (p_source->>'amount')::numeric;
  total numeric := (p_source->>'total_amount')::numeric;
  divisor numeric;
begin
  if unit = 'fixed_total' then return total; end if;
  if unit is null or unit not in ('per_day','per_hour','per_teaching_unit') then return null; end if;
  divisor := case unit when 'per_hour' then 3600 when 'per_teaching_unit' then 2700 else 1 end;
  return total - (
    round(rate * private.shared_schedule_quantity(p_source->'sessions',p_source->>'time_zone',unit) / divisor,2)
    - round(rate * private.shared_schedule_quantity(p_target,p_source->>'time_zone',unit) / divisor,2)
  );
end;
$$;

create function private.linked_retirement_changes(p_source jsonb, p_session uuid)
returns jsonb language plpgsql stable set search_path = '' as $$
declare
  target record;
  kept jsonb;
  total numeric;
begin
  select * into target from private.linked_retirement_target((p_source->>'claim_id')::uuid, p_session);
  if not found then return null; end if;
  select jsonb_agg(slot order by (slot->>'starts_at')::timestamptz) into kept
    from jsonb_array_elements(p_source->'sessions') slot
    where ((slot->>'starts_at')::timestamptz, (slot->>'ends_at')::timestamptz)
      <> (target.starts_at, target.ends_at);
  if kept is null or jsonb_array_length(kept) <> jsonb_array_length(p_source->'sessions') - 1 then
    return null;
  end if;
  total := private.corrected_schedule_total(p_source,kept);
  if total is null or total < 0 or (total = 0 and total <> (p_source->>'total_amount')::numeric) then
    return null;
  end if;
  return jsonb_build_object('sessions',kept, 'total_amount',total);
end;
$$;

create function private.linked_retirement_proposal(p_source jsonb, p_session uuid)
returns jsonb language plpgsql stable set search_path = '' as $$
declare changes jsonb := private.linked_retirement_changes(p_source, p_session);
begin
  if changes is null then raise exception 'Linked session cannot be retired' using errcode = '22023'; end if;
  return private.assignment_change_normalize(p_source, changes) || jsonb_build_object('retire_session_id',p_session);
end;
$$;

create function private.linked_retirement_candidates(p_source jsonb)
returns jsonb language sql stable set search_path = '' as $$
  select coalesce(jsonb_agg(jsonb_build_object('session_id',entry->'id', 'starts_at',entry->'starts_at',
    'ends_at',entry->'ends_at', 'proposed_total_amount',changes.value->'total_amount')
    order by entry->>'starts_at'), '[]'::jsonb)
  from jsonb_array_elements(p_source->'session_evidence') entry
  cross join lateral (select private.linked_retirement_changes(p_source,(entry->>'id')::uuid) value offset 0) changes
  where changes.value is not null
    and ((changes.value->>'total_amount')::numeric = (p_source->>'total_amount')::numeric
      or private.assignment_change_money_authority((p_source->>'claim_id')::uuid))
$$;

create function private.apply_linked_retirement(p_request private.assignment_change_requests, p_proposal jsonb, p_amendment uuid)
returns void language plpgsql set search_path = '' as $$
declare
  slot_id uuid := (p_proposal->>'retire_session_id')::uuid;
  run_id uuid := (p_request.original->>'course_run_id')::uuid;
begin
  -- The caller already owns the claim and slot locks and has revalidated the proposal.
  update public.assignment_sessions set released_at = clock_timestamp()
    where id = slot_id and claim_id = p_request.claim_id and released_at is null;
  if not found then raise exception 'Existing allocation changed' using errcode = '40001'; end if;
  insert into private.assignment_session_supersessions(session_id, amendment_id) values (slot_id, p_amendment);
  perform private.replace_shared_course_session_count(run_id, p_request.id, p_proposal->'sessions');
end;
$$;

-- The direct path is an explicit management correction of an own draft. The
-- ordinary consent actions and shared/customer coordination keep their gates.
create function private.assignment_staff_correction_actor()
returns boolean language sql stable set search_path = '' as $$
  select (select edition from private.installation_identity) = 'internal'
    and private.has_role(array['admin','management']) and private.has_permission('jobs.manage')
$$;

create function private.assignment_staff_correction_eligible(p_claim uuid)
returns boolean language sql stable set search_path = '' as $$
  select private.assignment_staff_correction_actor()
    and exists (
      select 1 from public.job_claims claim join public.jobs job on job.id = claim.job_id
      where claim.id = p_claim and claim.status = 'confirmed' and job.status = 'filled'
        and not job.company_internal and job.capacity = 1 and not private.course_schedule_requires_group(job.course_run_id)
        and not exists (select 1 from public.assignment_sessions slot where slot.claim_id = claim.id
          and slot.released_at is null and slot.starts_at <= statement_timestamp())
        and not exists (select 1 from public.invoice_items item where item.claim_id = claim.id)
        and not exists (select 1 from private.invoice_review_requests request where request.claim_id = claim.id)
        and not private.assignment_change_customer_invoiced(claim.id) and not private.invoice_series_reserved(claim.id)
        and not exists (select 1 from private.client_course_requests request where request.job_id = job.id
          and (job.course_run_id is null or request.creation_options->>'kind' is distinct from 'course_run_job'
            or request.creation_options->>'course_run_id' is distinct from job.course_run_id::text))
    )
$$;

create function private.can_correct_assignment_fee(p_claim uuid)
returns boolean language sql stable set search_path = '' as $$
  select private.assignment_staff_correction_eligible(p_claim) and private.assignment_change_money_authority(p_claim)
$$;

create function private.can_correct_assignment_schedule(p_claim uuid)
returns boolean language sql stable set search_path = '' as $$
  select private.assignment_staff_correction_eligible(p_claim) and exists (
    select 1 from public.job_claims claim join public.jobs job on job.id = claim.job_id
    where claim.id = p_claim and (job.course_run_id is null or private.linked_assignment_schedule_editable(job.id,claim.id))
  )
$$;

create function private.direct_schedule_proposal(p_source jsonb, p_sessions jsonb)
returns jsonb language plpgsql stable set search_path = '' as $$
declare
  normalized jsonb := private.assignment_change_normalize(p_source,jsonb_build_object('sessions',p_sessions));
  slots jsonb := normalized->'sessions';
begin
  if slots = p_source->'sessions' or jsonb_array_length(slots) <> jsonb_array_length(p_source->'sessions') then
    raise exception 'Direct schedule correction must move existing sessions' using errcode = '22023';
  end if;
  return private.assignment_change_normalize(p_source,
    jsonb_build_object('sessions',slots,'total_amount',private.corrected_schedule_total(p_source,slots)))
    || '{"direct_schedule_correction":true}'::jsonb;
end;
$$;

create function private.can_apply_assignment_direct_correction(p_request private.assignment_change_requests)
returns boolean language sql stable set search_path = '' as $$
  select private.assignment_staff_correction_actor() and p_request.status = 'draft' and p_request.requester_id = auth.uid()
    and not p_request.requested_by_customer and p_request.shared_schedule_group_id is null
    and not private.course_schedule_requires_group((p_request.original->>'course_run_id')::uuid)
    and (p_request.proposed ? 'retire_session_id' or (
      p_request.proposed ? 'direct_schedule_correction' and private.can_correct_assignment_schedule(p_request.claim_id)
    ) or (
      p_request.proposed->'direct_fee_correction' = 'true'::jsonb
      and private.can_correct_assignment_fee(p_request.claim_id)
      and private.assignment_change_price_changed(p_request.original,p_request.proposed)
      and private.assignment_change_normalize(p_request.original,'{}'::jsonb)-array['amount','total_amount']
        = p_request.proposed-array['amount','total_amount','direct_fee_correction']
    ) or (
      private.can_correct_assignment_schedule(p_request.claim_id)
      and p_request.original->'sessions' is distinct from p_request.proposed->'sessions'
      and private.corrected_schedule_total(p_request.original,p_request.proposed->'sessions')
        = (p_request.original->>'total_amount')::numeric
      and private.assignment_change_normalize(p_request.original,'{}'::jsonb)-'sessions'
        = p_request.proposed-'sessions'
    ))
    and (not private.assignment_change_price_changed(p_request.original,p_request.proposed)
      or private.assignment_change_money_authority(p_request.claim_id))
$$;

revoke all on function private.linked_retirement_target(uuid,uuid), private.corrected_schedule_total(jsonb,jsonb),
  private.linked_retirement_changes(jsonb,uuid),
  private.linked_retirement_proposal(jsonb,uuid), private.linked_retirement_candidates(jsonb),
  private.apply_linked_retirement(private.assignment_change_requests,jsonb,uuid),
  private.assignment_staff_correction_actor(), private.assignment_staff_correction_eligible(uuid),
  private.can_correct_assignment_fee(uuid), private.can_correct_assignment_schedule(uuid), private.direct_schedule_proposal(jsonb,jsonb),
  private.can_apply_assignment_direct_correction(private.assignment_change_requests)
from public, anon, authenticated, service_role;

do $migration$
declare patch record; definition text;
begin
  for patch in select * from (values
    ('private.save_assignment_change(uuid,uuid,jsonb,integer,uuid)',
      $old$ v_reason=trim(p_payload->>'reason');$old$,
      $new$ if (p_payload->'changes') ?| array['retire_session_id','direct_fee_correction','direct_schedule_correction']
   and (customer or not private.assignment_staff_correction_actor()) then raise insufficient_privilege; end if;
 v_reason=trim(p_payload->>'reason');$new$, 1),
    ('private.save_assignment_change(uuid,uuid,jsonb,integer,uuid)',
      $old$   (p_payload->'changes') ?| array['amount','total_amount','rate_unit','terms']$old$,
      $new$   ((p_payload->'changes') ?| array['amount','total_amount','rate_unit','terms']
     and not ((p_payload->'changes') ? 'direct_fee_correction'))$new$, 1),
    ('private.save_assignment_change(uuid,uuid,jsonb,integer,uuid)',
      $old$   or ((p_payload->'changes') ? 'sessions' and not exists ($old$,
      $new$   or ((p_payload->'changes') ? 'sessions' and not ((p_payload->'changes') ? 'direct_schedule_correction') and not exists ($new$, 1),
    ('private.save_assignment_change(uuid,uuid,jsonb,integer,uuid)',
      $old$    proposal=private.assignment_change_normalize(source,p_payload->'changes');$old$,
      $new$    if (p_payload->'changes') ? 'retire_session_id' then
      if (p_payload->'changes')-'retire_session_id' <> '{}'::jsonb
        or jsonb_typeof(p_payload->'changes'->'retire_session_id') is distinct from 'string' then
        raise invalid_parameter_value;
      end if;
      proposal := private.linked_retirement_proposal(source,(p_payload->'changes'->>'retire_session_id')::uuid);
    elsif (p_payload->'changes') ? 'direct_fee_correction' then
      if customer or not private.can_correct_assignment_fee(p_claim_id) then raise insufficient_privilege; end if;
      if p_payload->'changes'->'direct_fee_correction' is distinct from 'true'::jsonb
        or jsonb_typeof(p_payload->'changes'->'amount') is distinct from 'number'
        or jsonb_typeof(p_payload->'changes'->'total_amount') is distinct from 'number'
        or (p_payload->'changes')-array['direct_fee_correction','amount','total_amount'] <> '{}'::jsonb then
        raise invalid_parameter_value;
      end if;
      proposal := private.assignment_change_normalize(source,(p_payload->'changes')-'direct_fee_correction')
        || '{"direct_fee_correction":true}'::jsonb;
      if not private.assignment_change_price_changed(source,proposal) then raise invalid_parameter_value; end if;
    elsif (p_payload->'changes') ? 'direct_schedule_correction' then
      if not private.can_correct_assignment_schedule(p_claim_id) then raise insufficient_privilege; end if;
      if p_payload->'changes'->'direct_schedule_correction' is distinct from 'true'::jsonb
        or jsonb_typeof(p_payload->'changes'->'sessions') is distinct from 'array'
        or (p_payload->'changes')-array['direct_schedule_correction','sessions'] <> '{}'::jsonb then
        raise invalid_parameter_value;
      end if;
      proposal := private.direct_schedule_proposal(source,p_payload->'changes'->'sessions');
    else
      proposal := private.assignment_change_normalize(source,p_payload->'changes');
    end if;$new$, 1),
    ('private.assignment_change_validate(uuid,jsonb)',
      $old$ if (j.course_run_id is not null or exists($old$,
      $new$ if p_proposed ? 'direct_schedule_correction' and p_proposed is distinct from private.direct_schedule_proposal(
   private.assignment_change_source(c.id),p_proposed->'sessions') then raise invalid_parameter_value; end if;
 if p_proposed ? 'retire_session_id' then
  if p_proposed is distinct from private.linked_retirement_proposal(
    private.assignment_change_source(c.id),(p_proposed->>'retire_session_id')::uuid) then
    raise invalid_parameter_value;
  end if;
 elsif (j.course_run_id is not null or exists($new$, 1),
    ('private.assignment_change_action(uuid,text,integer,text,uuid)',
      $old$not in('submit','coordinate','accept','reject','withdraw','apply')$old$,
      $new$not in('submit','coordinate','accept','reject','withdraw','apply','apply_direct_correction')$new$, 1),
    ('private.assignment_change_action(uuid,text,integer,text,uuid)',
      $old$if p_action='apply' and ($old$,
      $new$if p_action='apply_direct_correction' and not private.assignment_staff_correction_actor() then raise insufficient_privilege; end if;
 if p_action in ('apply','apply_direct_correction') and ($new$, 1),
    ('private.assignment_change_action(uuid,text,integer,text,uuid)',
      $old$ if p_action='apply' then$old$,
      $new$ if p_action in ('apply','apply_direct_correction') then$new$, 1),
    ('private.assignment_change_action(uuid,text,integer,text,uuid)',
      $old$  perform pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended(r.lecturer_id::text,0));$old$,
      $new$  perform pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended(r.lecturer_id::text,0));
  if r.proposed ?| array['retire_session_id','direct_fee_correction','direct_schedule_correction'] then
    perform pg_advisory_xact_lock(hashtextextended('invoice:' || r.lecturer_id::text,0));
  end if;$new$, 1),
    ('private.assignment_change_action(uuid,text,integer,text,uuid)',
      $old$ if p_action='submit' then
  if r.requester_id<>auth.uid()$old$,
      $new$ if p_action='submit' then
  if r.proposed ? 'retire_session_id' and not private.assignment_staff_correction_actor() then raise insufficient_privilege; end if;
  if r.proposed ?| array['direct_fee_correction','direct_schedule_correction'] then raise invalid_parameter_value; end if;
  if r.requester_id<>auth.uid()$new$, 1),
    ('private.assignment_change_action(uuid,text,integer,text,uuid)',
      $old$  if r.status<>'accepted' or r.manager_approved_by is null or r.manager_approved_by=r.lecturer_id or r.lecturer_approved_at is null then raise exception 'Independent management and lecturer acceptance required' using errcode='42501';end if;
  source=private.assignment_change_source(r.claim_id);$old$,
      $new$  if p_action='apply_direct_correction' then
    if not private.can_apply_assignment_direct_correction(r) then raise insufficient_privilege; end if;
    if length(btrim(p_note)) < 5 then raise invalid_parameter_value; end if;
  elsif r.status<>'accepted' or r.manager_approved_by is null or r.manager_approved_by=r.lecturer_id or r.lecturer_approved_at is null then
    raise exception 'Independent management and lecturer acceptance required' using errcode='42501';
  end if;
  if r.proposed ? 'direct_fee_correction' then
    perform 1 from public.job_claims where id=r.claim_id for update;
    if not private.can_correct_assignment_fee(r.claim_id) then raise insufficient_privilege; end if;
  end if;
  if r.proposed ? 'direct_schedule_correction' then
    perform 1 from public.job_claims where id=r.claim_id for update;
    perform 1 from public.assignment_sessions where claim_id=r.claim_id and released_at is null order by id for update;
    if not private.can_correct_assignment_schedule(r.claim_id) then raise insufficient_privilege; end if;
  end if;
  if r.proposed ? 'retire_session_id' then
    -- Evidence writers lock the claim before the allocation. Recheck the
    -- destination and snapshot after taking these exact dependency locks.
    perform 1 from public.job_claims where id = r.claim_id for update;
    perform 1 from public.assignment_sessions where claim_id = r.claim_id
      and id = (r.proposed->>'retire_session_id')::uuid for update;
    perform private.lock_training_delivery(j.course_run_id);
    perform 1 from public.course_sessions slot join public.job_sessions offer on offer.course_session_id = slot.id
      where offer.job_id = j.id and exists (select 1 from private.linked_retirement_target(r.claim_id,
        (r.proposed->>'retire_session_id')::uuid) target where target.course_session_id = slot.id)
      for update of slot, offer;
  end if;
  source=private.assignment_change_source(r.claim_id);$new$, 1),
    ('private.assignment_change_action(uuid,text,integer,text,uuid)',
      $old$  proposal=private.assignment_change_normalize(r.original,r.proposed-'claim_id'-'job_id'-'course_run_id'-'lecturer_id'-'title'-'time_zone'-'delivery_type'-'currency');$old$,
      $new$  proposal := case when r.proposed ?| array['retire_session_id','direct_fee_correction','direct_schedule_correction'] then r.proposed
    else private.assignment_change_normalize(r.original,r.proposed-'claim_id'-'job_id'-'course_run_id'-'lecturer_id'-'title'-'time_zone'-'delivery_type'-'currency') end;$new$, 1),
    ('private.assignment_change_action(uuid,text,integer,text,uuid)',
      $old$  insert into private.assignment_amendments(claim_id,change_id,version,original,accepted,manager_id,lecturer_id)
   values(r.claim_id,r.id,(r.original->>'amendment_version')::integer+1,r.original,proposal,r.manager_approved_by,r.lecturer_id) returning id into amendment_id;$old$,
      $new$  insert into private.assignment_amendments(claim_id,change_id,version,original,accepted,manager_id,lecturer_id,approval_mode)
   values(r.claim_id,r.id,(r.original->>'amendment_version')::integer+1,r.original,proposal,
     case when p_action='apply_direct_correction' then auth.uid() else r.manager_approved_by end,r.lecturer_id,
     case when p_action='apply_direct_correction' then 'staff_correction' else 'consented' end) returning id into amendment_id;$new$, 1),
    ('private.assignment_change_action(uuid,text,integer,text,uuid)',
      $old$   if changed_schedule then$old$,
      $new$   if proposal ? 'retire_session_id' then
    perform private.apply_linked_retirement(r,proposal,amendment_id);
   elsif changed_schedule then$new$, 1),
    ('private.changeable_assignments()',
      $old$or private.has_permission('finance.manage'))) order by c.created_at desc,c.id)$old$,
      $new$or private.has_permission('finance.manage')),
   'can_direct_fee_correct',private.can_correct_assignment_fee(c.id),
   'can_direct_schedule_correct',private.can_correct_assignment_schedule(c.id))
 || case when private.assignment_staff_correction_actor() and private.assignment_change_staff_access(c.id)
   and (c.lecturer_id=auth.uid() or private.has_permission('finance.manage'))
   then jsonb_build_object('retirement_candidates',private.linked_retirement_candidates(private.assignment_change_source(c.id)))
   else '{}'::jsonb end order by c.created_at desc,c.id)$new$, 1),
    ('private.assignment_change_projection(uuid)',
      $old$  'manager_approved',r.manager_approved_at is not null,'lecturer_approved',r.lecturer_approved_at is not null,$old$,
      $new$  'can_apply_direct_correction',not customer and private.can_apply_assignment_direct_correction(r),
  'can_direct_fee_correct',not customer and r.status='draft' and r.requester_id=auth.uid()
    and private.can_correct_assignment_fee(r.claim_id),
  'direct_fee_correction',not customer and r.proposed ? 'direct_fee_correction',
  'can_direct_schedule_correct',not customer and r.status='draft' and r.requester_id=auth.uid()
    and private.can_correct_assignment_schedule(r.claim_id),
  'direct_schedule_correction',not customer and r.proposed ? 'direct_schedule_correction',
  'applied_as_correction',exists (select 1 from private.assignment_amendments amendment
    where amendment.change_id = r.id and amendment.approval_mode = 'staff_correction'),
  'retire_session_id',case when not customer then r.proposed->'retire_session_id' end,
  'retired_session',case when not customer then (
    select jsonb_build_object('session_id',entry->'id','starts_at',entry->'starts_at','ends_at',entry->'ends_at')
    from jsonb_array_elements(r.original->'session_evidence') entry
    where entry->'id' = r.proposed->'retire_session_id'
  ) end,
  'manager_approved',r.manager_approved_at is not null,'lecturer_approved',r.lecturer_approved_at is not null,$new$, 1),
    ('private.assignment_change_projection(uuid)',
      $old$'can_submit',r.status='draft'and r.requester_id=auth.uid()$old$,
      $new$'can_submit',r.status='draft'and r.requester_id=auth.uid()
    and not (r.proposed ?| array['direct_fee_correction','direct_schedule_correction'])$new$, 1),
    ('private.assignment_change_projection(uuid)',
      $old$where e.change_id=r.id),'[]'::jsonb));$old$,
      $new$where e.change_id=r.id),'[]'::jsonb))
 || case when not customer and r.status='draft' and r.requester_id=auth.uid()
   and private.assignment_staff_correction_actor() and price
   then jsonb_build_object('retirement_candidates',private.linked_retirement_candidates(private.assignment_change_source(r.claim_id)))
   else '{}'::jsonb end;$new$, 1)
  ) patches(signature, previous, replacement, matches)
  loop
    definition := pg_catalog.pg_get_functiondef(patch.signature::regprocedure);
    if cardinality(string_to_array(definition,patch.previous)) <> patch.matches + 1 then
      raise exception 'Unexpected single linked retirement definition in %', patch.signature;
    end if;
    execute replace(definition,patch.previous,patch.replacement);
  end loop;
end;
$migration$;

commit;
