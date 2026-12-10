-- Company contacts stage dedicated invoice evidence for an exact, audited review.
-- Only accepting a reviewed intake records an invoice in the existing ledger.
begin;

create table private.company_invoice_intakes (
  id uuid primary key default gen_random_uuid(),
  organisation_id uuid not null references public.organisations(id),
  submitted_by uuid references public.profiles(id) on delete set null,
  submission_key uuid not null,
  submission_fingerprint text not null,
  number text not null check (length(number) between 1 and 80),
  issued_on date not null,
  due_on date not null check (due_on >= issued_on),
  currency text not null check (currency in ('EUR','AUD','USD','CHF')),
  total_amount numeric(12,2) not null check (total_amount > 0),
  accepted_amount numeric(12,2) not null check (accepted_amount > 0),
  difference_reason text not null check (length(difference_reason) <= 1000),
  document_id uuid unique references public.documents(id),
  document_version_id uuid unique references public.document_versions(id),
  invoice_id uuid unique references private.accounting_customer_invoices(id),
  status text not null default 'pending' check (status in ('pending','approving','approved','rejected')),
  version integer not null default 1,
  submitted_at timestamptz not null default clock_timestamp(),
  reviewed_at timestamptz,
  reviewed_by uuid references public.profiles(id) on delete set null,
  review_key uuid,
  review_fingerprint text,
  review_reason text check (length(review_reason) <= 1000),
  unique (submitted_by, submission_key),
  unique (reviewed_by, review_key),
  check ((status = 'approved') = (invoice_id is not null)),
  check ((status = 'rejected') = (document_id is null)),
  check ((document_id is null) = (document_version_id is null)),
  check ((status in ('approved','rejected')) = (reviewed_at is not null))
);
create unique index company_invoice_intakes_pending_number
  on private.company_invoice_intakes(organisation_id,number) where status in ('pending','approving');
create index company_invoice_intakes_recent on private.company_invoice_intakes(submitted_at desc,id desc);
create index company_invoice_intakes_by_company on private.company_invoice_intakes(organisation_id,submitted_at desc,id desc);
create index company_invoice_intakes_by_status on private.company_invoice_intakes(status,submitted_at desc,id desc);

-- A charge can be under one pending review. Row locks in the invoice writer
-- serialize reservations and final registration with other billing paths.
create table private.company_invoice_intake_claims (
  claim_id uuid primary key references public.job_claims(id),
  intake_id uuid not null references private.company_invoice_intakes(id) on delete cascade
);
create index company_invoice_intake_claims_by_intake on private.company_invoice_intake_claims(intake_id);
alter table private.company_invoice_intakes enable row level security;
alter table private.company_invoice_intake_claims enable row level security;
revoke all on private.company_invoice_intakes, private.company_invoice_intake_claims from public, anon, authenticated, service_role;

create function private.company_invoice_intake_internal() returns boolean
language sql stable security definer set search_path = '' as $$
  select private.actor_active() and exists (
    select 1 from private.installation_identity where edition = 'internal'
  );
$$;

-- This authority admits submitted cases only. It is not a gross finance grant.
create function private.company_invoice_intake_review_allowed() returns boolean
language sql stable security definer set search_path = '' as $$
  select private.company_invoice_intake_internal() and (
    private.has_permission('finance.gross.read')
    or (private.has_role(array['management']) and private.has_permission('jobs.manage')
      and private.has_permission('organisations.manage'))
  );
$$;

create function private.company_invoice_intake_held_pdf(p_document_id uuid) returns boolean
language sql stable security definer set search_path = '' as $$
  select exists (
    select 1 from private.company_invoice_intakes where document_id = p_document_id and status = 'pending'
  );
$$;

-- Pending evidence is protected by the same triggers as registered invoice
-- files. During approval, only the private reviewer temporarily advances the
-- locked row, inside the transaction that registers this exact document.
create or replace function private.accounting_pdf_is_retained(p_document_id uuid) returns boolean
language sql stable security invoker set search_path = '' as $$
  select exists (select 1 from private.accounting_customer_invoices where document_id = p_document_id)
    or exists (select 1 from private.accounting_customer_credit_notes where document_id = p_document_id)
    or private.company_invoice_intake_held_pdf(p_document_id);
