//! Course readiness projections keep the reader's existing run boundaries.
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn start_run_times() -> SelectStatement {
    Query::select()
        .columns([("s", "course_run_id"), ("s", "starts_at"), ("s", "ends_at")])
        .from_as(("public", "course_sessions"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "start_run_index_v2"),
            "r",
            Expr::col(("r", "id")).equals(("s", "course_run_id")),
        )
        .take()
}

pub(super) fn start_staff() -> SelectStatement {
    let internal_manager = Query::select()
        .expr(Expr::col("manager").and(Expr::col("internal")))
        .from(("private", "start_actor"))
        .take();
    Query::select()
        .column(("p", "id"))
        .expr_as(Expr::col(("p", "display_name")), "name")
        .from_as(("public", "profiles"), "p")
        .and_where(Expr::col(("p", "active")))
        .and_where(Expr::SubQuery(None, Box::new(internal_manager.into())))
        .and_where(crate::training_dao::permission("courses.manage"))
        .take()
}

fn visible_run(query: &mut SelectStatement, alias: &'static str) -> SelectStatement {
    query
        .join_as(
            JoinType::InnerJoin,
            ("private", "readiness_runs"),
            "r",
            Expr::col(("r", "id")).equals((alias, "course_run_id")),
        )
        .take()
}

pub(super) fn start_settings() -> SelectStatement {
    let fields = [
        "course_run_id",
        "version",
        "materials_required",
        "customer_required",
        "contact_required",
        "agreement_required",
        "instructions_required",
        "instructions",
        "instruction_version",
        "meeting_url",
        "preparation_deadline",
        "confirmed_schedule",
        "confirmed_staffing",
    ];
    visible_run(
        Query::select()
            .columns(fields.map(|name| ("s", name)))
            .from_as(("private", "course_readiness_settings"), "s"),
        "s",
    )
}

pub(super) fn start_tasks() -> SelectStatement {
    visible_run(
        Query::select()
            .columns([
                ("t", "course_run_id"),
                ("t", "id"),
                ("t", "title"),
                ("t", "required"),
                ("t", "responsible_user_id"),
            ])
            .expr_as(Expr::col(("p", "display_name")), "responsible_name")
            .columns([
                ("t", "due_at"),
                ("t", "completed_at"),
                ("t", "version"),
                ("t", "created_at"),
            ])
            .from_as(("private", "course_readiness_tasks"), "t"),
        "t",
    )
    .join_as(
        JoinType::InnerJoin,
        ("public", "profiles"),
        "p",
        Expr::col(("p", "id")).equals(("t", "responsible_user_id")),
    )
    .and_where(Expr::col(("t", "archived_at")).is_null())
    .take()
}

pub(super) fn start_jobs() -> SelectStatement {
    visible_run(
        Query::select()
            .columns([
                ("j", "course_run_id"),
                ("j", "id"),
                ("j", "title"),
                ("j", "created_at"),
            ])
            .from_as(("public", "jobs"), "j")
            .join_as(
                JoinType::InnerJoin,
                ("private", "reader_visible_jobs"),
                "v",
                Expr::col(("v", "id")).equals(("j", "id")),
            ),
        "j",
    )
}

pub(super) fn start_preparation() -> SelectStatement {
    let teaching = Query::select()
        .column("course_run_id")
        .from(("private", "start_teaching"))
        .take();
    Query::select()
        .columns(["run_id", "done"])
        .from(("private", "course_preparation_items"))
        .and_where(Expr::col("run_id").in_subquery(teaching))
        .take()
}

#[test]
fn readiness_jobs_require_both_permissions() {
    let sql = start_jobs().to_string(sea_query::PostgresQueryBuilder);
    assert!(sql.contains("reader_visible_jobs") && sql.contains("readiness_runs"));
}
