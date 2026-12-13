//! Single-record staff editor. Raw finance inputs are visible only to the
//! internal service for an authorised staff request. Rust determines which
//! fields the current editor may disclose and change.
use super::Projection;
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "correction_actor",
        r#"select a.id,p.gross,p.price_own,
 exists(select from private.reader_grants where permission='finance.manage') finance,
 exists(select from private.reader_roles where role='management') management
 from private.market_actor a cross join private.pricing_capabilities p where a.manager
 and exists(select from private.reader_roles where role in ('owner','admin','management'))
 and current_setting('request.path',true) in ('/rpc/job_direct_edit_snapshot','/rpc/apply_job_direct_edit')"#,
    ),
    Projection::new(
        "correction_source",
        r#"select j.id,j.course_run_id,j.status,j.title,j.description,j.time_zone,j.delivery_type,j.location,j.lifecycle_version,
 j.terms_version,j.terms,j.requires_contract,j.claim_deadline,j.capacity,j.company_internal,j.created_by=a.id owned,
 j.amount,j.total_amount,j.currency,j.rate_unit,
 a.gross,a.finance,a.management,a.price_own,
 o.job_id is not null commissioned,o.gross_amount,o.gross_total_amount,o.platform_percent_override,o.platform_share_per_teaching_day,
 o.training_components is not null structured,
 exists(select from public.jobs sibling where sibling.course_run_id=j.course_run_id and sibling.id<>j.id) sibling,
 exists(select from public.job_claims h where h.job_id=j.id) history
 from public.jobs j cross join private.correction_actor a left join private.job_commission_offers o on o.job_id=j.id
 where j.id=nullif(current_setting('luminovia.edit_job',true),'')::uuid"#,
    ),
    Projection::new(
        "correction_assignments",
        r#"select c.id,c.lecturer_id,c.lecturer_id=auth.uid() as own,
 c.amount,c.total_amount,c.terms,c.rate_unit,c.currency,c.contract_id,
 l.claim_id is not null ledger,l.gross_amount,l.gross_total_amount,l.organisation_id,
 m.accepted,m.version,
 (select s.starts_at from public.assignment_sessions s where s.claim_id=c.id and s.released_at is null order by s.starts_at limit 1) first_start,
 exists(select from public.invoice_items i where i.claim_id=c.id) invoiced,
 exists(select from private.invoice_review_requests r where r.claim_id=c.id) under_review,
 exists(select from private.accounting_customer_items i where i.claim_id=c.id) billed,
 exists(select from private.invoice_series_approvals b where b.claim_id=c.id and b.revoked_at is null) reserved
 from private.correction_source j join public.job_claims c on c.job_id=j.id and c.status='confirmed'
 left join private.claim_revenue_ledger l on l.claim_id=c.id
 left join lateral(select version,accepted from private.assignment_amendments where claim_id=c.id order by version desc limit 1)m on true"#,
    ),
    Projection::new(
        "correction_sessions",
        r#"select s.id,s.starts_at,s.ends_at,s.course_session_id from private.correction_source j join public.job_sessions s on s.job_id=j.id"#,
    ),
    Projection::new(
        "correction_topics",
        r#"select t.topic_id from private.correction_source j join public.job_requirements t on t.job_id=j.id"#,
    ),
];
