begin;

-- Customer payment/refund receipts also exist with timestamps rendered in a
-- request's local zone. Compare the typed instant without rewriting evidence.
do $migration$
declare
  definition text;
  anchor text;
begin
  definition := pg_get_functiondef('private.customer_invoice_payment(uuid,text,timestamptz,text,uuid,uuid)'::regprocedure);
  anchor := $old$if prior.payload<>operation then$old$;
  if cardinality(string_to_array(definition, anchor)) <> 2 then
    raise exception 'Unexpected customer payment receipt check';
  end if;
  definition := replace(definition, anchor, $new$if prior.payload - 'paid_at' is distinct from operation - 'paid_at'
    or (prior.payload->>'paid_at')::timestamptz is distinct from p_paid_at then$new$);

  anchor := $old$  amount:=p_amount::numeric;
  if amount<=0 or position.received_total+amount>invoice.total_amount then$old$;
  if cardinality(string_to_array(definition, anchor)) <> 2 then
    raise exception 'Unexpected customer payment balance check';
  end if;
  execute replace(definition, anchor, $new$  amount:=p_amount::numeric;
  if exists (
    select 1 from private.accounting_customer_payments receipt
    where receipt.invoice_id=invoice.id and receipt.reverses_id is null
      and receipt.amount=p_amount::numeric and receipt.paid_at=p_paid_at
      and lower(receipt.reference)=lower(btrim(p_reference))
      and not exists (
        select 1 from private.accounting_customer_payments reversal where reversal.reverses_id=receipt.id
      )
  ) then
    raise exception 'payment_already_recorded' using errcode='PT409';
  end if;
  if amount<=0 or position.received_total+amount>invoice.total_amount then$new$);

  definition := pg_get_functiondef('private.customer_settlement_retry(uuid,jsonb)'::regprocedure);
  anchor := $old$if previous.payload is distinct from p_operation then$old$;
  if cardinality(string_to_array(definition, anchor)) <> 2 then
    raise exception 'Unexpected customer settlement receipt check';
  end if;
  execute replace(definition, anchor, $new$if previous.payload is distinct from p_operation and not (
    p_operation->>'action' is not distinct from 'customer_refund_recorded'
    and previous.payload - 'refunded_at' is not distinct from p_operation - 'refunded_at'
    and (previous.payload->>'refunded_at')::timestamptz
      is not distinct from (p_operation->>'refunded_at')::timestamptz
  ) then$new$);

  definition := pg_get_functiondef('private.record_invoice_payment(uuid,numeric,timestamptz,text,uuid)'::regprocedure);
  anchor := $old$ if not found or invoice.status<>'approved' then raise exception 'An approved unpaid invoice is required' using errcode='22023';end if;$old$;
  if cardinality(string_to_array(definition, anchor)) <> 2 then
    raise exception 'Unexpected lecturer payment balance check';
  end if;
  execute replace(definition, anchor, $new$ if invoice.id is not null and length(btrim(p_reference)) > 0 and exists (
   select 1 from public.payment_records receipt
   where receipt.invoice_id=invoice.id and receipt.voided_at is null
     and receipt.amount=p_amount and receipt.paid_at=p_paid_at
     and lower(btrim(receipt.reference))=lower(btrim(p_reference))
 ) then
   raise exception 'payment_already_recorded' using errcode='PT409';
 end if;
 if invoice.id is null or invoice.status<>'approved' then raise exception 'An approved unpaid invoice is required' using errcode='22023';end if;$new$);
end;
$migration$;

alter function private.customer_invoice_payment(uuid,text,timestamptz,text,uuid,uuid) set timezone to 'UTC';
alter function private.change_customer_invoice_refund(uuid,text,timestamptz,text,uuid,uuid) set timezone to 'UTC';

commit;
