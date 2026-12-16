//! Internal edition only. The session gate is applied to every view by the installer.
//! Customer and teacher amounts have separate visibility boundaries.
use super::Projection;
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "analytics_actor",
        r#"select p.id,p.time_zone,
 exists(select from private.reader_roles where role in ('lecturer','senior_lecturer')) as personal,exists(select from private.reader_grants where permission='jobs.manage') as jobs,
 exists(select from private.reader_grants where permission='finance.manage') as finance,exists(select from private.reader_grants where permission='finance.gross.read') as gross,p.display_name
 from public.profiles p where p.id=auth.uid() and (select operational from private.reader_identity)
 and exists(select from private.installation_identity where singleton and edition='internal')"#,
    ),
    Projection::new(
        "analytics_organisations",
        r#"select o.id,o.name,o.time_zone,m.organisation_id as membership
 from public.organisations o cross join private.analytics_actor a
 left join private.dashboard_memberships m on m.organisation_id=o.id
 where a.jobs or a.finance or m.organisation_id is not null"#,
    ),
    // Session visibility is independent of permission to read claim prices.
    Projection::new(
        "analytics_claim_scope",
        r#"select c.id,c.lecturer_id,c.job_id,j.company_internal,
 coalesce(l.organisation_id,r.organisation_id,f.organisation_id,req.organisation_id) as organisation_id,
 a.finance or (a.personal and c.lecturer_id=a.id) as net,
 ((a.finance or a.jobs) and a.gross) or m.organisation_id is not null as gross,
 a.finance and a.gross as margin
 from public.job_claims c
 join public.jobs j on j.id=c.job_id
 cross join private.analytics_actor a
 left join public.course_runs r on r.id=j.course_run_id
 left join private.claim_revenue_ledger l on l.claim_id=c.id
 left join private.job_commission_offers f on f.job_id=j.id
 left join private.client_course_requests req on req.job_id=j.id
 left join private.dashboard_memberships m on m.organisation_id=coalesce(l.organisation_id,r.organisation_id,f.organisation_id,req.organisation_id)
 where c.status='confirmed' and exists(select from public.assignment_sessions x where x.claim_id=c.id and x.released_at is null)
 and (a.finance or a.jobs or m.organisation_id is not null or (a.personal and c.lecturer_id=a.id))"#,
    ),
    Projection::new(
        "analytics_sessions",
        r#"select c.id,c.lecturer_id,c.organisation_id,s.starts_at,s.ends_at
 from private.analytics_claim_scope c join public.assignment_sessions s on s.claim_id=c.id where s.released_at is null"#,
    ),
    // The Rust reader obtains the first instant from the same authorized slots
    // it uses to measure attendance.
    Projection::new(
        "analytics_revisions",
        r#"select a.id,a.lecturer_id,a.organisation_id,am.version
 from private.analytics_claim_scope a
 left join private.assignment_amendments am on a.net and am.claim_id=a.id"#,
    ),
    Projection::new(
        "analytics_terms",
        r#"select a.id,a.lecturer_id,c.currency,a.job_id,a.company_internal,a.organisation_id,
 net.total_amount,am.version,
 am.accepted->>'total_amount' as revised_total,price.gross_total_amount,case when a.margin then internal.amount end as internal_amount,
 internal.calculation->'fee'->>'total' as internal_fee
 from private.analytics_claim_scope a join public.job_claims c on c.id=a.id
 left join lateral (select c.total_amount where a.net) net on true
 left join private.assignment_amendments am on a.net and am.claim_id=a.id
 left join private.claim_revenue_ledger price on price.claim_id=a.id and a.gross
 left join private.internal_course_revenue internal on a.company_internal and internal.job_id=a.job_id and a.net"#,
    ),
    Projection::new(
        "analytics_jobs_v2",
        r#"select j.id,j.capacity,j.claim_deadline,
 coalesce(r.organisation_id,f.organisation_id,req.organisation_id) as organisation_id
 from public.jobs j cross join private.analytics_actor a
 left join public.course_runs r on r.id=j.course_run_id
 left join private.job_commission_offers f on f.job_id=j.id
 left join private.client_course_requests req on req.job_id=j.id
 where j.status='published' and a.jobs"#,
    ),
    Projection::new(
        "analytics_job_times",
        "select s.job_id,s.starts_at from public.job_sessions s join private.analytics_jobs_v2 j on j.id=s.job_id",
    ),
    Projection::new(
        "analytics_taken",
        r#"select c.job_id from public.job_claims c cross join private.analytics_actor a
 where c.status='confirmed' and a.jobs"#,
    ),
    Projection::new(
        "analytics_payments",
        r#"select i.user_id,p.currency,p.paid_at,p.amount
 from public.payment_records p join public.invoices i on i.id=p.invoice_id cross join private.analytics_actor a
 where p.voided_at is null and (a.finance or (a.personal and i.user_id=a.id))"#,
    ),
    Projection::new(
        "analytics_repayments",
        r#"select c.lecturer_id,x.currency,r.received_on,r.amount
 from private.invoice_series_repayments r join private.invoice_series_corrections x on x.id=r.correction_id
 join public.job_claims c on c.id=x.claim_id cross join private.analytics_actor a
 where r.voided_at is null and (a.finance or (a.personal and c.lecturer_id=a.id))"#,
    ),
    Projection::new(
        "analytics_receipts",
        r#"select i.organisation_id,i.currency,p.paid_at,p.amount,p.reverses_id
 from private.accounting_customer_payments p join private.accounting_customer_invoices i on i.id=p.invoice_id
 cross join private.analytics_actor a left join private.dashboard_memberships m on m.organisation_id=i.organisation_id
 where ((a.finance or a.jobs) and a.gross) or m.organisation_id is not null"#,
    ),
    Projection::new(
        "analytics_refunds",
        r#"select i.organisation_id,i.currency,p.refunded_at,p.created_at,p.amount,p.reverses_id
 from private.accounting_customer_refunds p join private.accounting_customer_invoices i on i.id=p.invoice_id
 cross join private.analytics_actor a left join private.dashboard_memberships m on m.organisation_id=i.organisation_id
 where ((a.finance or a.jobs) and a.gross) or m.organisation_id is not null"#,
    ),
];
