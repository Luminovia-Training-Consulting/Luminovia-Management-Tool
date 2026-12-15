use super::{Projection, commands::Commands};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "appeal_policy",
        r#"select mode,lead_hours,revision from private.assignment_customer_policy where (select manager from private.market_actor)"#,
    ),
    Projection::new(
        "appeal_history",
        r#"select a.claim_id,c.job_id,c.title,p.display_name,e.details->>'reason' removal_reason,a.reason,a.created_at,a.decision,a.decision_reason
 from private.assignment_removal_appeals a join private.release_claims_v2 c on c.id=a.claim_id
 join public.profiles p on p.id=c.lecturer_id left join public.audit_events e on e.id=a.removal_event_id
 where (select manager from private.market_actor)"#,
    ),
    Projection::new(
        "appeal_subject",
        r#"select c.id,c.lecturer_id,c.own from private.release_claims_v2 c cross join private.market_actor a
 where c.id=nullif(current_setting('luminovia.appeal_id',true),'')::uuid and (
 (current_setting('request.path',true)='/rpc/submit_assignment_removal_appeal' and a.teacher and c.own and c.status='cancelled')
 or (current_setting('request.path',true)='/rpc/review_assignment_removal_appeal' and a.manager and not c.own))"#,
    ),
    Projection::new(
        "appeal_managers",
        r#"select p.id from public.profiles p where p.active and p.id<>auth.uid() and exists(select from private.appeal_subject where own)
 and exists(select from public.user_roles u join public.role_permissions r on r.role=u.role where u.user_id=p.id and r.permission='jobs.manage')"#,
    ),
    Projection::new(
        "appeal_events",
        r#"select e.id,e.actor_id,e.details->>'reason' reason,e.created_at from public.audit_events e join private.appeal_subject s on s.id=e.resource_id
 where e.action='claim.cancelled' and s.own"#,
    ),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("appeal_write_","current_setting('request.path',true)='/rpc/save_assignment_customer_settings' and (select manager from private.market_actor)",&[
 ("policy","mode,lead_hours,revision","private.assignment_customer_policy","true","select,update(mode,lead_hours,revision)")
 ])?;
    c.install("appeal_write_","exists(select from private.appeal_subject)",&[
 ("claims","id,lecturer_id","public.job_claims","id in(select id from private.appeal_subject)","select,update(id)"),
 ("own","claim_id,removal_event_id,reason","private.assignment_removal_appeals","claim_id in(select id from private.appeal_subject where own)","select,insert"),
 ("review","claim_id,decision,decision_reason,reviewed_by,reviewed_at","private.assignment_removal_appeals","claim_id in(select id from private.appeal_subject where not own)","select,update(decision,decision_reason,reviewed_by,reviewed_at)"),
 ("notifications","user_id,kind,resource_id,created_at,read_at,id","public.notifications","resource_id in(select id from private.appeal_subject) and ((kind='course_assignment_removal_appeal' and user_id in(select id from private.appeal_managers)) or (kind='claim_cancelled' and user_id in(select lecturer_id from private.appeal_subject where not own)))","select,insert(user_id,kind,resource_id),update(created_at,read_at)"),
 ("audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and resource_id in(select id from private.appeal_subject where not own) and action='assignment.removal_appeal_reviewed'","insert")
 ])
}
