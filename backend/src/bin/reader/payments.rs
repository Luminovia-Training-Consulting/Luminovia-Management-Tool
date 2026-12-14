//! Invoice commands. Owners can edit labels, never payment or review fields.
use super::commands::Commands;
use std::io::{self, Write};
pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    c.install("billing_","current_setting('request.path',true)='/rpc/set_invoice_labels' and exists(select from private.analytics_actor)",&[
  ("labels","id,labels","public.invoices","user_id=auth.uid() or (select finance from private.analytics_actor)","select,update(labels)"),
  ("label_audit","actor_id,action,resource_id","public.audit_events","actor_id=auth.uid() and action='invoice.labels_changed' and resource_id in(select id from private.billing_labels)","insert")
 ])?;
    c.install("billing_","current_setting('request.path',true) in ('/rpc/review_invoice','/rpc/record_invoice_payment','/rpc/void_invoice_payment') and (select finance from private.analytics_actor)",&[
 ("invoices","id,user_id,status,total_amount,currency,series_approval_id,note,reviewed_by,reviewed_at","public.invoices","true","select,update(status,note,reviewed_by,reviewed_at)"),
 ("lines","invoice_id,active,claim_id","public.invoice_items","current_setting('request.path',true)='/rpc/review_invoice'","select,update(active)"),
 ("payments","id,invoice_id,amount,currency,paid_at,reference,recorded_by,client_id,voided_at,voided_by,void_reason","public.payment_records","true","select"),
 ("new","id,invoice_id,amount,currency,paid_at,reference,recorded_by,client_id","public.payment_records","current_setting('request.path',true)='/rpc/record_invoice_payment' and recorded_by=auth.uid()","select(id),insert(invoice_id,amount,currency,paid_at,reference,recorded_by,client_id)"),
 ("void","id,voided_at,voided_by,void_reason","public.payment_records","current_setting('request.path',true)='/rpc/void_invoice_payment' and (voided_by is null or voided_by=auth.uid())","select,update(voided_at,voided_by,void_reason)"),
 ("corrections","credited_payment_ids","private.invoice_series_corrections","withdrawn_at is null","select"),
 ("credits","payment_id","private.invoice_series_credits","exists(select from public.invoice_items x where x.active and x.invoice_id=invoice_series_credits.invoice_id)","select"),
 ("audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and ((action='invoice.reviewed' and resource_id in(select id from private.billing_invoices)) or (action in ('invoice.payment_recorded','invoice.payment_voided') and resource_id in(select id from private.billing_payments)))","insert"),
 ("notices","user_id,kind,resource_id,created_at,read_at","public.notifications","kind in ('invoice_approved','invoice_rejected','invoice_cancelled','invoice_paid','invoice_fully_credited','payment_received') and exists(select from private.billing_invoices i where i.user_id=notifications.user_id and i.id=notifications.resource_id)","select,insert(user_id,kind,resource_id),update(created_at,read_at)")
 ])
}
pub(super) fn separate_writers(out: &mut impl Write, login: &str) -> io::Result<()> {
    for (table, name, event, handler) in [
        (
            "invoices",
            "invoice_inbox_activity",
            "INSERT OR UPDATE OF status",
            "notify_invoice_activity",
        ),
        (
            "invoices",
            "invoice_submission_review_receipt",
            "INSERT OR UPDATE OF status",
            "notify_invoice_submission_review",
        ),
        (
            "payment_records",
            "payment_inbox_activity",
            "INSERT",
            "notify_invoice_payment",
        ),
    ] {
        let original =
            format!("CREATE TRIGGER {name} AFTER {event} ON public.{table} FOR EACH ROW");
        writeln!(
            out,
            r#"select (case when exists(select from pg_trigger t where t.tgrelid='public.{table}'::regclass
 and t.tgname='{name}' and not t.tgisinternal and t.tgenabled='O'
 and t.tgfoid='private.{handler}()'::regprocedure
 and (pg_get_triggerdef(t.oid)=$original${original} EXECUTE FUNCTION private.{handler}()$original$
 or (obj_description(t.oid,'pg_trigger')='Luminovia Rust invoice commands v1'
 and starts_with(pg_get_triggerdef(t.oid),$start${original} WHEN $start$))))
 then '{login}' else '' end)::regrole;
create or replace trigger {name} after {event} on public.{table} for each row
 when (session_user<>'{login}'::name or current_setting('luminovia.billing_event',true) is distinct from 'rust-v1')
 execute function private.{handler}();
comment on trigger {name} on public.{table} is 'Luminovia Rust invoice commands v1';"#
        )?;
    }
    Ok(())
}
