begin;

-- A direct staff revision records actual management authority separately from
-- the ordinary mutual workflow. No lecturer acceptance timestamp is supplied.
alter table private.assignment_change_requests add column staff_direct boolean not null default false;

create table private.job_direct_edit_receipts (
  actor_id uuid not null references public.profiles(id) on delete cascade,
  request_id uuid not null,
  request_digest bytea not null check (octet_length(request_digest) = 32),
  result jsonb not null,
  money_scope text check (money_scope in ('net','gross')),
  primary key (actor_id, request_id)
);
alter table private.job_direct_edit_receipts enable row level security;
revoke all on private.job_direct_edit_receipts from public, anon, authenticated, service_role;
-- Actor-owned retry receipts retain a digest rather than a second copy of
-- authored job content. Their deletion follows the native account workflow.
alter function private.deletion_scope(text,uuid) rename to deletion_scope_before_job_direct_edit;
create function private.deletion_scope(p_kind text,p_id uuid) returns jsonb
language plpgsql stable security definer set search_path = '' as $$
declare
  scope jsonb := private.deletion_scope_before_job_direct_edit(p_kind,p_id);
begin
  if p_kind = 'account' then
    scope := private.deletion_add_scope(scope,'private.job_direct_edit_receipts',
      format('x.actor_id=%L::uuid',p_id));
  end if;
  return scope;
end;
$$;
revoke all on function private.deletion_scope(text,uuid),private.deletion_scope_before_job_direct_edit(text,uuid)
  from public, anon, authenticated, service_role;
create trigger permanent_deletion_fence before insert or update or delete
  on private.job_direct_edit_receipts for each row execute function private.guard_permanent_deletion();

create function private.job_direct_edit_allowed()
returns boolean language sql stable set search_path = '' as $$
  select (select edition from private.installation_identity) = 'internal'
    and private.has_role(array['owner','admin','management'])
    and private.has_permission('jobs.manage')
$$;
revoke all on function private.job_direct_edit_allowed() from public, anon, authenticated, service_role;

-- The shared reconciliation already preserves identical intervals and archives
-- retired linked-session evidence. Unlinked offers follow the same interval
-- identity rule and preserve their old rows in the amendment snapshot.
create function private.apply_staff_job_schedule(
  p_job uuid, p_run uuid, p_claim uuid, p_change uuid, p_amendment uuid, p_sessions jsonb
) returns void language plpgsql set search_path = '' as $$
begin
  if exists (
    select 1 from public.assignment_sessions slot
    join private.course_lesson_log_versions lesson on lesson.session_id=slot.id
    where slot.claim_id=p_claim and slot.released_at is null and not exists (
      select 1 from jsonb_to_recordset(p_sessions) as target(starts_at timestamptz,ends_at timestamptz)
      where (target.starts_at,target.ends_at)=(slot.starts_at,slot.ends_at)
    )
  ) then raise exception 'Changed sessions have retained lesson logs' using errcode='22023'; end if;
  if p_run is not null then
    perform private.lock_training_delivery(p_run);
    if exists (
      select 1 from public.course_sessions slot
      join private.training_session_delivery delivery on delivery.course_session_id=slot.id
      where slot.course_run_id=p_run and not exists (
        select 1 from jsonb_to_recordset(p_sessions) as target(starts_at timestamptz, ends_at timestamptz)
        where (target.starts_at,target.ends_at)=(slot.starts_at,slot.ends_at)
      )
    ) then raise exception 'Changed sessions have scheduled delivery overrides' using errcode='22023'; end if;
    perform private.replace_shared_course_session_count(p_run, p_change, p_sessions);
  else
    delete from public.job_sessions slot
    where slot.job_id = p_job and not exists (
      select 1 from jsonb_to_recordset(p_sessions) as target(starts_at timestamptz, ends_at timestamptz)
      where (target.starts_at, target.ends_at) = (slot.starts_at, slot.ends_at)
    );
    insert into public.job_sessions(job_id, starts_at, ends_at)
    select p_job, target.starts_at, target.ends_at
    from jsonb_to_recordset(p_sessions) as target(starts_at timestamptz, ends_at timestamptz)
    where not exists (
      select 1 from public.job_sessions slot where slot.job_id = p_job
        and (target.starts_at, target.ends_at) = (slot.starts_at, slot.ends_at)
    );
  end if;

  with released as (
    update public.assignment_sessions slot set released_at = clock_timestamp()
    where slot.claim_id = p_claim and slot.released_at is null and not exists (
      select 1 from jsonb_to_recordset(p_sessions) as target(starts_at timestamptz, ends_at timestamptz)
      where (target.starts_at, target.ends_at) = (slot.starts_at, slot.ends_at)
    )
    returning slot.id
  )
  insert into private.assignment_session_supersessions(session_id, amendment_id)
  select released.id, p_amendment from released;

  insert into public.assignment_sessions(claim_id, lecturer_id, starts_at, ends_at)
  select p_claim, claim.lecturer_id, target.starts_at, target.ends_at
  from public.job_claims claim
  cross join jsonb_to_recordset(p_sessions) as target(starts_at timestamptz, ends_at timestamptz)
  where claim.id = p_claim and not exists (
    select 1 from public.assignment_sessions slot where slot.claim_id = p_claim and slot.released_at is null
      and (target.starts_at, target.ends_at) = (slot.starts_at, slot.ends_at)
  );
