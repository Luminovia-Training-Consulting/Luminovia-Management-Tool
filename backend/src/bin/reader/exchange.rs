use super::Projection;
// Import review never needs a complete course, a price, or private account data.
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "exchange_scope",
        r#"select
 exists(select from private.reader_roles where role in ('admin','management'))
 and exists(select from private.reader_grants where permission='courses.manage') as staff,
 exists(select from private.reader_grants where permission='jobs.manage') as jobs,
 exists(select from private.reader_roles where role='client') as client
 from private.installation_identity where singleton and edition='internal'"#,
    ),
    Projection::new(
        "exchange_clients",
        r#"select o.id from public.organisations o where o.archived_at is null
 and exists(select from private.exchange_scope where staff and jobs)"#,
    ),
    Projection::new(
        "exchange_teachers",
        r#"select p.id,p.display_name from public.profiles p where p.active
 and exists(select from private.exchange_scope where staff and jobs)
 and exists(select from public.user_roles u where u.user_id=p.id and u.role in ('lecturer','senior_lecturer'))"#,
    ),
    Projection::new(
        "exchange_roster",
        r#"select m.organisation_id,m.lecturer_id from private.company_lecturers m
 where exists(select from private.exchange_scope where staff and jobs)"#,
    ),
    Projection::new(
        "exchange_blocks",
        r#"select b.organisation_id,b.lecturer_id from private.company_lecturer_blocks b
 where b.blocked and exists(select from private.exchange_scope where staff and jobs)"#,
    ),
    Projection::new(
        "exchange_templates",
        r#"select t.id,t.title,t.owner_organisation_id as organisation_id
 from public.course_templates t cross join private.exchange_scope a
 where a.staff or exists(select from private.dashboard_memberships m where m.organisation_id=t.owner_organisation_id)"#,
    ),
    Projection::new(
        "exchange_runs",
        r#"select r.id,t.title,r.organisation_id from public.course_runs r
 join public.course_templates t on t.id=r.template_id cross join private.exchange_scope a
 where a.staff or exists(select from private.dashboard_memberships m where m.organisation_id=r.organisation_id)"#,
    ),
    Projection::new(
        "exchange_jobs",
        r#"select j.id,j.title,o.organisation_id from public.jobs j
 join private.reader_job_owners o on o.job_id=j.id cross join private.exchange_scope a
 where (a.staff and a.jobs) or (exists(select from private.dashboard_memberships m where m.organisation_id=o.organisation_id)
 and exists(select from private.reader_visible_jobs v where v.id=j.id))"#,
    ),
    Projection::new(
        "exchange_labels",
        r#"select j.id,p.display_name from public.jobs j join public.job_claims c on c.job_id=j.id
 join public.profiles p on p.id=c.lecturer_id
 where j.company_internal and c.status='confirmed'
 and exists(select from private.exchange_scope where staff and jobs)
 and exists(select from private.reader_grants where permission='finance.manage')
 and exists(select from private.reader_grants where permission='finance.gross.read')
 and exists(select from private.reader_visible_jobs v where v.id=j.id)"#,
    ),
    Projection::new(
        "exchange_requests",
        r#"select q.id,q.organisation_id,q.payload->>'title' as title,q.payload->'sessions' as sessions
 from private.client_course_requests q where q.status='submitted' and q.job_id is null
 and exists(select from private.dashboard_memberships m where m.organisation_id=q.organisation_id)
 and exists(select from private.exchange_scope where client)"#,
    ),
    Projection::new(
        "exchange_run_slots",
        r#"select s.course_run_id as id,s.starts_at,s.ends_at from public.course_sessions s
 join private.exchange_runs r on r.id=s.course_run_id"#,
    ),
    Projection::new(
        "exchange_job_slots",
        r#"select s.job_id as id,s.starts_at,s.ends_at from public.job_sessions s
 join private.exchange_jobs j on j.id=s.job_id"#,
    ),
];

