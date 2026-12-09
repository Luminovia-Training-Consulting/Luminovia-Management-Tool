-- Company proposals use the existing assignment timeline, but have a separate
-- management decision. Submission records facts and does not change delivery.
begin;

alter table private.assignment_change_requests
  add column company_review_patch jsonb,
  add column company_review_organisation_id uuid references public.organisations(id),
  add column company_review_price jsonb,
  add constraint assignment_change_company_review_shape check (
    (company_review_patch is null and company_review_organisation_id is null and company_review_price is null)
    or (company_review_patch is not null and jsonb_typeof(company_review_patch) = 'object'
      and requested_by_customer and company_review_organisation_id is not null
      and company_review_price is not null and jsonb_typeof(company_review_price) = 'object')
  );

-- Resolve the same retained company relationship as the legacy customer flow.
create function private.company_assignment_change_organisation(p_claim_id uuid)
returns uuid language sql stable set search_path = '' as $$
  select coalesce(ledger.organisation_id, run.organisation_id)
  from public.job_claims claim
  join public.jobs job on job.id = claim.job_id
  left join public.course_runs run on run.id = job.course_run_id
  left join private.claim_revenue_ledger ledger on ledger.claim_id = claim.id
  where claim.id = p_claim_id;
$$;

-- Both the picker and command use active, unstarted single assignments. The
-- direct edit still rechecks calendar, source identity and independent evidence.
create function private.company_assignment_change_eligible(p_claim_id uuid)
returns boolean language sql stable set search_path = '' as $$
  select (select edition from private.installation_identity) = 'internal' and exists (
    select 1 from public.job_claims claim
    join public.jobs job on job.id = claim.job_id
    where claim.id = p_claim_id and claim.status = 'confirmed' and job.capacity = 1
      and job.status in ('published','filled')
      and (select count(*) from public.job_claims other where other.job_id = job.id and other.status = 'confirmed') = 1
      and exists (select 1 from public.assignment_sessions slot where slot.claim_id = claim.id and slot.released_at is null)
      and not exists (select 1 from public.assignment_sessions slot where slot.claim_id = claim.id
        and slot.released_at is null and slot.starts_at <= statement_timestamp())
  );
$$;

create function private.company_assignment_change_reviewer()
returns boolean language sql stable set search_path = '' as $$
  select private.actor_active() and private.job_direct_edit_allowed();
$$;

-- Only customer-facing gross values are eligible for this read. An internal
-- or net-only assignment has no quoted customer price and exposes no fallback.
create function private.company_assignment_change_price(p_claim_id uuid)
returns jsonb language sql stable set search_path = '' as $$
  select jsonb_build_object(
    'amount', ledger.gross_amount, 'total_amount', ledger.gross_total_amount,
    'currency', ledger.currency, 'rate_unit', claim.rate_unit
  )
  from private.claim_revenue_ledger ledger
  join public.job_claims claim on claim.id = ledger.claim_id
  where ledger.claim_id = p_claim_id;
$$;

-- An associated requester retains access while their original company still
-- owns the assignment. Lecturers see the resulting operational amendment, not
-- the private review or the customer price proposal.
create or replace function private.assignment_change_row_visible(p_request private.assignment_change_requests)
returns boolean language sql stable set search_path = '' as $$
  select case when p_request.company_review_patch is not null then
    private.company_assignment_change_reviewer() or (
      p_request.requester_id = auth.uid() and private.actor_active()
      and p_request.company_review_organisation_id = private.company_assignment_change_organisation(p_request.claim_id)
      and private.client_has_organisation(p_request.company_review_organisation_id)
    )
  else
    private.assignment_change_access(p_request.claim_id)
    and (p_request.requester_id = auth.uid() or (
      private.assignment_change_staff_access(p_request.claim_id)
      and (not private.assignment_change_pending_coordination(p_request)
        or (p_request.status <> 'draft' and private.has_permission('jobs.manage')))
    ))
  end;
$$;