end;
$$;
revoke all on function private.apply_staff_job_schedule(uuid,uuid,uuid,uuid,uuid,jsonb)
  from public, anon, authenticated, service_role;

-- Keep both native validators as the source of overlap, attendance, delivery,
-- contract, finance and course dependencies. The staff entry points differ at
-- attribution and may reconcile future linked session counts.
create function pg_temp.replace_job_edit(definition text, anchor text, replacement text)
returns text language plpgsql set search_path = '' as $$
begin
  if cardinality(string_to_array(definition, anchor)) <> 2 then
    raise exception 'Unexpected staff direct-edit integration point: %', anchor;
  end if;
  return replace(definition, anchor, replacement);
end;
$$;

do $migration$
declare
  definition text;
begin
  definition := pg_get_functiondef('private.linked_assignment_schedule_editable(uuid,uuid)'::regprocedure);
  definition := pg_temp.replace_job_edit(definition, 'FUNCTION private.linked_assignment_schedule_editable(',
    'FUNCTION private.staff_direct_linked_schedule_editable(');
  -- The original customer request or course-origin creation receipt remains
  -- intact. Its origin is no longer a request for fresh mutual approval here.
  definition := pg_temp.replace_job_edit(definition, $old$   and not exists(select 1 from private.client_course_requests cr where cr.job_id=j.id)$old$, '');
  definition := pg_temp.replace_job_edit(definition, $old$   and not exists(select 1 from private.course_run_job_requests request where request.job_id=j.id)$old$, '');
  execute definition;

  definition := pg_get_functiondef('private.assignment_change_validate(uuid,jsonb)'::regprocedure);
  definition := pg_temp.replace_job_edit(definition, 'FUNCTION private.assignment_change_validate(',
    'FUNCTION private.validate_staff_direct_job_change(');
  definition := pg_temp.replace_job_edit(definition,
    $old$if not (private.linked_assignment_schedule_editable(j.id,c.id) or private.shared_linked_schedule_editable(j.course_run_id)) then$old$,
    $new$if not private.staff_direct_linked_schedule_editable(j.id,c.id) then$new$);
  definition := pg_temp.replace_job_edit(definition, $old$  if not private.course_schedule_requires_group(j.course_run_id)
     and jsonb_array_length(p_proposed->'sessions')<>(select count(*) from public.job_sessions s where s.job_id=j.id) then
   raise exception 'Linked course schedule must keep its session count' using errcode='22023';
  end if;$old$, '');
  definition := pg_temp.replace_job_edit(definition,
    $old$or private.assignment_change_customer_invoiced(c.id)$old$,
    $new$or private.invoice_series_reserved(c.id) or private.assignment_change_customer_invoiced(c.id)$new$);
  execute definition;

  definition := pg_get_functiondef('private.can_apply_assignment_direct_correction(private.assignment_change_requests)'::regprocedure);
  execute pg_temp.replace_job_edit(definition, 'FUNCTION private.can_apply_assignment_direct_correction(',
    'FUNCTION private.can_apply_assignment_direct_correction_before_json(');
