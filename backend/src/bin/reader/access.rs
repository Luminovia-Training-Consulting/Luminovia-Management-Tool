//! Read-only facts shared by the direct finance repositories.
use super::Projection;
// Finance-only visibility for older confirmed claims that never received a
// schedule of their own. Even one historical assignment excludes the fallback.
// Do not use this scope to grant course access or invoice eligibility.
macro_rules! unscheduled_claim {
    () => {
        r#"not exists(select from public.assignment_sessions history where history.claim_id=c.id)
 and not exists(select from public.claim_events ev where ev.claim_id=c.id
   and ev.event_type in ('cancelled','substituted_out','emergency_day_released'))
 and not exists(select from private.emergency_assignment_days d where d.source_claim_id=c.id)"#
    };
}
// Keep the anchor lookup independent of pricing tables. Both projections
// must use the same permission gate and active assignment population.
macro_rules! forecast_claims {
    ($columns:literal, $joins:literal) => {
        concat!(
            "select c.id as claim_id,c.job_id,",
            $columns,
            r#"
from public.job_claims c
join public.jobs j on j.id=c.job_id
"#,
            $joins,
            r#"
where c.status='confirmed' and (
  exists(select from public.assignment_sessions active where active.claim_id=c.id and active.released_at is null)
  or (j.status in ('published','filled') and exists(select from public.job_sessions plan where plan.job_id=c.job_id)
    and "#, unscheduled_claim!(), r#"))
 and (select authorized from private.dashboard_reader)
  and exists(select from private.reader_grants where permission='finance.manage')"#
        )
    };
}
pub(super) const LOGIN: &[Projection] = &[Projection::new(
    "dashboard_reader",
    r#"select session_user = :'finance_reader'::name as authorized"#,
)];
pub(super) const MEMBERSHIPS: &[Projection] = &[
    // Resolve the authenticated actor once per scope. The service login and
    // account state gates are independent of any requested report filters.
    Projection::new(
        "reader_roles",
        r#"select u.role from public.user_roles u
 where u.user_id=(select auth.uid()) and (select operational from private.reader_identity)"#,
    ),
    Projection::new(
        "reader_grants",
        r#"select p.permission from public.role_permissions p
 join private.reader_roles r on r.role=p.role"#,
    ),
    Projection::new(
        "dashboard_memberships",
        r#"select m.organisation_id
from public.client_organisation_memberships m
join public.organisations o on o.id=m.organisation_id
where (select authorized from private.dashboard_reader)
  and exists(select from private.reader_roles where role='client')
  and m.user_id=(select auth.uid()) and m.removed_at is null and o.archived_at is null"#,
    ),
    Projection::new(
        "reader_lms_clients",
        r#"select m.organisation_id from private.dashboard_memberships m
 where not exists(select from private.installation_identity where edition='internal')
 or not exists(select from private.dashboard_memberships other where other.organisation_id<>m.organisation_id)"#,
    ),
];
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "dashboard_company_inputs",
        r#"select o.id as organisation_id,o.name as organisation_name,entry.currency,
       accepted.gross_total_amount,entry.own_only,entry.requested_total
