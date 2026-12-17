//! Release operations bind an authorized claim. Existing access from course
//! enrolment and explicit chat membership is independent of that claim.
use super::{Projection, commands::Commands};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "decision_target",
        r#"select c.id,c.job_id,c.lecturer_id,c.status,c.lecturer_id=auth.uid() as own,
 exists(select from public.invoice_items x where x.claim_id=c.id) billed,
 exists(select from private.emergency_assignment_days e where e.source_claim_id=c.id) emergency
 from public.job_claims c where c.id=nullif(current_setting('luminovia.release_id',true),'')::uuid and (
 (current_setting('request.path',true) in ('/rpc/decide_company_lecturer','/rpc/release_company_rejection')
  and exists(select from private.reader_job_owners o join private.dashboard_memberships m using(organisation_id) where o.job_id=c.job_id))
 or (current_setting('request.path',true)='/rpc/resolve_company_invoice_rejection' and (select finance from private.analytics_actor)))"#,
    ),
    Projection::new(
        "decision_pending",
        r#"select c.id,c.job_id,j.title,p.display_name,d.decided_at
 from private.company_lecturer_decisions d join public.job_claims c on c.id=d.claim_id
 join public.jobs j on j.id=c.job_id join public.profiles p on p.id=c.lecturer_id
 where d.decision='review_required' and (select finance from private.analytics_actor)"#,
    ),
    Projection::new(
        "decision_invoices",
        r#"select x.claim_id,i.id,i.number,i.status,i.created_at,x.active,
 exists(select from public.payment_records p where p.invoice_id=i.id and p.voided_at is null) paid
 from public.invoice_items x join private.decision_pending d on d.id=x.claim_id join public.invoices i on i.id=x.invoice_id"#,
    ),
    Projection::new(
        "decision_sessions",
        r#"select s.starts_at from public.assignment_sessions s join private.decision_target t on t.id=s.claim_id
 where s.released_at is null"#,
    ),
    Projection::new(
        "release_claims_v2",
        r#"select c.id,c.job_id,c.lecturer_id,c.status,c.lecturer_id=a.id as own,j.title,j.course_run_id,
 exists(select from public.invoice_items i where i.claim_id=c.id) as invoiced,
 exists(select from private.emergency_assignment_days e where e.source_claim_id=c.id) as emergency
 from public.job_claims c join public.jobs j on j.id=c.job_id cross join private.market_actor a
 where a.manager or a.id=c.lecturer_id or c.id in(select id from private.decision_target) or (current_setting('request.path',true)='/rpc/claim_replacement' and a.teacher and exists(select from private.replacement_offers o
 where o.original_claim_id=c.id and o.status='open' and o.id=nullif(current_setting('luminovia.replacement_id',true),'')::uuid and (o.mode='open' or a.id=any(o.invited_user_ids)))) or (current_setting('request.path',true)='/rpc/respond_job_substitution' and
 exists(select from private.job_substitutions sub where sub.original_claim_id=c.id and sub.target_user_id=a.id
 and sub.id=nullif(current_setting('luminovia.substitution_id',true),'')::uuid and sub.status in ('pending','accepting')))"#,
    ),
    Projection::new(
        "release_session_times",
        "select c.id as claim_id,s.starts_at from public.assignment_sessions s join private.release_claims_v2 c on c.id=s.claim_id",
    ),
    Projection::new(
        "release_items_v2",
        r#"select w.id,w.claim_id,w.lecturer_id,w.reason,w.review_reason,w.status,w.created_at,w.resolved_at,
 c.job_id,c.title,c.status as claim_status,c.invoiced,c.own,c.emergency,p.display_name
 from private.assignment_withdrawals w join private.release_claims_v2 c on c.id=w.claim_id and c.lecturer_id=w.lecturer_id
 join public.profiles p on p.id=w.lecturer_id"#,
    ),
    Projection::new(
        "release_target",
        r#"select c.id,c.job_id,c.lecturer_id,c.course_run_id from private.release_claims_v2 c cross join private.market_actor a
 where c.id=nullif(current_setting('luminovia.release_id',true),'')::uuid and (
 c.id in(select id from private.decision_target) or (current_setting('request.path',true)='/rpc/claim_replacement' and a.teacher and exists(select from private.replacement_offers o
 where o.original_claim_id=c.id and o.status='open' and o.id=nullif(current_setting('luminovia.replacement_id',true),'')::uuid and (o.mode='open' or a.id=any(o.invited_user_ids)))) or (current_setting('request.path',true) in ('/rpc/request_replacement','/rpc/propose_job_substitution','/rpc/substitution_candidates') and (a.manager or (a.teacher and c.own)))
 or (current_setting('request.path',true)='/rpc/respond_job_substitution' and a.teacher and exists(select from private.job_substitutions sub
 where sub.original_claim_id=c.id and sub.target_user_id=a.id and sub.id=nullif(current_setting('luminovia.substitution_id',true),'')::uuid and sub.status in ('pending','accepting')))
 or (current_setting('request.path',true) in ('/rpc/request_assignment_withdrawal','/rpc/report_assignment_sick_day') and c.own and a.teacher)
 or (current_setting('request.path',true)='/rpc/cancel_job_assignment' and (a.manager or (a.teacher and c.own)))
 or (a.manager and current_setting('request.path',true) in ('/rpc/review_assignment_withdrawal','/rpc/replace_job_lecturer','/rpc/assignment_change_action')))"#,
    ),
    Projection::new(
        "release_facts",
        r#"select c.id,
 exists(select from public.jobs j join public.job_claims a on j.id=a.job_id where j.course_run_id=c.course_run_id and a.lecturer_id=c.lecturer_id and a.status='confirmed') as teaches,
 exists(select from public.course_enrolments e where e.course_run_id=c.course_run_id and e.user_id=c.lecturer_id and e.status in ('enrolled','completed')) as enrolled,
 exists(select from public.jobs j where j.course_run_id=c.course_run_id and j.status='draft' and j.id<>c.job_id) as other_draft
 from private.release_target c"#,
    ),
    Projection::new(
        "release_managers",
        r#"select p.id from public.profiles p where p.active and exists(select from private.release_target)
 and exists(select from public.user_roles u join public.role_permissions r on r.role=u.role where u.user_id=p.id and r.permission='jobs.manage')"#,
    ),
    Projection::new(
        "release_successors",
        r#"select r.id as room_id,c.lecturer_id,c.created_at,c.id from private.release_target a
 join public.chat_rooms r on r.job_id=a.job_id and r.kind='lecturer_course'
 join public.chat_members m on m.room_id=r.id and m.removed_at is null
 join public.job_claims c on c.job_id=a.job_id and c.lecturer_id=m.user_id and c.status='confirmed'
 join public.profiles p on p.id=m.user_id and p.active
 where exists(select from public.user_roles u where u.user_id=p.id and u.role in ('admin','owner','management','senior_lecturer','lecturer'))"#,
    ),
    Projection::new(
        "handover_claims",
        r#"select c.id,c.job_id,c.lecturer_id,c.status,c.invoiced,c.emergency,j.status job_status,
 exists(select from private.accounting_customer_items x where x.claim_id=c.id) billed,
 exists(select from public.job_claims other where other.job_id=c.job_id and other.status='confirmed' and other.id<>c.id) occupied,
 exists(select from private.training_block_imports b where b.job_id=c.job_id) block,
 exists(select from private.reader_grants where permission='courses.manage') as courses,
 exists(select from private.reader_roles where role in ('admin','management')) as staff
 from private.release_claims_v2 c join public.jobs j on j.id=c.job_id where (select manager from private.market_actor)"#,
    ),
    Projection::new(
        "handover_sessions",
        r#"select c.id,c.job_id,s.starts_at,s.ends_at,s.released_at
 from private.handover_claims c join public.assignment_sessions s on s.claim_id=c.id"#,
    ),
    Projection::new(
        "handover_blocks",
        r#"select job_id,provisional,authorized_publication from private.training_block_imports
 where (select manager from private.market_actor)"#,
    ),
    Projection::new(
        "handover_training_ends",
        r#"select b.job_id,q.lecturer_id,q.state,
 exists(select from private.training_block_responses r where r.job_id=b.job_id and r.lecturer_id=q.lecturer_id and r.response='reserved') reserved,
 s.ends_at
 from private.training_block_imports b join private.training_module_qualifications q on q.organisation_id=b.organisation_id
 and q.module_key=b.module_key
 left join lateral (
 select x.ends_at from private.training_block_imports other
 join public.job_claims c on c.job_id=other.job_id and c.lecturer_id=q.lecturer_id and c.status='confirmed'
 join public.assignment_sessions x on x.claim_id=c.id and x.released_at is null
 where other.job_id<>b.job_id and other.organisation_id=b.organisation_id and other.module_key=b.module_key
 ) s on true
 where (select manager from private.market_actor)"#,
    ),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("decision_write_","exists(select from private.decision_target)",&[
 ("profiles","id","public.profiles","id=auth.uid() and active","select,update(id)"),
 ("items","claim_id,decision,decided_by,decided_at","private.company_lecturer_decisions","claim_id in(select id from private.decision_target)","select,insert(claim_id,decision,decided_by),update(decision,decided_by,decided_at)"),
 ("rejections","claim_id,rejection_released_at,rejection_released_by","private.company_lecturer_decisions","current_setting('request.path',true)='/rpc/release_company_rejection' and decision='rejected' and claim_id in(select c.id from public.job_claims c join private.decision_target d on d.job_id=c.job_id and d.lecturer_id=c.lecturer_id)","select,update(rejection_released_at,rejection_released_by)"),
 ("invoices","id","public.invoices","current_setting('request.path',true)='/rpc/resolve_company_invoice_rejection' and id in(select i.id from private.decision_invoices i join private.decision_target d on d.id=i.claim_id)","select,update(id)"),
 ("reviews","claim_id,reviewer_id,note","private.company_rejection_finance_resolutions","current_setting('request.path',true)='/rpc/resolve_company_invoice_rejection' and claim_id in(select id from private.decision_target)","select(claim_id),insert"),
 ("actions","actor_id,request_id,payload,result","private.job_lifecycle_requests","actor_id=auth.uid() and result in(select id from private.decision_target)","insert"),
 ("audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and resource_id in(select id from private.decision_target) and action in ('company.lecturer_rejection_released','company.lecturer_rejection_finance_review','company.lecturer_accepted','company.lecturer_rejected','company.rejection_finance_resolved')","insert")
 ])?;
    c.install("handover_write_","(select manager from private.market_actor) and current_setting('request.path',true)='/rpc/replace_job_lecturer'",&[
 ("blocks","job_id,authorized_publication","private.training_block_imports","job_id=(select job_id from private.release_target)","select,update(authorized_publication)"),
 ("approvals","job_id,lecturer_id,request_id,approved_by,reason","private.training_block_assignment_approvals","job_id=(select job_id from private.release_target) and lecturer_id=(select teacher from private.allocation_scope) and approved_by=auth.uid()","insert")
 ])?;
    c.install(
        "release_write_",
        "exists(select from private.market_actor where teacher or manager)",
        &[
            (
                "commands",
                "actor_id,request_id,payload,withdrawal_id",
                "private.assignment_withdrawal_commands",
                "actor_id=auth.uid()",
                "select,insert",
            ),
            (
                "actions",
                "actor_id,request_id,payload,result",
                "private.job_lifecycle_requests",
                "actor_id=auth.uid()",
                "select,insert",
            ),
        ],
    )?;
    // The writer can retire only withdrawals with a matching lecturer.
    // Leave the original hook active on any inconsistent historical row.
    use sea_query::{Expr, ExprTrait, Query};
    let pending = |table: &'static str, key: &'static str| {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", table), "pending")
                .and_where(Expr::col(("pending", key)).equals(("t", "id")))
                .and_where(Expr::col(("pending", "status")).eq("pending"))
                .take(),
        )
    };
    let retired = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "release_target"), "t")
        .and_where(pending("assignment_withdrawals", "claim_id").not())
        .and_where(pending("job_substitutions", "original_claim_id").not())
        .take();
    c.guard("release_retired", Expr::exists(retired))?;
    c.install("release_write_","exists(select from private.release_target)",&[
 ("claims","id,status","public.job_claims","id=(select id from private.release_target)","select,update(status)"),
 ("jobs","id,status,capacity,lifecycle_version,claim_deadline","public.jobs","id=(select job_id from private.release_target)","select,update(capacity,status,lifecycle_version,claim_deadline)"),
 ("slots","claim_id,released_at","public.assignment_sessions","claim_id=(select id from private.release_target)","select,update(released_at)"),
 ("events","claim_id,actor_id,event_type","public.claim_events","actor_id=auth.uid() and claim_id=(select id from private.release_target) and event_type in ('cancelled','substituted_out','emergency_day_released')","insert"),
 ("items","id,claim_id,lecturer_id,status,reason,review_reason,reviewed_by,resolved_at","private.assignment_withdrawals","claim_id=(select id from private.release_target) and lecturer_id=(select lecturer_id from private.release_target)","select,insert(claim_id,lecturer_id,status,reason,resolved_at),update(status,review_reason,reviewed_by,resolved_at)"),
 ("audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and action in ('claim.cancelled','assignment.emergency_day_released','assignment.withdrawal_pending','assignment.withdrawal_approved','assignment.withdrawal_rejected','assignment.withdrawal_withdrawn','job.reopened_after_assignment_release','assignment.lecturer_replaced')","insert"),
 ("notices","user_id,kind,resource_id,read_at,created_at,id","public.notifications","(kind='job_reopened' and resource_id=(select job_id from private.release_target)) or (kind='claim_cancelled' and resource_id=(select id from private.release_target)) or (kind in ('assignment_withdrawal_requested','assignment_withdrawal_withdrawn','assignment_withdrawal_approved','assignment_withdrawal_rejected') and resource_id in (select id from private.release_write_items))","select,insert(user_id,kind,resource_id),update(read_at,created_at)"),
 ("runs","id","public.course_runs","id=(select course_run_id from private.release_target)","select,update(id)"),
 ("rooms","id,owner_id,kind","public.chat_rooms","(job_id=(select job_id from private.release_target) and kind='lecturer_course') or (course_run_id=(select course_run_id from private.release_target) and kind='participant_course')","select,update(owner_id)"),
 ("members","room_id,user_id,removed_at","public.chat_members","room_id in (select id from private.release_write_rooms) and user_id=(select lecturer_id from private.release_target)","select,update(removed_at)"),
 ("origins","room_id,user_id,assignment,manual,unknown","private.participant_chat_origins","room_id in (select id from private.release_write_rooms) and user_id=(select lecturer_id from private.release_target)","select,update(assignment)"),
 ])
}
