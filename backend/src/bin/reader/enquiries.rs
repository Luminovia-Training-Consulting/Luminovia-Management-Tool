use super::Projection;
use std::io::{self, Write};
// Website intake is optional on installations that only host the Academy.
pub(super) fn install(out: &mut impl Write, login: &str, _writer: Option<&str>) -> io::Result<()> {
    writeln!(
        out,
        r"select to_regclass('private.website_enquiries') is not null as website_relation \gset
\if :website_relation"
    )?;
    for view in PROJECTIONS {
        view.emit(out, login)?;
    }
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
        "intake_courses",
        r#"select r.id,r.organisation_id,r.published,
 exists(select from public.course_enrolments e where e.course_run_id=r.id) enrolled,
 (select s.starts_at from public.course_sessions s where s.course_run_id=r.id order by s.starts_at limit 1) first_start
 from public.course_runs r where r.id in(select course_run_id from private.intake_records)"#,
    ),
    Projection::new(
        "intake_jobs",
        r#"select j.id,j.course_run_id,j.status,exists(select from public.job_claims c where c.job_id=j.id) assigned
 from public.jobs j join private.intake_courses r on r.id=j.course_run_id"#,
    ),
];
