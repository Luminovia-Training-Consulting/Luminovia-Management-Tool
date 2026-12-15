use super::Projection;
use std::io::{self, Write};
// Website intake is optional on installations that only host the Academy.
pub(super) fn install(out: &mut impl Write, login: &str, writer: Option<&str>) -> io::Result<()> {
    writeln!(
        out,
        r"select to_regclass('private.website_enquiries') is not null as website_relation \gset
\if :website_relation"
    )?;
    for view in PROJECTIONS {
        view.emit(out, login)?;
    }
    let mut access = super::commands::Commands::new(out, writer);
    access.install("intake_write_","current_setting('request.path',true) in ('/rpc/manage_enquiry','/rpc/course_creator_draft_action') and (select companies from private.catalogue_actor)", &[
 ("rows","id,payload,status,version,responsible_id,organisation_id,course_run_id,updated_at","private.website_enquiries","id::text=current_setting('luminovia.enquiry_id',true)","select,update(status,version,responsible_id,organisation_id,course_run_id,updated_at)"),
 ("receipts","actor_id,request_id,signature,enquiry_id","private.website_enquiry_requests","actor_id=auth.uid()","select,insert"),
 ("events","actor_id,enquiry_id,action,reason","private.website_enquiry_events","actor_id=auth.uid() and enquiry_id::text=current_setting('luminovia.enquiry_id',true)","insert"),
 ("audit","actor_id,resource_id,action","public.audit_events","actor_id=auth.uid() and action like 'enquiry.%'","insert"),
 ("jobs","id,course_run_id","public.jobs","course_run_id in(select course_run_id from private.intake_write_rows) and (select courses from private.catalogue_actor)","select,update(id)"),
 ("courses","id","public.course_runs","id in(select course_run_id from private.intake_write_rows) and (select courses from private.catalogue_actor)","select,update(id)"),
 ("clients","id","public.organisations","archived_at is null","select,update(id)"),
 ("templates","id","public.course_templates","archived_at is null and (select courses from private.catalogue_actor)","select,update(id)")
 ])?;
    writeln!(out, r"\endif")
}
const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "intake_staff",
        r#"select p.id,p.display_name label from public.profiles p where p.active and (select companies from private.catalogue_actor)
 and exists(select from public.user_roles u join public.role_permissions r on r.role=u.role where u.user_id=p.id and r.permission='organisations.manage')"#,
    ),
    Projection::new(
        "intake_clients",
        r#"select id,name label from public.organisations where archived_at is null and (select companies from private.catalogue_actor)"#,
    ),
    Projection::new(
        "intake_templates",
        r#"select id,title label from public.course_templates where archived_at is null and (select companies and courses from private.catalogue_actor)"#,
    ),
    Projection::new(
        "intake_records",
        r#"select e.id,e.payload,e.status,e.version,e.updated_at,e.received_at,e.responsible_id,p.display_name responsible_name,e.organisation_id,
 case when a.courses then e.course_run_id end course_run_id from private.website_enquiries e cross join private.catalogue_actor a
 left join public.profiles p on p.id=e.responsible_id where a.companies"#,
    ),
    Projection::new(
        "intake_history",
        r#"select h.id,h.enquiry_id,h.action,h.reason,p.display_name actor_name,h.created_at from private.website_enquiry_events h left join public.profiles p on p.id=h.actor_id
 where (select companies from private.catalogue_actor)"#,
    ),
    Projection::new(
        "intake_detachment",
        r#"select r.id,r.organisation_id,r.published,f.kind,f.starts_at,f.status
 from public.course_runs r
 cross join lateral (
   select 'course'::text kind,null::timestamptz starts_at,null::text status
   union all select 'session',s.starts_at,null from public.course_sessions s where s.course_run_id=r.id
   union all (select 'enrolment',null,null from public.course_enrolments e where e.course_run_id=r.id limit 1)
   union all select 'job',null,j.status::text from public.jobs j where j.course_run_id=r.id
   union all (select 'claim',null,null from public.jobs j join public.job_claims c on c.job_id=j.id where j.course_run_id=r.id limit 1)
 ) f
 where r.id in(select course_run_id from private.intake_records)"#,
    ),
];
