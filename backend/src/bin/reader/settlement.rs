//! Gross-access columns come from a privileged lateral row. In its absence
//! the outer joins return only the same masked company data as before.
use super::Projection;
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "settlement_invoices",
        r#"select i.id,i.currency,i.total_amount,i.organisation_id,i.issued_on,i.due_on,
 m.organisation_id is not null as member, a.gross,
 privileged_fields.number,privileged_fields.document_id,privileged_fields.document_version_id
 from private.accounting_customer_invoices i cross join private.analytics_actor a
 left join lateral(select i.number,i.document_id,i.document_version_id where a.gross) privileged_fields on true
 left join private.dashboard_memberships m on m.organisation_id=i.organisation_id
 where a.gross or m.organisation_id is not null"#,
    ),
    Projection::new(
        "settlement_credits",
        r#"select c.invoice_id,c.id,c.created_at,c.reverses_id,n.amount,
 privileged_fields.credit_note_id,privileged_fields.reference,privileged_fields.reason
 from private.accounting_customer_credit_applications c
 join private.accounting_customer_credit_notes n on n.id=c.credit_note_id
 join private.settlement_invoices i on i.id=c.invoice_id
 left join lateral(select c.credit_note_id,n.reference,c.reason where i.gross) privileged_fields on true"#,
    ),
    Projection::new(
        "settlement_payments",
        r#"select p.invoice_id,p.id,p.created_at,p.reverses_id,p.amount,
 privileged_fields.reference,privileged_fields.paid_at
 from private.accounting_customer_payments p join private.settlement_invoices i on i.id=p.invoice_id
 left join lateral(select p.reference,p.paid_at where i.gross) privileged_fields on true"#,
    ),
    Projection::new(
        "settlement_refunds",
        r#"select r.invoice_id,r.id,r.created_at,r.reverses_id,r.amount,
 privileged_fields.reference,privileged_fields.refunded_at
 from private.accounting_customer_refunds r join private.settlement_invoices i on i.id=r.invoice_id
 left join lateral(select r.reference,r.refunded_at where i.gross) privileged_fields on true"#,
    ),
];