-- Reuse the normalizer's offset, length and overlap validation without
-- requiring the old schedule's cardinality. The editable proposal and full
-- original snapshot are retained separately from the narrowly writable patch.
create function private.submit_company_assignment_change(p_claim_id uuid,p_payload jsonb,p_request_id uuid)
returns uuid language plpgsql security definer set search_path = '' as $$
declare
  actor_id uuid := auth.uid();
  company_id uuid;
  reason text;
  source jsonb;
  proposed jsonb;
  edits jsonb;
  patch jsonb := '{}'::jsonb;
  old_price jsonb;
  new_price jsonb;
  requested_amount numeric;
  requested_total numeric;
  field text;
  retry_payload jsonb;
  result uuid;
begin
  if (select edition from private.installation_identity) is distinct from 'internal' then raise insufficient_privilege; end if;
  if p_request_id is null or jsonb_typeof(p_payload) is distinct from 'object'
    or pg_column_size(p_payload) > 65536 or (p_payload - array['reason','changes','source_version']) <> '{}'::jsonb
    or jsonb_typeof(p_payload->'reason') is distinct from 'string'
    or jsonb_typeof(p_payload->'changes') is distinct from 'object'
    or (p_payload ? 'source_version' and (jsonb_typeof(p_payload->'source_version') is distinct from 'number'
      or coalesce(p_payload->>'source_version','') !~ '^[1-9][0-9]{0,9}$')) then
    raise invalid_parameter_value using message = 'A reason and assignment changes are required';
  end if;
  reason := btrim(p_payload->>'reason');
  edits := p_payload->'changes';
  if length(reason) not between 5 and 2000 or edits = '{}'::jsonb
    or (edits - array['sessions','location','scope','title',
      'gross_amount','gross_total_amount','rate_unit']) <> '{}'::jsonb then
    raise invalid_parameter_value using message = 'Invalid reason or assignment fields';
  end if;

  perform 1 from public.profiles where id = actor_id and active for share;
  if not found then raise insufficient_privilege; end if;
  perform pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended('client-membership:'||actor_id,0));
  company_id := private.company_assignment_change_organisation(p_claim_id);
  perform 1 from public.organisations where id = company_id and archived_at is null for share;
  if not found or not private.client_has_organisation(company_id) then raise insufficient_privilege; end if;

  perform pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended('assignment-change-request:'||actor_id||p_request_id,0));
  retry_payload := jsonb_build_object('action','company_submit','claim',p_claim_id,'company',company_id,'values',p_payload);
  result := private.assignment_change_retry(p_request_id,retry_payload);
  if result is not null then return result; end if;
  if not private.company_assignment_change_eligible(p_claim_id) then
    raise invalid_parameter_value using message = 'Only a current unstarted confirmed assignment can be requested';
  end if;

  source := private.assignment_change_source(p_claim_id);
  if p_payload ? 'source_version' and p_payload->'source_version' is distinct from source->'job_version' then
    raise exception 'Assignment changed; reload before submitting' using errcode = 'PT409';
  end if;
  foreach field in array array['location','scope','sessions'] loop
    if edits ? field then
      if jsonb_typeof(edits->field) is distinct from (case when field = 'sessions' then 'array' else 'string' end) then
        raise invalid_parameter_value using message = 'Invalid schedule, location or scope';
      end if;
      patch := patch || jsonb_build_object(field,edits->field);
    end if;
  end loop;
  proposed := private.assignment_change_normalize(source,patch);
  if edits ? 'title' then
    if jsonb_typeof(edits->'title') is distinct from 'string' or length(btrim(edits->>'title')) not between 1 and 200 then
      raise invalid_parameter_value using message = 'Invalid assignment title';
    end if;
    proposed := proposed || jsonb_build_object('title',btrim(edits->>'title'));
  end if;

  patch := '{}'::jsonb;
  foreach field in array array['title','location','scope','sessions'] loop
    if source->field is distinct from proposed->field then
      patch := patch || jsonb_build_object(case when field = 'scope' then 'description' else field end,proposed->field);
    end if;
  end loop;

  old_price := private.company_assignment_change_price(p_claim_id);
  new_price := old_price;
  if edits ?| array['gross_amount','gross_total_amount','rate_unit'] then
    if old_price is null or jsonb_typeof(edits->'gross_amount') is distinct from 'number'
      or jsonb_typeof(edits->'gross_total_amount') is distinct from 'number'
      or (edits ? 'rate_unit' and edits->'rate_unit' is distinct from old_price->'rate_unit') then
      raise invalid_parameter_value using message = 'Use the current customer currency and rate unit';
    end if;
    requested_amount := (edits->>'gross_amount')::numeric;
    requested_total := (edits->>'gross_total_amount')::numeric;
    if requested_amount not between 0.01 and 9999999999.99 or requested_total not between 0.01 and 9999999999.99
      or requested_amount <> round(requested_amount,2) or requested_total <> round(requested_total,2)
      or (old_price->>'rate_unit' = 'fixed_total' and requested_amount <> requested_total) then
      raise invalid_parameter_value using message = 'Enter exact customer amounts';
    end if;
    new_price := old_price || jsonb_build_object('amount',requested_amount,'total_amount',requested_total);
    if new_price is distinct from old_price then
      patch := patch || jsonb_build_object('gross_amount',requested_amount,'gross_total_amount',requested_total);
    end if;
  end if;
  if patch = '{}'::jsonb then raise invalid_parameter_value using message = 'The proposal does not change the assignment'; end if;

  insert into private.assignment_change_requests(
    claim_id,requester_id,lecturer_id,reason,status,original,proposed,source_hash,
    requested_by_customer,company_review_patch,company_review_organisation_id,company_review_price
  ) values (p_claim_id,actor_id,(source->>'lecturer_id')::uuid,reason,'submitted',source,proposed,md5(source::text),true,
    patch,company_id,jsonb_build_object('original',old_price,'proposed',new_price)) returning id into result;
  insert into private.assignment_change_operations values(actor_id,p_request_id,retry_payload,result);
  insert into private.assignment_change_events(change_id,actor_id,action,previous_version,note)
    values(result,actor_id,'submitted',0,reason);
  insert into public.audit_events(actor_id,action,resource_id,details)
    values(actor_id,'assignment.change.company_submitted',result,jsonb_build_object('claim_id',p_claim_id,'organisation_id',company_id));
  insert into public.notifications(user_id,kind,resource_id)
    select profile.id,'assignment_change',result from public.profiles profile where profile.active and exists (
      select 1 from public.user_roles role join public.role_permissions permission on permission.role = role.role
      where role.user_id = profile.id and role.role in ('owner','admin','management') and permission.permission = 'jobs.manage'
    ) on conflict(user_id,kind,resource_id) do nothing;
  return result;
