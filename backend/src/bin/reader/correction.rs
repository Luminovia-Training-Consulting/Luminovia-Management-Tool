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
 and current_setting('request.path',true) in ('/rpc/job_direct_edit_snapshot','/rpc/apply_job_direct_edit','/rpc/decide_company_assignment_change')"#,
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
 l.claim_id is not null ledger,l.gross_amount,l.gross_total_amount,l.organisation_id,l.currency as ledger_currency,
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

use std::io::{self, Write};
pub(super) fn commands(c: &mut super::commands::Commands<'_, impl Write>) -> io::Result<()> {
    c.install("correct_","exists(select from private.correction_actor) and current_setting('request.path',true) in ('/rpc/apply_job_direct_edit','/rpc/decide_company_assignment_change')",&[
 ("receipts","actor_id,request_id,request_digest,result,money_scope","private.job_direct_edit_receipts","actor_id=auth.uid()","select,insert"),
 ("people","id,active","public.profiles","id=auth.uid() or id in(select lecturer_id from private.correction_assignments)","select,update(id)"),
 ("topics","user_id,topic_id","public.lecturer_topics","user_id in(select lecturer_id from private.correction_assignments)","select,update(topic_id)"),
 ("jobs","id,title,description,location,terms,requires_contract,claim_deadline,currency,rate_unit,amount,total_amount,lifecycle_version,terms_version","public.jobs","id=nullif(current_setting('luminovia.edit_job',true),'')::uuid","select,update(title,description,location,terms,requires_contract,claim_deadline,currency,rate_unit,amount,total_amount,lifecycle_version,terms_version)"),
 ("claims","id,lecturer_id","public.job_claims","job_id=(select id from private.correct_jobs) and status='confirmed'","select,update(id)"),
 ("runs","id,venue,archived_at","public.course_runs","id=(select course_run_id from private.correction_source)","select,update(venue)"),
 ("agreements","id,parent_contract_id,version,effective_from,expires_at,status,revoked_at","public.contracts","user_id in(select lecturer_id from private.correct_claims)","select"),
 ("teacher","user_id,role","public.user_roles","user_id in(select lecturer_id from private.correct_claims) and role in ('lecturer','senior_lecturer')","select"),
 ("other","starts_at,ends_at","public.assignment_sessions","lecturer_id in(select lecturer_id from private.correct_claims) and claim_id not in(select id from private.correct_claims) and released_at is null","select"),
 ("calendar","starts_at,ends_at","public.personal_events","user_id in(select lecturer_id from private.correct_claims)","select"),
 ("blocked","starts_at,ends_at","public.lecturer_availability","user_id in(select lecturer_id from private.correct_claims) and kind='unavailable'","select"),
 ("replacement","id","private.replacement_offers","original_claim_id in(select id from private.correct_claims) and status='open'","select"),
 ("slots","id,claim_id,lecturer_id,starts_at,ends_at,released_at","public.assignment_sessions","exists(select from private.correct_claims a where a.id=assignment_sessions.claim_id and a.lecturer_id=assignment_sessions.lecturer_id)","select,update(released_at),insert(claim_id,lecturer_id,starts_at,ends_at)"),
 ("changes","id,claim_id,requester_id,lecturer_id,reason,status,original,proposed,source_hash,manager_approved_by,manager_approved_at,staff_direct,version,applied_at,updated_at","private.assignment_change_requests","staff_direct and requester_id=auth.uid() and manager_approved_by=auth.uid() and lecturer_id<>auth.uid() and exists(select from private.correct_claims a where a.id=assignment_change_requests.claim_id and a.lecturer_id=assignment_change_requests.lecturer_id)","select,insert,update(status,version,applied_at,updated_at)"),
 ("amendments","id,claim_id,change_id,version,original,accepted,manager_id,lecturer_id,approval_mode","private.assignment_amendments","manager_id=auth.uid() and approval_mode='staff_correction' and exists(select from private.correct_changes d where d.id=assignment_amendments.change_id and d.claim_id=assignment_amendments.claim_id and d.lecturer_id=assignment_amendments.lecturer_id)","select,insert"),
 ("ledger","amendment_id,claim_id,organisation_id,currency,gross_amount,gross_total_amount,lecturer_net_amount,lecturer_net_total_amount,platform_amount,platform_total_amount,platform_percent","private.assignment_financial_amendments","amendment_id in(select id from private.correct_amendments) and claim_id in(select id from private.correct_claims)","insert"),
 ("outdated","session_id,amendment_id","private.assignment_session_supersessions","session_id in(select id from private.correct_slots)","select,insert"),
 ("events","change_id,actor_id,action,note,previous_version","private.assignment_change_events","actor_id=auth.uid() and action='apply_staff_direct' and change_id in(select id from private.correct_changes)","insert"),
 ("operations","actor_id,request_id,payload,result","private.assignment_change_operations","actor_id=auth.uid() and result in(select id from private.correct_changes)","insert"),
 ("readiness","course_run_id,meeting_url,version,confirmed_at,updated_at","private.course_readiness_settings","course_run_id in(select id from private.correct_runs)","select,insert(course_run_id,meeting_url,version),update(meeting_url,version,updated_at)"),
 ("ready_events","course_run_id,actor_id,action,details","private.course_readiness_events","actor_id=auth.uid() and course_run_id in(select id from private.correct_runs) and action='assignment_amendment'","insert"),
 ("managers","id","public.profiles","active and exists(select from public.user_roles u join public.role_permissions r on r.role=u.role where u.user_id=profiles.id and r.permission='jobs.manage')","select"),
 ("notify","user_id,kind,resource_id","public.notifications","kind='assignment_change' and resource_id in(select id from private.correct_changes) and (user_id=auth.uid() or user_id in(select id from private.correct_managers) or user_id in(select lecturer_id from private.correct_claims))","insert"),
 ("audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and ((action='job.staff_direct_edit' and resource_id in(select id from private.correct_jobs)) or (action='assignment.change.apply_direct_correction' and resource_id in(select id from private.correct_changes)))","insert"),
 ("courses","id,course_run_id,starts_at,ends_at","public.course_sessions","course_run_id in(select id from private.correct_runs)","select,insert(course_run_id,starts_at,ends_at),delete,update(id)"),
 ("retired","course_session_id,group_id,course_session,offer_sessions","private.shared_course_retired_sessions","course_session_id in(select id from private.correct_courses) and group_id in(select id from private.correct_changes)","insert"),
 ("enrolled","course_run_id","public.course_enrolments","course_run_id in(select id from private.correct_runs)","select"),
 ("completed","run_id","private.course_completion_records","run_id in(select id from private.correct_runs)","select"),
 ("roll","session_id","private.course_attendance","session_id in(select id from private.correct_courses)","select"),
 ("attendance","session_id","private.course_attendance_audit","session_id in(select id from private.correct_courses)","select"),
 ("evidence","session_id","private.course_attendance_evidence","session_id in(select id from private.correct_courses)","select"),
 ("overrides","course_session_id","private.training_session_delivery","course_session_id in(select id from private.correct_courses)","select"),
 ("delivery","session_id,latest_submission_id","private.delivery_records","session_id in(select id from private.correct_slots)","select"),
 ("timesheets","session_id","private.teaching_timesheets","session_id in(select id from private.correct_slots)","select"),
 ("logs","session_id","private.course_lesson_log_versions","session_id in(select id from private.correct_slots)","select"),
 ("offer_links","id,job_id,course_session_id","public.job_sessions","course_session_id in(select id from private.correct_courses)","select,update(id)")
 ])
}
pub(super) fn separate_writers(out: &mut impl Write, login: &str) -> io::Result<()> {
    writeln!(
        out,
        r#"select (case when exists(select from pg_trigger t where t.tgrelid='private.assignment_amendments'::regclass
 and t.tgname='capture_assignment_financial_amendment' and not t.tgisinternal and t.tgenabled='O'
 and t.tgfoid=to_regprocedure('private.capture_assignment_financial_amendment()')
 and (pg_get_triggerdef(t.oid)='CREATE TRIGGER capture_assignment_financial_amendment AFTER INSERT ON private.assignment_amendments FOR EACH ROW EXECUTE FUNCTION private.capture_assignment_financial_amendment()'
 or obj_description(t.oid,'pg_trigger')='Luminovia Rust correction v1'))
 then '{login}' else '' end)::regrole;
create or replace trigger capture_assignment_financial_amendment after insert on private.assignment_amendments for each row
 when (session_user<>'{login}'::name or current_setting('luminovia.financial_amendment',true) is distinct from 'rust-v1')
 execute function private.capture_assignment_financial_amendment();
comment on trigger capture_assignment_financial_amendment on private.assignment_amendments is 'Luminovia Rust correction v1';"#
    )
}