end;
$migration$;

-- Both entry points keep the native correction action and approval mode.
-- Only this module creates staff_direct drafts, and applies them in the same
-- transaction. The original form keeps its independent correction rules.
create or replace function private.can_apply_assignment_direct_correction(p_request private.assignment_change_requests)
returns boolean language sql stable set search_path = '' as $$
  select case when p_request.staff_direct then
    private.job_direct_edit_allowed() and p_request.status='draft'
    and p_request.requester_id=auth.uid() and p_request.manager_approved_by=auth.uid()
    and p_request.lecturer_id<>auth.uid() and p_request.lecturer_approved_at is null
    and not p_request.requested_by_customer and p_request.shared_schedule_group_id is null
    and (not private.assignment_change_price_changed(p_request.original,p_request.proposed)
      or private.assignment_change_money_authority(p_request.claim_id))
  else private.can_apply_assignment_direct_correction_before_json(p_request) end
$$;

do $migration$
declare
  definition text := pg_get_functiondef('private.assignment_change_action(uuid,text,integer,text,uuid)'::regprocedure);
begin
  definition := pg_temp.replace_job_edit(definition,
    $old$if p_action='apply_direct_correction' and not private.assignment_staff_correction_actor() then raise insufficient_privilege; end if;$old$,
    $new$if p_action='apply_direct_correction' and not (
   case when r.staff_direct then private.job_direct_edit_allowed() else private.assignment_staff_correction_actor() end
 ) then raise insufficient_privilege; end if;$new$);
  definition := pg_temp.replace_job_edit(definition,
    $old$if r.proposed ?| array['retire_session_id','direct_fee_correction','direct_schedule_correction'] then$old$,
    $new$if r.staff_direct or r.proposed ?| array['retire_session_id','direct_fee_correction','direct_schedule_correction'] then$new$);
  definition := pg_temp.replace_job_edit(definition,
    $old$  proposal := case when r.proposed ?| array['retire_session_id','direct_fee_correction','direct_schedule_correction'] then r.proposed
    else private.assignment_change_normalize(r.original,r.proposed-'claim_id'-'job_id'-'course_run_id'-'lecturer_id'-'title'-'time_zone'-'delivery_type'-'currency') end;
  perform private.assignment_change_validate(r.claim_id,proposal);$old$,
    $new$  if r.staff_direct then
   proposal := private.assignment_change_normalize(r.original,
     r.proposed-array['claim_id','job_id','course_run_id','lecturer_id','title','time_zone','delivery_type','currency','claim_deadline'])
     || jsonb_build_object('title',r.proposed->'title','claim_deadline',r.proposed->'claim_deadline');
   perform private.validate_staff_direct_job_change(r.claim_id,proposal);
  else
   proposal := case when r.proposed ?| array['retire_session_id','direct_fee_correction','direct_schedule_correction'] then r.proposed
     else private.assignment_change_normalize(r.original,r.proposed-'claim_id'-'job_id'-'course_run_id'-'lecturer_id'-'title'-'time_zone'-'delivery_type'-'currency') end;
   perform private.assignment_change_validate(r.claim_id,proposal);
  end if;$new$);
  definition := pg_temp.replace_job_edit(definition, $old$   if proposal ? 'retire_session_id' then$old$, $new$   if changed_schedule and r.staff_direct then
    perform private.apply_staff_job_schedule(j.id,j.course_run_id,c.id,r.id,amendment_id,proposal->'sessions');
   elsif proposal ? 'retire_session_id' then$new$);
  definition := pg_temp.replace_job_edit(definition, $old$   if j.course_run_id is not null then update public.course_runs set venue=proposal->>'location' where id=j.course_run_id;end if;$old$, $new$   if r.staff_direct then
    update public.jobs set title=proposal->>'title', claim_deadline=(proposal->>'claim_deadline')::timestamptz
      where id=j.id and (title,claim_deadline) is distinct from
        (proposal->>'title',(proposal->>'claim_deadline')::timestamptz);
   end if;
   if j.course_run_id is not null then update public.course_runs set venue=proposal->>'location' where id=j.course_run_id;end if;$new$);
  definition := pg_temp.replace_job_edit(definition,
    $old$values(r.id,auth.uid(),p_action,p_note,r.version);$old$,
    $new$values(r.id,auth.uid(),case when r.staff_direct then 'apply_staff_direct' else p_action end,p_note,r.version);$new$);
  execute definition;
