use crate::commands::selected_uuid;
use sea_query::JoinType::{CrossJoin, InnerJoin};
use sea_query::{Asterisk, Expr, ExprTrait, Query, SelectStatement};

fn c(alias: &'static str, field: &'static str) -> Expr {
    Expr::col((alias, field))
}
fn source(table: &'static str, alias: &'static str) -> SelectStatement {
    Query::select()
        .expr(1)
        .from_as(("private", table), alias)
        .take()
}
fn kind(name: &'static str) -> Expr {
    c("a", "kind").eq(name)
}
fn route(name: &'static str) -> Expr {
    c("a", "route").eq(name)
}

fn workspace_writer() -> Expr {
    let operation = |notice, action| kind(notice).and(c("w", "operation").eq(action));
    let staff = || c("w", "staff");
    let premium = || c("w", "premium");
    let learner = || c("w", "learner");
    let gates = operation("course_preparation_updated", "preparation_toggle")
        .and(staff())
        .or(operation("course_question", "question")
            .and(premium())
            .and(staff().or(learner())))
        .or(operation("course_answer", "answer")
            .and(premium())
            .and(staff()))
        .or(operation("course_resource_shared", "resource_share").and(staff().or(c("w", "client"))))
        .or(operation("course_quiz_published", "quiz_config")
            .and(premium())
            .and(staff()))
        .or(operation("course_attendance_updated", "attendance_verify")
            .and(premium())
            .and(staff())
            .and(c("w", "session_key").equals(("a", "row_id")))
            .and(c("w", "subject").equals(("a", "person"))))
        .or(operation("course_completion_issued", "completion_issue")
            .and(premium())
            .and(learner()))
        .or(operation("course_completion_revoked", "completion_revoke")
            .and(premium())
            .and(staff()));
    Expr::exists(
        source("ws_writer", "w")
            .and_where(c("w", "id").equals(("a", "run_id")))
            .and_where(c("w", "actor").equals(("a", "actor")))
            .and_where(gates)
            .take(),
    )
}
fn worksheet() -> Expr {
    let premium = source("company_premium_settings", "p")
        .join_as(
            InnerJoin,
            ("public", "organisations"),
            "o",
            c("o", "id")
                .equals(("p", "organisation_id"))
                .and(c("o", "archived_at").is_null()),
        )
        .and_where(c("p", "organisation_id").equals(("r", "organisation_id")))
        .and_where(c("p", "enabled"))
        .and_where(c("p", "activation"))
        .take();
    let external = c("a", "licensed").and(c("a", "kind").is_in([
        "course_resource_shared",
        "course_attendance_updated",
        "course_completion_issued",
        "course_completion_revoked",
    ]));
    Expr::case(
        c("a", "internal"),
        c("i", "enabled").and(Expr::exists(premium)),
    )
    .finally(external)
    .into()
}
fn scoped(gate: Expr) -> SelectStatement {
    Query::select()
        .column(("a", Asterisk))
        .column(("r", "organisation_id"))
        .expr_as(worksheet(), "workspace_enabled")
        .from_as(("private", "learning_notice_request"), "a")
        .join_as(
            InnerJoin,
            ("public", "course_runs"),
            "r",
            c("r", "id").equals(("a", "run_id")),
        )
        .join_as(
            CrossJoin,
            ("private", "reader_installation"),
            "i",
            Expr::val(true),
        )
        .and_where(c("a", "resource_id").is_not_null())
        .and_where(gate)
        .take()
}

pub(super) fn scope_workspace() -> SelectStatement {
    scoped(
        c("a", "route")
            .is_in([
                "/rpc/course_workspace_action",
                "/rpc/academy_learning_action",
            ])
            .and(workspace_writer()),
    )
}

