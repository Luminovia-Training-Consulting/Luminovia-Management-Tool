begin;

-- Keep the scope on each immutable export so an account's staff permissions
-- never stand in for a live company relationship when reopening that export.
alter table private.accounting_exports
  drop constraint accounting_exports_source_check,
  add constraint accounting_exports_source_check check (source in ('own','lecturer_all','customer','company'));

create function private.can_read_accounting_customer_invoice(p_source text, p_invoice_id uuid)
returns boolean language sql stable security invoker set search_path = '' as $$
  select case p_source
    when 'company' then private.actor_active() and exists (
      select 1 from private.accounting_customer_invoices invoice
      where invoice.id=p_invoice_id and private.client_has_organisation(invoice.organisation_id)
    )
    when 'customer' then private.can_read_customer_invoice(p_invoice_id)
    else false
  end;
$$;

revoke all on function private.can_read_accounting_customer_invoice(text,uuid)
  from public, anon, authenticated, service_role;

-- A company request uses the customer-safe projection even when the actor
-- separately holds platform finance permissions.
create or replace function private.accounting_record(p_source text,p_id uuid) returns jsonb language plpgsql stable security definer set search_path='' as $$
declare result jsonb; gross boolean;
begin
 if not private.actor_active() then raise exception 'Active account required' using errcode='42501';end if;
 if p_source in('own','lecturer_all') then
  if not private.can_read_invoice(p_id) or (p_source='lecturer_all' and not private.has_permission('finance.manage'))
   or (p_source='own' and not exists(select 1 from public.invoices where id=p_id and user_id=auth.uid())) then raise exception 'Lecturer invoice access required' using errcode='42501';end if;
  select jsonb_build_object('id',i.id,'kind','lecturer_invoice','number',i.number,'issued_on',i.issued_on,'due_on',i.due_on,'currency',i.currency,
   'recorded_total',i.total_amount::text,'paid_total',coalesce(paid.total,0)::numeric(12,2)::text,'outstanding_total',(i.total_amount-coalesce(paid.total,0))::numeric(12,2)::text,
   'status',i.status,'document_id',v.document_id,'document_version_id',v.id,'document_sha256',v.sha256,'organisation_id',null,'organisation_name',null,
   'accepted_charge_total',null,'difference_reason',null,
   'assignments',(select coalesce(jsonb_agg(jsonb_build_object('claim_id',c.id,'job_id',j.id,'title',j.title,'customer_name',j.customer_name,'active_invoice_item',x.active) order by c.id),'[]'::jsonb) from public.invoice_items x join public.job_claims c on c.id=x.claim_id join public.jobs j on j.id=c.job_id where x.invoice_id=i.id),
   'payments',(select coalesce(jsonb_agg(jsonb_build_object('id',p.id,'amount',p.amount::text,'currency',p.currency,'paid_at',p.paid_at,'reference',p.reference,'voided_at',p.voided_at,'void_reason',p.void_reason,'reverses_id',null) order by p.created_at,p.id),'[]'::jsonb) from public.payment_records p where p.invoice_id=i.id),
   'tax',jsonb_build_object('status','not_recorded','net',null,'gross',null,'vat_amount',null,'vat_rate',null),'credit_note_reference',null)
  into result from public.invoices i join public.document_versions v on v.id=i.document_version_id left join lateral(select sum(p.amount) total from public.payment_records p where p.invoice_id=i.id and p.voided_at is null) paid on true where i.id=p_id;
 elsif p_source in('customer','company') then
  if not private.can_read_accounting_customer_invoice(p_source,p_id) then raise exception 'Customer invoice access required' using errcode='42501';end if;
  gross := p_source='customer' and private.has_permission('finance.gross.read');
  select jsonb_build_object('id',i.id,'kind','customer_invoice','number',i.number,'issued_on',i.issued_on,'due_on',i.due_on,'currency',i.currency,
   'recorded_total',i.total_amount::text,'paid_total',coalesce(paid.total,0)::numeric(12,2)::text,'outstanding_total',(i.total_amount-coalesce(paid.total,0))::numeric(12,2)::text,
   'status',case when paid.total=i.total_amount then 'paid' when paid.total>0 then 'partially_paid' else 'registered' end,
   'document_id',i.document_id,'document_version_id',i.document_version_id,'document_sha256',i.document_sha256,'organisation_id',i.organisation_id,'organisation_name',o.name,
   'accepted_charge_total',case when gross then i.accepted_charge_total::text end,
   'difference_reason',case when gross then i.difference_reason end,
   'assignments',(select coalesce(jsonb_agg(jsonb_build_object('claim_id',case when gross then x->>'claim_id' end,'job_id',x->>'job_id','title',x->>'title','customer_name',o.name,'active_invoice_item',true)),'[]'::jsonb) from jsonb_array_elements(i.claim_references) x),
   'payments',(select coalesce(jsonb_agg(jsonb_build_object('id',p.id,'amount',p.amount::text,'currency',i.currency,'paid_at',p.paid_at,'reference',p.reference,'voided_at',null,'void_reason',null,'reverses_id',p.reverses_id) order by p.created_at,p.id),'[]'::jsonb) from private.accounting_customer_payments p where p.invoice_id=i.id),
   'tax',jsonb_build_object('status','not_recorded','net',null,'gross',null,'vat_amount',null,'vat_rate',null),'credit_note_reference',null)
  into result from private.accounting_customer_invoices i join public.organisations o on o.id=i.organisation_id left join lateral(select sum(case when p.reverses_id is null then p.amount else -p.amount end) total from private.accounting_customer_payments p where p.invoice_id=i.id) paid on true where i.id=p_id;
 else raise exception 'Invalid accounting source' using errcode='22023';end if;
 if result is null or length(btrim(result->>'number'))=0 or result->>'document_sha256' is null
  or (result->>'document_sha256')!~'^[a-f0-9]{64}$' or (result->>'paid_total')::numeric<0
  or (result->>'paid_total')::numeric>(result->>'recorded_total')::numeric
  or exists(select 1 from jsonb_array_elements(result->'payments') p where p->>'currency'<>result->>'currency') then
  raise exception 'Incomplete or inconsistent invoice cannot be exported' using errcode='22023';end if;
 return result;
