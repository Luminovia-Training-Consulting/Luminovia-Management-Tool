//! Change case facts. Limit access by claim and requester before pagination.
//! Scheduled groups expose consent state, never another instructor's fee.
use super::Projection;

// Both projections scope the course alias r independently. Return only
// presence flags, never learner identities, attempts or uploaded files.
macro_rules! schedule_facts {
    () => {
        r#" exists(select from public.course_enrolments e where e.course_run_id=r.id and e.status='completed') completed,
 exists(select from public.course_enrolments e where e.course_run_id=r.id and e.status='enrolled') active,
 exists(select from private.company_premium_settings s join public.organisations o on o.id=s.organisation_id
 where o.id=r.organisation_id and o.archived_at is null and s.enabled and s.activation) premium,
 exists(select from private.course_completion_records s where s.run_id=r.id) certificates,
 exists(select from private.course_quiz_attempts s where s.run_id=r.id) attempts,
 exists(select from private.course_exam_documents s where s.run_id=r.id) documents,
 exists(select from private.course_exam_settings s where s.run_id=r.id and s.required) exam,
 exists(select from private.course_readiness_settings s where s.course_run_id=r.id and s.confirmed_at is not null) ready
"#
    };
}
pub(super) use schedule_facts;

// A non-null client_course_requests.job_id is unique. The reader exposes
// comparisons only, never creation options, foreign run IDs or prices.
// Keep SQL NULL for incomplete metadata so the Rust rule can fail closed.
macro_rules! request_facts {
    () => {
        r#" request.job_id is not null requested,
 request.creation_options->>'kind' = 'course_run_job' request_kind_matches,
 request.creation_options->>'course_run_id' = j.course_run_id::text request_run_matches"#
    };
}
pub(super) use request_facts;

pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "change_actor",
        r#"select a.*,
 exists(select from private.reader_grants where permission='finance.manage') finance,
 exists(select from private.reader_grants where permission='finance.gross.read') gross,
 exists(select from private.reader_roles where role in ('admin','management')) correction,
 exists(select from private.reader_roles where role='owner') owner
 from private.market_actor a"#,
    ),
    Projection::new(
        "change_claims",
        r#"select c.id,c.job_id,c.lecturer_id,c.status,c.created_at,j.course_run_id,
 a.manager or (a.teacher and c.lecturer_id=a.id) staff,
 m.organisation_id as customer_id,l.claim_id is not null commissioned
 from public.job_claims c join public.jobs j on j.id=c.job_id cross join private.change_actor a
 left join public.course_runs r on r.id=j.course_run_id
 left join private.claim_revenue_ledger l on l.claim_id=c.id
 left join private.dashboard_memberships m on m.organisation_id=coalesce(l.organisation_id,r.organisation_id)
 where a.manager or (a.teacher and c.lecturer_id=a.id) or m.organisation_id is not null"#,
    ),
    Projection::new(
        "change_visible",
        r#"select r.id,r.claim_id,r.status,r.created_at,r.reason,r.requires_coordination,
 r.shared_schedule_group_id as group_id,r.company_review_patch is not null as review,
 r.original->>'job_id' as job_id,r.original->>'title' as title,r.original->>'time_zone' as time_zone,
 r.original->>'course_run_id' as run_id,r.proposed->>'cancel' as cancel,c.job_id current_job,c.staff,
 p.display_name as lecturer_name
 from private.assignment_change_requests r join private.change_claims c on c.id=r.claim_id
 cross join private.change_actor a left join public.profiles p on p.id=r.lecturer_id and c.staff
 where (r.requester_id=a.id or c.staff) and
 ((r.company_review_patch is not null and ((a.manager and (a.owner or a.correction))
 or (r.requester_id=a.id and r.company_review_organisation_id=c.customer_id)))
 or (r.company_review_patch is null and (r.requester_id=a.id or
 (c.staff and (not r.requires_coordination or r.shared_schedule_group_id is not null or (r.status<>'draft' and a.manager))))))"#,
    ),
    Projection::new(
        "change_group",
        r#"select r.shared_schedule_group_id as group_id,r.status,r.id,r.shared_schedule_offer_hash,
 r.original->>'course_run_id' as run_id,
 r.original->'amount' is distinct from r.proposed->'amount' or r.original->'total_amount' is distinct from r.proposed->'total_amount'
 or r.original->'rate_unit' is distinct from r.proposed->'rate_unit' as repriced,
 exists(select from private.claim_revenue_ledger l where l.claim_id=r.claim_id) commissioned
 from private.assignment_change_requests r
 where exists(select from private.change_visible v where v.group_id=r.shared_schedule_group_id)"#,
    ),
    Projection::new(
        "change_courses",
        concat!(
            r#"select r.id,r.archived_at,
 exists(select from public.course_enrolments e where e.course_run_id=r.id) enrolled,
"#,
            schedule_facts!(),
            r#" from public.course_runs r where exists(select from private.change_claims c where c.course_run_id=r.id)"#
        ),
    ),
    Projection::new(
        "change_offer_facts",
        concat!(
            r#"select r.id run_id,j.id,j.status,j.capacity,j.lifecycle_version,j.terms_version,
 exists(select from private.course_run_job_requests q where q.job_id=j.id) issued,
"#,
            request_facts!(),
            r#"
 from private.change_courses r join public.jobs j on j.course_run_id=r.id
 left join private.client_course_requests request on request.job_id=j.id"#
        ),
    ),
    Projection::new(
        "change_staffing",
        r#"select j.id as job_id,c.id from private.change_offer_facts j join public.job_claims c on c.job_id=j.id where c.status='confirmed'"#,
    ),
    Projection::new(
        "change_slots",
        r#"select s.course_run_id,s.id,s.starts_at,s.ends_at,
 exists(select from private.course_attendance t where t.session_id=s.id) attendance,
 exists(select from private.course_attendance_audit t where t.session_id=s.id) history,
 exists(select from private.course_attendance_evidence t where t.session_id=s.id) evidence,
 exists(select from private.training_session_delivery t where t.course_session_id=s.id) delivery,
 exists(select from public.job_sessions t join public.jobs j on j.id=t.job_id
 where t.course_session_id=s.id and j.course_run_id is distinct from s.course_run_id) foreign_job
 from public.course_sessions s join private.change_courses r on r.id=s.course_run_id"#,
    ),
    Projection::new(
        "change_offer_slots",
        r#"select s.job_id,s.id,s.course_session_id,s.starts_at,s.ends_at
 from public.job_sessions s join private.change_offer_facts j on j.id=s.job_id"#,
    ),
    Projection::new(
        "change_versions",
        r#"select c.id,m.version from private.change_claims c
 left join private.assignment_amendments m on m.claim_id=c.id"#,
    ),
    Projection::new(
        "change_source_v4",
        concat!(
            r#"select c.id,c.job_id,c.lecturer_id,c.course_run_id,c.staff,c.commissioned,
 c.status claim_status,j.title,j.time_zone,j.delivery_type,j.location,j.description,j.lifecycle_version,j.status job_status,j.capacity,j.company_internal,
 b.amount,b.total_amount,b.currency,b.rate_unit,b.terms,p.display_name,
 m.version,m.accepted,m.accepted->>'amount' effective_rate,m.accepted->>'total_amount' effective_total,
 j.requires_contract,p.active and exists(select from public.user_roles u where u.user_id=p.id and u.role in ('lecturer','senior_lecturer')) teacher,
 exists(select from private.replacement_offers t where t.original_claim_id=c.id and t.status='open') replacement,
 exists(select from public.assignment_sessions x where x.claim_id=c.id and x.released_at is not null and not exists(select from private.assignment_session_supersessions ss where ss.session_id=x.id)) released,
 exists(select from public.assignment_sessions x join private.delivery_records t on t.session_id=x.id where x.claim_id=c.id and t.latest_submission_id is not null) submitted,
 d.version readiness_version,d.meeting_url,
 l.gross_amount,l.gross_total_amount,l.currency gross_currency,l.organisation_id ledger_company,
 exists(select from private.reader_customer_jobs x where x.id=j.id) disclosed,
 exists(select from public.job_claims x where x.job_id=j.id and x.status='confirmed' and x.id<>c.id) sibling,
 exists(select from public.invoice_items i where i.claim_id=c.id) invoiced,
 exists(select from private.accounting_customer_items i where i.claim_id=c.id) billed,
 exists(select from private.invoice_review_requests i where i.claim_id=c.id) under_review,
 exists(select from private.invoice_series_approvals i where i.claim_id=c.id and i.revoked_at is null) reserved,
 "#,
            request_facts!(),
            r#",
 exists(select from public.assignment_sessions x where x.claim_id=c.id and
 (exists(select from private.delivery_records t where t.session_id=x.id)
 or exists(select from private.teaching_timesheets t where t.session_id=x.id))) evidence,cr.organisation_id run_company
 from private.change_claims c join public.jobs j on j.id=c.job_id join public.job_claims b on b.id=c.id
 join public.profiles p on p.id=c.lecturer_id left join public.course_runs cr on cr.id=j.course_run_id
 left join private.client_course_requests request on request.job_id=j.id
 left join private.course_readiness_settings d on d.course_run_id=j.course_run_id
 left join private.claim_revenue_ledger l on l.claim_id=c.id
 left join private.assignment_amendments m on m.claim_id=c.id"#
        ),
    ),
    Projection::new(
        "change_allocations",
        r#"select s.id,s.claim_id,s.lecturer_id,s.starts_at,s.ends_at,
 exists(select from private.delivery_records t where t.session_id=s.id)
 or exists(select from private.teaching_timesheets t where t.session_id=s.id)
 or exists(select from private.course_lesson_log_versions t where t.session_id=s.id) protected
 from public.assignment_sessions s join private.change_claims c on c.id=s.claim_id where s.released_at is null"#,
    ),
    Projection::new(
        "change_source_times",
        r#"select s.id,s.job_id,s.course_session_id,s.starts_at,s.ends_at from public.job_sessions s
 where exists(select from private.change_claims c where c.job_id=s.job_id)"#,
    ),
    Projection::new(
        "change_details",
        r#"select r.id,r.claim_id,r.status,r.created_at,r.reason,r.requires_coordination,
 r.shared_schedule_group_id as group_id,r.company_review_patch is not null as review,
 r.original->>'course_run_id' as run_id,r.original,r.proposed,r.version,r.requester_id,r.lecturer_id,r.staff_direct,
 r.company_review_price,r.company_review_patch,r.manager_approved_by,r.manager_approved_at,r.lecturer_approved_at,r.updated_at,r.applied_at,
 r.requested_by_customer,exists(select from private.assignment_amendments a where a.change_id=r.id and a.approval_mode='staff_correction') corrected
 from private.assignment_change_requests r join private.change_visible v on v.id=r.id"#,
    ),
    Projection::new(
        "change_events",
        r#"select e.id,e.change_id,e.action,e.created_at,e.actor_id,e.note,p.display_name
 from private.assignment_change_events e join private.change_visible v on v.id=e.change_id join public.profiles p on p.id=e.actor_id"#,
    ),
    Projection::new(
        "change_offer_terms",
        r#"select j.course_run_id run_id,j.rate_unit,j.time_zone,j.status,j.claim_deadline
 from public.jobs j join private.change_courses c on c.id=j.course_run_id"#,
    ),
    Projection::new(
        "change_pinned",
        r#"select j.course_run_id run_id,x.starts_at,x.ends_at from public.assignment_sessions x
 join public.job_claims c on c.id=x.claim_id and c.status='confirmed' join public.jobs j on j.id=c.job_id
 join private.change_courses r on r.id=j.course_run_id where x.released_at is null and
 (exists(select from private.delivery_records t where t.session_id=x.id) or exists(select from private.teaching_timesheets t where t.session_id=x.id))"#,
    ),
];