$$;

do $migration$
declare
  definition text;
  anchor text;
begin
  definition := pg_get_functiondef('private.course_document_is_dedicated(uuid)'::regprocedure);
  anchor := 'select private.course_document_in_original_registry(p_document)';
  if cardinality(string_to_array(definition, anchor)) <> 2 then
    raise exception 'Unexpected invoice intake course document boundary';
  end if;
  execute replace(definition, anchor, 'select private.company_invoice_intake_held_pdf(p_document) or private.course_document_in_original_registry(p_document)');

  definition := pg_get_functiondef('private.can_access_document(uuid)'::regprocedure);
  anchor := ' select id into invoice from private.accounting_customer_invoices where document_id=p_id;';
  if cardinality(string_to_array(definition, anchor)) <> 2 then
    raise exception 'Unexpected invoice intake document access boundary';
  end if;
  execute replace(definition, anchor, $new$
 if exists (select 1 from private.company_invoice_intakes intake where intake.document_id=p_id) then
  return private.company_invoice_intake_internal() and exists (
   select 1 from private.company_invoice_intakes intake
   join public.documents d on d.id=intake.document_id
   join public.document_versions v on v.id=intake.document_version_id and v.document_id=d.id
   where d.id=p_id and intake.status in ('pending','approved') and d.deleted_at is null
    and d.status='clean' and v.status='clean' and d.current_version_id=v.id
    and (private.company_invoice_intake_review_allowed() or private.client_has_organisation(intake.organisation_id))
  );
 end if;
$new$ || anchor);

  definition := pg_get_functiondef('private.separate_customer_invoice_pdf()'::regprocedure);
  anchor := 'return new;';
  if cardinality(string_to_array(definition, anchor)) <> 2 then
    raise exception 'Unexpected invoice intake evidence trigger';
  end if;
  execute replace(definition, anchor, $new$
 if exists (select 1 from private.company_invoice_intakes intake
    where intake.document_version_id=new.document_version_id and intake.status in ('pending','approving')) then
   raise exception 'Pending company invoice evidence cannot be used for a lecturer invoice' using errcode='23514';
 end if;
 return new;
$new$);
end;
$migration$;

create function private.company_invoice_intake_row(p_intake_id uuid) returns jsonb
language sql stable security definer set search_path = '' as $$
  select jsonb_build_object(
    'id',i.id,'organisation_id',i.organisation_id,'organisation_name',o.name,
    'number',i.number,'issued_on',i.issued_on,'due_on',i.due_on,'currency',i.currency,
    'total_amount',i.total_amount::text,'accepted_amount',i.accepted_amount::text,
    'difference_reason',i.difference_reason,'review_reason',i.review_reason,
    'document_id',i.document_id,'document_version_id',i.document_version_id,'pdf_name',v.original_name,
    'status',i.status,'version',i.version,'submitted_at',i.submitted_at,'reviewed_at',i.reviewed_at,
    'invoice_id',i.invoice_id,
    'agreements',case i.status
      when 'pending' then coalesce((select jsonb_agg(jsonb_build_object(
        'claim_id',r.claim_id,'job_id',l.job_id,'title',j.title,'accepted_charge',l.gross_total_amount::text
      ) order by r.claim_id) from private.company_invoice_intake_claims r
      join private.claim_revenue_ledger l on l.claim_id=r.claim_id
      join public.jobs j on j.id=l.job_id where r.intake_id=i.id),'[]'::jsonb)
      when 'approved' then coalesce((select jsonb_agg(ref- 'accepted_at' order by ref->>'claim_id')
        from jsonb_array_elements(accounting.claim_references) ref),'[]'::jsonb)
      else '[]'::jsonb
    end
  ) from private.company_invoice_intakes i
  join public.organisations o on o.id=i.organisation_id
  left join public.document_versions v on v.id=i.document_version_id
  left join private.accounting_customer_invoices accounting on accounting.id=i.invoice_id
  where i.id=p_intake_id;
$$;