pub(super) fn scope_session_attendance() -> SelectStatement {
    let attendance = source("att_session", "s")
        .and_where(c("s", "run_id").equals(("a", "run_id")))
        .and_where(c("s", "id").equals(("a", "row_id")))
        .and_where(c("s", "user_key").equals(("a", "person")))
        .take();
    scoped(
        c("a", "route")
            .is_in([
                "/rpc/save_course_session_attendance",
                "/rpc/import_course_session_attendance",
            ])
            .and(kind("course_attendance_updated"))
            .and(Expr::exists(attendance)),
    )
}

fn assessment_exists() -> Expr {
    Expr::exists(
        source("assessment_course", "s")
            .and_where(c("s", "id").equals(("a", "run_id")))
            .and_where(c("s", "staff"))
            .and_where(c("s", "writable"))
            .take(),
    )
}

pub(super) fn scope_bank_quiz() -> SelectStatement {
    scoped(
        route("/rpc/course_question_bank_action")
            .and(kind("course_quiz_published"))
            .and(assessment_exists()),
    )
}

pub(super) fn scope_exam() -> SelectStatement {
    scoped(
        route("/rpc/course_text_exam_action")
            .and(kind("course_text_exam_graded"))
            .and(assessment_exists()),
    )
}

pub(super) fn scope_weighted() -> SelectStatement {
    let grading = source("grading_subject", "s")
        .and_where(c("s", "run").equals(("a", "run_id")))
        .and_where(c("s", "user_id").equals(("a", "person")))
        .and_where(c("s", "assessor"))
        .and_where(c("s", "writable"))
        .take();
    scoped(
        route("/rpc/course_weighted_gradebook_command")
            .and(kind("course_weighted_grade_released"))
            .and(Expr::exists(grading)),
    )
}

pub(super) fn scope_enrolled() -> SelectStatement {
    let target = source("enrol_target", "s")
        .and_where(c("s", "id").equals(("a", "run_id")))
        .and_where(c("s", "person").equals(("a", "person")))
        .take();
    scoped(
        kind("academy_course_enrolled")
            .and(c("a", "internal").not())
            .and(c("a", "licensed"))
            .and(route("/rpc/manage_course_enrolment"))
            .and(Expr::exists(target)),
    )
}

pub(super) fn scope_participant_enrolled() -> SelectStatement {
    let assignment = source("participant_target", "s")
        .and_where(c("s", "org").equals(("r", "organisation_id")))
        .and_where(c("s", "target").equals(("a", "person")))
        .and_where(selected_uuid(c("r", "id"), "luminovia.participant_runs"))
        .take();
    scoped(
        kind("academy_course_enrolled")
            .and(c("a", "internal").not())
            .and(c("a", "licensed"))
            .and(route("/rpc/assign_company_participant_courses"))
            .and(c("r", "archived_at").is_null())
            .and(Expr::exists(assignment)),
    )
}

pub(super) fn scope_assigned() -> SelectStatement {
    let coursework = source("coursework_scope", "s")
        .and_where(c("s", "id").equals(("a", "run_id")))
        .and_where(c("s", "task").equals(("a", "resource_id")))
        .and_where(c("s", "writable"))
        .and_where(c("s", "staff").or(c("s", "editor")))
        .take();
    scoped(
        route("/rpc/course_assignment_action")
            .and(kind("course_assignment_published"))
            .and(c("a", "internal").or(c("a", "licensed")))
            .and(Expr::exists(coursework)),
    )
}

pub(super) fn learning_notice_scope() -> SelectStatement {
    let select_all = |view: &'static str| {
        Query::select()
            .column(Asterisk)
            .from(("private", view))
            .take()
    };
    let mut query = select_all("learning_notice_scope_workspace");
    for view in [
        "learning_notice_scope_session_attendance",
        "learning_notice_scope_bank_quiz",
        "learning_notice_scope_weighted",
        "learning_notice_scope_exam",
        "learning_notice_scope_enrolled",
        "learning_notice_scope_participant_enrolled",
        "learning_notice_scope_assigned",
    ] {
        query.union(sea_query::UnionType::All, select_all(view));
    }
    query
}
