//! Only the import login can write these rows. Keep document paths and
//! third-party billing data out of the importer's granted columns.
use crate::commands::{Commands, allowed, member, uid};
use sea_query::{Expr, ExprTrait, Func, Query};

fn current_cv() -> Expr {
    let version = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "document_versions"), "v")
        .and_where(Expr::col(("v", "id")).equals(("documents", "current_version_id")))
        .and_where(Expr::col(("v", "document_id")).equals(("documents", "id")))
        .and_where(Expr::col(("v", "status")).eq("clean"))
        .take();
    Expr::col("kind")
        .eq("cv")
        .and(Expr::col("scope").eq("personal"))
        .and(Expr::col("status").eq("clean"))
        .and(Expr::col("deleted_at").is_null())
        .and(Expr::exists(version))
}

fn internal_job() -> Expr {
    let commission = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "job_commission_offers"), "o")
        .and_where(Expr::col(("o", "job_id")).equals(("jobs", "id")))
        .take();
    Expr::col("company_internal")
        .and(Expr::col("course_run_id").is_not_null())
        .and(Expr::col("currency").eq("EUR"))
        .and(Expr::col("total_amount").eq(0))
        .and(Expr::col("amount").eq(0))
        .and(Expr::col("capacity").eq(1))
        .and(Expr::exists(commission).not())
}

fn upload() -> Expr {
    let job = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "import_jobs"), "j")
        .and_where(Expr::col(("j", "id")).equals(("documents", "job_id")))
        .and_where(Expr::col(("j", "created_by")).eq(uid()))
        .take();
    let personal = Expr::col("scope")
        .eq("personal")
        .and(Expr::col("job_id").is_null());
    let assigned = Expr::col("scope")
        .is_in(["job_before", "job_after"])
        .and(Expr::exists(job));
    Expr::col("owner_id")
        .eq(uid())
        .and(Expr::col("status").eq("clean"))
        .and(Expr::col("kind").eq("material"))
        .and(Expr::col("deleted_at").is_null())
        .and(personal.or(assigned))
}

fn version() -> Expr {
    let file = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "portable_clean_files"), "f")
        .and_where(Expr::col(("f", "version_id")).equals(("document_versions", "id")))
        .and_where(Expr::col(("f", "current_version_id")).equals(("document_versions", "id")))
        .and_where(Expr::col(("f", "scope")).eq("personal"))
        .take();
    Expr::col("uploaded_by").eq(uid()).and(Expr::exists(file))
}

fn staged() -> Expr {
    let sibling = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "document_versions"), "other")
        .and_where(Expr::col(("other", "document_id")).equals(("document_versions", "document_id")))
        .and_where(Expr::col(("other", "id")).ne(Expr::col(("document_versions", "id"))))
        .take();
    let used = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "course_resources"), "r")
        .and_where(Expr::col(("r", "version_id")).equals(("document_versions", "id")))
        .take();
    Expr::col("uploaded_by")
        .eq(uid())
        .and(Expr::col("version").eq(1))
        .and(Expr::exists(sibling).not())
        .and(Expr::exists(used).not())
}

fn resource() -> Expr {
    let premium = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "import_premium"), "p")
        .and_where(Expr::col(("p", "organisation_id")).equals(("r", "organisation_id")))
        .take();
    let run = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "import_runs"), "r")
        .and_where(Expr::col(("r", "id")).equals(("course_resources", "run_id")))
        .and_where(
            Expr::col(("course_resources", "category"))
                .eq("material")
                .or(Expr::exists(premium)),
        )
        .take();
    Expr::col("created_by")
        .eq(uid())
        .and(Expr::col("ownership_kind").eq("staff"))
        .and(member("version_id", "import_versions", "id"))
        .and(Expr::exists(run))
}