pub(super) fn commands(
    c: &mut super::commands::Commands<'_, impl std::io::Write>,
) -> std::io::Result<()> {
    c.install("amend_","exists(select from private.change_actor) and current_setting('request.path',true) in ('/rpc/save_assignment_change','/rpc/assignment_change_action','/rpc/submit_company_assignment_change','/rpc/decide_company_assignment_change')",&[
 ("profile","id","public.profiles","id=auth.uid() and active","select,update(id)"),
 ("company","id","public.organisations","id in(select customer_id from private.change_claims where id=nullif(current_setting('luminovia.amend_claim',true),'')::uuid) and archived_at is null","select,update(id)"),
 ("claims","id,job_id,lecturer_id","public.job_claims","id=nullif(current_setting('luminovia.amend_claim',true),'')::uuid and id in(select id from private.change_claims)","select,update(id)"),
 ("agreements","id,parent_contract_id,version,effective_from,expires_at,status,revoked_at","public.contracts","user_id in(select lecturer_id from private.amend_claims)","select"),
 ("other","starts_at,ends_at","public.assignment_sessions","lecturer_id in(select lecturer_id from private.amend_claims) and claim_id not in(select id from private.amend_claims) and released_at is null","select"),
 ("calendar","starts_at,ends_at","public.personal_events","user_id in(select lecturer_id from private.amend_claims)","select"),
 ("blocked","starts_at,ends_at","public.lecturer_availability","user_id in(select lecturer_id from private.amend_claims) and kind='unavailable'","select"),
 ("requests","id,claim_id,requester_id,lecturer_id,reason,status,version,original,proposed,source_hash,manager_approved_by,manager_approved_at,lecturer_approved_at,created_at,updated_at,applied_at,requested_by_customer,shared_schedule_group_id,shared_schedule_offer_hash,requires_coordination,staff_direct,company_review_patch,company_review_organisation_id,company_review_price","private.assignment_change_requests",
 "requester_id=auth.uid() and company_review_patch is null and exists(select from private.amend_claims c where c.id=assignment_change_requests.claim_id and c.lecturer_id=assignment_change_requests.lecturer_id)",
 "select,insert(claim_id,requester_id,lecturer_id,reason,original,proposed,source_hash,requested_by_customer,requires_coordination),update(reason,proposed,requires_coordination,version,updated_at)"),
 ("events","change_id,actor_id,action,previous_version,snapshot","private.assignment_change_events","actor_id=auth.uid() and action='saved' and change_id in(select id from private.amend_requests)","insert"),
 ("operations","actor_id,request_id,payload,result","private.assignment_change_operations","actor_id=auth.uid()","select,insert")
 ])
}
