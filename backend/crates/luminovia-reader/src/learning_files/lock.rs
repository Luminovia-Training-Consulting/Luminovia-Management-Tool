use crate::commands::{Commands, scalar_field, uid};
use sea_query::{Expr, ExprTrait, Query};

fn exists_writer() -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "learning_file_writer"))
            .take(),
    )
}

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let restorable = Query::select()
        .column("id")
        .from(("private", "learning_file_personal"))
        .and_where(Expr::col("restorable"))
        .take();
    c.install_built(
        "material_restore_",
        crate::commands::path()
            .eq("/rpc/restore_personal_material")
            .and(scalar_field("reader_identity", "operational")),
        &[
            (
                "actor",
                "id",
                "public.profiles",
                Expr::col("id").eq(uid()).and(Expr::col("active")),
                "select,update(id)",
            ),
            (
                "file",
                "id,deleted_at",
                "public.documents",
                Expr::col("id")
                    .eq(crate::commands::setting_uuid("luminovia.material_document"))
                    .and(Expr::col("id").in_subquery(restorable.clone())),
                "select,update(deleted_at)",
            ),
            (
                "audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                Expr::col("actor_id")
                    .eq(uid())
                    .and(Expr::col("action").eq("document.restored"))
                    .and(
                        Expr::col("resource_id").in_subquery(
                            Query::select()
                                .column("id")
                                .from(("private", "material_restore_file"))
                                .and_where(Expr::col("deleted_at").is_null())
                                .take(),
                        ),
                    ),
                "insert",
            ),
        ],
    )?;

    let retained = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "learning_file_retained_scope"))
            .take(),
    );
    c.install_built(
        "material_inspect_",
        retained,
        &[
            (
                "actor",
                "id",
                "public.profiles",
                Expr::col("id").eq(uid()).and(Expr::col("active")),
                "select,update(id)",
            ),
            (
                "role",
                "role",
                "public.user_roles",
                Expr::col("user_id")
                    .eq(uid())
                    .and(Expr::col("role").eq("admin")),
                "select,update(role)",
            ),
            (
                "company",
                "id",
                "public.organisations",
                Expr::col("id").eq(scalar_field("learning_file_retained_scope", "org")),
                "select,update(id)",
            ),
            (
                "run",
                "id",
                "public.course_runs",
                Expr::col("id").eq(scalar_field("learning_file_retained_scope", "id")),
                "select,update(id)",
            ),
            (
                "audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                Expr::col("actor_id")
                    .eq(uid())
                    .and(Expr::col("action").eq("course.retained_files_inspected"))
                    .and(
                        Expr::col("resource_id")
                            .eq(scalar_field("learning_file_retained_scope", "id")),
                    ),
                "insert",
            ),
        ],
    )?;

    let file_runs = Query::select()
        .column("id")
        .from(("private", "learning_file_writer"))
        .take();
    let orgs = Query::select()
        .column("organisation_id")
        .from(("private", "learning_file_writer"))
        .take();
    c.install_built(
        "material_lock_",
        exists_writer(),
        &[
            (
                "identity",
                "singleton",
                "private.installation_identity",
                Expr::col("singleton").and(Expr::col("edition").ne("internal")),
                "select,update(singleton)",
            ),
            (
                "platform",
                "enabled",
                "private.platform_lms_settings",
                Expr::col("enabled"),
                "select,update(enabled)",
            ),
            (
                "actor",
                "id",
                "public.profiles",
                Expr::col("id").eq(uid()).and(Expr::col("active")),
                "select,update(id)",
            ),
            (
                "roles",
                "role",
                "public.user_roles",
                Expr::col("user_id").eq(uid()),
                "select,update(role)",
            ),
            (
                "runs",
                "id",
                "public.course_runs",
                Expr::col("id").in_subquery(file_runs.clone()),
                "select,update(id)",
            ),
            (
                "companies",
                "id",
                "public.organisations",
                Expr::col("id").in_subquery(orgs.clone()),
                "select,update(id)",
            ),
            (
                "premium",
                "organisation_id",
                "private.company_premium_settings",
                Expr::col("organisation_id")
                    .in_subquery(orgs.clone())
                    .and(Expr::col("enabled"))
                    .and(Expr::col("activation")),
                "select,update(organisation_id)",
            ),
            (
                "clients",
                "organisation_id",
                "public.client_organisation_memberships",
                Expr::col("user_id")
                    .eq(uid())
                    .and(Expr::col("organisation_id").in_subquery(orgs)),
                "select,update(organisation_id)",
            ),
            (
                "claims",
                "id",
                "public.job_claims",
                Expr::col("lecturer_id")
                    .eq(uid())
                    .and(Expr::col("status").eq("confirmed"))
                    .and(
                        Expr::col("job_id").in_subquery(
                            Query::select()
                                .column("id")
                                .from(("public", "jobs"))
                                .and_where(Expr::col("course_run_id").in_subquery(file_runs))
                                .take(),
                        ),
                    ),
                "select,update(id)",
            ),
            (
                "document",
                "id",
                "public.documents",
                Expr::col("id").eq(scalar_field("learning_file_version", "document_id")),
                "select,update(id)",
            ),
            (
                "version",
                "id",
                "public.document_versions",
                Expr::col("id").eq(scalar_field("learning_file_version", "id")),
                "select,update(id)",
            ),
            (
                "source",
                "id",
                "private.course_resources",
                Expr::col("id")
                    .eq(crate::commands::setting_uuid("luminovia.material_resource"))
                    .and(
                        Expr::col("run_id").in_subquery(
                            Query::select()
                                .column("id")
                                .from(("private", "learning_file_writer"))
                                .take(),
                        ),
                    )
                    .and(
                        Expr::col("version_id").in_subquery(
                            Query::select()
                                .column("id")
                                .from(("private", "learning_file_version"))
                                .take(),
                        ),
                    )
                    .and(Expr::col("removed_at").is_null()),
                "select,update(id)",
            ),
        ],
    )?;
    Ok(())
}