create function private.company_invoice_intake_candidates(p_organisation_id uuid) returns jsonb
language plpgsql stable security definer set search_path = '' as $$
begin
  if p_organisation_id is null or not private.company_invoice_intake_internal()
     or not private.client_has_organisation(p_organisation_id) then
    raise insufficient_privilege;
  end if;
  return (
    select coalesce(jsonb_agg(jsonb_build_object(
      'claim_id',c.claim_id,'job_id',c.job_id,'title',c.title,'currency',c.currency,'accepted_charge',c.gross_total_amount::text
    ) order by c.accepted_at desc,c.claim_id), '[]'::jsonb)
    from (
      select l.claim_id,l.job_id,j.title,l.currency,l.gross_total_amount,l.accepted_at
      from private.claim_revenue_ledger l
      join public.jobs j on j.id=l.job_id
      where l.organisation_id=p_organisation_id
        and not exists(select 1 from private.accounting_customer_items x where x.claim_id=l.claim_id)
        and not exists(select 1 from private.company_invoice_intake_claims x where x.claim_id=l.claim_id)
        and l.gross_total_amount>coalesce((select sum(released_gross)
          from private.emergency_assignment_days where source_claim_id=l.claim_id),-1)
        and not private.customer_invoice_staffing_conflict(l.claim_id,'{}'::uuid[])
      order by l.accepted_at desc,l.claim_id limit 200
    ) c
  );
end;
$$;

create function private.company_invoice_intakes(p_organisation_id uuid,p_status text) returns jsonb
language plpgsql stable security definer set search_path = '' as $$
declare reviewer boolean := private.company_invoice_intake_review_allowed();
begin
  if not private.company_invoice_intake_internal()
     or (not reviewer and (p_organisation_id is null or not private.client_has_organisation(p_organisation_id))) then
    raise insufficient_privilege;
  end if;
  if p_status is not null and p_status not in ('pending','approved','rejected') then
    raise invalid_parameter_value;
  end if;
  return (
    select coalesce(jsonb_agg(private.company_invoice_intake_row(i.id) order by i.submitted_at desc,i.id desc),'[]'::jsonb)
    from (
      select id,submitted_at from private.company_invoice_intakes
      where (p_organisation_id is null or organisation_id=p_organisation_id)
        and (p_status is null or status=p_status) and status<>'approving'
      order by submitted_at desc,id desc limit 100
    ) i
  );
end;
$$;

-- A narrow, ungranted overload reuses the actual deployed writer and all of
-- its prior fixes. Its explicit intake argument is checked together with the
-- frozen file and exact fields, and cannot be provided through the public API.
do $migration$
declare
  definition text := pg_get_functiondef('private.register_customer_invoice(jsonb,uuid)'::regprocedure);
  anchor text;
