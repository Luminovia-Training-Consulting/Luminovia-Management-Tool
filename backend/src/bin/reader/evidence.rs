//! Attendance evidence. Only a confirmed submission is visible to an
//! organisation. Draft notes and invoice identifiers are protected separately.
use super::Projection;
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "evidence_actor",
        r#"select a.id,a.finance,a.personal teacher,
 exists(select from private.reader_roles where role='client') client,
 a.finance or exists(select from private.reader_grants where permission='courses.manage') manager
 from private.analytics_actor a"#,
    ),
    Projection::new(
        "evidence_sessions",
        r#"select s.id,c.id claim_id,c.job_id,j.course_run_id,j.title,p.display_name,s.starts_at,s.ends_at,j.time_zone,
 d.status,d.version,d.latest_submission_id,c.lecturer_id=a.id own,a.manager,a.teacher,m.organisation_id is not null member,
 c.status claim_status,s.released_at,case when c.lecturer_id=a.id then d.draft end draft,
 c.lecturer_id
 from public.assignment_sessions s join public.job_claims c on c.id=s.claim_id join public.jobs j on j.id=c.job_id
 join public.profiles p on p.id=c.lecturer_id join private.delivery_records d on d.session_id=s.id cross join private.evidence_actor a
 left join public.course_runs run on run.id=j.course_run_id left join private.dashboard_memberships m on m.organisation_id=run.organisation_id
 where c.lecturer_id=a.id or a.manager or (m.organisation_id is not null and d.status='confirmed')"#,
    ),
    Projection::new(
        "evidence_invoice_items",
        r#"select x.claim_id,x.invoice_id id,x.interim,i.created_at
 from public.invoice_items x join public.invoices i on i.id=x.invoice_id
 cross join private.evidence_actor a
 where x.active and exists(select from private.evidence_sessions r
 where r.claim_id=x.claim_id and (a.finance or r.own))"#,
    ),
    Projection::new(
        "evidence_submissions",
        r#"select v.id,v.session_id,v.revision,v.outcome,v.actual_start,v.actual_end,v.time_zone,v.scheduled_start,v.scheduled_end,v.created_at,
 case when r.own or r.manager then v.notes end notes,case when r.own or r.manager then v.correction_reason end correction_reason
 from private.delivery_submissions v join private.evidence_sessions r on r.id=v.session_id where r.own or r.manager or r.latest_submission_id=v.id"#,
    ),
    Projection::new(
        "evidence_events",
        r#"select e.id,e.session_id,e.submission_id,e.action,e.created_at,case when r.own or r.manager then e.note end note
 from private.delivery_events e join private.evidence_sessions r on r.id=e.session_id
 where r.own or r.manager or e.action in ('confirmed','customer_confirmed')"#,
    ),
    Projection::new(
        "evidence_reviewers",
        r#"select distinct p.id from public.profiles p join public.user_roles u on u.user_id=p.id
 join public.role_permissions rp on rp.role=u.role where p.active and p.id<>auth.uid() and rp.permission in ('courses.manage','finance.manage')
 and current_setting('request.path',true)='/rpc/submit_delivery' and exists(select from private.evidence_sessions r where r.own and r.teacher and r.id::text=current_setting('luminovia.evidence_id',true))"#,
    ),
];
pub(super) fn commands(
    c: &mut super::commands::Commands<'_, impl std::io::Write>,
) -> std::io::Result<()> {
    c.install("evidence_write_","current_setting('request.path',true) in ('/rpc/save_delivery_draft','/rpc/submit_delivery','/rpc/review_delivery','/rpc/confirm_customer_delivery') and exists(select from private.evidence_sessions r where r.id::text=current_setting('luminovia.evidence_id',true))",&[
 ("actor","id,active","public.profiles","id=auth.uid() and active","select,update(id)"),
 ("claim","id","public.job_claims","id in(select r.claim_id from private.evidence_sessions r where r.id::text=current_setting('luminovia.evidence_id',true))","select,update(id)"),
 ("slot","id","public.assignment_sessions","id::text=current_setting('luminovia.evidence_id',true)","select,update(id)"),
 ("record","session_id,status,version,draft,latest_submission_id,updated_at","private.delivery_records","session_id::text=current_setting('luminovia.evidence_id',true)","select,update(status,version,draft,latest_submission_id,updated_at)"),
 ("ops","actor_id,request_id,payload,result","private.delivery_operations","actor_id=auth.uid() and payload->>'session_id'=current_setting('luminovia.evidence_id',true)","select,insert"),
 ("sub","id,session_id,revision,lecturer_id,outcome,actual_start,actual_end,time_zone,notes,correction_reason,scheduled_start,scheduled_end","private.delivery_submissions","session_id::text=current_setting('luminovia.evidence_id',true) and lecturer_id=auth.uid()","select,insert(session_id,revision,lecturer_id,outcome,actual_start,actual_end,time_zone,notes,correction_reason,scheduled_start,scheduled_end)"),
 ("event","id,session_id,submission_id,actor_id,action,note","private.delivery_events","session_id::text=current_setting('luminovia.evidence_id',true) and actor_id=auth.uid()","select,insert(session_id,submission_id,actor_id,action,note)"),
 ("notify","user_id,kind,resource_id","public.notifications","resource_id in(select id from private.evidence_write_event) and kind in ('delivery_confirmed','delivery_disputed','delivery_customer_confirmed','delivery_correction_requested','delivery_submitted') and (user_id in(select id from private.evidence_reviewers) or user_id in(select lecturer_id from private.evidence_sessions where id::text=current_setting('luminovia.evidence_id',true)))","insert"),
 ("audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and action in ('delivery.submit','delivery.confirm','delivery.customer_confirm','delivery.dispute','delivery.request_correction') and resource_id::text=current_setting('luminovia.evidence_id',true)","insert")
 ])
}
