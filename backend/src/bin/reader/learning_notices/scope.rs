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
pub(super) fn learning_notice_scope() -> SelectStatement {
    let attendance = source("att_session", "s")
        .and_where(c("s", "run_id").equals(("a", "run_id")))
        .and_where(c("s", "id").equals(("a", "row_id")))
        .and_where(c("s", "user_key").equals(("a", "person")))
        .take();
    let assessment = source("assessment_course", "s")
        .and_where(c("s", "id").equals(("a", "run_id")))
        .and_where(c("s", "staff"))
        .and_where(c("s", "writable"))
        .take();
    let grading = source("grading_subject", "s")
        .and_where(c("s", "run").equals(("a", "run_id")))
        .and_where(c("s", "user_id").equals(("a", "person")))
        .and_where(c("s", "assessor"))
        .and_where(c("s", "writable"))
        .take();
    let target = source("enrol_target", "s")
        .and_where(c("s", "id").equals(("a", "run_id")))
        .and_where(c("s", "person").equals(("a", "person")))
        .take();
    let assignment = source("participant_target", "s")
        .and_where(c("s", "org").equals(("r", "organisation_id")))
        .and_where(c("s", "target").equals(("a", "person")))
        .and_where(selected_uuid(c("r", "id"), "luminovia.participant_runs"))
        .take();
    let enrolment = kind("academy_course_enrolled")
        .and(c("a", "internal").not())
        .and(c("a", "licensed"))
        .and(
            route("/rpc/manage_course_enrolment")
                .and(Expr::exists(target))
                .or(route("/rpc/assign_company_participant_courses")
                    .and(c("r", "archived_at").is_null())
                    .and(Expr::exists(assignment))),
        );
    let coursework = source("coursework_scope", "s")
        .and_where(c("s", "id").equals(("a", "run_id")))
        .and_where(c("s", "task").equals(("a", "resource_id")))
        .and_where(c("s", "writable"))
        .and_where(c("s", "staff").or(c("s", "editor")))
        .take();
    let gates = c("a", "route")
        .is_in([
            "/rpc/course_workspace_action",
            "/rpc/academy_learning_action",
        ])
        .and(workspace_writer())
        .or(c("a", "route")
            .is_in([
                "/rpc/save_course_session_attendance",
                "/rpc/import_course_session_attendance",
            ])
            .and(kind("course_attendance_updated"))
            .and(Expr::exists(attendance)))
        .or(route("/rpc/course_question_bank_action")
            .and(kind("course_quiz_published"))
            .and(Expr::exists(assessment.clone())))
        .or(route("/rpc/course_text_exam_action")
            .and(kind("course_text_exam_graded"))
            .and(Expr::exists(assessment)))
        .or(route("/rpc/course_weighted_gradebook_command")
            .and(kind("course_weighted_grade_released"))
            .and(Expr::exists(grading)))
        .or(enrolment)
        .or(route("/rpc/course_assignment_action")
            .and(kind("course_assignment_published"))
            .and(c("a", "internal").or(c("a", "licensed")))
            .and(Expr::exists(coursework)));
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
        .and_where(gates)
        .take()
}
