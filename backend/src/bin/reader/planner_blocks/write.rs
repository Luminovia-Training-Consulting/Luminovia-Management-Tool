use crate::commands::{Commands, member, path, scalar_field, uid};
use sea_query::{Expr, ExprTrait, JoinType, Query};

fn target() -> Expr {
    scalar_field("block_actor", "target")
}
fn document_link(relation: &'static str) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", relation), "l")
            .join_as(
                JoinType::InnerJoin,
                ("public", "document_versions"),
                "v",
                Expr::col(("v", "id"))
                    .equals(("l", "document_version_id"))
                    .and(Expr::col(("l", "sha256")).equals(("v", "sha256"))),
            )
            .and_where(
                Expr::col(("l", "document_version_id")).equals(("documents", "current_version_id")),
            )
            .take(),
    )
}
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install_built(
        "block_log_",
        Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", "block_actor"))
                .take(),
        ),
        &[(
            "events",
            "actor_id,action,resource_id,details",
            "public.audit_events",
            Expr::col("actor_id").eq(uid()).and(
                Expr::col("action")
                    .is_in(["training_block.interested", "training_block.reserved"])
                    .and(path().eq("/rpc/respond_to_training_block"))
                    .and(member("resource_id", "block_jobs", "job_id"))
                    .or(scalar_field("block_actor", "manager").and(
                        Expr::col("action")
                            .eq("training_block.internal_documents")
                            .and(Expr::col("resource_id").eq(target()))
                            .or(Expr::col("action")
                                .is_in([
                                    "training_block.imported",
                                    "training_block.review",
                                    "training_block.publish",
                                    "training_block.withdraw",
                                    "training_block.assignment_confirmed",
                                ])
                                .and(member("resource_id", "block_originals", "job_id"))),
                    )),
            ),
            "insert",
        )],
    )?;
    c.install_built(
        "block_respond_",
        path()
            .eq("/rpc/respond_to_training_block")
            .and(scalar_field("block_actor", "teacher")),
        &[
            (
                "job",
                "id",
                "public.jobs",
                Expr::col("id")
                    .eq(scalar_field("block_actor", "target"))
                    .and(member("id", "reader_visible_jobs", "id")),
                "select,update(id)",
            ),
            (
                "answers",
                "job_id,lecturer_id,response,changed_at",
                "private.training_block_responses",
                Expr::col("lecturer_id").eq(uid()).and(
                    member("job_id", "block_respond_job", "id")
                        .and(Expr::col("response").is_in(["interested", "reserved"])),
                ),
                "select,insert(job_id,lecturer_id,response),update(response,changed_at)",
            ),
        ],
    )?;
    c.install_built(
        "block_assign_",
        path()
            .eq("/rpc/confirm_training_block_assignment")
            .and(scalar_field("block_actor", "manager")),
        &[
            (
                "job",
                "id,terms_version,lifecycle_version",
                "public.jobs",
                Expr::col("id").eq(scalar_field("block_actor", "target")),
                "select,update(id)",
            ),
            (
                "import",
                "job_id,version",
                "private.training_block_imports",
                Expr::col("job_id").eq(scalar_field("block_actor", "target")),
                "select,update(version)",
            ),
            (
                "approvals",
                "job_id,lecturer_id,request_id,approved_by,reason",
                "private.training_block_assignment_approvals",
                Expr::col("job_id")
                    .eq(scalar_field("block_actor", "target"))
                    .and(Expr::col("lecturer_id").eq(scalar_field("allocation_scope", "teacher"))),
                "select,insert,delete",
            ),
        ],
    )?;
    c.install_built(
        "block_file_",
        path()
            .is_in([
                "/rpc/review_training_block",
                "/rpc/bind_training_block_internal_documents",
            ])
            .and(scalar_field("block_actor", "manager")),
        &[
            (
                "docs",
                "id,current_version_id",
                "public.documents",
                Expr::col("deleted_at")
                    .is_null()
                    .and(Expr::col("scope").eq("personal"))
                    .and(Expr::col("kind").eq("material"))
                    .and(Expr::col("status").eq("clean"))
                    .and(
                        Expr::col("owner_id")
                            .eq(uid())
                            .or(document_link("block_links"))
                            .or(document_link("block_internal_links")),
                    ),
                "select,update(id)",
            ),
            (
                "versions",
                "id,document_id,sha256,size_bytes",
                "public.document_versions",
                Expr::col("mime_type").eq("application/pdf").and(
                    Expr::col("status").eq("clean").and(member(
                        "id",
                        "block_file_docs",
                        "current_version_id",
                    )),
                ),
                "select,update(id)",
            ),
        ],
    )?;
    c.install_built(
        "block_bind_",
        path()
            .eq("/rpc/bind_training_block_internal_documents")
            .and(scalar_field("block_actor", "manager")),
        &[
            (
                "plan",
                "organisation_id,source_key,external_id,source",
                "private.training_block_internal_schedule",
                Expr::col("organisation_id").eq(scalar_field("block_actor", "target")),
                "select,update(external_id)",
            ),
            (
                "links",
                "organisation_id,source_key,external_id,sha256,document_version_id",
                "private.training_block_internal_documents",
                Expr::col("organisation_id")
                    .eq(scalar_field("block_actor", "target"))
                    .and(member("document_version_id", "block_file_versions", "id")),
                "select,insert,update(document_version_id)",
            ),
        ],
    )?;
    c.install_built(
        "block_edit_",
        path()
            .eq("/rpc/review_training_block")
            .and(scalar_field("block_actor", "manager")),
        &[
            (
                "jobs",
                "id,title,description,terms,amount,total_amount,delivery_type,location,\
                status,lifecycle_version,terms_version,capacity",
                "public.jobs",
                Expr::col("id")
                    .eq(scalar_field("block_actor", "target"))
                    .and(member("id", "block_originals", "job_id")),
                "select,update(capacity,title,description,terms,amount,total_amount,\
                delivery_type,location,terms_version)",
            ),
            (
                "imports",
                "job_id,reviewed,provisional,version,source,authorized_publication",
                "private.training_block_imports",
                Expr::col("job_id").eq(scalar_field("block_actor", "target")),
                "select,update(reviewed,provisional,version,authorized_publication)",
            ),
            (
                "runs",
                "id,template_id,delivery_type,venue",
                "public.course_runs",
                Expr::col("id").in_subquery(
                    Query::select()
                        .column("course_run_id")
                        .from(("private", "block_originals"))
                        .and_where(Expr::col("job_id").eq(target()))
                        .take(),
                ),
                "select,update(delivery_type,venue)",
            ),
            (
                "templates",
                "id,title,description",
                "public.course_templates",
                member("id", "block_edit_runs", "template_id"),
                "select,update(title,description)",
            ),
            (
                "links",
                "job_id,sha256,document_version_id,release_to_lecturers",
                "private.training_block_document_links",
                Expr::col("job_id")
                    .eq(scalar_field("block_actor", "target"))
                    .and(member("document_version_id", "block_file_versions", "id")),
                "select,insert,update(document_version_id,release_to_lecturers)",
            ),
        ],
    )?;
    c.install_built(
        "block_load_",
        path()
            .eq("/rpc/import_training_blocks")
            .and(scalar_field("block_actor", "manager")),
        &[
            (
                "company",
                "id",
                "public.organisations",
                Expr::col("id")
                    .eq(scalar_field("block_actor", "target"))
                    .and(Expr::col("archived_at").is_null()),
                "select,update(id)",
            ),
            (
                "templates",
                "id,title,owner_organisation_id",
                "public.course_templates",
                member("owner_organisation_id", "block_load_company", "id"),
                "select(id),insert(title,owner_organisation_id)",
            ),
            (
                "runs",
                "id,template_id,organisation_id,time_zone,creation_origin",
                "public.course_runs",
                member("organisation_id", "block_load_company", "id").and(
                    member("template_id", "block_load_templates", "id").and(
                        Expr::col("creation_origin")
                            .eq("staff")
                            .and(Expr::col("time_zone").eq("Europe/Berlin")),
                    ),
                ),
                "select(id),insert(template_id,organisation_id,time_zone,creation_origin)",
            ),
            (
                "times",
                "id,course_run_id,starts_at,ends_at",
                "public.course_sessions",
                member("course_run_id", "block_load_runs", "id"),
                "select,insert(course_run_id,starts_at,ends_at)",
            ),
            (
                "jobs",
                "id,course_run_id,title,description,customer_name,delivery_type,\
                time_zone,status,amount,total_amount,currency,rate_unit,terms,requires_contract,\
                created_by",
                "public.jobs",
                Expr::col("created_by").eq(uid()).and(
                    Expr::col("status")
                        .eq("draft")
                        .and(
                            Expr::col("amount")
                                .eq(0)
                                .and(Expr::col("total_amount").eq(0).and(
                                    Expr::col("requires_contract").and(member(
                                        "course_run_id",
                                        "block_load_runs",
                                        "id",
                                    )),
                                )),
                        ),
                ),
                "select(id),insert(course_run_id,title,description,customer_name,\
                delivery_type,time_zone,status,amount,total_amount,currency,rate_unit,\
                terms,requires_contract,created_by)",
            ),
            (
                "slots",
                "job_id,course_session_id,starts_at,ends_at",
                "public.job_sessions",
                member("job_id", "block_load_jobs", "id").and(member(
                    "course_session_id",
                    "block_load_times",
                    "id",
                )),
                "insert",
            ),
            (
                "imports",
                "job_id,course_run_id,organisation_id,source_key,source_version,\
                external_id,module_key,source,provisional",
                "private.training_block_imports",
                Expr::col("organisation_id")
                    .eq(scalar_field("block_actor", "target"))
                    .and(member("job_id", "block_load_jobs", "id").and(member(
                        "course_run_id",
                        "block_load_runs",
                        "id",
                    ))),
                "insert",
            ),
            (
                "schedule",
                "organisation_id,source_key,external_id,source_version,source",
                "private.training_block_internal_schedule",
                Expr::col("organisation_id").eq(scalar_field("block_actor", "target")),
                "insert",
            ),
        ],
    )
}
