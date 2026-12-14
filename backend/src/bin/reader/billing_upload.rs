//! No scanner verdicts or status changes are exposed to user requests.
use super::{Projection, commands::Commands};
#[path = "billing_upload/service.rs"]
mod service;
pub(super) use service::service_views;
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "billing_upload_invoice",
        r#"select d.id from private.case_actor a
 join public.document_versions v on v.uploaded_by=a.id and v.id=nullif(current_setting('luminovia.billing_version',true),'')::uuid
 join public.documents d on d.id=v.document_id and d.current_version_id=v.id
 join public.profiles p on p.id=d.owner_id and p.active
 where current_setting('request.path',true)='/rpc/can_finalize_invoice_upload'
 and d.id=nullif(current_setting('luminovia.billing_document',true),'')::uuid
 and d.deleted_at is null and d.kind='invoice' and d.scope='personal' and v.mime_type='application/pdf'
 and not exists(select from private.learning_file_fences f where f.id=d.id)
 and exists(select from public.user_roles u where u.user_id=d.owner_id and u.role in ('lecturer','senior_lecturer'))
 and (d.owner_id=a.id or a.finance)"#,
    ),
    Projection::new(
        "billing_upload_expense",
        r#"select d.id,d.scope,d.kind,d.owner_id,d.uploaded_by,d.room_id,d.job_id,d.original_name,
 d.mime_type,d.size_bytes,d.status,d.created_at,v.id as version_id,v.status as version_status,v.sha256,v.scanner_version
 from private.case_actor a join public.document_versions v on v.uploaded_by=a.id
 join public.documents d on d.id=v.document_id and d.owner_id=a.id and d.current_version_id=v.id
 where a.lecturer and current_setting('request.path',true) in ('/rpc/reserve_expense_receipt','/rpc/expense_receipt_upload_status')
 and d.id=nullif(current_setting('luminovia.billing_document',true),'')::uuid
 and v.id=nullif(current_setting('luminovia.billing_version',true),'')::uuid
 and d.kind='expense_receipt' and d.deleted_at is null and not exists(select from private.learning_file_fences f where f.id=d.id)"#,
    ),
    Projection::new(
        "billing_upload_status",
        r#"select e.id,e.scope,e.kind,e.owner_id,e.uploaded_by,e.room_id,e.job_id,e.original_name,
 e.mime_type,e.size_bytes,e.status,e.created_at,e.version_id,r.expected_sha256
 from private.billing_upload_expense e join private.expense_receipt_reservations r on r.version_id=e.version_id and r.owner_id=auth.uid()
 where current_setting('request.path',true)='/rpc/expense_receipt_upload_status'
 and (e.status<>'clean' or (e.version_status='clean' and e.sha256=r.expected_sha256 and e.scanner_version is not null))"#,
    ),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("billing_upload_write_","current_setting('request.path',true)='/rpc/reserve_expense_receipt'",&[
 ("receipt","version_id,owner_id,expected_sha256","private.expense_receipt_reservations",
 "owner_id=auth.uid() and version_id in(select version_id from private.billing_upload_expense)","select,insert")
 ])
}
