//! The personal projection never exposes billing customers or reviewer identities.
use super::Projection;
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "expense_actor",
        r#"select a.id,a.time_zone,a.personal,a.finance,
 (a.finance and current_setting('luminovia.expense_mode',true)='review') staff
 from private.analytics_actor a where a.personal or a.finance"#,
    ),
    Projection::new(
        "expense_selection",
        r#"select e.id,e.claim_id,e.lecturer_id,e.session_id,e.session_starts_at,e.state,e.revision,e.category,e.spent_on,e.description,e.currency,
 e.requested_amount,e.approved_amount,e.receipt_version_id,e.review_note,e.invoice_id,e.paid_on,e.payment_reference,
 j.title,j.course_run_id,v.original_name,i.number,i.status invoice_status,
 case when a.staff then p.display_name end lecturer_name,case when a.staff then o.id end customer_id,
 case when a.staff then o.name end customer_name,
 case when a.staff and o.name is null then j.customer_name end job_customer_name
 from private.lecturer_expenses e cross join private.expense_actor a join public.job_claims c on c.id=e.claim_id
 join public.jobs j on j.id=c.job_id join public.document_versions v on v.id=e.receipt_version_id
 join public.profiles p on p.id=e.lecturer_id left join public.invoices i on i.id=e.invoice_id
 left join private.claim_revenue_ledger l on l.claim_id=e.claim_id left join public.course_runs r on r.id=j.course_run_id
 left join public.organisations o on o.id=coalesce(l.organisation_id,r.organisation_id)
 where a.staff or (a.personal and e.lecturer_id=a.id)"#,
    ),
    Projection::new(
        "expense_invoices",
        r#"select e.id expense_id,i.id,i.number,i.issued_on from private.lecturer_expenses e
 join public.invoice_items x on x.claim_id=e.claim_id and x.active join public.invoices i on i.id=x.invoice_id and i.user_id=e.lecturer_id
 where i.currency=e.currency and i.status in ('approved','paid') and e.lecturer_id<>auth.uid() and (select staff from private.expense_actor)"#,
    ),
    Projection::new(
        "expense_assignments",
        r#"select c.id,c.created_at,j.title from public.job_claims c join public.jobs j on j.id=c.job_id
 where c.status='confirmed' and c.lecturer_id=auth.uid() and (select personal from private.expense_actor)"#,
    ),
    Projection::new(
        "expense_slots",
        r#"select s.id,s.starts_at,s.claim_id from public.assignment_sessions s
 join private.expense_assignments c on c.id=s.claim_id where s.lecturer_id=auth.uid()"#,
    ),
];
pub(super) fn commands(
    c: &mut super::commands::Commands<'_, impl std::io::Write>,
) -> std::io::Result<()> {
    c.install("expense_write_","current_setting('request.path',true)='/rpc/lecturer_expense_action' and exists(select from private.expense_actor)",&[
 ("commands","actor_id,request_id,expense_id,revision,command,result","private.lecturer_expense_commands","actor_id=auth.uid()","select,insert"),
 ("own","id,claim_id,lecturer_id,session_id,session_starts_at,category,spent_on,description,currency,requested_amount,receipt_version_id,state,revision,review_note,updated_at","private.lecturer_expenses","lecturer_id=auth.uid() and (select personal and not staff from private.expense_actor)","select,insert(claim_id,lecturer_id,session_id,session_starts_at,category,spent_on,description,currency,requested_amount,receipt_version_id,state,revision),update(session_id,session_starts_at,category,spent_on,description,currency,requested_amount,receipt_version_id,state,revision,review_note,updated_at)"),
 ("staff","id,lecturer_id,claim_id,currency,requested_amount,spent_on,revision,state,approved_amount,review_note,invoice_id,paid_on,payment_reference,updated_at","private.lecturer_expenses","lecturer_id<>auth.uid() and (select staff from private.expense_actor)","select,update(state,revision,approved_amount,review_note,invoice_id,paid_on,payment_reference,updated_at)"),
 ("claims","id,status","public.job_claims","lecturer_id=auth.uid() and (select personal from private.expense_actor)","select,update(id)"),
 ("slots","id,claim_id,starts_at","public.assignment_sessions","lecturer_id=auth.uid() and (select personal from private.expense_actor)","select,update(id)"),
 ("reservations","version_id,expense_id","private.expense_receipt_reservations",r#"owner_id=auth.uid() and (select personal from private.expense_actor)
 and exists(select from public.document_versions v join public.documents d on d.id=v.document_id
 where v.id=expense_receipt_reservations.version_id and v.status='clean' and v.scanner_version is not null and v.sha256=expense_receipt_reservations.expected_sha256
 and d.owner_id=auth.uid() and d.kind='expense_receipt' and d.deleted_at is null
 and not exists(select from private.deletion_operations op where (op.kind='document' and op.target_id=d.id)
 or (op.status<>'completed' and op.target_id in(d.owner_id,d.uploaded_by,d.job_id,d.room_id,d.current_version_id)))
 and not exists(select from private.deletion_storage_fences f where f.path=v.object_path and f.bucket in ('portal-clean','portal-quarantine')))"#,"select,update(expense_id)"),
 ("invoices","id","public.invoices","id in(select id from private.expense_invoices)","select,update(id)"),
 ("items","invoice_id,claim_id","public.invoice_items","active and invoice_id in(select id from private.expense_invoices)","select,update(invoice_id)"),
 ("audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and action in ('expense.submit','expense.resubmit','expense.correction','expense.rejected','expense.approve','expense.link','expense.reimburse') and resource_id in(select expense_id from private.expense_write_commands)","insert")
 ])
}