begin
  anchor := 'private.register_customer_invoice(p_payload jsonb, p_request_id uuid)';
  if cardinality(string_to_array(definition, anchor)) <> 2 then raise exception 'Unexpected invoice writer signature'; end if;
  definition := replace(definition,anchor,'private.register_customer_invoice_for_intake(p_payload jsonb, p_request_id uuid, p_intake_id uuid)');

  anchor := ' refs jsonb;prior private.accounting_operations;';
  if cardinality(string_to_array(definition, anchor)) <> 2 then raise exception 'Unexpected invoice writer setup'; end if;
  definition := replace(definition,anchor,' intake private.company_invoice_intakes; reviewed boolean := p_intake_id is not null;' || anchor);

  anchor := ' if not found or not private.has_permission(''finance.gross.read'') then raise exception ''Customer finance permission required'' using errcode=''42501'';end if;';
  if cardinality(string_to_array(definition, anchor)) <> 2 then raise exception 'Unexpected invoice writer authority'; end if;
  definition := replace(definition,anchor,$new$
 if not found or not (case when reviewed then private.company_invoice_intake_review_allowed() else private.has_permission('finance.gross.read') end) then
  raise exception 'Customer finance permission required' using errcode='42501';
 end if;
 if reviewed then
  select * into intake from private.company_invoice_intakes where id=p_intake_id and status='approving' for update;
  if not found then raise insufficient_privilege; end if;
 end if;
$new$);

  anchor := ' perform 1 from public.job_claims c where c.id=any(ids) order by c.id for update;';
  if cardinality(string_to_array(definition, anchor)) <> 2 then raise exception 'Unexpected invoice claim locks'; end if;
  definition := replace(definition,anchor,anchor || $new$
 if exists(select 1 from private.company_invoice_intake_claims r where r.claim_id=any(ids) and r.intake_id is distinct from p_intake_id) then
  raise exception 'A customer agreement is pending invoice review' using errcode='PT409';
 end if;
 if reviewed and (ids is distinct from (select array_agg(r.claim_id order by r.claim_id) from private.company_invoice_intake_claims r where r.intake_id=intake.id)
    or number is distinct from intake.number or issued is distinct from intake.issued_on or due is distinct from intake.due_on
    or v_currency is distinct from intake.currency or total is distinct from intake.total_amount
    or (p_payload->>'document_version_id')::uuid is distinct from intake.document_version_id) then
  raise insufficient_privilege;
 end if;
$new$);

  anchor := 'document.owner_id<>auth.uid() or document.uploaded_by<>auth.uid()';
  if cardinality(string_to_array(definition, anchor)) <> 2 then raise exception 'Unexpected invoice evidence ownership'; end if;
  definition := replace(definition,anchor,$new$
 (case when reviewed then document.id is distinct from intake.document_id or intake.organisation_id is distinct from org
  else document.owner_id<>auth.uid() or document.uploaded_by<>auth.uid() end)$new$);
  execute definition;
end;
$migration$;

create or replace function private.register_customer_invoice(p_payload jsonb,p_request_id uuid) returns jsonb
language sql security definer set search_path = '' as $$
  select private.register_customer_invoice_for_intake(p_payload,p_request_id,null);
$$;

create function private.submit_company_invoice_intake(p_organisation_id uuid,p_request_id uuid,p_payload jsonb) returns jsonb
language plpgsql security definer set search_path = '' as $$
declare
  actor uuid := auth.uid();
  claim_ids uuid[];
  exact_version uuid;
  issued date;
  due date;
  invoice_number text;
  invoice_currency text;
  total numeric;
  accepted numeric;
  accepted_count integer;
  note text;
  fingerprint text;
  document public.documents;
  proof public.document_versions;
  intake private.company_invoice_intakes;