end;
$$;

-- A management decision itself constitutes approval. Applying through the
-- staff command is atomic with this request's terminal status and history.
create function private.decide_company_assignment_change(
  p_id uuid,p_action text,p_expected_version integer,p_note text,p_request_id uuid
)
returns uuid language plpgsql security definer set search_path = '' as $$
declare
  actor_id uuid := auth.uid();
  request_row private.assignment_change_requests;
  source jsonb;
  applied jsonb;
  retry_payload jsonb;
  result uuid;
  note text := btrim(p_note);
begin
  if not private.company_assignment_change_reviewer() then raise insufficient_privilege; end if;
  if p_action is null or p_action not in ('approve','reject') or p_expected_version is null or p_expected_version < 1
    or p_request_id is null or note is null or length(note) > 2000 or (p_action = 'reject' and length(note) < 5) then
    raise invalid_parameter_value using message = 'Invalid decision or missing rejection reason';
  end if;
  select * into request_row from private.assignment_change_requests where id = p_id and company_review_patch is not null;
  if not found then raise insufficient_privilege; end if;
  perform pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended('assignment-change-request:'||actor_id||p_request_id,0));
  if not private.company_assignment_change_reviewer() then raise insufficient_privilege; end if;
  retry_payload := jsonb_build_object('action','company_'||p_action,'id',p_id,'version',p_expected_version,'note',note);
  result := private.assignment_change_retry(p_request_id,retry_payload);
  if result is not null then return result; end if;
  -- Serialize decisions without taking the history row before the staff
  -- command's assignment locks. Its final compare-and-swap guards the status.
  perform pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended('company-assignment-review:'||p_id,0));
  select * into request_row from private.assignment_change_requests where id = p_id;
  if not private.company_assignment_change_reviewer() then raise insufficient_privilege; end if;
  if request_row.id is null or request_row.version <> p_expected_version or request_row.status <> 'submitted' then
    raise exception 'Company request changed; reload' using errcode = 'PT409';
  end if;
  if p_action = 'approve' then
    source := private.assignment_change_source(request_row.claim_id);
    if request_row.source_hash is distinct from md5(source::text)
      or request_row.company_review_organisation_id is distinct from private.company_assignment_change_organisation(request_row.claim_id)
      or not private.company_assignment_change_eligible(request_row.claim_id) then
      raise exception 'Original assignment changed; request a fresh proposal' using errcode = 'PT409';
    end if;
    if request_row.company_review_patch ? 'gross_amount' then
      -- Accepted customer gross belongs to its billing agreement. The direct
      -- staff amendment changes lecturer net without repricing this ledger.
      raise exception 'Accepted customer price requires a separate financial decision' using errcode = 'PT409';
    end if;
    applied := private.apply_job_direct_edit((source->>'job_id')::uuid,(source->>'job_version')::integer,
      md5('company-assignment-change:'||p_id||':'||p_request_id)::uuid,request_row.company_review_patch,request_row.reason);
    if applied->>'assignment_id' is distinct from request_row.claim_id::text then
      raise exception 'Assignment changed during approval' using errcode = 'PT409';
    end if;
  end if;
  update private.assignment_change_requests set
    status = case when p_action = 'approve' then 'applied' else 'rejected' end,
    manager_approved_by = case when p_action = 'approve' then actor_id end,
    manager_approved_at = case when p_action = 'approve' then clock_timestamp() end,
    applied_at = case when p_action = 'approve' then clock_timestamp() end,
    updated_at = clock_timestamp(),version = version + 1
  where id = p_id and version = p_expected_version and status = 'submitted';
  if not found then raise exception 'Company request changed; reload' using errcode = 'PT409'; end if;
  insert into private.assignment_change_operations values(actor_id,p_request_id,retry_payload,p_id);
  insert into private.assignment_change_events(change_id,actor_id,action,previous_version,note,snapshot)
    values(p_id,actor_id,case when p_action = 'approve' then 'approved' else 'rejected' end,p_expected_version,note,applied);
  insert into public.audit_events(actor_id,action,resource_id,details)
    values(actor_id,'assignment.change.company_'||p_action,p_id,jsonb_build_object('claim_id',request_row.claim_id,
      'organisation_id',request_row.company_review_organisation_id,'amendment_id',applied->'amendment_id'));
  if exists (select 1 from public.client_organisation_memberships membership join public.profiles profile on profile.id = membership.user_id
      where membership.organisation_id = request_row.company_review_organisation_id
        and membership.user_id = request_row.requester_id and membership.removed_at is null and profile.active) then
    insert into public.notifications(user_id,kind,resource_id)
      values(request_row.requester_id,'assignment_change',p_id)
      on conflict(user_id,kind,resource_id) do update set read_at = null,created_at = clock_timestamp();
  end if;
  return p_id;
