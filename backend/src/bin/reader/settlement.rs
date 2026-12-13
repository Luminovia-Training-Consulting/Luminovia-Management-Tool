use super::Projection;
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "settlement_invoices",
        r#"select i.id,i.currency,i.total_amount,i.organisation_id,i.issued_on,i.due_on,
 m.organisation_id is not null as member, a.gross,
 case when a.gross then i.number end as number,
 case when a.gross then i.document_id end as document_id,
 case when a.gross then i.document_version_id end as document_version_id
 from private.accounting_customer_invoices i cross join private.analytics_actor a
 left join private.dashboard_memberships m on m.organisation_id=i.organisation_id
 where a.gross or m.organisation_id is not null"#,
    ),
    Projection::new(
        "settlement_credits",
        r#"select c.invoice_id,c.id,c.created_at,c.reverses_id,n.amount,
 case when i.gross then c.credit_note_id end as credit_note_id,
 case when i.gross then n.reference end as reference,
 case when i.gross then c.reason end as reason
 from private.accounting_customer_credit_applications c
 join private.accounting_customer_credit_notes n on n.id=c.credit_note_id
 join private.settlement_invoices i on i.id=c.invoice_id"#,
    ),
    Projection::new(
        "settlement_payments",
        r#"select p.invoice_id,p.id,p.created_at,p.reverses_id,p.amount,
 case when i.gross then p.reference end as reference,case when i.gross then p.paid_at end as paid_at
 from private.accounting_customer_payments p join private.settlement_invoices i on i.id=p.invoice_id"#,
    ),
    Projection::new(
        "settlement_refunds",
        r#"select r.invoice_id,r.id,r.created_at,r.reverses_id,r.amount,
 case when i.gross then r.reference end as reference,case when i.gross then r.refunded_at end as refunded_at
 from private.accounting_customer_refunds r join private.settlement_invoices i on i.id=r.invoice_id"#,
    ),
];
