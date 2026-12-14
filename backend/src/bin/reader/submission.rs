//! Lecturer-owned submissions. The current idempotency key limits insert
//! targets, including the subsequent item, credit and audit records.
use super::{Projection, commands::Commands};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "submission_actor",
        r#"select a.id,current_setting('request.path',true) as path,
 nullif(current_setting('luminovia.submission_client',true),'')::uuid as client,
 nullif(current_setting('luminovia.submission_version',true),'')::uuid as version_id,
 nullif(current_setting('luminovia.submission_approval',true),'')::uuid as approval
 from private.case_actor a where a.lecturer and current_setting('request.path',true)
 in ('/rpc/submit_invoice','/rpc/submit_exception_invoice','/rpc/submit_invoice_series_entry')"#,
    ),
    Projection::new(
        "submission_previous",
        r#"select i.id,i.number,i.issued_on,i.due_on,i.document_version_id,i.series_approval_id,i.exception_approval_id
 from private.submission_actor a join public.invoices i on i.user_id=a.id and i.client_id=a.client"#,
    ),
    Projection::new(
        "submission_items",
        r#"select x.claim_id from private.submission_previous p join public.invoice_items x on x.invoice_id=p.id"#,
    ),
    Projection::new(
        "submission_receipt",
        r#"select e.id,v.id as version_id,v.original_name,v.mime_type,v.size_bytes,v.sha256
 from private.lecturer_expenses e join private.expense_receipt_reservations r on r.expense_id=e.id and e.receipt_version_id=r.version_id
 join public.document_versions v on v.id=r.version_id join public.documents d on d.id=v.document_id
 cross join private.case_actor a where current_setting('request.path',true)='/rpc/expense_receipt_download'
 and (a.finance or (a.lecturer and e.lecturer_id=a.id)) and d.kind='expense_receipt' and d.deleted_at is null
 and not exists(select from private.learning_file_fences f where f.id=d.id)
 and v.status='clean' and v.sha256=r.expected_sha256 and v.scanner_version is not null"#,
    ),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("submission_lock_","exists(select from private.submission_actor)",&[
 ("profile","id","public.profiles","id=auth.uid() and active","select,update(id)"),
 ("claim","id","public.job_claims","lecturer_id=auth.uid()","select,update(id)"),
 ("exception","id,claim_id","private.invoice_exception_approvals","id=(select approval from private.submission_actor where path='/rpc/submit_exception_invoice') and claim_id in(select id from private.submission_lock_claim)","select,update(id)"),
 ("series","id,claim_id","private.invoice_series_approvals","id=(select approval from private.submission_actor where path='/rpc/submit_invoice_series_entry') and claim_id in(select id from private.submission_lock_claim)","select,update(id)"),
 ("pdf","id","public.documents","owner_id=auth.uid() and deleted_at is null and scope='personal' and kind='invoice'","select,update(id)"),
 ("version","id,document_id","public.document_versions","id=(select version_id from private.submission_actor) and document_id in(select id from private.submission_lock_pdf) and status='clean' and mime_type='application/pdf' and sha256 is not null","select,update(id)")
 ])?;
    c.install("submission_write_","exists(select from private.submission_actor)",&[
 ("invoice","id,user_id,number,issued_on,due_on,currency,total_amount,document_version_id,client_id,exception_approval_id,series_approval_id","public.invoices",
 "user_id=auth.uid() and client_id=(select client from private.submission_actor) and document_version_id in(select id from private.submission_lock_version)
 and ((current_setting('request.path',true)='/rpc/submit_invoice' and exception_approval_id is null and series_approval_id is null)
 or (exception_approval_id in(select id from private.submission_lock_exception) and series_approval_id is null)
 or (series_approval_id in(select id from private.submission_lock_series) and exception_approval_id is null))",
 "select(id),insert(user_id,number,issued_on,due_on,currency,total_amount,document_version_id,client_id,exception_approval_id,series_approval_id)"),
 ("items","invoice_id,claim_id,amendment_id,interim","public.invoice_items",
 "invoice_id in(select id from private.submission_previous) and claim_id in(select id from private.submission_lock_claim)","insert"),
 ("credits","invoice_id,payment_id","private.invoice_series_credits",
 "invoice_id in(select id from private.submission_previous where series_approval_id=(select approval from private.submission_actor))
 and payment_id in(select unnest(credited_payment_ids) from private.series_approvals where mine and id=(select approval from private.submission_actor))","insert"),
 ("audit","actor_id,action,resource_id,details","public.audit_events",
 "actor_id=auth.uid() and action='invoice.submitted' and resource_id in(select id from private.submission_previous)","insert")
 ])
}
