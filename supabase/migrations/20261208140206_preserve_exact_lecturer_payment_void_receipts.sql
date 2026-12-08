begin;

do $migration$
declare
  definition text := pg_get_functiondef('private.void_invoice_payment_before_series(uuid,text)'::regprocedure);
  anchor constant text := $old$ select * into invoice from public.invoices where id=payment.invoice_id for update;$old$;
begin
  if cardinality(string_to_array(definition, anchor)) <> 2 then
    raise exception 'Unexpected lecturer payment reversal lock';
  end if;
  -- The invoice row serializes all ordinary payment writes. Re-read the
  -- reversal under that lock so only the original actor and reason can retry.
  execute replace(definition, anchor, anchor || $new$
 select * into strict payment from public.payment_records where id=p_payment_id;
 if payment.voided_at is not null then
   if (payment.voided_by, payment.void_reason) is not distinct from (auth.uid(), trim(p_reason)) then
     return;
   end if;
   raise exception 'payment_already_voided' using errcode='PT409';
 end if;$new$);
end;
$migration$;

commit;
