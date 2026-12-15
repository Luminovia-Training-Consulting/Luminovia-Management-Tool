use super::Projection;
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "statement_invoices",
        r#"select i.id,i.number,i.status,i.total_amount,i.created_at,i.due_on,i.series_approval_id,i.exception_approval_id,
 t.claim_id,t.interim,c.total_amount as base_amount,a.accepted->>'total_amount' as amended,series.kind,series.gross_amount
 from public.invoice_items t join public.invoices i on i.id=t.invoice_id
 join public.job_claims c on c.id=t.claim_id left join private.assignment_amendments a on a.id=t.amendment_id
 left join private.invoice_series_approvals series on series.id=i.series_approval_id cross join private.analytics_actor actor
 where t.active and (actor.finance or (actor.personal and i.user_id=actor.id and c.lecturer_id=actor.id))"#,
    ),
    Projection::new(
        "statement_payments",
        r#"select p.invoice_id,p.amount from public.payment_records p
 join public.invoices i on i.id=p.invoice_id cross join private.analytics_actor a
 where p.voided_at is null and (a.finance or (a.personal and i.user_id=a.id))"#,
    ),
    Projection::new(
        "statement_time",
        r#"select s.claim_id,t.lecturer_id,t.starts_at,t.ends_at,t.break_minutes
 from private.teaching_timesheets t join public.assignment_sessions s on s.id=t.session_id cross join private.analytics_actor a
 where t.state='approved' and (a.finance or (a.personal and t.lecturer_id=a.id))"#,
    ),
    Projection::new(
        "statement_reservations",
        r#"select r.claim_id from private.invoice_series_approvals r
 join public.job_claims c on c.id=r.claim_id cross join private.analytics_actor a
 where r.revoked_at is null and (a.finance or (a.personal and c.lecturer_id=a.id))"#,
    ),
    Projection::new(
        "reconcile_base",
        r#"select c.id,c.currency,c.status,c.total_amount,c.created_at,c.job_id,j.title,j.customer_name,p.display_name,
 ledger.gross_total_amount,approval.amount as compensation,a.gross
 from public.job_claims c join private.analytics_actor a on a.finance join public.jobs j on j.id=c.job_id join public.profiles p on p.id=c.lecturer_id
 left join private.claim_revenue_ledger ledger on a.gross and ledger.claim_id=c.id
 left join private.invoice_exception_approvals approval on approval.claim_id=c.id and approval.revoked_at is null and approval.currency=c.currency"#,
    ),
    Projection::new(
        "reconcile_versions",
        "select c.id,m.version from private.reconcile_base c left join private.assignment_amendments m on m.claim_id=c.id",
    ),
    Projection::new(
        "reconcile_prices",
        "select c.id,p.created_at,p.amendment_id from private.reconcile_base c join private.assignment_financial_amendments p on p.claim_id=c.id and c.gross",
    ),
    Projection::new(
        "reconcile_terms",
        "select c.id,m.version,m.accepted->>'total_amount' as revised from private.reconcile_base c join private.assignment_amendments m on m.claim_id=c.id",
    ),
    Projection::new(
        "reconcile_gross",
        "select c.id,p.amendment_id,p.gross_total_amount from private.reconcile_base c join private.assignment_financial_amendments p on p.claim_id=c.id and c.gross",
    ),
    Projection::new(
        "reconcile_slots",
        r#"select claim_id,starts_at,ends_at from public.assignment_sessions where exists(select from private.analytics_actor where finance)"#,
    ),
    Projection::new(
        "reconcile_time",
        r#"select s.claim_id,t.starts_at,t.ends_at,t.break_minutes,t.state
 from private.teaching_timesheets t join public.assignment_sessions s on s.id=t.session_id
 where t.state in ('approved','submitted') and exists(select from private.analytics_actor where finance)"#,
    ),
    Projection::new(
        "reconcile_delivery",
        r#"select s.claim_id,d.actual_start,d.actual_end from public.assignment_sessions s
 join private.delivery_records r on r.session_id=s.id join private.delivery_submissions d on d.id=r.latest_submission_id
 where r.status='confirmed' and exists(select from private.analytics_actor where finance)"#,
    ),
    Projection::new(
        "reconcile_expenses",
        r#"select claim_id,currency,approved_amount,state from private.lecturer_expenses
 where state in ('approved','reimbursed') and exists(select from private.analytics_actor where finance)"#,
    ),
    Projection::new(
        "reconcile_bills",
        r#"select i.id,i.number,i.status,i.total_amount,i.currency,i.created_at,
 i.exception_approval_id,i.series_approval_id,t.claim_id,c.total_amount as base_amount,a.accepted->>'total_amount' as amended
 from public.invoice_items t join public.invoices i on i.id=t.invoice_id
 join public.job_claims c on c.id=t.claim_id left join private.assignment_amendments a on a.id=t.amendment_id
 where t.active and i.status not in ('rejected','cancelled') and exists(select from private.analytics_actor where finance)"#,
    ),
    Projection::new(
        "reconcile_payments",
        r#"select invoice_id,amount from public.payment_records
 where voided_at is null and exists(select from private.analytics_actor where finance)"#,
    ),
    Projection::new(
        "reconcile_customer",
        r#"select item.claim_id,i.id,i.number,i.total_amount,i.currency,
 null::boolean as grouped -- Keep the prior projection shape. Rust reads the actual item keys.
 from private.accounting_customer_items item join private.settlement_invoices i on i.id=item.invoice_id
 where i.gross and exists(select from private.analytics_actor where finance)"#,
    ),
];
