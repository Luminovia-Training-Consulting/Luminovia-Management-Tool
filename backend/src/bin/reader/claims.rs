use super::{Projection, commands::Commands};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "receivable_actor",
        r#"select a.id,a.gross,k.org,k.key,k.route,k.version_key,k.selected,
 a.gross or (a.jobs and exists(select from private.reader_roles where role='management')
 and exists(select from private.reader_grants where permission='organisations.manage')) reviewer
 from private.analytics_actor a cross join (select current_setting('request.path',true) route,
 nullif(current_setting('luminovia.bill_org',true),'')::uuid org,nullif(current_setting('luminovia.bill_key',true),'')::uuid key,
 nullif(current_setting('luminovia.bill_version',true),'')::uuid version_key,
 nullif(current_setting('luminovia.bill_selected',true),'')::uuid[] selected) k
 where (a.gross and k.route in ('/rpc/accounting_customer_claims','/rpc/register_customer_invoice','/rpc/register_customer_credit_note',
 '/rpc/record_customer_invoice_payment','/rpc/reverse_customer_invoice_payment','/rpc/record_customer_invoice_refund',
 '/rpc/reverse_customer_invoice_refund','/rpc/apply_customer_invoice_credit_note','/rpc/reverse_customer_invoice_credit_note'))
 or (k.route in ('/rpc/company_invoice_intake_candidates','/rpc/company_invoice_intake_candidates_page','/rpc/submit_company_invoice_intake','/rpc/company_invoice_intakes')
 and k.org in(select organisation_id from private.dashboard_memberships))
 or (k.route in ('/rpc/company_invoice_intakes','/rpc/review_company_invoice_intake')
 and (a.gross or (a.jobs and exists(select from private.reader_roles where role='management')
 and exists(select from private.reader_grants where permission='organisations.manage'))))"#,
    ),
    Projection::new(
        "receivable_ledger",
        r#"select l.claim_id,l.job_id,j.title,l.organisation_id,o.name organisation_name,
 l.currency,l.gross_total_amount,l.accepted_at,j.capacity,x.claim_id is not null billed,r.intake_id reserved
 from private.claim_revenue_ledger l join public.jobs j on j.id=l.job_id join public.organisations o on o.id=l.organisation_id
 cross join private.receivable_actor a left join private.accounting_customer_items x on x.claim_id=l.claim_id
 left join private.company_invoice_intake_claims r on r.claim_id=l.claim_id
 where a.route='/rpc/accounting_customer_claims'
 or (a.route in ('/rpc/company_invoice_intake_candidates','/rpc/company_invoice_intake_candidates_page') and l.organisation_id=a.org)
 or (l.claim_id=any(a.selected) and (a.route='/rpc/register_customer_invoice'
 or (a.route='/rpc/submit_company_invoice_intake' and l.organisation_id=a.org)
 or (a.route='/rpc/review_company_invoice_intake' and r.intake_id=a.key)))"#,
    ),
    Projection::new(
        "receivable_releases",
        r#"select d.source_claim_id,d.released_gross from private.emergency_assignment_days d
 join private.receivable_ledger l on l.claim_id=d.source_claim_id"#,
    ),
    Projection::new(
        "receivable_replacements",
        r#"select l.claim_id,b.claim_id other,l.accepted_at first_at,b.accepted_at second_at,
 s.claim_id source,s.starts_at,s.released_at
 from private.receivable_ledger l join private.claim_revenue_ledger b on l.job_id=b.job_id and l.claim_id<>b.claim_id
 join public.job_claims c on c.id in(l.claim_id,b.claim_id) and c.status='cancelled'
 join public.assignment_sessions s on s.claim_id=c.id cross join private.receivable_actor a
 where l.capacity=1 and (exists(select from private.accounting_customer_items i where i.claim_id=b.claim_id)
 or (a.route in ('/rpc/register_customer_invoice','/rpc/submit_company_invoice_intake','/rpc/review_company_invoice_intake') and b.claim_id=any(a.selected)))"#,
    ),
    Projection::new(
        "receivable_intakes",
        r#"select i.id,i.organisation_id,o.name organisation_name,i.number,i.issued_on,i.due_on,i.currency,
 i.total_amount::text total_amount,i.accepted_amount::text accepted_amount,i.difference_reason,i.review_reason,
 i.document_id,i.document_version_id,v.original_name pdf_name,i.status,i.version,i.submitted_at,i.reviewed_at,i.invoice_id
 from private.company_invoice_intakes i join public.organisations o on o.id=i.organisation_id
 left join public.document_versions v on v.id=i.document_version_id cross join private.receivable_actor a
 where i.status<>'approving' and ((a.route='/rpc/company_invoice_intakes' and (a.org=i.organisation_id or (a.org is null and a.reviewer)))
 or (a.route='/rpc/submit_company_invoice_intake' and i.submitted_by=a.id and i.organisation_id=a.org)
 or (a.route='/rpc/review_company_invoice_intake' and i.id=a.key))"#,
    ),
    Projection::new(
        "receivable_pending",
        r#"select r.intake_id,r.claim_id,l.job_id,j.title,l.gross_total_amount::text accepted_charge
 from private.receivable_intakes i join private.company_invoice_intake_claims r on r.intake_id=i.id
 join private.claim_revenue_ledger l on l.claim_id=r.claim_id join public.jobs j on j.id=l.job_id where i.status='pending'"#,
    ),
    Projection::new(
        "receivable_approved",
        r#"select i.id,x.claim_references from private.receivable_intakes i
 join private.accounting_customer_invoices x on x.id=i.invoice_id where i.status='approved'"#,
    ),
    Projection::new(
        "receivable_numbers",
        r#"select i.number from private.accounting_customer_invoices i
 join private.receivable_actor a on a.org=i.organisation_id where a.route='/rpc/submit_company_invoice_intake'"#,
    ),
    Projection::new(
        "receivable_original",
        r#"select i.document_sha256 from private.accounting_customer_invoices i
 join private.accounting_customer_invoices x using(organisation_id) join private.receivable_actor a on x.id=a.key
 where a.route='/rpc/register_customer_credit_note'"#,
    ),
    // learning_file_documents applies the optional website registry and
    // excludes pending intake PDFs. The reviewer must first lock and promote
    // the exact intake to 'approving' in this same transaction.
    Projection::new(
        "receivable_proof",
        r#"select d.id,v.id version_id,v.sha256
 from private.receivable_actor a join public.document_versions v on v.id=a.version_key
 join private.learning_file_documents d on d.id=v.document_id and d.current_version_id=v.id and d.unfenced
 join public.documents meta on meta.id=d.id
 where d.deleted_at is null and d.scope='personal' and d.kind='material' and d.status='clean'
 and v.status='clean' and v.mime_type='application/pdf' and v.sha256 is not null
 and not exists(select from public.document_versions u where u.document_id=d.id and u.id<>v.id)
 and not exists(select from private.course_resources x where x.version_id=v.id)
 and not exists(select from private.wiki_revision_attachments x where x.version_id=v.id)
 and ((a.route='/rpc/review_company_invoice_intake' and exists(select from private.company_invoice_intakes i
 where i.id=a.key and i.status='approving' and i.document_id=d.id and i.document_version_id=v.id))
 or (a.route in ('/rpc/register_customer_invoice','/rpc/register_customer_credit_note','/rpc/submit_company_invoice_intake')
 and d.owner_id=a.id and d.uploaded_by=a.id))
 and (a.route<>'/rpc/register_customer_credit_note' or (v.uploaded_by=a.id and meta.mime_type='application/pdf'
 and not exists(select from public.messages m where m.document_id=d.id)
 and not exists(select from public.invoices i where i.document_version_id=v.id)
 and not exists(select from public.contracts x where x.document_version_id=v.id)
 and not exists(select from private.qualification_evidence q where q.document_version_id=v.id)
 and not exists(select from private.course_exam_documents e where e.version_id=v.id)
 and not exists(select from private.course_attendance_evidence e where e.version_id=v.id)))"#,
    ),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("receivable_","exists(select from private.receivable_actor where route not in ('/rpc/accounting_customer_claims','/rpc/company_invoice_intake_candidates','/rpc/company_invoice_intake_candidates_page','/rpc/company_invoice_intakes'))",&[
 ("actor_lock","id","public.profiles","id=auth.uid() and active","select,update(id)"),
 ("audit","actor_id,action,resource_id","public.audit_events","actor_id=auth.uid() and action in ('accounting.customer_invoice_registered','accounting.customer_credit_note_registered','accounting.customer_credit_note_applied','accounting.customer_credit_application_reversed','accounting.customer_payment_recorded','accounting.customer_payment_reversed','accounting.customer_refund_recorded','accounting.customer_refund_reversed','accounting.company_invoice_submitted','accounting.company_invoice_approved','accounting.company_invoice_rejected')","insert")
 ])?;
    c.install("receivable_","exists(select from private.receivable_actor where route not in ('/rpc/accounting_customer_claims','/rpc/company_invoice_intake_candidates','/rpc/company_invoice_intake_candidates_page','/rpc/company_invoice_intakes','/rpc/submit_company_invoice_intake'))",&[
 ("operations","actor_id,request_id,payload,result","private.accounting_operations","actor_id=auth.uid()","select,insert"),
 ("invoice_lock","id,organisation_id,total_amount,currency,issued_on","private.accounting_customer_invoices","id=(select key from private.receivable_actor where gross)","select,update(id)"),
 ("notes","id,invoice_id,amount","private.accounting_customer_credit_notes","invoice_id in(select id from private.receivable_invoice_lock)","select")
 ])?;
    c.install("receivable_","exists(select from private.receivable_actor where gross)",&[
 ("payments","id,invoice_id,amount,paid_at,reference,reverses_id,recorded_by","private.accounting_customer_payments","recorded_by=auth.uid() and invoice_id=(select key from private.receivable_actor where route in ('/rpc/record_customer_invoice_payment','/rpc/reverse_customer_invoice_payment'))","select,insert(invoice_id,amount,paid_at,reference,reverses_id,recorded_by)"),
 ("refunds","id,invoice_id,amount,refunded_at,reference,reverses_id,recorded_by","private.accounting_customer_refunds","recorded_by=auth.uid() and invoice_id=(select key from private.receivable_actor where route in ('/rpc/record_customer_invoice_refund','/rpc/reverse_customer_invoice_refund'))","select,insert(invoice_id,amount,refunded_at,reference,reverses_id,recorded_by)"),
 ("applications","id,invoice_id,credit_note_id,reverses_id,reason,recorded_by","private.accounting_customer_credit_applications","recorded_by=auth.uid() and invoice_id=(select key from private.receivable_actor where route in ('/rpc/apply_customer_invoice_credit_note','/rpc/reverse_customer_invoice_credit_note')) and credit_note_id in(select id from private.receivable_notes)","select,insert(invoice_id,credit_note_id,reverses_id,reason,recorded_by)"),
 ("credit","id,invoice_id,organisation_id,registered_by,reference,issued_on,currency,amount,reason,document_id,document_version_id,document_sha256","private.accounting_customer_credit_notes","registered_by=auth.uid() and (invoice_id,document_version_id) in(select key,version_key from private.receivable_actor where route='/rpc/register_customer_credit_note')","select(id),insert(invoice_id,organisation_id,registered_by,reference,issued_on,currency,amount,reason,document_id,document_version_id,document_sha256)")
 ])?;
    c.install("receivable_","exists(select from private.receivable_actor where route in ('/rpc/register_customer_invoice','/rpc/register_customer_credit_note','/rpc/submit_company_invoice_intake','/rpc/review_company_invoice_intake'))",&[
 ("jobs","id","public.jobs","id in(select job_id from private.receivable_ledger)","select,update(id)"),
 ("claims","id","public.job_claims","id in(select claim_id from private.receivable_ledger)","select,update(id)"),
 ("documents","id","public.documents","id in(select id from private.receivable_proof)","select,update(id)"),
 ("versions","id","public.document_versions","id in(select version_id from private.receivable_proof)","select,update(id)"),
 ("classify","id,kind","public.documents","id in(select id from private.receivable_proof) and current_setting('request.path',true)<>'/rpc/submit_company_invoice_intake'","select,update(kind)")
 ])?;
    c.install("receivable_","exists(select from private.receivable_actor where route in ('/rpc/register_customer_invoice','/rpc/review_company_invoice_intake'))",&[
 ("new","id,organisation_id,registered_by,number,issued_on,due_on,currency,total_amount,accepted_charge_total,difference_reason,claim_references,document_id,document_version_id,document_sha256","private.accounting_customer_invoices","registered_by=auth.uid() and document_version_id=(select version_key from private.receivable_actor)","select(id),insert(organisation_id,registered_by,number,issued_on,due_on,currency,total_amount,accepted_charge_total,difference_reason,claim_references,document_id,document_version_id,document_sha256)"),
 ("items","claim_id,invoice_id","private.accounting_customer_items","claim_id in(select claim_id from private.receivable_ledger) and invoice_id in(select id from private.receivable_new)","insert")
 ])?;
    c.install("receivable_","exists(select from private.receivable_actor where route in ('/rpc/submit_company_invoice_intake','/rpc/review_company_invoice_intake'))",&[
 ("company","id","public.organisations","archived_at is null and id=(select org from private.receivable_actor)","select,update(id)"),
 ("membership","organisation_id","public.client_organisation_memberships","user_id=auth.uid() and removed_at is null and organisation_id=(select org from private.receivable_actor where route='/rpc/submit_company_invoice_intake')","select,update(organisation_id)"),
 ("submissions","id,organisation_id,submitted_by,submission_key,submission_fingerprint,number,issued_on,due_on,currency,total_amount,accepted_amount,difference_reason,document_id,document_version_id","private.company_invoice_intakes","submitted_by=auth.uid() and organisation_id=(select org from private.receivable_actor where route='/rpc/submit_company_invoice_intake')","select,insert(organisation_id,submitted_by,submission_key,submission_fingerprint,number,issued_on,due_on,currency,total_amount,accepted_amount,difference_reason,document_id,document_version_id)"),
 ("reserve","claim_id,intake_id","private.company_invoice_intake_claims","claim_id in(select claim_id from private.receivable_ledger) and intake_id in(select id from private.receivable_submissions)","insert"),
 ("review","id,organisation_id,version,status,number,issued_on,due_on,currency,total_amount,accepted_amount,document_id,document_version_id,reviewed_at,reviewed_by,review_key,review_fingerprint,review_reason,invoice_id","private.company_invoice_intakes","id=(select key from private.receivable_actor where route='/rpc/review_company_invoice_intake')","select,update(version,status,document_id,document_version_id,reviewed_at,reviewed_by,review_key,review_fingerprint,review_reason,invoice_id)"),
 ("release","claim_id,intake_id","private.company_invoice_intake_claims","intake_id=(select key from private.receivable_actor where route='/rpc/review_company_invoice_intake')","select,delete")
 ])
}