end;$$;

-- Apply membership before balance projection and the page boundary.
create or replace function private.accounting_invoices(p_source text default 'own',p_before_at timestamptz default null,p_before_id uuid default null,p_limit integer default 40) returns jsonb language plpgsql stable security definer set search_path='' as $$
declare result jsonb;total integer;
begin
 if not private.actor_active() or (p_source='lecturer_all' and not private.has_permission('finance.manage')) then raise exception 'Accounting access required' using errcode='42501';end if;
 if p_source is null or p_source not in('own','lecturer_all','customer','company') or p_limit is null or p_limit not between 1 and 100 or ((p_before_at is null)<>(p_before_id is null)) or (p_before_at is not null and not isfinite(p_before_at)) then raise exception 'Invalid accounting page' using errcode='22023';end if;
 select coalesce(jsonb_agg(x.record||jsonb_build_object('created_at',x.created_at) order by x.created_at desc,x.id desc),'[]'::jsonb),count(*) into result,total from (
  select i.id,i.created_at,private.accounting_record(p_source,i.id) record from public.invoices i where p_source in('own','lecturer_all') and (p_source='lecturer_all' or i.user_id=auth.uid()) and (p_before_at is null or (i.created_at,i.id)<(p_before_at,p_before_id))
  union all
  select i.id,i.created_at,private.accounting_record(p_source,i.id) from private.accounting_customer_invoices i where p_source in('customer','company') and private.can_read_accounting_customer_invoice(p_source,i.id) and (p_before_at is null or (i.created_at,i.id)<(p_before_at,p_before_id))
  order by created_at desc,id desc limit p_limit+1
 ) x;
 return jsonb_build_object('items',case when total>p_limit then result-p_limit else result end,'has_more',total>p_limit);
