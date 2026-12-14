//! Single-job visibility, customer release and company membership are
//! independent. Assignment history is restricted again per lecturer.
use super::{Projection, commands::Commands};
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "dispatch_scope",
        r#"select j.id,j.status,j.lifecycle_version,j.capacity,j.capacity_basis,j.course_run_id,r.organisation_id,
 r.archived_at is not null as archived,o.id is not null as active,
 a.manager,a.teacher,
 exists(select from private.reader_grants where permission='courses.manage') as courses,
 exists(select from private.reader_grants where permission='finance.gross.read') as gross,
 v.id is not null as visible,m.job_id is not null as company,
 exists(select from private.reader_customer_jobs x where x.id=j.id) as released,
 exists(select from public.job_claims c where c.job_id=j.id and c.lecturer_id=a.id and c.status='confirmed') as assigned
 from public.jobs j cross join private.market_actor a
 left join private.reader_visible_jobs v on v.id=j.id
 left join (select x.job_id from private.reader_job_owners x join private.dashboard_memberships d using(organisation_id)) m on m.job_id=j.id
 left join public.course_runs r on r.id=j.course_run_id
 left join public.organisations o on o.id=r.organisation_id and o.archived_at is null
 where v.id is not null or m.job_id is not null"#,
    ),
    Projection::new(
        "dispatch_prices",
        r#"select j.id,j.total_amount,o.pricing_mode,o.gross_total_amount,o.job_id is not null commissioned
 from public.jobs j join private.dispatch_scope a on a.id=j.id and a.visible
 left join private.job_commission_offers o on o.job_id=j.id"#,
    ),
    Projection::new(
        "dispatch_references",
        r#"select b.job_id,b.version,b.contact_visibility
 from private.job_briefings b join private.dispatch_scope a on a.id=b.job_id where a.visible"#,
    ),
    Projection::new(
        "dispatch_brief",
        r#"select b.job_id,b.reference_url,b.reference_label,b.reference_description,b.contact_name,b.contact_email,b.contact_phone,b.contact_description
 from private.job_briefings b join private.dispatch_scope a on a.id=b.job_id where a.visible and a.released"#,
    ),
    Projection::new(
        "dispatch_attached",
        r#"select d.job_id,d.class_id,d.class_name,d.meeting_url
 from private.job_dispatch d join private.dispatch_scope a on a.id=d.job_id and a.organisation_id=d.organisation_id
 where a.manager or a.company or (a.teacher and a.assigned and a.released)"#,
    ),
    Projection::new(
        "dispatch_companies",
        r#"select o.id from public.organisations o cross join private.market_actor a
 where o.archived_at is null and (a.manager or exists(select from private.dashboard_memberships m where m.organisation_id=o.id))"#,
    ),
    Projection::new(
        "dispatch_contacts",
        r#"select c.organisation_id,c.id,c.name,c.email,c.phone,c.created_at,
 d.organisation_id is not null as configured,d.contact_id as default_id
 from public.organisation_contacts c join public.organisations o on o.id=c.organisation_id and o.archived_at is null
 left join private.company_dispatch_settings d on d.organisation_id=c.organisation_id
 where c.archived_at is null and (exists(select from private.dispatch_companies a where a.id=c.organisation_id)
 or exists(select from private.dispatch_scope a where a.organisation_id=c.organisation_id and a.teacher and a.assigned and a.released and not a.archived))"#,
    ),
    Projection::new(
        "dispatch_course_contact",
        r#"select a.id,w.contact_id from private.dispatch_scope a join private.course_workspace_settings w on w.run_id=a.course_run_id
 where not a.archived and (a.manager or a.company or (a.teacher and a.assigned and a.released))"#,
    ),
    Projection::new(
        "dispatch_classes",
        r#"select c.id,c.organisation_id,c.name,c.meeting_url from private.course_classes c
 join private.dispatch_companies x on x.id=c.organisation_id where exists(select from private.reader_installation where enabled)"#,
    ),
    Projection::new(
        "dispatch_bookings",
        r#"select c.id,c.job_id,c.status,c.lecturer_id,c.created_at,p.display_name,
 exists(select from public.invoice_items i where i.claim_id=c.id) invoiced
 from public.job_claims c join public.profiles p on p.id=c.lecturer_id join private.dispatch_scope a on a.id=c.job_id
 where a.manager or c.lecturer_id=auth.uid()"#,
    ),
    Projection::new(
        "dispatch_capacity",
        r#"select c.id,c.job_id from public.job_claims c join private.dispatch_scope a on a.id=c.job_id where c.status='confirmed'"#,
    ),
    Projection::new(
        "dispatch_sessions",
        r#"select c.job_id,s.claim_id,s.starts_at,s.ends_at,s.released_at from public.assignment_sessions s join private.dispatch_bookings c on c.id=s.claim_id"#,
    ),
    Projection::new(
        "dispatch_events",
        r#"select c.job_id,e.claim_id,e.event_type,e.created_at,e.id,a.details->>'reason' reason from public.claim_events e join private.dispatch_bookings c on c.id=e.claim_id
 left join public.audit_events a on a.resource_id=c.id and a.action='claim.cancelled' and e.event_type='cancelled'"#,
    ),
    Projection::new(
        "dispatch_dependencies",
        r#"select a.id,r.published,t.owner_organisation_id is not null owned,
 exists(select from private.client_course_requests q where q.job_id=a.id) requested,
 exists(select from public.jobs j where j.course_run_id=r.id and j.id<>a.id) sibling,
 exists(select from public.course_enrolments e where e.course_run_id=r.id) enrolled,
 exists(select from public.chat_rooms x where x.course_run_id=r.id or x.job_id=a.id) rooms,
 exists(select from private.course_class_assignments x where x.course_id=r.id) classes,
 exists(select from private.course_workspace_settings x where x.run_id=r.id and x.contact_id is not null) contact,
 exists(select from private.course_resources x where x.run_id=r.id and x.removed_at is null) resources,
 exists(select from private.course_readiness_settings x where x.course_run_id=r.id and x.meeting_url<>'') meeting
 from private.dispatch_scope a left join public.course_runs r on r.id=a.course_run_id
 left join public.course_templates t on t.id=r.template_id where a.manager"#,
    ),
    Projection::new(
        "dispatch_job_times",
        r#"select s.job_id,s.course_session_id,s.starts_at,s.ends_at from public.job_sessions s join private.dispatch_scope a on a.id=s.job_id and a.manager"#,
    ),
    Projection::new(
        "dispatch_course_times",
        r#"select a.id as job_id,s.id,s.starts_at,s.ends_at,
 exists(select from private.course_attendance t where t.session_id=s.id) attendance,
 exists(select from private.course_attendance_audit t where t.session_id=s.id) reviewed,
 exists(select from private.course_attendance_evidence t where t.session_id=s.id) evidence
 from public.course_sessions s join private.dispatch_scope a on a.course_run_id=s.course_run_id and a.manager"#,
    ),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install("dispatch_write_","exists(select from private.market_actor)",&[
 ("jobs","id,lifecycle_version,status,capacity","public.jobs","id in (select id from private.dispatch_scope where manager or company)","select,update(capacity,lifecycle_version)"),
 ("classes","id,organisation_id,name,meeting_url","private.course_classes","organisation_id in (select id from private.dispatch_companies)","select,update(id)"),
 ("details","job_id,organisation_id,class_id,class_name,meeting_url,contact","private.job_dispatch","job_id in (select id from private.dispatch_scope where manager or company)","select,insert,update(organisation_id,class_id,class_name,meeting_url,contact)"),
 ("audit","actor_id,action,resource_id,details","public.audit_events","actor_id=auth.uid() and action in ('job.dispatch_saved','job.briefing.saved') and resource_id in (select id from private.dispatch_scope where manager or company)","insert")
 ])?;
    c.install("dispatch_write_","(select manager from private.market_actor)",&[
 ("brief","job_id,reference_url,reference_label,reference_description,contact_name,contact_email,contact_phone,contact_description,contact_visibility,version,updated_by,updated_at","private.job_briefings","true","select,insert,update(reference_url,reference_label,reference_description,contact_name,contact_email,contact_phone,contact_description,contact_visibility,version,updated_by,updated_at)"),
 ("requests","actor_id,request_id,job_id,expected_version,request_payload,saved_version","private.job_briefing_requests","actor_id=auth.uid()","select,insert")
 ])
}