begin
  if p_organisation_id is null or not private.company_invoice_intake_internal() then raise insufficient_privilege; end if;
  perform 1 from public.profiles where id=actor and active for share;
  if not found then raise insufficient_privilege; end if;
  perform 1 from public.client_organisation_memberships where user_id=actor and organisation_id=p_organisation_id and removed_at is null for share;
  if not found or not private.client_has_organisation(p_organisation_id) then raise insufficient_privilege; end if;
  if p_request_id is null or jsonb_typeof(p_payload) is distinct from 'object' or pg_column_size(p_payload)>16000
    or (select count(*) from jsonb_object_keys(p_payload)) <> 8
    or exists(select 1 from jsonb_each(p_payload) x where x.key not in ('claim_ids','number','issued_on','due_on','currency','total_amount','document_version_id','difference_reason')
      or (x.key<>'claim_ids' and jsonb_typeof(x.value)<>'string'))
    or jsonb_typeof(p_payload->'claim_ids') is distinct from 'array'
    or (p_payload->>'total_amount') !~ '^(0|[1-9][0-9]{0,9})\.[0-9]{2}$'
    or (p_payload->>'issued_on') !~ '^[0-9]{4}-[0-9]{2}-[0-9]{2}$'
    or (p_payload->>'due_on') !~ '^[0-9]{4}-[0-9]{2}-[0-9]{2}$' then
    raise invalid_parameter_value;
  end if;
  if jsonb_array_length(p_payload->'claim_ids') not between 1 and 50
    or exists (select 1 from jsonb_array_elements(p_payload->'claim_ids') x where jsonb_typeof(x)<>'string') then
    raise invalid_parameter_value;
  end if;
  begin
    select array_agg(value::uuid order by value::uuid) into claim_ids from jsonb_array_elements_text(p_payload->'claim_ids');
    exact_version:=(p_payload->>'document_version_id')::uuid;
    issued:=(p_payload->>'issued_on')::date;
    due:=(p_payload->>'due_on')::date;
  exception when invalid_text_representation or invalid_datetime_format or datetime_field_overflow then
    raise invalid_parameter_value;
  end;
  invoice_number:=btrim(p_payload->>'number');
  invoice_currency:=p_payload->>'currency';
  total:=(p_payload->>'total_amount')::numeric;
  note:=btrim(p_payload->>'difference_reason');
  if cardinality(claim_ids)<>(select count(distinct value) from unnest(claim_ids) value)
    or exact_version is null or issued is null or due is null or due<issued
    or length(invoice_number) not between 1 and 80 or invoice_number~'[[:cntrl:]]' or length(note)>1000
    or invoice_currency not in ('EUR','AUD','USD','CHF') or total<=0 then raise invalid_parameter_value; end if;

  fingerprint:=encode(extensions.digest(convert_to(jsonb_build_object('organisation_id',p_organisation_id,'payload',p_payload)::text,'UTF8'),'sha256'),'hex');
  perform pg_advisory_xact_lock(hashtextextended('company-invoice-submitter:'||actor::text,0));
  select * into intake from private.company_invoice_intakes where submitted_by=actor and submission_key=p_request_id;
  if found then
    if intake.submission_fingerprint<>fingerprint then raise exception 'Invoice submission request conflicts' using errcode='PT409'; end if;
    return private.company_invoice_intake_row(intake.id);
  end if;
  perform 1 from public.organisations where id=p_organisation_id and archived_at is null for share;
  if not found then raise insufficient_privilege; end if;
  perform 1 from public.jobs j where exists (select 1 from public.job_claims c where c.id=any(claim_ids) and c.job_id=j.id) order by j.id for update;
  perform 1 from public.job_claims c where c.id=any(claim_ids) order by c.id for update;
  select count(*),sum(l.gross_total_amount) into accepted_count,accepted
  from private.claim_revenue_ledger l where l.claim_id=any(claim_ids) and l.organisation_id=p_organisation_id and l.currency=invoice_currency;
  if accepted_count<>cardinality(claim_ids) then raise insufficient_privilege; end if;
  if accepted<=0 or accepted>=10000000000 then raise invalid_parameter_value; end if;
  if exists(select 1 from private.accounting_customer_items c where c.claim_id=any(claim_ids))
    or exists(select 1 from private.company_invoice_intake_claims c where c.claim_id=any(claim_ids))
    or exists(select 1 from unnest(claim_ids) c where private.customer_invoice_staffing_conflict(c,claim_ids))
    or exists(select 1 from private.accounting_customer_invoices i where i.organisation_id=p_organisation_id and i.number=invoice_number) then
    raise exception 'Company invoice or accepted agreement is already recorded or pending' using errcode='PT409';
  end if;
  if exists(select 1 from private.emergency_assignment_days where source_claim_id=any(claim_ids))
    and total>accepted-coalesce((select sum(released_gross) from private.emergency_assignment_days where source_claim_id=any(claim_ids)),0) then
    raise exception 'Invoice exceeds the remaining eligible charge' using errcode='PT409';
  end if;

  select * into proof from public.document_versions where id=exact_version;
  select * into document from public.documents where id=proof.document_id for update;
  select * into proof from public.document_versions where id=exact_version for update;
  if document.id is null or document.owner_id is distinct from actor or document.uploaded_by is distinct from actor
    or document.scope<>'personal' or document.kind<>'material' or document.deleted_at is not null
    or document.current_version_id is distinct from proof.id or proof.status<>'clean' or document.status<>'clean'
    or proof.mime_type<>'application/pdf' or proof.sha256 is null
    or (select count(*) from public.document_versions v where v.document_id=document.id)<>1
    or private.deletion_document_fenced(document.id) or private.course_document_is_dedicated(document.id)
    or exists(select 1 from private.course_resources r join public.document_versions v on v.id=r.version_id where v.document_id=document.id)
    or exists(select 1 from private.wiki_revision_attachments r join public.document_versions v on v.id=r.version_id where v.document_id=document.id) then
    raise insufficient_privilege;
  end if;

  insert into private.company_invoice_intakes(organisation_id,submitted_by,submission_key,submission_fingerprint,number,issued_on,due_on,currency,total_amount,accepted_amount,difference_reason,document_id,document_version_id)
  values(p_organisation_id,actor,p_request_id,fingerprint,invoice_number,issued,due,invoice_currency,total,accepted,note,document.id,proof.id)
  returning * into intake;
  insert into private.company_invoice_intake_claims(claim_id,intake_id) select value,intake.id from unnest(claim_ids) value;
  insert into public.audit_events(actor_id,action,resource_id) values(actor,'accounting.company_invoice_submitted',intake.id);
  return private.company_invoice_intake_row(intake.id);
