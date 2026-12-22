//! Company editors can access uncommitted drafts owned by their company.
//! Scope checks use presence only, never participant or contract details.
use crate::{
    Projection,
    commands::{path, scalar_field},
};
use sea_query::{
    Expr, ExprTrait,
    JoinType::{InnerJoin, LeftJoin},
    Query, SelectStatement,
};
mod write {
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
}
pub(super) use write::commands;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("editor_actor", actor()),
    built_view!("editor_companies", companies()),
    built_view!("editor_templates", templates()),
    built_view!("editor_runs", runs()),
    built_view!("editor_slots", slots()),
    built_view!("editor_bindings", bindings()),
    built_view!("editor_client_drafts", drafts()),
];
fn col(a: &'static str, k: &'static str) -> Expr {
    Expr::col((a, k))
}
fn manager() -> Expr {
    scalar_field("editor_actor", "manager")
}

fn actor() -> SelectStatement {
    let membership = Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "dashboard_memberships"))
            .take(),
    );
    let internal = Expr::col("internal").and(Expr::col("courses").or(membership));
    let academy = Expr::col("internal")
        .not()
        .and(Expr::col("courses"))
        .and(path().is_in([
            "/rpc/course_creator_draft_action",
            "/rpc/academy_create_course_draft",
        ]));
    Query::select()
        .expr_as(Expr::col("courses"), "manager")
        .column("jobs")
        .from(("private", "work_actor"))
        .and_where(internal.or(academy))
        .take()
}
fn companies() -> SelectStatement {
    let member = Query::select()
        .expr(1)
        .from(("private", "dashboard_memberships"))
        .and_where(Expr::col("organisation_id").equals(("o", "id")))
        .take();
    Query::select()
        .column(("o", "id"))
        .from_as(("public", "organisations"), "o")
        .from_as(("private", "editor_actor"), "a")
        .and_where(col("o", "archived_at").is_null())
        .and_where(col("a", "manager").or(Expr::exists(member)))
        .take()
}
fn owner(template: &'static str) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "editor_companies"), "o")
            .and_where(col("o", "id").equals((template, "owner_organisation_id")))
            .take(),
    )
}
fn templates() -> SelectStatement {
    Query::select()
        .columns(
            [
                "id",
                "owner_organisation_id",
                "exam_required",
                "archived_at",
                "building_block_id",
                "building_block_source_id",
            ]
            .map(|k| ("t", k)),
        )
        .from_as(("public", "course_templates"), "t")
        .from_as(("private", "editor_actor"), "a")
        .and_where(col("a", "manager").or(owner("t")))
        .take()
}
fn independent(template: &'static str) -> Expr {
    col(template, "building_block_id")
        .is_null()
        .and(col(template, "building_block_source_id").is_null())
}
fn unlinked(run: &'static str, table: &'static str) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", table), "link")
            .and_where(col("link", "course_run_id").equals((run, "id")))
            .take(),
    )
    .not()
}
fn uncommitted(run: &'static str) -> Expr {
    col(run, "published")
        .not()
        .and(col(run, "creation_origin").eq("company"))
        .and(unlinked(run, "course_enrolments"))
}
fn company_draft() -> Expr {
    col("r", "organisation_id")
        .equals(("t", "owner_organisation_id"))
        .and(uncommitted("r"))
        .and(independent("t"))
        .and(unlinked("r", "jobs"))
}
fn with_template(schema: &'static str, table: &'static str) -> SelectStatement {
    Query::select()
        .from_as((schema, table), "r")
        .join_as(
            InnerJoin,
            ("private", "editor_templates"),
            "t",
            col("t", "id").equals(("r", "template_id")),
        )
        .take()
}
fn runs() -> SelectStatement {
    with_template("public", "course_runs")
        .columns(
            [
                "id",
                "organisation_id",
                "template_id",
                "creation_origin",
                "time_zone",
                "delivery_type",
                "venue",
                "teaching_language",
                "published",
                "archived_at",
            ]
            .map(|k| ("r", k)),
        )
        .join_as(InnerJoin, ("private", "editor_actor"), "a", Expr::val(true))
        .and_where(col("a", "manager").or(company_draft()))
        .take()
}
fn slots() -> SelectStatement {
    Query::select()
        .columns(["id", "course_run_id", "starts_at", "ends_at"].map(|k| ("s", k)))
        .from_as(("public", "course_sessions"), "s")
        .join_as(
            InnerJoin,
            ("private", "editor_runs"),
            "r",
            col("r", "id").equals(("s", "course_run_id")),
        )
        .take()
}
fn bindings() -> SelectStatement {
    with_template("public", "course_runs")
        .columns([
            ("r", "template_id"),
            ("r", "organisation_id"),
            ("r", "published"),
            ("r", "archived_at"),
            ("j", "status"),
        ])
        .join_as(
            LeftJoin,
            ("public", "jobs"),
            "j",
            col("j", "course_run_id").equals(("r", "id")),
        )
        .and_where(manager().or(col("r", "organisation_id").equals(("t", "owner_organisation_id"))))
        .take()
}
fn drafts() -> SelectStatement {
    with_template("private", "editor_runs")
        .column(("r", "id"))
        .join_as(
            InnerJoin,
            ("private", "dashboard_memberships"),
            "m",
            col("m", "organisation_id").equals(("r", "organisation_id")),
        )
        .and_where(col("t", "archived_at").is_null())
        .and_where(company_draft())
        .take()
}
#[test]
fn client_drafts_require_ownership_and_no_commitments() {
    let sql = drafts().to_string(sea_query::PostgresQueryBuilder);
    for term in [
        "dashboard_memberships",
        "owner_organisation_id",
        "course_enrolments",
        "jobs",
        "building_block_source_id",
        "archived_at",
    ] {
        assert!(sql.contains(term), "{sql}");
    }
}