end;
$migration$;

revoke all on function private.staff_direct_linked_schedule_editable(uuid,uuid),
  private.validate_staff_direct_job_change(uuid,jsonb),
  private.can_apply_assignment_direct_correction(private.assignment_change_requests),
  private.can_apply_assignment_direct_correction_before_json(private.assignment_change_requests)
  from public, anon, authenticated, service_role;

-- Return only the portable fields; accepted compensation uses the current
-- amendment and commissioned offers expose the authoritative gross separately.
create function private.job_direct_edit_snapshot(p_job_id uuid)
returns jsonb language plpgsql stable security definer set search_path = '' set timezone = 'UTC' as $$
declare
  job public.jobs;
  claim public.job_claims;
  offer private.job_commission_offers;
  amounts jsonb;
  gross_allowed boolean;
  net_allowed boolean;
  gross_rate numeric;
  gross_total numeric;
  sessions jsonb;
  topics jsonb;
begin
  if not private.job_direct_edit_allowed() then raise insufficient_privilege; end if;
  select * into job from public.jobs where id=p_job_id;
  if not found then raise insufficient_privilege; end if;
  select * into claim from public.job_claims where job_id=job.id and status='confirmed'
    order by id limit 1;
  select * into offer from private.job_commission_offers where job_id=job.id;
  gross_allowed := private.has_permission('finance.gross.read');
  if gross_allowed then
    if claim.id is not null then
      select ledger.gross_amount,ledger.gross_total_amount into gross_rate,gross_total
        from private.claim_revenue_ledger ledger where ledger.claim_id=claim.id;
    else
      gross_rate := offer.gross_amount;
      gross_total := offer.gross_total_amount;
    end if;
  end if;
  net_allowed := case when claim.id is not null then private.assignment_change_money_authority(claim.id)
    else private.has_permission('finance.manage') end;
  if net_allowed and claim.id is not null then
    amounts := private.effective_assignment(claim.id);
  elsif net_allowed and offer.job_id is null and not job.company_internal then
    amounts := jsonb_build_object('amount',job.amount,'total_amount',job.total_amount);
  end if;
  select coalesce(jsonb_agg(jsonb_build_object('starts_at',slot.starts_at,'ends_at',slot.ends_at)
    order by slot.starts_at,slot.id),'[]'::jsonb) into sessions
    from public.job_sessions slot where slot.job_id=job.id;
  select coalesce(jsonb_agg(topic_id order by topic_id),'[]'::jsonb) into topics
    from public.job_requirements where job_id=job.id;
  return jsonb_build_object(
    'job_id',job.id,'version',job.lifecycle_version,'assignment_id',claim.id,
    'can_edit_compensation',net_allowed and not job.company_internal and
      (claim.id is not null or (offer.job_id is null and not exists(
        select 1 from public.job_claims history where history.job_id=job.id
      ))),
    'can_edit_gross',gross_allowed and offer.job_id is not null and claim.id is null
      and not exists(select 1 from public.job_claims history where history.job_id=job.id),
    'fields',jsonb_build_object(
      'title',job.title,'description',job.description,'location',job.location,'time_zone',job.time_zone,
      'delivery_type',job.delivery_type,'status',job.status,'requires_contract',job.requires_contract,
      'terms',coalesce(amounts->>'terms',job.terms),'currency',job.currency,
      'rate_unit',coalesce(amounts->>'rate_unit',job.rate_unit),
      'amount',amounts->'amount','total_amount',amounts->'total_amount',
      'gross_amount',gross_rate,'gross_total_amount',gross_total,
      'sessions',sessions,'topic_ids',topics,'claim_deadline',job.claim_deadline
    )
  );
