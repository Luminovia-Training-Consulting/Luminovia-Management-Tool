//! Invoice review cases. Read only the actor's claims or cases within the
//! finance role. Keep submitted evidence separate from corrected schedules.
use super::{
    Projection,
    commands::{Commands, Definition},
};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "case_actor",
        r#"select a.id,a.lecturer,a.finance from private.commercial_scope a
        join private.reader_installation i on i.edition='internal' where a.lecturer or a.finance"#,
    ),
    Projection::new(
        "case_claims",
        r#"select c.id,c.job_id,j.title,c.lecturer_id,p.display_name,c.status,c.created_at,c.total_amount,c.currency,
        c.lecturer_id=auth.uid() as mine,j.company_internal,
        exists(select from public.invoice_items it where it.claim_id=c.id and it.active) as invoiced
        from public.job_claims c join public.jobs j on j.id=c.job_id join public.profiles p on p.id=c.lecturer_id
        cross join private.case_actor a where a.finance or (a.lecturer and a.id=c.lecturer_id)"#,
    ),
    Projection::new(
        "case_sessions",
        r#"select c.id as claim_id,s.id,s.starts_at,s.ends_at,s.released_at,
        exists(select from private.assignment_session_supersessions x where x.session_id=s.id) as superseded
        from private.case_claims c join public.assignment_sessions s on s.claim_id=c.id"#,
    ),
    Projection::new(
        "case_schedule",
        r#"select s.id,s.job_id from public.job_sessions s
        where exists(select from private.case_claims c where c.job_id=s.job_id)"#,
    ),
    Projection::new(
        "case_requests",
        r#"select r.id,r.claim_id,r.reason,r.status,r.requested_at,r.resolution_note,
        r.requested_by=auth.uid() as mine,exists(select from private.invoice_exception_approvals b
          where b.request_id=r.id and b.revoked_at is null and not exists(select from public.invoice_items i
             where i.claim_id=b.claim_id and i.active)) as outstanding
        from private.invoice_review_requests r cross join private.case_actor a where a.finance or (a.lecturer and r.requested_by=a.id)"#,
    ),
];
pub(super) fn commands(access: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let defs:&[Definition]=&[
        ("submit","id,claim_id,requested_by,request_id,reason,status","private.invoice_review_requests",
         "requested_by=auth.uid() and (select lecturer from private.case_actor) and exists(select from private.case_claims c where c.id=claim_id and c.mine)",
         "select,insert(claim_id,requested_by,request_id,reason)"),
        ("resolve","id,claim_id,reason,status,resolved_by,resolved_at,resolution_note","private.invoice_review_requests",
         "(select finance from private.case_actor)","select,update(status,resolved_by,resolved_at,resolution_note)"),
        ("audit","actor_id,action,resource_id,details","public.audit_events",
         "actor_id=auth.uid() and ((action='invoice.review_requested' and exists(select from private.case_submit r where r.id=resource_id))
            or (action='invoice.review_resolved' and exists(select from private.case_resolve r where r.id=resource_id and r.resolved_by=auth.uid())))",
         "insert"),
    ];
    access.install("case_", "exists(select from private.case_actor)", defs)
}