end;
$$;

-- Graft only the new request projection and guard onto the installed legacy
-- functions. Prior lecturer and coordination workflows retain their logic.
do $migration$
declare
  patch record;
  definition text;
begin
  for patch in select * from (values
    ('private.assignment_change_projection(uuid)'::regprocedure,
      $old$'can_respond',not customer and not private.assignment_change_pending_coordination(r)$old$,
      $new$'can_respond',r.company_review_patch is null and not customer and not private.assignment_change_pending_coordination(r)$new$),
    ('private.assignment_change_projection(uuid)'::regprocedure,
      $old$'can_withdraw',r.status in($old$,
      $new$'can_withdraw',r.company_review_patch is null and r.status in($new$),
    ('private.assignment_change_projection(uuid)'::regprocedure,
      $old$'note',case when not customer or e.actor_id=auth.uid()then e.note else ''end,$old$,
      $new$'note',case when r.company_review_patch is not null or not customer or e.actor_id=auth.uid()then e.note else ''end,$new$),
    ('private.assignment_change_projection(uuid)'::regprocedure,
      $old$where e.change_id=r.id),'[]'::jsonb))$old$,
      $new$where e.change_id=r.id),'[]'::jsonb))
  || case when r.company_review_patch is not null then jsonb_build_object(
    'review_mode','management',
    'can_review',r.status='submitted' and private.company_assignment_change_reviewer(),
    'can_approve',not (r.company_review_patch ? 'gross_amount') and r.status='submitted'
      and private.company_assignment_change_reviewer(),
    'customer_price',case when customer or private.has_permission('finance.gross.read')
      then r.company_review_price end
  ) else '{}'::jsonb end$new$),
    ('private.assignment_change_action(uuid,text,integer,text,uuid)'::regprocedure,
      $old$ perform 1 from public.profiles where id in(auth.uid(),r.lecturer_id)order by id for share;$old$,
      $new$ if r.company_review_patch is not null then raise insufficient_privilege using message = 'Use company management review'; end if;
 perform 1 from public.profiles where id in(auth.uid(),r.lecturer_id)order by id for share;$new$),
    ('private.changeable_assignments()'::regprocedure,
      $old$'current',private.assignment_change_visible_snapshot$old$,
      $new$'company_change_editable',not private.assignment_change_staff_access(c.id) and private.company_assignment_change_eligible(c.id),
 'company_source_version',case when not private.assignment_change_staff_access(c.id) then j.lifecycle_version end,
 'customer_price',case when not private.assignment_change_staff_access(c.id) then private.company_assignment_change_price(c.id) end,
 'current',private.assignment_change_visible_snapshot$new$),
    ('private.changeable_assignments()'::regprocedure,
      $old$and not exists(select 1 from public.invoice_items where claim_id=c.id)and not private.assignment_change_customer_invoiced(c.id)$old$,
      $new$and ((not exists(select 1 from public.invoice_items where claim_id=c.id) and not private.assignment_change_customer_invoiced(c.id))
   or (not private.assignment_change_staff_access(c.id) and private.company_assignment_change_eligible(c.id)))$new$),
    ('private.notification_target_before_invoice_reviews(text,uuid)'::regprocedure,
      $old$   (private.assignment_change_staff_access(r.claim_id)
      or (r.requester_id=auth.uid() and private.assignment_change_customer_access(r.claim_id)));$old$,
      $new$   (case when r.company_review_patch is not null then private.assignment_change_row_visible(r)
    else private.assignment_change_staff_access(r.claim_id)
      or (r.requester_id=auth.uid() and private.assignment_change_customer_access(r.claim_id)) end);$new$)
  ) as patches(signature,previous,replacement)
  loop
    definition := pg_catalog.pg_get_functiondef(patch.signature);
    if cardinality(string_to_array(definition,patch.previous)) <> 2 then
      raise exception 'Unexpected company assignment review integration in %',patch.signature;
    end if;
    execute replace(definition,patch.previous,patch.replacement);
  end loop;