end;
$$;

-- Use the same price and publication transactions as the form editor. The
-- caller owns the job row and final request receipt for the whole patch.
create function private.apply_unaccepted_job_direct_edit(p_job public.jobs, p_patch jsonb, p_reason text)
returns text language plpgsql set search_path = '' as $$
declare
  offer private.job_commission_offers;
  lifecycle jsonb;
  net_amount numeric;
  total numeric;
  price_currency text;
  unit text;
  contract boolean;
  money text;
begin
  select * into offer from private.job_commission_offers where job_id=p_job.id;
  lifecycle := p_patch - array['status','amount','total_amount','gross_amount','gross_total_amount','currency','rate_unit','requires_contract'];
  if lifecycle <> '{}'::jsonb then
    if lifecycle - array['title','description'] = '{}'::jsonb then
      perform private.manage_job_offer(p_job.id,'edit_metadata',p_job.lifecycle_version,gen_random_uuid(),lifecycle);
    else
      perform private.manage_job_offer(p_job.id,'edit',p_job.lifecycle_version,gen_random_uuid(),
        lifecycle || jsonb_build_object('reason',left(p_reason,1000)));
    end if;
  end if;
  if p_patch ?| array['amount','total_amount','gross_amount','gross_total_amount','currency','rate_unit','requires_contract'] then
    if p_job.status not in ('draft','published') or exists (
      select 1 from public.job_claims history where history.job_id=p_job.id
    ) then raise exception 'Offer terms retain accepted history' using errcode = '22023'; end if;
    contract := coalesce((p_patch->>'requires_contract')::boolean,p_job.requires_contract);
    if p_job.company_internal and contract then
      raise exception 'An internal company offer has no contract requirement' using errcode = '22023';
    end if;
    if p_patch ?| array['amount','total_amount','gross_amount','gross_total_amount','currency','rate_unit'] then
      if p_job.company_internal then
        raise exception 'An internal company offer has no compensation' using errcode = '22023';
      end if;
      price_currency := coalesce(p_patch->>'currency',p_job.currency);
      unit := coalesce(p_patch->>'rate_unit',p_job.rate_unit);
      if price_currency not in ('EUR','AUD','USD','CHF') or unit not in ('per_day','per_hour','per_teaching_unit','fixed_total') then
        raise invalid_parameter_value;
      end if;
      if offer.job_id is null then
        if not private.has_permission('finance.manage') then raise insufficient_privilege; end if;
        if p_patch ?| array['gross_amount','gross_total_amount'] then raise invalid_parameter_value; end if;
        net_amount := coalesce((p_patch->>'amount')::numeric,p_job.amount);
        total := coalesce((p_patch->>'total_amount')::numeric,p_job.total_amount);
        if net_amount not between 0.01 and 9999999999.99 or total not between 0.01 and 9999999999.99
          or net_amount<>round(net_amount,2) or total<>round(total,2) or (unit='fixed_total' and net_amount<>total) then
          raise exception 'Exact original-currency offer compensation is required' using errcode='22023';
        end if;
        update public.jobs set amount=net_amount,
          total_amount=total,currency=price_currency,rate_unit=unit,requires_contract=contract
          where id=p_job.id;
        money := 'net';
      else
        if not private.has_permission('finance.gross.read') then raise insufficient_privilege; end if;
        if p_patch ?| array['amount','total_amount'] then raise invalid_parameter_value; end if;
        if (unit,price_currency) is distinct from (p_job.rate_unit,p_job.currency)
          and offer.training_components is not null then
          raise exception 'Review structured compensation before changing its unit or currency' using errcode='22023';
        end if;
        update public.jobs set currency=price_currency,rate_unit=unit,requires_contract=contract
          where id=p_job.id;
        perform private.set_job_commission(p_job.id,
          coalesce((p_patch->>'gross_amount')::numeric,offer.gross_amount),
          coalesce((p_patch->>'gross_total_amount')::numeric,offer.gross_total_amount),offer.platform_percent_override);
        money := 'gross';
      end if;
    else
      update public.jobs set requires_contract=contract where id=p_job.id;
    end if;
  end if;
  return money;
