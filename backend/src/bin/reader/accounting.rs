//! Invoice evidence is scoped by source and actor. Restrict company reads
//! even when the actor also has global financial privileges.
use super::Projection;
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "register_candidates",
        r#"select l.claim_id,l.job_id,j.title,l.organisation_id,o.name organisation_name,l.currency,l.gross_total_amount,l.accepted_at,j.capacity
 from private.claim_revenue_ledger l join public.jobs j on j.id=l.job_id join public.organisations o on o.id=l.organisation_id
 where (select gross from private.analytics_actor) and not exists(select from private.accounting_customer_items x where x.claim_id=l.claim_id)"#,
    ),
    Projection::new(
        "register_staffing",
        r#"select l.claim_id,l.job_id,l.accepted_at,c.status,x.claim_id billed
 from private.claim_revenue_ledger l join public.job_claims c on c.id=l.claim_id
 left join private.accounting_customer_items x on x.claim_id=l.claim_id where (select gross from private.analytics_actor)"#,
    ),
    Projection::new(
        "register_staffing_sessions",
        r#"select s.claim_id,s.starts_at,s.released_at
 from public.assignment_sessions s where (select gross from private.analytics_actor)"#,
    ),
    Projection::new(
        "register_released",
        r#"select d.source_claim_id,d.released_gross
 from private.emergency_assignment_days d where (select gross from private.analytics_actor)"#,
    ),
    Projection::new(
        "journal_credits",
        r#"select c.id,c.reverses_id,c.invoice_id,c.created_at,n.currency,n.amount,n.reference
 from private.accounting_customer_credit_applications c join private.accounting_customer_credit_notes n on n.id=c.credit_note_id
 where (select gross from private.analytics_actor)"#,
    ),
    Projection::new(
        "journal_refunds",
        r#"select r.id,r.invoice_id,r.reverses_id,r.refunded_at,r.created_at,i.currency,r.amount,r.reference,previous.reference as original_reference
 from private.accounting_customer_refunds r join private.accounting_customer_invoices i on i.id=r.invoice_id
 left join private.accounting_customer_refunds previous on previous.id=r.reverses_id and previous.invoice_id=r.invoice_id
 where (select gross from private.analytics_actor)"#,
    ),
    Projection::new(
        "journal_repayments",
        r#"select r.id,r.correction_id,r.received_on,r.recorded_at,r.voided_at,c.currency,r.amount,r.reference
 from private.invoice_series_repayments r join private.invoice_series_corrections c on c.id=r.correction_id
 where (select finance from private.analytics_actor)"#,
    ),
    Projection::new(
        "journal_expenses",
        r#"select e.id,e.claim_id,e.paid_on,e.currency,e.approved_amount,e.payment_reference,c.recorded_at
 from private.lecturer_expenses e join private.lecturer_expense_commands c on c.expense_id=e.id and c.command->>0='reimburse'
 where (select finance from private.analytics_actor) and e.state='reimbursed'"#,
    ),
    Projection::new(
        "register_snapshots",
        r#"select e.id,e.source,e.invoice_ids,e.records,e.created_at,e.sha256,e.requires_gross from private.accounting_exports e join private.analytics_actor a on a.id=e.actor_id where (not e.requires_gross or a.gross) and (e.source<>'lecturer_all' or a.finance)"#,
    ),
    Projection::new(
        "register_lecturer",
        r#"select i.id,i.number,i.issued_on,i.due_on,i.currency,i.total_amount,i.status,i.created_at,
 v.document_id,v.id document_version_id,v.sha256 document_sha256
 from public.invoices i join public.document_versions v on v.id=i.document_version_id cross join private.analytics_actor a
 where (current_setting('luminovia.register_source',true)='own' and i.user_id=a.id)
 or (current_setting('luminovia.register_source',true)='lecturer_all' and a.finance)"#,
    ),
    Projection::new(
        "register_lecturer_links",
        r#"select x.invoice_id,x.claim_id,x.active,c.job_id,j.title,customer.customer_name
 from public.invoice_items x join private.register_lecturer i on i.id=x.invoice_id
 join public.job_claims c on c.id=x.claim_id join public.jobs j on j.id=c.job_id
 left join public.jobs customer on customer.id=j.id and exists(select from private.reader_customer_jobs x where x.id=j.id)"#,
    ),
    Projection::new(
        "register_lecturer_paid",
        r#"select p.invoice_id,p.id,p.amount,p.currency,p.paid_at,p.reference,p.voided_at,p.void_reason,p.created_at
 from public.payment_records p join private.register_lecturer i on i.id=p.invoice_id"#,
    ),
    Projection::new(
        "register_customer",
        r#"select i.id,i.number,i.issued_on,i.due_on,i.currency,i.total_amount,i.created_at,
 i.document_id,i.document_version_id,i.document_sha256,i.organisation_id,o.name organisation_name,
 privileged_fields.accepted_charge_total,privileged_fields.difference_reason,privileged_fields.claim_references
 from private.accounting_customer_invoices i join public.organisations o on o.id=i.organisation_id cross join private.analytics_actor a
 left join lateral(select i.accepted_charge_total::text::numeric as accepted_charge_total,i.difference_reason,i.claim_references
 where a.gross and current_setting('luminovia.register_source',true)='customer') privileged_fields on true
 left join private.dashboard_memberships m on m.organisation_id=i.organisation_id
 where (current_setting('luminovia.register_source',true)='company' and m.organisation_id is not null)
 or (current_setting('luminovia.register_source',true)='customer' and (a.gross or m.organisation_id is not null))"#,
    ),
    Projection::new(
        "register_customer_links",
        r#"select i.id invoice_id,r.pos,r.item->>'job_id' job_id,r.item->>'title' title,
 visible.claim_id
 from private.accounting_customer_invoices i join private.register_customer c on c.id=i.id
 cross join lateral jsonb_array_elements(i.claim_references) with ordinality r(item,pos)
 left join lateral(select r.item->>'claim_id' as claim_id where c.claim_references is not null) visible on true"#,
    ),
    Projection::new(
        "register_customer_paid",
        r#"select p.invoice_id,p.id,p.amount,i.currency,p.paid_at,p.reference,p.reverses_id,p.created_at
 from private.accounting_customer_payments p join private.register_customer i on i.id=p.invoice_id"#,
    ),
    Projection::new(
        "register_notes",
        r#"select c.invoice_id,c.id,c.reference,c.issued_on,c.currency,c.amount,c.reason,c.document_id,c.document_version_id,c.document_sha256,c.created_at
 from private.accounting_customer_credit_notes c where exists(select from private.analytics_actor where gross)"#,
    ),
];
pub(super) fn commands(
    c: &mut super::commands::Commands<'_, impl std::io::Write>,
) -> std::io::Result<()> {
    c.install("register_write_","current_setting('request.path',true)='/rpc/create_accounting_export' and exists(select from private.analytics_actor)",&[
 ("account","id","public.profiles","id=auth.uid() and active","select,update(id)"),
 ("lecturer","id","public.invoices","id in(select id from private.register_lecturer)","select,update(id)"),
 ("customer","id","private.accounting_customer_invoices","id in(select id from private.register_customer)","select,update(id)"),
 ("snapshots","id,actor_id,source,requires_gross,invoice_ids,records,sha256","private.accounting_exports","actor_id=auth.uid() and source=current_setting('luminovia.register_source',true) and (not requires_gross or (select gross from private.analytics_actor))","select(id),insert(actor_id,source,requires_gross,invoice_ids,records,sha256)"),
 ("operations","actor_id,request_id,payload,result","private.accounting_operations","actor_id=auth.uid()","select,insert"),
 ("audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and action='accounting.export_created' and resource_id in(select id from private.register_snapshots)","insert")
 ])
}