end;$$;

-- Recheck the stored authority for each invoice. The serialized snapshot
-- keeps the accounting/1 customer source and original checksum.
create or replace function private.accounting_export(p_id uuid) returns jsonb language plpgsql stable security definer set search_path='' as $$
declare e private.accounting_exports;invoice uuid;
begin
 select * into e from private.accounting_exports where id=p_id and actor_id=auth.uid();
 if not found or not private.actor_active() then raise exception 'Own accounting export required' using errcode='42501';end if;
 if e.requires_gross and not private.has_permission('finance.gross.read') then raise exception 'Original gross-finance disclosure is no longer authorized' using errcode='42501';end if;
 foreach invoice in array e.invoice_ids loop perform private.accounting_record(e.source,invoice);end loop;
 return jsonb_build_object('schema_version','luminovia.accounting/1','id',e.id,'source',case when e.source='company' then 'customer' else e.source end,'created_at',e.created_at,'sha256',e.sha256,'invoices',e.records);
end;$$;

-- The stored scope also separates request keys and content deduplication
-- from platform customer exports with the same invoice data.
create or replace function private.create_accounting_export(p_source text,p_invoice_ids uuid[],p_request_id uuid) returns jsonb language plpgsql security definer set search_path='' as $$
declare normalized uuid[];invoice uuid;records jsonb:='[]'::jsonb;checksum text;export_id uuid;prior private.accounting_operations;operation jsonb;result jsonb;
begin
 perform 1 from public.profiles p where p.id=auth.uid() and p.active for share;
 if not found or not private.actor_active() then raise exception 'Active account required' using errcode='42501';end if;
 if p_source is null or p_source not in('own','lecturer_all','customer','company') or p_request_id is null or p_invoice_ids is null or cardinality(p_invoice_ids) not between 1 and 100 then raise exception 'Select one to one hundred invoices' using errcode='22023';end if;
 select array_agg(distinct id order by id) into normalized from unnest(p_invoice_ids) id;
 if cardinality(normalized)<>cardinality(p_invoice_ids) or array_position(normalized,null) is not null then raise exception 'Unique invoice identities required' using errcode='22023';end if;
 perform pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended('accounting-actor:'||auth.uid()::text,0));
 -- Lock source invoices in deterministic order against concurrent payments.
 if p_source in('customer','company') then
  perform 1 from private.accounting_customer_invoices i
  where i.id=any(normalized) and (p_source='customer' or private.client_has_organisation(i.organisation_id))
  order by i.id for update;
 else perform 1 from public.invoices where id=any(normalized) order by id for update;end if;
 foreach invoice in array normalized loop records:=records||jsonb_build_array(private.accounting_record(p_source,invoice));end loop;
 operation:=jsonb_build_object('action','export','source',p_source,'invoice_ids',normalized);
 select * into prior from private.accounting_operations where actor_id=auth.uid() and request_id=p_request_id;
 if found then
  if prior.payload<>operation then raise exception 'Accounting request key conflict' using errcode='22023';end if;
  return private.accounting_export((prior.result->>'id')::uuid);
 end if;
 checksum:=encode(pg_catalog.sha256(convert_to(records::text,'UTF8')),'hex');
 insert into private.accounting_exports(actor_id,source,requires_gross,invoice_ids,records,sha256) values(auth.uid(),p_source,p_source='customer' and private.has_permission('finance.gross.read'),normalized,records,checksum) on conflict(actor_id,source,sha256) do nothing returning id into export_id;
 if export_id is null then select id into export_id from private.accounting_exports where actor_id=auth.uid() and source=p_source and sha256=checksum;end if;
 result:=jsonb_build_object('id',export_id);
 insert into private.accounting_operations(actor_id,request_id,payload,result) values(auth.uid(),p_request_id,operation,result);
 insert into public.audit_events(actor_id,action,resource_id,details) values(auth.uid(),'accounting.export_created',export_id,jsonb_build_object('count',cardinality(normalized),'source',p_source));
 return private.accounting_export(export_id);