end;
$$;
revoke all on function private.apply_unaccepted_job_direct_edit(public.jobs,jsonb,text)
  from public, anon, authenticated, service_role;

create function private.apply_job_direct_edit(
  p_job_id uuid, p_expected_version integer, p_request_id uuid, p_payload jsonb, p_reason text
) returns jsonb language plpgsql security definer set search_path = '' set timezone = 'UTC' as $$
declare
  who uuid := auth.uid();
  job public.jobs;
  candidate public.job_claims;
  claim public.job_claims;
  prior private.job_direct_edit_receipts;
  incoming_digest bytea;
  snapshot jsonb;
  patch jsonb;
  source jsonb;
  proposal jsonb;
  proposed_fields jsonb;
  new_change uuid;
  amendment uuid;
  deadline timestamptz;
  desired_status text;
  action text;
  receipt jsonb;
  money text;
  has_history boolean;
  final_version integer;
  reason text := coalesce(nullif(btrim(p_reason),''),'Updated through the staff record editor');
begin
  if not private.job_direct_edit_allowed() then raise insufficient_privilege; end if;
  if p_job_id is null or p_request_id is null or p_expected_version is null or p_expected_version<1
    or reason is null or length(reason) not between 5 and 2000
    or jsonb_typeof(p_payload) is distinct from 'object' then raise invalid_parameter_value; end if;
  if exists (
    select 1 from jsonb_each(p_payload) field
    where case
      when field.key in ('title','description','location','time_zone','delivery_type','status','terms','currency','rate_unit')
        then jsonb_typeof(field.value)<>'string'
      when field.key in ('amount','total_amount','gross_amount','gross_total_amount')
        then jsonb_typeof(field.value) not in ('number','null')
      when field.key in ('sessions','topic_ids') then jsonb_typeof(field.value)<>'array'
      when field.key='requires_contract' then jsonb_typeof(field.value)<>'boolean'
      when field.key='claim_deadline' then jsonb_typeof(field.value) not in ('string','null')
        or (jsonb_typeof(field.value)='string' and (field.value #>> '{}') !~ 'T[0-9]{2}:[0-9]{2}.*(Z|[+-][0-9]{2}:[0-9]{2})$')
      else true
    end
  ) then raise exception 'Unsupported job edit property or value' using errcode='22023'; end if;

  incoming_digest := extensions.digest(convert_to(
    jsonb_build_array(p_job_id,p_expected_version,p_payload,reason)::text,'UTF8'),'sha256');
  perform pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended('staff-job-edit:'||who::text||p_request_id::text,0));
  select * into prior from private.job_direct_edit_receipts where actor_id=who and request_id=p_request_id;
  if found then
    perform 1 from public.profiles where id=who and active for share;
    if not found or not private.job_direct_edit_allowed()
      or (prior.money_scope='gross' and not private.has_permission('finance.gross.read'))
      or (prior.money_scope='net' and not private.has_permission('finance.manage')) then raise insufficient_privilege; end if;
    if prior.request_digest is distinct from incoming_digest then
      raise exception 'Job edit request key was reused with changed values' using errcode='22023';
    end if;
    return prior.result;
  end if;

  -- Match the amendment/cancellation lecturer-before-job ordering, then
  -- reject any claim established or removed while this edit was queued.
  select * into candidate from public.job_claims where job_id=p_job_id and status='confirmed'
    order by id limit 1;
  perform 1 from public.profiles where id in (who,candidate.lecturer_id) order by id for share;
  if not private.job_direct_edit_allowed() then raise insufficient_privilege; end if;
  if candidate.id is not null then
    perform private.lock_assignment_change_customer(candidate.id);
    perform pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended(candidate.lecturer_id::text,0));
    perform pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended('invoice:'||candidate.lecturer_id::text,0));
    perform 1 from public.lecturer_topics where user_id=candidate.lecturer_id order by topic_id for share;
  end if;
  select * into job from public.jobs where id=p_job_id for update;
  if not found then raise insufficient_privilege; end if;
  select * into claim from public.job_claims where job_id=p_job_id and status='confirmed'
    order by id limit 1 for update;
  if job.lifecycle_version<>p_expected_version or claim.id is distinct from candidate.id then
    raise exception 'Job changed; refresh before saving' using errcode='PT409';
  end if;

  snapshot := private.job_direct_edit_snapshot(job.id);
  select coalesce(jsonb_object_agg(field.key,field.value),'{}'::jsonb) into patch
    from jsonb_each(p_payload) field where field.value is distinct from snapshot->'fields'->field.key;

  -- A fixed total has one amount. Infer only the omitted side of an explicit
  -- edit, never a conflicting second input or a time/unit-based total.
  if coalesce(p_payload->>'rate_unit',snapshot->'fields'->>'rate_unit')='fixed_total' then
    select patch || coalesce(jsonb_object_agg(pair.target,p_payload->pair.source),'{}'::jsonb) into patch
    from (values ('amount','total_amount'),('total_amount','amount'),
      ('gross_amount','gross_total_amount'),('gross_total_amount','gross_amount')) pair(source,target)
    where patch ? pair.source and not (p_payload ? pair.target);
  end if;
  if exists (select 1 from jsonb_each(patch) money_field
    where money_field.key in ('amount','total_amount','gross_amount','gross_total_amount')
      and jsonb_typeof(money_field.value)<>'number') then raise invalid_parameter_value; end if;
  desired_status := patch->>'status';
  if desired_status is not null and desired_status not in ('draft','published','archived') then
    raise exception 'Assignment status requires its dedicated workflow' using errcode='22023';
  end if;
  if patch ? 'claim_deadline' then
    deadline := (patch->>'claim_deadline')::timestamptz;
    if deadline is not null and (not isfinite(deadline) or deadline<=clock_timestamp()) then
      raise exception 'A future offer deadline is required' using errcode='22023';
    end if;
  else
    deadline := job.claim_deadline;
  end if;

  if claim.id is not null then
    if claim.lecturer_id=who or job.status='archived' or job.capacity<>1
      or private.course_schedule_requires_group(job.course_run_id) then
      raise exception 'Use the separate staffing workflow for this assignment' using errcode='22023';
    end if;
    if patch ?| array['currency','gross_amount','gross_total_amount','requires_contract','topic_ids','time_zone','delivery_type']
      or (desired_status is not null and (job.status,desired_status) is distinct from ('draft'::text,'published'::text)) then
      raise exception 'Protected accepted terms require their separate workflow' using errcode='22023';
    end if;
    if patch - 'status' <> '{}'::jsonb then
      perform 1 from public.course_runs where id=job.course_run_id for update;
      if job.course_run_id is not null then
        perform pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended('course-readiness:'||job.course_run_id::text,0));
      end if;
      source := private.assignment_change_source(claim.id);
      proposed_fields := patch - array['status','title','claim_deadline','description'];
      if patch ? 'description' then proposed_fields := proposed_fields || jsonb_build_object('scope',patch->'description'); end if;
      if patch ? 'title' and length(btrim(patch->>'title')) not between 1 and 200 then raise invalid_parameter_value; end if;
      proposal := private.assignment_change_normalize(source,proposed_fields) || jsonb_build_object(
        'title',coalesce(btrim(patch->>'title'),job.title),'claim_deadline',deadline
      );
      if deadline is not null and deadline>(proposal->'sessions'->0->>'starts_at')::timestamptz then
        raise exception 'Deadline must precede the first session' using errcode='22023';
      end if;
      if private.assignment_change_price_changed(source,proposal) then
        if not private.assignment_change_money_authority(claim.id) then raise insufficient_privilege; end if;
        money := case when exists(select 1 from private.claim_revenue_ledger accepted where accepted.claim_id=claim.id)
          then 'gross' else 'net' end;
      end if;
      insert into private.assignment_change_requests(
        claim_id,requester_id,lecturer_id,reason,status,original,proposed,source_hash,
        manager_approved_by,manager_approved_at,staff_direct
      ) values (
        claim.id,who,claim.lecturer_id,reason,'draft',source || jsonb_build_object('claim_deadline',job.claim_deadline),
        proposal,md5(source::text),who,clock_timestamp(),true
      ) returning id into new_change;
      perform private.assignment_change_action(new_change,'apply_direct_correction',1,reason,gen_random_uuid());
      select id into strict amendment from private.assignment_amendments where assignment_amendments.change_id=new_change;
    end if;
  else
    money := private.apply_unaccepted_job_direct_edit(job,patch,reason);
  end if;

  if desired_status is not null then
    select * into strict job from public.jobs where id=p_job_id;
    select exists(select 1 from public.job_claims history where history.job_id=job.id)
      into has_history;
    action := case when desired_status='published' and claim.id is null and has_history
      then 'reopen' else desired_status end;
    perform private.manage_job_offer(job.id,action,job.lifecycle_version,gen_random_uuid(),
      jsonb_build_object('reason',left(reason,1000)));
  end if;
  select lifecycle_version into strict final_version from public.jobs where id=p_job_id;
  receipt := jsonb_build_object('job_id',p_job_id,'version',final_version,'assignment_id',claim.id,'amendment_id',amendment);
  insert into private.job_direct_edit_receipts(actor_id,request_id,request_digest,result,money_scope)
    values (who,p_request_id,incoming_digest,receipt,money);
  if patch <> '{}'::jsonb then
    insert into public.audit_events(actor_id,action,resource_id,details)
    values(who,'job.staff_direct_edit',p_job_id,jsonb_build_object('amendment_id',amendment,
      'fields',(select jsonb_agg(field order by field) from jsonb_object_keys(patch) field)));
  end if;
  return receipt;
end;
$$;

create function public.job_direct_edit_snapshot(p_job_id uuid)
returns jsonb language sql stable security invoker set search_path = '' as $$
  select private.job_direct_edit_snapshot(p_job_id)
$$;
create function public.apply_job_direct_edit(
  p_job_id uuid, p_expected_version integer, p_request_id uuid, p_payload jsonb, p_reason text
) returns jsonb language sql security invoker set search_path = '' as $$
  select private.apply_job_direct_edit(p_job_id,p_expected_version,p_request_id,p_payload,p_reason)
$$;

revoke all on function private.job_direct_edit_snapshot(uuid),public.job_direct_edit_snapshot(uuid),
  private.apply_job_direct_edit(uuid,integer,uuid,jsonb,text),public.apply_job_direct_edit(uuid,integer,uuid,jsonb,text)
  from public, anon, authenticated, service_role;
grant execute on function private.job_direct_edit_snapshot(uuid),public.job_direct_edit_snapshot(uuid),
  private.apply_job_direct_edit(uuid,integer,uuid,jsonb,text),public.apply_job_direct_edit(uuid,integer,uuid,jsonb,text)
  to authenticated;

notify pgrst,'reload schema';
commit;