exception when unique_violation then
  raise exception 'Company invoice or accepted agreement is already recorded or pending' using errcode='PT409';
end;
$$;

create function private.review_company_invoice_intake(p_intake_id uuid,p_expected_version integer,p_action text,p_reason text,p_request_id uuid) returns jsonb
language plpgsql security definer set search_path = '' as $$
declare
  actor uuid := auth.uid();
  intake private.company_invoice_intakes;
  reason text := btrim(p_reason);
  fingerprint text;
  claims jsonb;
  registration jsonb;
  target_status text;
begin
  if not private.company_invoice_intake_review_allowed() then raise insufficient_privilege; end if;
  perform 1 from public.profiles where id=actor and active for share;
  if not found or not private.company_invoice_intake_review_allowed() then raise insufficient_privilege; end if;
  if p_intake_id is null or p_request_id is null or p_expected_version is null or p_expected_version<1
    or p_action is null or p_action not in ('approve','reject') or reason is null or length(reason)>1000 then
    raise invalid_parameter_value;
  end if;
  fingerprint:=encode(extensions.digest(convert_to(jsonb_build_object('version',p_expected_version,'action',p_action,'reason',reason)::text,'UTF8'),'sha256'),'hex');
  perform pg_advisory_xact_lock(hashtextextended('company-invoice-reviewer:'||actor::text,0));
  select * into intake from private.company_invoice_intakes where id=p_intake_id for update;
  if not found or not private.company_invoice_intake_review_allowed() then raise insufficient_privilege; end if;
  if intake.reviewed_by=actor and intake.review_key=p_request_id then
    if intake.review_fingerprint<>fingerprint then raise exception 'Invoice review request conflicts' using errcode='PT409'; end if;
    return private.company_invoice_intake_row(intake.id);
  end if;
  if intake.status<>'pending' or intake.version<>p_expected_version then
    raise exception 'Invoice review changed' using errcode='PT409';
  end if;
  if (p_action='reject' or intake.total_amount<>intake.accepted_amount) and length(reason)<5 then
    raise exception 'Explain the invoice decision' using errcode='22023';
  end if;
  if p_action='approve' then
    perform 1 from public.organisations where id=intake.organisation_id and archived_at is null for share;
    if not found then raise exception 'Invoice company no longer active' using errcode='PT409'; end if;
    select jsonb_agg(claim_id order by claim_id) into claims from private.company_invoice_intake_claims where intake_id=intake.id;
    update private.company_invoice_intakes set status='approving' where id=intake.id;
    -- Use a fresh internal writer key; the review key belongs to this API.
    registration:=private.register_customer_invoice_for_intake(jsonb_build_object(
      'claim_ids',claims,'number',intake.number,'issued_on',intake.issued_on,'due_on',intake.due_on,
      'currency',intake.currency,'total_amount',intake.total_amount::text,'document_version_id',intake.document_version_id,
      'difference_reason',reason
    ),gen_random_uuid(),intake.id);
    target_status:='approved';
  else
    target_status:='rejected';
  end if;
  update private.company_invoice_intakes
    set status=target_status,version=version+1,reviewed_at=clock_timestamp(),reviewed_by=actor,review_key=p_request_id,
      review_fingerprint=fingerprint,review_reason=nullif(reason,''),invoice_id=(registration->>'id')::uuid,
      document_id=case when p_action='approve' then document_id end,
      document_version_id=case when p_action='approve' then document_version_id end
    where id=intake.id;
  delete from private.company_invoice_intake_claims where intake_id=intake.id;
  insert into public.audit_events(actor_id,action,resource_id)
    values(actor,'accounting.company_invoice_'||target_status,intake.id);
  return private.company_invoice_intake_row(intake.id);