from (
  select r.organisation_id,r.payload->>'currency' as currency,r.job_id,
         r.payload ? 'own_lecturers_only' as own_only,r.payload->>'gross_total_amount' as requested_total
  from private.client_course_requests r where r.status<>'cancelled'
  union all
  select f.organisation_id,f.currency,f.job_id,false,null::text
  from private.job_commission_offers f
  where not exists (select 1 from private.client_course_requests r where r.job_id=f.job_id)
) entry
join public.organisations o on o.id=entry.organisation_id
left join (
  select l.job_id,l.gross_total_amount
  from private.claim_revenue_ledger l
  join public.job_claims c on c.id=l.claim_id and c.status='confirmed'
) accepted on accepted.job_id=entry.job_id
where o.id in (select organisation_id from private.dashboard_memberships)"#,
    ),
    Projection::new(
        "book_invoices",
        r#"select i.id,i.user_id,i.number,i.status,i.currency,i.issued_on,i.due_on,i.created_at,i.note,i.labels,
 i.total_amount,i.document_version_id,p.display_name
 from public.invoices i join public.profiles p on p.id=i.user_id
 join private.reader_identity a on a.operational
 where i.user_id=a.id or exists(select from private.reader_grants where permission='finance.manage')"#,
    ),
    Projection::new(
        "book_items",
        r#"select x.invoice_id,x.claim_id from public.invoice_items x join private.book_invoices i on i.id=x.invoice_id"#,
    ),
    Projection::new(
        "book_receipts",
        r#"select p.id,p.invoice_id,p.amount,p.currency,p.paid_at,p.reference,p.created_at,p.voided_at,p.void_reason
 from public.payment_records p join private.book_invoices i on i.id=p.invoice_id"#,
    ),
    Projection::new(
        "invoice_payment_recorders",
        r#"select r.id as payment_id, p.display_name
from public.payment_records r
join public.profiles p on p.id = r.recorded_by
join public.invoices i on i.id=r.invoice_id
where (select operational from private.reader_identity) and (i.user_id=auth.uid()
 or exists(select from private.reader_grants where permission='finance.manage'))"#,
    ),
    Projection::new(
        "earning_base",
        r#"select c.id as claim_id, c.job_id, c.lecturer_id, p.display_name as lecturer_name,
       j.title, customer.customer_name, c.created_at, c.status, c.amount,
       c.rate_unit, c.total_amount, c.currency,
       i.id as invoice_id, i.status as invoice_status, i.total_amount as invoice_total,
       i.series_approval_id is not null as series, a.gross_amount,
       i.exception_approval_id is not null as exceptional,
       i.series_approval_id, i.exception_approval_id, j.company_internal,
       internal.calculation->'fee'->>'total' as internal_fee
from public.job_claims c
join public.jobs j on j.id=c.job_id
join public.profiles p on p.id=c.lecturer_id
left join public.jobs customer on customer.id=j.id and exists(select from private.reader_customer_jobs cj where cj.id=j.id)
left join public.invoice_items item on item.claim_id=c.id and item.active and not item.interim
left join public.invoices i on i.id=item.invoice_id
left join private.invoice_series_approvals a on a.id=i.series_approval_id
left join private.internal_course_revenue internal on internal.job_id=j.id and j.company_internal
  and (exists(select from private.reader_grants where permission='finance.manage') or c.lecturer_id=auth.uid())
where c.status in ('confirmed','cancelled') and (select operational from private.reader_identity)
  and (not j.company_internal or (c.status='confirmed' and internal.calculation->'fee'->>'total' is not null))
  and (exists(select from private.reader_grants where permission='finance.manage')
       or (exists(select from private.reader_roles where role in ('lecturer','senior_lecturer')) and c.lecturer_id=(select auth.uid())))"#,
    ),
    Projection::new(
        "earning_versions",
        "select c.claim_id,c.lecturer_id,m.version from private.earning_base c
 left join private.assignment_amendments m on m.claim_id=c.claim_id and c.status='confirmed'",
    ),
    Projection::new(
        "earning_terms",
        "select c.claim_id as amended_claim,m.version,m.accepted->>'amount' as revised_amount,
 m.accepted->>'rate_unit' as revised_unit,m.accepted->>'total_amount' as revised_total
 from private.earning_base c join private.assignment_amendments m on m.claim_id=c.claim_id and c.status='confirmed'",
    ),
    Projection::new(
        "earning_reviews",
        "select c.claim_id as reviewed_claim,r.id as review_id,r.requested_at,r.status as review_status,r.resolution_note
 from private.earning_base c join private.invoice_review_requests r on r.claim_id=c.claim_id and r.requested_by=c.lecturer_id",
    ),
    Projection::new(
        "earning_session_inputs",
        r#"select c.claim_id, s.starts_at,s.ends_at,s.released_at,x.session_id as superseded
from private.earning_base c
join public.assignment_sessions s on s.claim_id=c.claim_id
left join private.assignment_session_supersessions x on x.session_id=s.id"#,
    ),
    Projection::new(
        "earning_plan_inputs",
        r#"select c.claim_id,s.id as session_id
from private.earning_base c
join public.job_sessions s on s.job_id=c.job_id"#,
    ),
    Projection::new(
        "commission_base",
        r#"select j.id as job_id, j.title, j.status, j.capacity, j.time_zone, j.rate_unit,
       j.currency as job_currency, j.amount as job_rate, j.total_amount as job_total,
       f.job_id as offer_id, f.organisation_id,
       o.name as organisation_name,
       f.currency as offer_currency, f.gross_amount as offer_rate, f.gross_total_amount as offer_total,
       f.platform_percent as offer_percent, f.platform_total_amount as offer_platform,
       f.lecturer_net_amount as offer_net, f.lecturer_net_total_amount as offer_net_total,
       f.platform_share_per_teaching_day as daily,
       c.id as claim_id,c.currency as claim_currency,c.amount as claim_rate,c.total_amount as claim_total,
       l.lecturer_id,p.display_name as lecturer_name,
       l.accepted_at,
       l.currency as ledger_currency,l.gross_amount as ledger_rate,l.gross_total_amount as ledger_total,
       l.platform_percent as ledger_percent,l.platform_total_amount as ledger_platform,
       l.lecturer_net_amount as ledger_net,l.lecturer_net_total_amount as ledger_net_total,
       r.organisation_id as run_organisation_id, j.customer_name as job_customer_name,
       c.lecturer_id as claim_lecturer_id, c.created_at as claimed_at
from public.jobs j
left join private.job_commission_offers f on f.job_id=j.id
left join public.course_runs r on r.id=j.course_run_id
left join public.organisations o on o.id=coalesce(f.organisation_id,r.organisation_id)
left join public.job_claims c on c.job_id=j.id and c.status='confirmed'
left join private.claim_revenue_ledger l on l.claim_id=c.id and l.job_id=j.id
left join public.profiles p on p.id=coalesce(l.lecturer_id,c.lecturer_id)
where not j.company_internal and exists(select from private.reader_grants where permission='finance.gross.read')"#,
    ),
    Projection::new(
        "commission_versions",
        "select c.claim_id,c.job_id,c.organisation_id,c.run_organisation_id,v.version,m.amendment_id is not null as financial
 from private.commission_base c
 left join private.assignment_amendments v on v.claim_id=c.claim_id
 left join private.assignment_financial_amendments m on m.amendment_id=v.id and m.claim_id=c.claim_id
 where c.claim_id is not null",
    ),
    Projection::new(
        "commission_terms",
        "select c.claim_id as amended_claim,v.version,v.accepted->>'amount' as revised_rate,v.accepted->>'total_amount' as revised_total
 from private.commission_base c join private.assignment_amendments v on v.claim_id=c.claim_id",
    ),
    Projection::new(
        "commission_prices",
        "select c.claim_id as priced_claim,v.version,m.platform_percent as revised_percent,m.platform_total_amount as revised_platform,
 m.lecturer_net_amount as revised_net,m.lecturer_net_total_amount as revised_net_total
 from private.commission_base c join private.assignment_financial_amendments m on m.claim_id=c.claim_id
 join private.assignment_amendments v on v.id=m.amendment_id and v.claim_id=c.claim_id",
    ),
    Projection::new(
        "commission_slot_inputs",
        r#"select s.job_id,s.id,s.starts_at,s.ends_at
from public.job_sessions s join public.jobs j on j.id=s.job_id
where not j.company_internal and exists(select from private.reader_grants where permission='finance.gross.read')"#,
    ),
    Projection::new(
        "forecast_confirmed",
        forecast_claims!("j.company_internal", ""),
    ),
    Projection::new(
        "forecast_active_sessions",
        r#"select f.claim_id,f.job_id,f.company_internal,s.starts_at
 from private.forecast_confirmed f join public.assignment_sessions s on s.claim_id=f.claim_id
 where s.released_at is null
 union all
 select f.claim_id,f.job_id,f.company_internal,s.starts_at
 from private.forecast_confirmed f join public.job_sessions s on s.job_id=f.job_id
 where not exists(select from public.assignment_sessions h where h.claim_id=f.claim_id)"#,
    ),
    Projection::new(
        "forecast_base_v2",
        forecast_claims!(
            "j.course_run_id,j.company_internal,c.currency,c.total_amount,l.gross_total_amount,case when exists(select from private.reader_grants where permission='finance.gross.read') then i.amount end as internal_amount,i.calculation->'fee'->>'total' as internal_fee",
            r#"left join private.claim_revenue_ledger l on l.claim_id=c.id
  and exists(select from private.reader_grants where permission='finance.gross.read')
left join private.internal_course_revenue i on i.job_id=c.job_id and j.company_internal"#
        ),
    ),
    Projection::new(
        "forecast_payment_inputs",
        r#"select paid_at, currency, amount from public.payment_records
where voided_at is null and (select authorized from private.dashboard_reader)
  and exists(select from private.reader_grants where permission='finance.manage')"#,
    ),
    Projection::new(
        "forecast_offer_inputs_v2",
        r#"select j.id as job_id, j.capacity, j.currency, j.rate_unit, j.total_amount, j.time_zone,
       j.claim_deadline, f.pricing_mode, f.gross_amount as offer_rate,
       f.gross_total_amount as offer_total, f.platform_share_fixed_total as fixed,
       f.platform_share_per_teaching_day as daily, f.platform_percent_override, f.regular_percent,
       j.company_internal, f.senior_percent, i.amount as internal_amount, i.calculation->'fee'->>'total' as internal_fee
from public.jobs j
left join private.job_commission_offers f on f.job_id=j.id
left join private.internal_course_revenue i on i.job_id=j.id and j.company_internal
  and exists(select from private.reader_grants where permission='finance.gross.read')
where j.status='published' and (select authorized from private.dashboard_reader)
  and exists(select from private.reader_grants where permission='finance.manage')"#,
    ),
    Projection::new(
        "forecast_positions",
        r#"select c.job_id from public.job_claims c where c.status='confirmed'
  and (select authorized from private.dashboard_reader)
  and exists(select from private.reader_grants where permission='finance.manage')"#,
    ),
    Projection::new(
        "forecast_schedule",
        r#"select s.job_id,s.starts_at,s.ends_at from public.job_sessions s
where (select authorized from private.dashboard_reader)
  and exists(select from private.reader_grants where permission='finance.manage')"#,
    ),
    Projection::new(
        "forecast_request_inputs",
        r#"select payload->>'currency' as currency, payload->>'gross_total_amount' as amount,
       payload->'sessions' as sessions from private.client_course_requests
where job_id is null and status='submitted' and (select authorized from private.dashboard_reader)
  and exists(select from private.reader_grants where permission='finance.manage')
  and exists(select from private.reader_grants where permission='finance.gross.read')"#,
    ),
    Projection::new(
        "staff_finance_reader",
        r#"select p.time_zone from public.profiles p
where p.id=auth.uid() and (select authorized from private.dashboard_reader)
 and exists(select from private.reader_roles where role in ('admin','management'))
 and exists(select from private.reader_grants where permission='finance.manage')
 and exists(select from private.installation_identity where singleton and edition='internal')"#,
    ),
    Projection::new(
        "staff_finance_subjects",
        r#"select p.id,p.display_name from public.profiles p
where exists(select from private.staff_finance_reader)
 and ((p.active and exists(select from public.user_roles u where u.user_id=p.id and u.role in ('lecturer','senior_lecturer')))
 or exists(select from public.job_claims c where c.lecturer_id=p.id and c.status='confirmed')
 or exists(select from public.invoices i where i.user_id=p.id and i.status in ('submitted','approved','paid')))"#,
    ),
    Projection::new(
        "staff_finance_sessions",
        r#"select c.lecturer_id,c.id as claim_id,s.starts_at,s.ends_at
from public.job_claims c join public.assignment_sessions s on s.claim_id=c.id and s.lecturer_id=c.lecturer_id
where c.status='confirmed' and s.released_at is null and exists(select from private.staff_finance_reader)
union all
select c.lecturer_id,f.claim_id,s.starts_at,s.ends_at
from private.forecast_confirmed f join public.job_claims c on c.id=f.claim_id
join public.job_sessions s on s.job_id=f.job_id
where exists(select from private.staff_finance_reader)
 and not exists(select from public.assignment_sessions h where h.claim_id=f.claim_id)"#,
    ),
    Projection::new(
        "forecast_versions_v2",
        r#"select f.claim_id,f.company_internal,m.version
 from private.forecast_confirmed f left join private.assignment_amendments m on m.claim_id=f.claim_id"#,
    ),
    Projection::new(
        "forecast_terms",
        r#"select f.claim_id,m.version,m.accepted->>'total_amount' as revised_total
 from private.forecast_confirmed f join private.assignment_amendments m on m.claim_id=f.claim_id"#,
    ),
    Projection::new(
        "staff_finance_base_v2",
        r#"select c.lecturer_id,f.claim_id,f.job_id,f.company_internal,f.currency,f.total_amount,
 f.gross_total_amount,f.internal_amount,j.title,exists(select from private.reader_visible_jobs vj where vj.id=f.job_id) as visible,
 l.currency as ledger_currency,l.platform_total_amount,f.internal_fee
from private.forecast_base_v2 f join public.job_claims c on c.id=f.claim_id
join public.jobs j on j.id=f.job_id
left join private.claim_revenue_ledger l on l.claim_id=c.id and exists(select from private.reader_grants where permission='finance.gross.read')
where exists(select from private.staff_finance_reader)"#,
    ),
    Projection::new(
        "staff_platform_versions",
        r#"select c.claim_id,c.lecturer_id,v.version
 from private.staff_finance_base_v2 c
 join private.assignment_financial_amendments m on m.claim_id=c.claim_id and m.currency=c.ledger_currency
 join private.assignment_amendments v on v.id=m.amendment_id and v.claim_id=c.claim_id"#,
    ),
    Projection::new(
        "staff_platform_terms",
        r#"select c.claim_id,c.lecturer_id,v.version,m.platform_total_amount
 from private.staff_finance_base_v2 c
 join private.assignment_financial_amendments m on m.claim_id=c.claim_id and m.currency=c.ledger_currency
 join private.assignment_amendments v on v.id=m.amendment_id and v.claim_id=c.claim_id"#,
    ),
    Projection::new(
        "staff_finance_repayments",
        r#"select c.lecturer_id,r.received_on,x.currency,r.amount
from private.invoice_series_repayments r join private.invoice_series_corrections x on x.id=r.correction_id
join public.job_claims c on c.id=x.claim_id
where r.voided_at is null and exists(select from private.staff_finance_reader)"#,
    ),
];
