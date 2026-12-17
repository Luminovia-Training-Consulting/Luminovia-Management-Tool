use crate::commands::{Commands, member, path, scalar_field, setting, setting_uuid, uid};
use sea_query::JoinType::InnerJoin;
use sea_query::{Expr, ExprTrait, Query};

fn writer(routes: [&'static str; 2]) -> Expr {
    path().is_in(routes).and(Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "learning_file_writer"))
            .take(),
    ))
}
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let run_access = || member("run_id", "learning_file_writer", "id");
    let shares = Expr::col("run_id")
        .eq(setting_uuid("luminovia.material_run"))
        .and(run_access())
        .and(Expr::col("version_id").eq(scalar_field("learning_file_version", "id")))
        .and(Expr::col("audience").eq(setting("luminovia.material_audience")));
    let personal_versions = Query::select()
        .column(("v", "id"))
        .from_as(("public", "document_versions"), "v")
        .join_as(
            InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id")).equals(("v", "document_id")),
        )
        .and_where(Expr::col(("d", "owner_id")).eq(uid()))
        .and_where(Expr::col(("d", "uploaded_by")).eq(uid()))
        .and_where(Expr::col(("v", "uploaded_by")).eq(uid()))
        .and_where(Expr::col(("d", "scope")).eq("personal"))
        .and_where(Expr::col(("d", "kind")).eq("material"))
        .take();
    let withdraw = path()
        .eq("/rpc/academy_course_material_action")
        .and(run_access())
        .and(Expr::col("id").eq(setting_uuid("luminovia.material_resource")))
        .and(Expr::col("created_by").eq(uid()))
        .and(Expr::col("version_id").in_subquery(personal_versions));
    let audit = Expr::col("actor_id").eq(uid()).and(
        Expr::col("action")
            .eq("course.resource_share")
            .and(member("resource_id", "material_publish_shares", "id"))
            .or(Expr::col("action").eq("course.resource_remove").and(member(
                "resource_id",
                "material_publish_withdraw",
                "id",
            ))),
    );
    c.install_built(
        "material_publish_",
        writer([
            "/rpc/academy_course_material_action",
            "/rpc/reuse_course_material",
        ]),
        &[
            (
                "shares",
                "id,run_id,version_id,audience,category,ownership_kind,created_by,removed_at",
                "private.course_resources",
                shares,
                "select,insert,update(category,removed_at)",
            ),
            (
                "withdraw",
                "id,version_id,run_id,ownership_kind,category,removed_at",
                "private.course_resources",
                withdraw,
                "select,update(removed_at)",
            ),
            (
                "audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                audit,
                "insert",
            ),
        ],
    )?;
    c.install_built(
        "material_edit_",
        writer([
            "/rpc/set_course_material_metadata",
            "/rpc/reuse_course_material",
        ]),
        &[
            (
                "revisions",
                "resource_id,revision,content,changed_by",
                "private.course_material_metadata_revisions",
                Expr::col("changed_by").eq(uid()).and(member(
                    "resource_id",
                    "material_lock_source",
                    "id",
                )),
                "insert",
            ),
            (
                "audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                Expr::col("actor_id")
                    .eq(uid())
                    .and(Expr::col("action").eq("course.material_metadata_revised"))
                    .and(member("resource_id", "material_lock_source", "id")),
                "insert",
            ),
        ],
    )
}
