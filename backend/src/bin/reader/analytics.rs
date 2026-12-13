//! Internal edition only. The session gate is applied to every view by the installer.
//! Customer and teacher amounts have separate visibility boundaries.
use super::Projection;
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "analytics_actor",
        r#"select p.id,p.time_zone,
 exists(select from private.reader_roles where role in ('lecturer','senior_lecturer')) as personal,exists(select from private.reader_grants where permission='jobs.manage') as jobs,
 exists(select from private.reader_grants where permission='finance.manage') as finance,exists(select from private.reader_grants where permission='finance.gross.read') as gross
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
    Projection::new(
        "analytics_claims",
        r#"select c.id,c.lecturer_id,c.currency,c.job_id,j.company_internal,
 coalesce(l.organisation_id,r.organisation_id,f.organisation_id,req.organisation_id) as organisation_id,
 first_slot.starts_at, net.total_amount,net.revised_total,price.gross_total_amount,internal.amount as internal_amount
 from public.job_claims c
 join public.jobs j on j.id=c.job_id
 cross join private.analytics_actor a
 left join public.course_runs r on r.id=j.course_run_id
 left join private.claim_revenue_ledger l on l.claim_id=c.id
 left join private.job_commission_offers f on f.job_id=j.id
 left join private.client_course_requests req on req.job_id=j.id
 left join private.dashboard_memberships m on m.organisation_id=coalesce(l.organisation_id,r.organisation_id,f.organisation_id,req.organisation_id)
 cross join lateral (select s.starts_at from public.assignment_sessions s
     where s.claim_id=c.id and s.released_at is null order by s.starts_at limit 1) first_slot
 left join lateral (select c.total_amount,am.accepted->>'total_amount' as revised_total
     from (select 1) seed left join lateral (select accepted from private.assignment_amendments
         where claim_id=c.id order by version desc limit 1) am on true
     where a.finance or (a.personal and c.lecturer_id=a.id)) net on true
 left join private.claim_revenue_ledger price on price.claim_id=c.id
     and (((a.finance or a.jobs) and a.gross) or m.organisation_id is not null)
 left join private.internal_course_revenue internal on j.company_internal and internal.job_id=j.id and a.finance and a.gross
 where c.status='confirmed' and (a.finance or a.jobs or m.organisation_id is not null or (a.personal and c.lecturer_id=a.id))"#,
    ),
    Projection::new(
        "analytics_sessions",
        r#"select c.id,c.lecturer_id,c.organisation_id,s.starts_at,s.ends_at
 from private.analytics_claims c join public.assignment_sessions s on s.claim_id=c.id where s.released_at is null"#,
    ),
    Projection::new(
        "analytics_jobs",
        r#"select j.id,j.capacity,j.claim_deadline,slot.starts_at,
 coalesce(r.organisation_id,f.organisation_id,req.organisation_id) as organisation_id
 from public.jobs j cross join private.analytics_actor a
 cross join lateral (select s.starts_at from public.job_sessions s where s.job_id=j.id order by s.starts_at limit 1) slot
 left join public.course_runs r on r.id=j.course_run_id
 left join private.job_commission_offers f on f.job_id=j.id
 left join private.client_course_requests req on req.job_id=j.id
 where j.status='published' and a.jobs"#,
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