// The import login sees no document contents, event titles, contact information
// or billing ledger. Each view is a simple column projection so PostgreSQL can
// enforce its predicates on inserts and updates as well as reads.
pub(super) fn commands(
    access: &mut super::commands::Commands<'_, impl std::io::Write>,
) -> std::io::Result<()> {
    use sea_query::{Expr, ExprTrait, Query};
    let staff_jobs = Query::select()
        .expr(Expr::val(1))
        .from(("private", "exchange_scope"))
        .and_where(Expr::col("staff"))
        .and_where(Expr::col("jobs"))
        .take();
    access.guard(
        "import_writer",
        super::commands::allowed("pricing_writer")
            .and(Expr::exists(staff_jobs))
            .and(super::reader_scope::grant("finance.manage")),
    )?;
    let definitions: &[super::commands::Definition] = &[
        (
            "receipts",
            "actor_id,request_id,request_digest,template_id,course_run_id,job_id,published",
            "private.course_json_import_receipts",
            "actor_id=auth.uid() and client_request_id is null and company_organisation_id is null",
            "select,insert",
        ),
        (
            "companies",
            "id,name",
            "public.organisations",
            "archived_at is null",
            "select",
        ),
        (
            "topics",
            "id,kind,label_de,label_en",
            "public.topics",
            "archived_at is null",
            "select",
        ),
        (
            "contracts",
            "id,user_id,version,parent_contract_id,effective_from,expires_at,revoked_at,status",
            "public.contracts",
            "exists(select from private.exchange_teachers t where t.id=contracts.user_id)",
            "select",
        ),
        (
            "exemptions",
            "lecturer_id",
            "private.lecturer_takeover_exemptions",
            "true",
            "select",
        ),
        (
            "cvs",
            "owner_id",
            "public.documents",
            "kind='cv' and scope='personal' and status='clean' and deleted_at is null and exists(select from public.document_versions v where v.id=documents.current_version_id and v.document_id=documents.id and v.status='clean')",
            "select",
        ),
        (
            "events",
            "user_id,starts_at,ends_at",
            "public.personal_events",
            "exists(select from private.exchange_teachers t where t.id=personal_events.user_id)",
            "select",
        ),
        (
            "unavailable",
            "user_id,starts_at,ends_at",
            "public.lecturer_availability",
            "kind='unavailable'",
            "select",
        ),
        (
            "plans",
            "job_id,state,audience,selection_ends_at",
            "private.job_publication_plans",
            "true",
            "select",
        ),
        (
            "invitees",
            "job_id,lecturer_id",
            "private.job_publication_invitees",
            "cancelled_at is null",
            "select",
        ),
        (
            "rejected",
            "claim_id",
            "private.company_lecturer_decisions",
            "decision='rejected' and rejection_released_at is null",
            "select",
        ),
        (
            "templates",
            "id,title,description,syllabus,prerequisites,owner_organisation_id,exam_required",
            "public.course_templates",
            "owner_organisation_id is not null",
            "select,insert(title,description,syllabus,prerequisites,owner_organisation_id,exam_required)",
        ),
        (
            "budget",
            "template_id,amount,currency,rate_unit",
            "private.course_template_planning_budgets",
            "true",
            "insert",
        ),
        (
            "taxonomy",
            "template_id,topic_id",
            "public.course_template_topics",
            "true",
            "insert",
        ),
        (
            "runs",
            "id,template_id,organisation_id,time_zone,delivery_type,venue,teaching_language,published,archived_at,creation_origin",
            "public.course_runs",
            "organisation_id is not null",
            "select,insert(template_id,organisation_id,time_zone,delivery_type,venue,teaching_language,published,creation_origin),update(published)",
        ),
        (
            "sessions",
            "id,course_run_id,starts_at,ends_at",
            "public.course_sessions",
            "true",
            "select,insert(course_run_id,starts_at,ends_at)",
        ),
        (
            "exams",
            "run_id,required,updated_by",
            "private.course_exam_settings",
            "updated_by=auth.uid()",
            "insert",
        ),
        (
            "jobs",
            "id,course_run_id,title,description,customer_name,delivery_type,location,time_zone,status,capacity,amount,currency,rate_unit,total_amount,terms,terms_version,requires_contract,created_by,company_internal,claim_deadline",
            "public.jobs",
            "company_internal and course_run_id is not null and currency='EUR' and total_amount=0 and amount=0 and capacity=1 and not exists(select from private.job_commission_offers o where o.job_id=jobs.id)",
            "select,insert(course_run_id,title,description,customer_name,delivery_type,location,time_zone,status,amount,currency,rate_unit,total_amount,terms,requires_contract,created_by,company_internal,claim_deadline),update(status)",
        ),
        (
            "slots",
            "job_id,course_session_id,starts_at,ends_at",
            "public.job_sessions",
            "exists(select from private.import_jobs j where j.id=job_id)",
            "select,insert",
        ),
        (
            "requirements",
            "job_id,topic_id",
            "public.job_requirements",
            "exists(select from private.import_jobs j where j.id=job_id)",
            "insert",
        ),
        (
            "staffing",
            "transaction_id,course_run_id,lecturer_id",
            "private.course_json_staffing_context",
            "transaction_id=pg_current_xact_id_if_assigned()",
            "select,insert,delete",
        ),
        (
            "claims",
            "id,job_id,lecturer_id,idempotency_key,status,amount,total_amount,currency,rate_unit,terms,terms_version,contract_id",
            "public.job_claims",
            "exists(select from private.import_jobs j where j.id=job_id)",
            "select,insert(job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version,contract_id)",
        ),
        (
            "assignments",
            "claim_id,lecturer_id,starts_at,ends_at",
            "public.assignment_sessions",
            "released_at is null",
            "select,insert",
        ),
        (
            "uploads",
            "id,current_version_id,scope,job_id,client_id,uploaded_by",
            "public.documents",
            "owner_id=auth.uid() and status='clean' and kind='material' and deleted_at is null and ((scope='personal' and job_id is null) or (scope in ('job_before','job_after') and exists(select from private.import_jobs j where j.id=documents.job_id and j.created_by=auth.uid())))",
            "select,update(scope,job_id)",
        ),
        (
            "versions",
            "id,document_id,client_id,original_name,mime_type,sha256,size_bytes,version",
            "public.document_versions",
            "uploaded_by=auth.uid() and exists(select from private.portable_clean_files f where f.version_id=document_versions.id and f.current_version_id=document_versions.id and f.scope='personal')",
            "select",
        ),
        (
            "staged",
            "id",
            "public.document_versions",
            "uploaded_by=auth.uid() and version=1 and not exists(select from public.document_versions other where other.document_id=document_versions.document_id and other.id<>document_versions.id) and not exists(select from private.course_resources r where r.version_id=document_versions.id)",
            "select",
        ),
        (
            "premium",
            "organisation_id",
            "private.company_premium_settings",
            "enabled and activation",
            "select",
        ),
        (
            "resources",
            "id,run_id,version_id,audience,category,created_by,ownership_kind",
            "private.course_resources",
            "created_by=auth.uid() and ownership_kind='staff' and exists(select from private.import_versions v where v.id=course_resources.version_id) and exists(select from private.import_runs r where r.id=course_resources.run_id and (course_resources.category='material' or exists(select from private.import_premium p where p.organisation_id=r.organisation_id)))",
            "select,insert(run_id,version_id,audience,category,created_by,ownership_kind)",
        ),
        (
            "audit",
            "actor_id,action,resource_id,details",
            "public.audit_events",
            "actor_id=auth.uid() and action in ('course.json.imported','course.resource_share','course.json.staffing_recorded','course.template.saved','course.run.saved','job.assigned')",
            "insert",
        ),
    ];
    access.install(
        "import_",
        "(select allowed from private.import_writer)",
        definitions,
    )
}