end;$$;

-- Use the same settlement calculation in both contexts. The company
-- projection provides balance totals and omits the private finance journal.
create function private.accounting_customer_settlement(p_invoice_id uuid, p_source text)
returns jsonb language plpgsql stable security definer set search_path = '' as $$
declare result jsonb; finance boolean;
begin
  if not private.can_read_accounting_customer_invoice(p_source,p_invoice_id)
    or not exists (select 1 from private.installation_identity where edition='internal') then
    raise exception 'Current customer invoice access required' using errcode='42501';
  end if;
  finance := p_source='customer' and private.can_manage_customer_credit_notes();
  select jsonb_build_object(
    'invoice_id',invoice.id,'currency',invoice.currency,'can_manage',finance,
    'original_total',position.original_total::numeric(12,2)::text,
    'credit_total',position.credit_total::numeric(12,2)::text,'net_total',position.net_total::numeric(12,2)::text,
    'received_total',position.received_total::numeric(12,2)::text,'refunded_total',position.refunded_total::numeric(12,2)::text,
    'retained_total',position.retained_total::numeric(12,2)::text,
    'outstanding_total',position.outstanding_total::numeric(12,2)::text,'refund_due_total',position.refund_due_total::numeric(12,2)::text,
    'status',case
      when position.refund_due_total>0 then 'refund_due'
      when position.outstanding_total=0 and position.refunded_total>0 then 'refunded'
      when position.outstanding_total=0 and position.net_total=0 then 'fully_credited'
      when position.outstanding_total=0 then 'settled'
      when position.retained_total>0 then 'partially_paid'
      else 'open' end,
    'credit_applications',case when finance then (
      select coalesce(jsonb_agg(jsonb_build_object(
        'id',entry.id,'credit_note_id',entry.credit_note_id,'reference',note.reference,'amount',note.amount::text,
        'reverses_id',entry.reverses_id,'reason',entry.reason,'created_at',entry.created_at
      ) order by entry.created_at,entry.id),'[]'::jsonb)
      from private.accounting_customer_credit_applications entry
      join private.accounting_customer_credit_notes note on note.id=entry.credit_note_id
      where entry.invoice_id=invoice.id
    ) end,
    'refunds',case when finance then (
      select coalesce(jsonb_agg(jsonb_build_object(
        'id',entry.id,'amount',entry.amount::text,'reference',entry.reference,'reverses_id',entry.reverses_id,
        'refunded_at',entry.refunded_at,'created_at',entry.created_at
      ) order by entry.created_at,entry.id),'[]'::jsonb)
      from private.accounting_customer_refunds entry where entry.invoice_id=invoice.id
    ) end
  ) into strict result
  from private.accounting_customer_invoices invoice
  cross join lateral private.calculate_customer_settlement(invoice.id) position
  where invoice.id=p_invoice_id;
  return result;
end;
$$;

create or replace function private.accounting_customer_settlement(p_invoice_id uuid)
returns jsonb language sql stable security definer set search_path = '' as $$
  select private.accounting_customer_settlement(p_invoice_id, 'customer');
$$;

create function public.accounting_company_settlement(p_invoice_id uuid)
returns jsonb language sql stable security invoker set search_path = '' as $$
  select private.accounting_customer_settlement(p_invoice_id, 'company');
$$;

revoke all on function private.accounting_customer_settlement(uuid,text), public.accounting_company_settlement(uuid)
  from public, anon, authenticated, service_role;
grant execute on function private.accounting_customer_settlement(uuid,text), public.accounting_company_settlement(uuid)
  to authenticated;

commit;