exception when unique_violation then
  raise exception 'Invoice review request conflicts or the invoice is already recorded' using errcode='PT409';
end;
$$;

create or replace function private.accounting_access() returns jsonb
language plpgsql stable security definer set search_path = '' as $$
begin
  if not private.actor_active() then raise exception 'Active account required' using errcode='42501'; end if;
  return jsonb_build_object(
    'can_export_all_lecturers',private.has_permission('finance.manage'),
    'can_manage_customer_invoices',private.has_permission('finance.gross.read'),
    'can_export_customer',private.has_permission('finance.gross.read') or exists(
      select 1 from public.client_organisation_memberships m where m.user_id=auth.uid() and private.client_has_organisation(m.organisation_id)
    ),
    'can_review_company_invoice_intakes',private.company_invoice_intake_review_allowed()
  );
end;
$$;

create function public.company_invoice_intake_candidates(p_organisation_id uuid) returns jsonb
language sql stable security invoker set search_path = '' as $$select private.company_invoice_intake_candidates(p_organisation_id);$$;
create function public.company_invoice_intakes(p_organisation_id uuid default null,p_status text default null) returns jsonb
language sql stable security invoker set search_path = '' as $$select private.company_invoice_intakes(p_organisation_id,p_status);$$;
create function public.submit_company_invoice_intake(p_organisation_id uuid,p_request_id uuid,p_payload jsonb) returns jsonb
language sql volatile security invoker set search_path = '' as $$select private.submit_company_invoice_intake(p_organisation_id,p_request_id,p_payload);$$;
create function public.review_company_invoice_intake(p_intake_id uuid,p_expected_version integer,p_action text,p_reason text,p_request_id uuid) returns jsonb
language sql volatile security invoker set search_path = '' as $$select private.review_company_invoice_intake(p_intake_id,p_expected_version,p_action,p_reason,p_request_id);$$;

revoke all on function private.company_invoice_intake_internal(),private.company_invoice_intake_review_allowed(),private.company_invoice_intake_held_pdf(uuid),private.company_invoice_intake_row(uuid),private.register_customer_invoice_for_intake(jsonb,uuid,uuid),
  private.company_invoice_intake_candidates(uuid),public.company_invoice_intake_candidates(uuid),private.company_invoice_intakes(uuid,text),public.company_invoice_intakes(uuid,text),
  private.submit_company_invoice_intake(uuid,uuid,jsonb),public.submit_company_invoice_intake(uuid,uuid,jsonb),
  private.review_company_invoice_intake(uuid,integer,text,text,uuid),public.review_company_invoice_intake(uuid,integer,text,text,uuid)
from public,anon,authenticated,service_role;
grant execute on function private.company_invoice_intake_candidates(uuid),public.company_invoice_intake_candidates(uuid),private.company_invoice_intakes(uuid,text),public.company_invoice_intakes(uuid,text),
  private.submit_company_invoice_intake(uuid,uuid,jsonb),public.submit_company_invoice_intake(uuid,uuid,jsonb),
  private.review_company_invoice_intake(uuid,integer,text,text,uuid),public.review_company_invoice_intake(uuid,integer,text,text,uuid)
to authenticated;

alter function private.admin_audit_actions() rename to admin_audit_actions_before_company_invoice_intake;
create function private.admin_audit_actions() returns text[]
language sql immutable set search_path = '' as $$
  select array(select distinct action from unnest(private.admin_audit_actions_before_company_invoice_intake() || array[
    'accounting.company_invoice_submitted','accounting.company_invoice_approved','accounting.company_invoice_rejected'
  ]) action order by action);
$$;
revoke all on function private.admin_audit_actions(),private.admin_audit_actions_before_company_invoice_intake()
from public,anon,authenticated,service_role;

notify pgrst,'reload schema';
commit;
