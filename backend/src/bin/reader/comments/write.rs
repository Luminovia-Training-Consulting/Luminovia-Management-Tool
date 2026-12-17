use super::{ADD, EDIT, EXAM, MODERATE, SCOPE, col};
use crate::commands::{Commands, filtered_member, member, path, setting_uuid, uid};
use sea_query::{Expr, ExprTrait, Query};

fn gate(route: &'static str, condition: Expr) -> Expr {
    path().eq(route).and(Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", SCOPE))
            .and_where(condition)
            .take(),
    ))
}
fn live() -> Expr {
    Expr::col("archived").not()
}
fn actor() -> Expr {
    Expr::col("actor_id").eq(uid())
}
fn author() -> Expr {
    Expr::col("author_id").eq(uid())
}
fn linked(key: &'static str, source: &'static str) -> Expr {
    filtered_member(key, source, "id", Expr::col("deleted_at").is_null())
}
fn creation() -> Expr {
    let target = |kind: &'static str, key, other| {
        col("a", "kind")
            .eq(kind)
            .and(col("resource_comments", key).equals(("a", "resource_id")))
            .and(col("resource_comments", other).is_null())
    };
    let scope = Query::select()
        .expr(1)
        .from_as(("private", SCOPE), "a")
        .and_where(col("a", "archived").not())
        .and_where(target("job", "job_id", "template_id").or(target(
            "template",
            "template_id",
            "job_id",
        )))
        .take();
    author()
        .and(Expr::col("request_id").eq(setting_uuid("luminovia.comment_request")))
        .and(Expr::exists(scope))
}
pub(crate) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let own = || Expr::col("lecturer_id").eq(uid());
    let moderator = || Expr::col("moderator");
    let exam = path().eq(EXAM).and(Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "comment_teaching_run"))
            .take(),
    ));
    let preparation = Expr::tuple([Expr::col("run_id"), Expr::col("lecturer_id")]).in_subquery(
        Query::select()
            .columns(["id", "lecturer_id"])
            .from(("private", "comment_teaching_staff"))
            .and_where(own())
            .take(),
    );
    let defs = [
        (
            "row",
            "id,job_id,template_id,author_id,request_id,body",
            "private.resource_comments",
            creation(),
            "select(id),insert(job_id,template_id,author_id,request_id,body)",
        ),
        (
            "audit",
            "actor_id,action,resource_id",
            "public.audit_events",
            actor()
                .and(Expr::col("action").eq("comment.created"))
                .and(member("resource_id", "comment_actor_receipt", "id")),
            "insert",
        ),
    ];
    c.install_built("comment_add_", gate(ADD, live()), &defs)?;
    let defs = [
        (
            "row",
            "id,version,body,hidden,moderation_reason,deleted_at,updated_at",
            "private.resource_comments",
            author().and(filtered_member("id", SCOPE, "comment_id", live())),
            "select,update(version,body,updated_at)",
        ),
        (
            "revision",
            "comment_id,version,actor_id,previous_body,action",
            "private.resource_comment_revisions",
            actor()
                .and(Expr::col("action").eq("edit"))
                .and(linked("comment_id", "comment_edit_row")),
            "insert",
        ),
        (
            "audit",
            "actor_id,action,resource_id",
            "public.audit_events",
            actor()
                .and(Expr::col("action").eq("comment.edited"))
                .and(linked("resource_id", "comment_edit_row")),
            "insert",
        ),
    ];
    c.install_built("comment_edit_", gate(EDIT, live()), &defs)?;
    let defs = [
        (
            "row",
            "id,version,body,hidden,moderation_reason,deleted_at,updated_at",
            "private.resource_comments",
            filtered_member("id", SCOPE, "comment_id", moderator()),
            "select,update(version,hidden,moderation_reason,updated_at)",
        ),
        (
            "revision",
            "comment_id,version,actor_id,previous_body,action,reason",
            "private.resource_comment_revisions",
            actor()
                .and(Expr::col("action").is_in(["hide", "restore"]))
                .and(linked("comment_id", "comment_moderate_row")),
            "insert",
        ),
        (
            "audit",
            "actor_id,action,resource_id,details",
            "public.audit_events",
            actor()
                .and(Expr::col("action").is_in(["comment.hidden", "comment.restored"]))
                .and(linked("resource_id", "comment_moderate_row")),
            "insert",
        ),
    ];
    c.install_built("comment_moderate_", gate(MODERATE, moderator()), &defs)?;
    let defs = [
        (
            "actor",
            "id",
            "public.profiles",
            Expr::col("id").eq(uid()).and(Expr::col("active")),
            "select,update(id)",
        ),
        (
            "exam",
            "run_id,version",
            "private.course_exam_settings",
            Expr::col("required").and(filtered_member(
                "run_id",
                "comment_teaching_staff",
                "id",
                own(),
            )),
            "select,update(run_id)",
        ),
        (
            "preparation",
            "run_id,lecturer_id,exam_version,prepared_at",
            "private.course_exam_preparation",
            preparation,
            "select,insert(run_id,lecturer_id,exam_version),update(exam_version,prepared_at)",
        ),
    ];
    c.install_built("comment_teaching_write_", exam, &defs)?;
    Ok(())
}
