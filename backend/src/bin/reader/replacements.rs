//! Scope each marketplace operation to the signed-in actor, original
//! assignment and offer. Prices and schedule decisions live in Rust.
use super::{Projection, commands::Commands};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "swap_assignments_v2",
        r#"select c.id,c.job_id,c.title,c.own,p.display_name
 from private.release_claims_v2 c join public.profiles p on p.id=c.lecturer_id
 where c.status='confirmed' and not c.invoiced and not c.emergency and
 not exists(select from private.replacement_offers o where o.original_claim_id=c.id and o.status='open')"#,
    ),
    Projection::new(
        "swap_job_times",
        "select s.job_id,s.starts_at from public.job_sessions s where exists(select from private.swap_assignments_v2 a where a.job_id=s.job_id)",
    ),
    Projection::new(
        "swap_board",
        r#"select n.*,o.created_at,o.emergency urgent,o.version,o.mode,o.reason,c.lecturer_id=auth.uid() as own,
 j.id job_id,j.time_zone,j.terms,j.terms_version,j.rate_unit,j.delivery_type,j.amount,j.total_amount,j.currency,
 f.pricing_mode,f.gross_amount,f.gross_total_amount,f.platform_percent_override,f.platform_share_fixed_total,
 f.platform_share_per_teaching_day,f.regular_percent,f.senior_percent,f.training_components,j.capacity
 from private.notice_replacements n join private.replacement_offers o on o.id=n.id
 join public.job_claims c on c.id=o.original_claim_id join public.jobs j on j.id=c.job_id
 left join private.job_commission_offers f on f.job_id=j.id
 where current_setting('request.path',true) in ('/rpc/replacement_marketplace','/rpc/claim_replacement')"#,
    ),
    Projection::new(
        "swap_times",
        r#"select a.id offer_id,t.id,t.starts_at,t.ends_at,d.defaults->>'mode' as mode,d.overrides_enabled,ov.config->>'mode' as override_mode
 from private.swap_board a join public.job_sessions t on t.job_id=a.job_id join public.jobs j on j.id=t.job_id
 left join private.training_course_delivery d on d.course_run_id=j.course_run_id
 left join private.training_session_delivery ov on ov.course_session_id=t.course_session_id"#,
    ),
    Projection::new(
        "swap_parties",
        r#"select o.id,c.job_id,o.original_claim_id,o.requested_by,c.lecturer_id,
 a.manager or (a.teacher and c.lecturer_id=a.id) as can_manage,
 exists(select from public.profiles p join public.user_roles u on u.user_id=p.id join public.role_permissions rp on rp.role=u.role
 where p.id=o.requested_by and p.active and rp.permission='jobs.manage') proposer_can_manage
 from private.replacement_offers o join public.job_claims c on c.id=o.original_claim_id cross join private.market_actor a
 where a.manager or c.lecturer_id=a.id or (a.teacher and (o.mode='open' or a.id=any(o.invited_user_ids))
 and current_setting('request.path',true)='/rpc/claim_replacement')"#,
    ),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("swap_write_","exists(select from private.market_actor) and current_setting('request.path',true) in ('/rpc/request_replacement','/rpc/claim_replacement','/rpc/cancel_replacement')",&[
 ("people","id,active","public.profiles","id=auth.uid()","select,update(id)"),
 ("receipts","actor_id,request_id,payload,result","private.replacement_requests","actor_id=auth.uid()","select,insert"),
 ("own","id,status","public.job_claims","lecturer_id=auth.uid()","select"),
 ("offers","id,original_claim_id,status,version,replacement_claim_id,completed_at","private.replacement_offers","id in (select id from private.swap_parties)","select,update(status,version,replacement_claim_id,completed_at)"),
 ("new","id,original_claim_id,requested_by,reason,mode,invited_user_ids,emergency,job_version","private.replacement_offers","requested_by=auth.uid() and original_claim_id=(select id from private.release_target) and current_setting('request.path',true)='/rpc/request_replacement'","insert,select(id)"),
 ("notices","user_id,kind,resource_id,id,created_at","public.notifications","exists(select from private.swap_parties s where s.id=notifications.resource_id and ((notifications.kind='replacement_available' and s.can_manage) or (notifications.kind='replacement_completed' and s.lecturer_id=notifications.user_id)))","select,insert(user_id,kind,resource_id)"),
 ("events","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and action in ('replacement.opened','replacement.cancelled','replacement.completed') and resource_id in (select id from private.swap_parties)","insert")
 ])
}
