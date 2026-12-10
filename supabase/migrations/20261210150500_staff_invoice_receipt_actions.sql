begin;

-- The exact staff invoice opens balances, booking history and receipt actions
-- from the same authorized invoice. Company callers keep their totals shape.
create or replace function private.accounting_customer_settlement(p_invoice_id uuid, p_source text)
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
  ) || case when finance then jsonb_build_object(
    'invoice_number',invoice.number,
    'invoice_pdf',jsonb_build_object(
      'document_id',invoice.document_id,'document_version_id',invoice.document_version_id
    ),
    'payments', (
    select coalesce(jsonb_agg(jsonb_build_object(
      'id',payment.id,'amount',payment.amount::text,'currency',invoice.currency,
      'paid_at',payment.paid_at,'reference',payment.reference,
      'voided_at',null,'void_reason',null,'reverses_id',payment.reverses_id
    ) order by payment.created_at,payment.id),'[]'::jsonb)
    from private.accounting_customer_payments payment where payment.invoice_id=invoice.id
  )) else '{}'::jsonb end into strict result
  from private.accounting_customer_invoices invoice
  cross join lateral private.calculate_customer_settlement(invoice.id) position
  where invoice.id=p_invoice_id;
  return result;
end;
$$;

commit;
