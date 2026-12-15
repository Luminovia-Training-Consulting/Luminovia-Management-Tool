use super::Projection;
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "control_actor",
        r#"select p.time_zone,exists(select from private.reader_grants where permission='jobs.manage') as jobs,
 exists(select from private.reader_grants where permission='courses.manage') as courses,exists(select from private.reader_grants where permission='contracts.read') as contracts,
 exists(select from private.reader_grants where permission='qualifications.verify') as qualifications,
 exists(select from private.reader_grants where permission='finance.manage') and exists(select from private.installation_identity where edition='internal') as exceptions
 from public.profiles p where p.id=auth.uid() and (select operational from private.reader_identity)"#,
    ),
    Projection::new(
        "control_exceptions",
        r#"select a.id,a.approved_at,a.request_id,j.title,p.display_name
 from private.invoice_exception_approvals a join public.job_claims c on c.id=a.claim_id
 join public.jobs j on j.id=c.job_id join public.profiles p on p.id=c.lecturer_id
 where exists(select from private.control_actor where exceptions) and a.revoked_at is null
 and not exists(select from public.invoice_items i where i.claim_id=c.id and i.active)"#,
    ),
    Projection::new(
        "control_jobs_v2",
        r#"select j.id,j.title,j.customer_name,j.capacity from public.jobs j
 where j.status='published' and exists(select from private.control_actor where jobs)"#,
    ),
    Projection::new(
        "control_job_times",
        r#"select s.job_id,s.starts_at from public.job_sessions s
 join private.control_jobs_v2 j on j.id=s.job_id"#,
    ),
    Projection::new(
        "control_taken",
        r#"select job_id from public.job_claims where status='confirmed'
 and exists(select from private.control_actor where jobs)"#,
    ),
    Projection::new(
        "control_material",
        r#"select j.id,j.title,s.starts_at from public.jobs j join public.job_sessions s on s.job_id=j.id
 where j.status in('published','filled') and exists(select from private.control_actor where jobs)
 and not exists(select from public.documents d where d.job_id=j.id and d.kind='material' and d.status='clean' and d.deleted_at is null)"#,
    ),
    Projection::new(
        "control_cancellations",
        r#"select c.id,j.id as job_id,j.title,c.lecturer_id,e.event_type,e.created_at
 from public.claim_events e join public.job_claims c on c.id=e.claim_id join public.jobs j on j.id=c.job_id
 where e.event_type in ('cancelled','substituted_out') and exists(select from private.control_actor where jobs)"#,
    ),
    Projection::new(
        "control_tasks",
        r#"select t.id,t.title,t.due_at,t.state,t.assignee_id from private.work_visible t
 where exists(select from private.control_actor where jobs) and t.state in ('open','doing')"#,
    ),
    Projection::new(
        "control_requests",
        r#"select r.id,r.organisation_id,o.name,r.payload->>'title' as title,r.status,r.job_id,r.created_at
 from private.client_course_requests r join public.organisations o on o.id=r.organisation_id
 where exists(select from private.control_actor where jobs)"#,
    ),
    Projection::new(
        "control_contracts",
        r#"select id,user_id,expires_at from public.contracts where status='active'
 and revoked_at is null and exists(select from private.control_actor where jobs and contracts)"#,
    ),
    Projection::new(
        "control_qualifications",
        r#"select t.user_id,t.topic_id,topic.label_de,topic.label_en,t.valid_until
 from public.lecturer_topics t join public.topics topic on topic.id=t.topic_id
 where t.verified and exists(select from private.control_actor where jobs and qualifications)"#,
    ),
    Projection::new(
        "control_slots",
        r#"select course_run_id,starts_at from public.course_sessions
 where exists(select from private.control_actor where jobs and courses)"#,
    ),
    Projection::new(
        "control_preparation",
        r#"select run_id,done,client_visible from private.course_preparation_items
 where exists(select from private.control_actor where jobs and courses)"#,
    ),
    Projection::new(
        "control_feedback",
        r#"select run_id,rating from private.course_feedback
 where exists(select from private.control_actor where jobs and courses)"#,
    ),
];
