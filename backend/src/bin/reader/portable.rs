use super::Projection;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

fn portable_clean_files() -> SelectStatement {
    let staff = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "exchange_scope"))
            .and_where(Expr::col("staff"))
            .take(),
    );
    let platform = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "platform_lms_settings"))
            .and_where(Expr::col("singleton"))
            .and_where(Expr::col("enabled"))
            .take(),
    );
    let attendance = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "course_attendance_evidence"), "e")
            .and_where(Expr::col(("e", "version_id")).equals(("v", "id")))
            .take(),
    );
    let exam = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "course_exam_documents"), "e")
            .and_where(Expr::col(("e", "version_id")).equals(("v", "id")))
            .take(),
    );
    Query::select()
        .columns([
            ("d", "id"),
            ("d", "current_version_id"),
            ("d", "job_id"),
            ("d", "scope"),
        ])
        .expr_as(Expr::col(("v", "id")), "version_id")
        .columns([("v", "original_name"), ("v", "sha256"), ("v", "size_bytes")])
        .from_as(("public", "documents"), "d")
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "document_id")).equals(("d", "id")),
        )
        .and_where(staff)
        .and_where(platform)
        .and_where(Expr::col(("d", "kind")).eq("material"))
        .and_where(Expr::col(("d", "deleted_at")).is_null())
        .and_where(Expr::col(("v", "status")).eq("clean"))
        .and_where(attendance.not())
        .and_where(exam.not())
        .and_where(crate::file_receipts::outside_support_and_billing())
        .and_where(crate::outline_dao::deletion_operation().not())
        .and_where(crate::outline_dao::storage_fence().not())
        .take()
}
// Explicit portable fields. In particular, never select credentials, meeting
// links, arbitrary venue details, audit bodies or settlement history.
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "portable_templates",
        r#"select t.id,t.title,t.description,t.syllabus,t.prerequisites,t.exam_required,o.name,
 b.amount,b.currency,b.rate_unit from public.course_templates t left join public.organisations o on o.id=t.owner_organisation_id
 left join private.course_template_planning_budgets b on b.template_id=t.id
 where exists(select from private.exchange_scope where staff)"#,
    ),
    Projection::new(
        "portable_runs",
        r#"select r.id,r.template_id,r.venue,r.delivery_type,r.time_zone,r.teaching_language,e.required,
 o.name,d.overrides_enabled,d.defaults->>'mode' as mode,d.defaults->>'meeting_platform' as platform,
 d.defaults ? 'venue_id' as has_venue,v.details->>'name' as venue_name
 from public.course_runs r left join public.organisations o on o.id=r.organisation_id
 left join private.course_exam_settings e on e.run_id=r.id
 left join private.training_course_delivery d on d.course_run_id=r.id
 left join private.training_venues v on v.id::text=d.defaults->>'venue_id' and v.organisation_id=r.organisation_id and v.archived_at is null
 where exists(select from private.exchange_scope where staff)"#,
    ),
    Projection::new(
        "portable_course_slots",
        r#"select s.id,s.course_run_id,s.starts_at,s.ends_at,
 d.config->>'mode' as mode,d.config->>'meeting_platform' as platform,d.config ? 'venue_id' as has_venue,v.details->>'name' as venue_name
 from public.course_sessions s join public.course_runs r on r.id=s.course_run_id
 left join private.training_session_delivery d on d.course_session_id=s.id
 left join private.training_venues v on v.id::text=d.config->>'venue_id' and v.organisation_id=r.organisation_id and v.archived_at is null
 where exists(select from private.exchange_scope where staff)"#,
    ),
    Projection::new(
        "portable_jobs",
        r#"select j.id,j.course_run_id,j.title,j.description,j.customer_name,j.delivery_type,j.time_zone,j.location,
 j.terms,j.requires_contract,j.claim_deadline,j.status,j.currency,j.rate_unit,j.amount,j.total_amount,j.company_internal,r.own_lecturers_only,
 exists(select from private.job_lifecycle_requests lr where lr.result=j.id and lr.payload->>'action'='create_capacity_job') as capacity_source,
 exists(select from public.audit_events a where a.resource_id=j.id and a.action in ('job.created.draft','job.created.published')) as standalone,
 exists(select from private.job_commission_offers o where o.job_id=j.id) as quoted,
 exists(select from private.job_commission_offers o where o.job_id=j.id and o.training_components is not null) as has_components
 from public.jobs j left join public.course_runs r on r.id=j.course_run_id where exists(select from private.exchange_scope where staff and jobs)"#,
    ),
    Projection::new(
        "portable_claims",
        r#"select c.id,c.job_id,t.display_name,
 exists(select from public.audit_events a where a.resource_id=c.id and a.action='course.json.staffing_recorded') as recorded
 from public.job_claims c left join private.exchange_teachers t on t.id=c.lecturer_id
 where c.status='confirmed' and exists(select from private.exchange_scope where staff and jobs)"#,
    ),
    Projection::new(
        "portable_intervals",
        r#"select s.job_id as job_id,null::uuid as claim_id,s.id,s.starts_at,s.ends_at
 from public.job_sessions s where exists(select from private.exchange_scope where staff and jobs)
 union all select null::uuid,s.claim_id,s.id,s.starts_at,s.ends_at from public.assignment_sessions s
 join private.portable_claims c on c.id=s.claim_id where s.released_at is null"#,
    ),
    Projection::new(
        "portable_topics",
        r#"select l.template_id,null::uuid as job_id,t.id,t.kind,t.label_de,t.label_en
 from public.course_template_topics l join public.topics t on t.id=l.topic_id where exists(select from private.exchange_scope where staff)
 union all select null::uuid,l.job_id,t.id,t.kind,t.label_de,t.label_en from public.job_requirements l
 join public.topics t on t.id=l.topic_id where exists(select from private.exchange_scope where staff and jobs)"#,
    ),
    built_view!("portable_clean_files", portable_clean_files()),
    Projection::new(
        "portable_course_files",
        r#"select r.id,r.run_id,r.category,r.audience,f.original_name,f.sha256,f.size_bytes
 from private.course_resources r join private.portable_clean_files f on f.version_id=r.version_id
 join public.course_runs c on c.id=r.run_id and c.archived_at is null
 join public.organisations o on o.id=c.organisation_id and o.archived_at is null
 where r.removed_at is null and (r.category='material' or (r.category='report' and exists(
 select from private.company_premium_settings p where p.organisation_id=o.id and p.enabled and p.activation)))
 and not exists(select from private.course_attendance_evidence e where e.resource_id=r.id)
 and not exists(select from private.deletion_operations op where op.status<>'completed' and
 op.target_id in (r.created_by,r.run_id,c.template_id,c.organisation_id,r.id))"#,
    ),
    Projection::new(
        "portable_job_files",
        r#"select f.id,f.job_id,f.version_id,f.scope,f.original_name,f.sha256,f.size_bytes
 from private.portable_clean_files f join private.reader_visible_jobs j on j.id=f.job_id
 where f.scope in ('job_before','job_after') and f.current_version_id=f.version_id
 and exists(select from private.exchange_scope where staff and jobs)
 and not exists(select from private.company_invoice_intakes x where x.document_id=f.id)"#,
    ),
];
