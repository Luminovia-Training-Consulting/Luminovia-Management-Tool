use crate::commands::{Commands, member, scalar_field, uid};
use sea_query::{Expr, ExprTrait, Query};

fn exists(relation: (&'static str, &'static str), predicate: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(relation)
            .and_where(predicate)
            .take(),
    )
}
fn actor_gate() -> Expr {
    exists(
        ("private", "plan_cat_actor"),
        Expr::col("management")
            .and(Expr::col("courses"))
            .and(Expr::col("request_id").is_not_null()),
    )
}

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let runs = "plan_cat_runs";
    let versions = "plan_cat_versions";
    let files = ("private", "portable_clean_files");
    c.install_built(
        "plan_cat_",
        actor_gate(),
        &[
            (
                "uploads",
                "id,current_version_id,scope,job_id,client_id,uploaded_by",
                "public.documents",
                Expr::col("owner_id")
                    .eq(uid())
                    .and(Expr::col("status").eq("clean"))
                    .and(Expr::col("kind").eq("material"))
                    .and(Expr::col("deleted_at").is_null())
                    .and(
                        Expr::col("scope")
                            .eq("personal")
                            .and(Expr::col("job_id").is_null())
                            .or(Expr::col("scope")
                                .is_in(["job_before", "job_after"])
                                .and(member("job_id", "plan_cat_job", "id"))),
                    ),
                "select,update(scope,job_id)",
            ),
            (
                "versions",
                "id,document_id,client_id,original_name,mime_type,sha256,size_bytes,version",
                "public.document_versions",
                Expr::col("uploaded_by").eq(uid()).and(exists(
                    files,
                    Expr::col("version_id")
                        .equals(("document_versions", "id"))
                        .and(
                            Expr::col("current_version_id")
                                .equals(("document_versions", "id"))
                                .and(Expr::col("scope").eq("personal")),
                        ),
                )),
                "select,update(id)",
            ),
            (
                "staged",
                "id",
                "public.document_versions",
                Expr::col("uploaded_by")
                    .eq(uid())
                    .and(Expr::col("version").eq(1))
                    .and(
                        Expr::exists(
                            Query::select()
                                .expr(Expr::val(1))
                                .from_as(("public", "document_versions"), "other")
                                .and_where(
                                    Expr::col(("other", "document_id"))
                                        .equals(("document_versions", "document_id")),
                                )
                                .and_where(
                                    Expr::col(("other", "id"))
                                        .ne(Expr::col(("document_versions", "id"))),
                                )
                                .take(),
                        )
                        .not(),
                    )
                    .and(
                        exists(
                            ("private", "course_resources"),
                            Expr::col("version_id").equals(("document_versions", "id")),
                        )
                        .not(),
                    ),
                "select",
            ),
            (
                "resources",
                "id,run_id,version_id,audience,category,created_by,ownership_kind",
                "private.course_resources",
                Expr::col("created_by")
                    .eq(uid())
                    .and(Expr::col("ownership_kind").eq("staff"))
                    .and(member("version_id", versions, "id"))
                    .and(member("run_id", runs, "id"))
                    .and(
                        Expr::col("category").eq("material").or(exists(
                            ("private", "company_premium_settings"),
                            Expr::col("enabled").and(Expr::col("activation")).and(
                                Expr::col("organisation_id")
                                    .eq(scalar_field("plan_cat_actor", "company")),
                            ),
                        )),
                    ),
                "select,insert(run_id,version_id,audience,category,created_by,ownership_kind)",
            ),
            (
                "files_audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                Expr::col("actor_id")
                    .eq(uid())
                    .and(Expr::col("action").eq("course.resource_share"))
                    .and(member("resource_id", "plan_cat_resources", "id")),
                "insert",
            ),
        ],
    )?;

    let quote = "plan_cat_quote";
    let company = scalar_field("plan_cat_actor", "company");
    let job = scalar_field("plan_cat_actor", "job");
    let scoped_job = Expr::col("job_id").in_subquery(
        Query::select()
            .column("id")
            .from(("private", "plan_cat_records"))
            .and_where(Expr::col("id").eq(job))
            .take(),
    );
    // Internal records carry no personal payout. The separate revenue
    // ledger owns the platform price, even when the lecturer is an admin.
    let no_payout = Expr::col("amount")
        .eq(0)
        .and(Expr::col("total_amount").eq(0))
        .and(Expr::col("currency").eq("EUR"))
        .and(Expr::col("rate_unit").eq("fixed_total"));
    c.install_built(
        "plan_cat_",
        exists(
            ("private", "plan_cat_actor"),
            Expr::col("management")
                .and(Expr::col("jobs"))
                .and(Expr::col("courses")),
        ),
        &[
            (
                "roster",
                "lecturer_id",
                "private.company_lecturers",
                Expr::col("organisation_id")
                    .eq(company)
                    .and(member("lecturer_id", quote, "id")),
                "select",
            ),
            (
                "contracts",
                "id,user_id,version,parent_contract_id,effective_from,expires_at,revoked_at,status",
                "public.contracts",
                member("user_id", quote, "id"),
                "select",
            ),
            (
                "exempt",
                "lecturer_id",
                "private.lecturer_takeover_exemptions",
                member("lecturer_id", quote, "id"),
                "select",
            ),
            (
                "cv",
                "owner_id",
                "public.documents",
                member("owner_id", quote, "id")
                    .and(Expr::col("kind").eq("cv"))
                    .and(Expr::col("scope").eq("personal"))
                    .and(Expr::col("status").eq("clean"))
                    .and(Expr::col("deleted_at").is_null())
                    .and(Expr::exists(
                        Query::select()
                            .expr(Expr::val(1))
                            .from_as(("public", "document_versions"), "v")
                            .and_where(
                                Expr::col(("v", "id")).equals(("documents", "current_version_id")),
                            )
                            .and_where(Expr::col(("v", "document_id")).equals(("documents", "id")))
                            .and_where(Expr::col(("v", "status")).eq("clean"))
                            .take(),
                    )),
                "select",
            ),
            (
                "events",
                "starts_at,ends_at",
                "public.personal_events",
                member("user_id", quote, "id"),
                "select",
            ),
            (
                "records",
                "id,course_run_id,title,description,customer_name,delivery_type,\
                location,time_zone,status,amount,currency,rate_unit,total_amount,\
                terms,terms_version,requires_contract,created_by,company_internal",
                "public.jobs",
                member("course_run_id", runs, "id")
                    .and(Expr::col("created_by").eq(uid()))
                    .and(Expr::col("status").eq("filled"))
                    .and(Expr::col("company_internal"))
                    .and(no_payout.clone())
                    .and(Expr::col("requires_contract").eq(false)),
                "select,insert(course_run_id,title,description,customer_name,delivery_type,\
                location,time_zone,status,amount,currency,rate_unit,total_amount,\
                terms,requires_contract,created_by,company_internal)",
            ),
            (
                "slots",
                "job_id,course_session_id,starts_at,ends_at",
                "public.job_sessions",
                scoped_job
                    .clone()
                    .and(member("course_session_id", "plan_cat_sessions", "id")),
                "select,insert",
            ),
            (
                "requirements",
                "job_id,topic_id",
                "public.job_requirements",
                scoped_job
                    .clone()
                    .and(member("topic_id", "plan_cat_topics", "id")),
                "insert",
            ),
            (
                "claims",
                "id,job_id,lecturer_id,idempotency_key,amount,total_amount,currency,\
                rate_unit,terms,terms_version",
                "public.job_claims",
                scoped_job
                    .and(member("lecturer_id", quote, "id"))
                    .and(no_payout),
                "select,insert(job_id,lecturer_id,idempotency_key,amount,total_amount,\
                currency,rate_unit,terms,terms_version)",
            ),
            (
                "assignments",
                "claim_id,lecturer_id,starts_at,ends_at",
                "public.assignment_sessions",
                member("claim_id", "plan_cat_claims", "id").and(member("lecturer_id", quote, "id")),
                "insert",
            ),
            (
                "record_audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                Expr::col("actor_id")
                    .eq(uid())
                    .and(Expr::col("action").eq("course.json.staffing_recorded"))
                    .and(member("resource_id", "plan_cat_claims", "id")),
                "insert",
            ),
        ],
    )
}