end;
$migration$;

create function public.submit_company_assignment_change(p_claim_id uuid,p_payload jsonb,p_request_id uuid)
returns uuid language sql security invoker set search_path = '' as $$
  select private.submit_company_assignment_change(p_claim_id,p_payload,p_request_id);
$$;
create function public.decide_company_assignment_change(p_id uuid,p_action text,p_expected_version integer,p_note text,p_request_id uuid)
returns uuid language sql security invoker set search_path = '' as $$
  select private.decide_company_assignment_change(p_id,p_action,p_expected_version,p_note,p_request_id);
$$;

revoke all on function private.company_assignment_change_organisation(uuid),private.company_assignment_change_eligible(uuid),
  private.company_assignment_change_reviewer(),private.company_assignment_change_price(uuid),
  private.submit_company_assignment_change(uuid,jsonb,uuid),public.submit_company_assignment_change(uuid,jsonb,uuid),
  private.decide_company_assignment_change(uuid,text,integer,text,uuid),
  public.decide_company_assignment_change(uuid,text,integer,text,uuid) from public,anon,authenticated,service_role;
grant execute on function private.submit_company_assignment_change(uuid,jsonb,uuid),public.submit_company_assignment_change(uuid,jsonb,uuid),
  private.decide_company_assignment_change(uuid,text,integer,text,uuid),
  public.decide_company_assignment_change(uuid,text,integer,text,uuid) to authenticated;

notify pgrst,'reload schema';
commit;