pub(super) fn install(access: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let job = || member("job_id", "import_jobs", "id");
    let teacher = || member("user_id", "exchange_teachers", "id");
    let definitions: &[crate::commands::Definition<Expr>] = &[
        (
            "receipts",
            "actor_id,request_id,request_digest,template_id,course_run_id,job_id,published",
            "private.course_json_import_receipts",
            Expr::col("actor_id")
                .eq(uid())
                .and(Expr::col("client_request_id").is_null())
                .and(Expr::col("company_organisation_id").is_null()),
            "select,insert",
        ),
        (
            "companies",
            "id,name",
            "public.organisations",
            Expr::col("archived_at").is_null(),
            "select",
        ),
        (
            "topics",
            "id,kind,label_de,label_en",
            "public.topics",
            Expr::col("archived_at").is_null(),
            "select",
        ),
        (
            "contracts",
            "id,user_id,version,parent_contract_id,effective_from,expires_at,revoked_at,status",
            "public.contracts",
            teacher(),
            "select",
        ),
        (
            "exemptions",
            "lecturer_id",
            "private.lecturer_takeover_exemptions",
            Expr::val(true),
            "select",
        ),
        (
            "cvs",
            "owner_id",
            "public.documents",
            current_cv(),
            "select",
        ),
        (
            "events",
            "user_id,starts_at,ends_at",
            "public.personal_events",
            teacher(),
            "select",
        ),
        (
            "unavailable",
            "user_id,starts_at,ends_at",
            "public.lecturer_availability",
            Expr::col("kind").eq("unavailable"),
            "select",
        ),
        (
            "plans",
            "job_id,state,audience,selection_ends_at",
            "private.job_publication_plans",
            Expr::val(true),
            "select",
        ),
        (
            "invitees",
            "job_id,lecturer_id",
            "private.job_publication_invitees",
            Expr::col("cancelled_at").is_null(),
            "select",
        ),
        (
            "rejected",
            "claim_id",
            "private.company_lecturer_decisions",
            Expr::col("decision")
                .eq("rejected")
                .and(Expr::col("rejection_released_at").is_null()),
            "select",
        ),
        (
            "templates",
            "id,title,description,syllabus,prerequisites,owner_organisation_id,exam_required",
            "public.course_templates",
            Expr::col("owner_organisation_id").is_not_null(),
            "select,insert(title,description,syllabus,prerequisites,owner_organisation_id,exam_required)",
        ),
        (
            "budget",
            "template_id,amount,currency,rate_unit",
            "private.course_template_planning_budgets",
            Expr::val(true),
            "insert",
        ),
        (
            "taxonomy",
            "template_id,topic_id",
            "public.course_template_topics",
            Expr::val(true),
            "insert",
        ),
        (
            "runs",
            "id,template_id,organisation_id,time_zone,delivery_type,venue,teaching_language,published,archived_at,creation_origin",
            "public.course_runs",
            Expr::col("organisation_id").is_not_null(),
            "select,insert(template_id,organisation_id,time_zone,delivery_type,venue,teaching_language,published,creation_origin),update(published)",
        ),
        (
            "sessions",
            "id,course_run_id,starts_at,ends_at",
            "public.course_sessions",
            Expr::val(true),
            "select,insert(course_run_id,starts_at,ends_at)",
        ),
        (
            "exams",
            "run_id,required,updated_by",
            "private.course_exam_settings",
            Expr::col("updated_by").eq(uid()),
            "insert",
        ),
        (
            "jobs",
            "id,course_run_id,title,description,customer_name,delivery_type,location,time_zone,status,capacity,amount,currency,rate_unit,total_amount,terms,terms_version,requires_contract,created_by,company_internal,claim_deadline",
            "public.jobs",
            internal_job(),
            "select,insert(course_run_id,title,description,customer_name,delivery_type,location,time_zone,status,amount,currency,rate_unit,total_amount,terms,requires_contract,created_by,company_internal,claim_deadline),update(status)",
        ),
        (
            "slots",
            "job_id,course_session_id,starts_at,ends_at",
            "public.job_sessions",
            job(),
            "select,insert",
        ),
        (
            "requirements",
            "job_id,topic_id",
            "public.job_requirements",
            job(),
            "insert",
        ),
        (
            "staffing",
            "transaction_id,course_run_id,lecturer_id",
            "private.course_json_staffing_context",
            Expr::col("transaction_id").eq(Func::cust("pg_catalog.pg_current_xact_id_if_assigned")),
            "select,insert,delete",
        ),
        (
            "claims",
            "id,job_id,lecturer_id,idempotency_key,status,amount,total_amount,currency,rate_unit,terms,terms_version,contract_id",
            "public.job_claims",
            job(),
            "select,insert(job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version,contract_id)",
        ),
        (
            "assignments",
            "claim_id,lecturer_id,starts_at,ends_at",
            "public.assignment_sessions",
            Expr::col("released_at").is_null(),
            "select,insert",
        ),
        (
            "uploads",
            "id,current_version_id,scope,job_id,client_id,uploaded_by",
            "public.documents",
            upload(),
            "select,update(scope,job_id)",
        ),
        (
            "versions",
            "id,document_id,client_id,original_name,mime_type,sha256,size_bytes,version",
            "public.document_versions",
            version(),
            "select",
        ),
        (
            "staged",
            "id",
            "public.document_versions",
            staged(),
            "select",
        ),
        (
            "premium",
            "organisation_id",
            "private.company_premium_settings",
            Expr::col("enabled").and(Expr::col("activation")),
            "select",
        ),
        (
            "resources",
            "id,run_id,version_id,audience,category,created_by,ownership_kind",
            "private.course_resources",
            resource(),
            "select,insert(run_id,version_id,audience,category,created_by,ownership_kind)",
        ),
        (
            "audit",
            "actor_id,action,resource_id,details",
            "public.audit_events",
            Expr::col("actor_id")
                .eq(uid())
                .and(Expr::col("action").is_in([
                    "course.json.imported",
                    "course.resource_share",
                    "course.json.staffing_recorded",
                    "course.template.saved",
                    "course.run.saved",
                    "job.assigned",
                ])),
            "insert",
        ),
    ];
    access.install_built("import_", allowed("import_writer"), definitions)
}
