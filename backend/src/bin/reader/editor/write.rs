use super::{col, independent, manager, owner, uncommitted, unlinked};
use crate::commands::{Commands, uid};
use sea_query::{Expr, ExprTrait, Query};

fn editable_run() -> Expr {
    let matching = Query::select()
        .expr(1)
        .from_as(("private", "edit_template"), "t")
        .and_where(col("t", "id").equals(("course_runs", "template_id")))
        .and_where(col("t", "owner_organisation_id").equals(("course_runs", "organisation_id")))
        .and_where(col("t", "archived_at").is_null())
        .take();
    // Even managers must use the job editor after an offer is attached.
    unlinked("course_runs", "jobs")
        .and(manager().or(uncommitted("course_runs").and(Expr::exists(matching))))
}

fn visible(view: &'static str, field: &'static str) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", view), "item")
            .and_where(col("item", "id").eq(Expr::col(field)))
            .take(),
    )
}

pub(crate) fn commands(access: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let gate = Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "editor_actor"))
            .take(),
    );
    let definitions = [
        (
            "template",
            "id,title,description,syllabus,prerequisites,exam_required,archived_at,owner_organisation_id",
            "public.course_templates",
            manager().or(independent("course_templates").and(owner("course_templates"))),
            "select,insert(title,description,syllabus,prerequisites,exam_required,archived_at,owner_organisation_id),update(title,description,syllabus,prerequisites,exam_required,archived_at,owner_organisation_id)",
        ),
        (
            "topic",
            "template_id,topic_id",
            "public.course_template_topics",
            visible("edit_template", "template_id"),
            "select,insert,delete",
        ),
        (
            "budget",
            "template_id,amount,currency,rate_unit",
            "private.course_template_planning_budgets",
            visible("edit_template", "template_id"),
            "select,insert,update(amount,currency,rate_unit),delete",
        ),
        (
            "run",
            "id,template_id,organisation_id,time_zone,delivery_type,venue,published,archived_at,teaching_language,creation_origin",
            "public.course_runs",
            editable_run(),
            "select,insert(template_id,organisation_id,time_zone,delivery_type,venue,published,archived_at,teaching_language,creation_origin),update(template_id,time_zone,delivery_type,venue,published,archived_at,teaching_language)",
        ),
        (
            "slot",
            "id,course_run_id,starts_at,ends_at",
            "public.course_sessions",
            visible("edit_run", "course_run_id"),
            "select,insert(course_run_id,starts_at,ends_at),delete",
        ),
        (
            "exam",
            "run_id,required,updated_by",
            "private.course_exam_settings",
            Expr::col("updated_by")
                .eq(uid())
                .and(visible("edit_run", "run_id")),
            "insert",
        ),
        (
            "audit",
            "actor_id,action,resource_id,details",
            "public.audit_events",
            Expr::col("actor_id")
                .eq(uid())
                .and(Expr::col("action").is_in(["course.run.saved", "course.template.saved"])),
            "insert",
        ),
    ];
    access.install_built("edit_", gate, &definitions)
}
