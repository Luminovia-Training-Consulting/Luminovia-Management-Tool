//! Pin inputs are transaction-local. Scope must be established even when a
//! course has no published content or completion policy yet.
use crate::commands::{path, selected_uuid, setting, setting_uuid};
use sea_query::{
    Expr, ExprTrait,
    JoinType::{InnerJoin, LeftJoin},
    Query, SelectStatement, UnionType,
};

fn enrolment() -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "enrol_target"), "e")
            .and_where(Expr::col(("e", "id")).equals(("t", "run_id")))
            .and_where(Expr::col(("e", "person")).equals(("t", "learner_id")))
            .take(),
    )
}
fn company() -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "participant_target"), "a")
            .join_as(
                InnerJoin,
                ("public", "course_runs"),
                "r",
                Expr::col(("r", "id"))
                    .equals(("t", "run_id"))
                    .and(Expr::col(("r", "organisation_id")).equals(("a", "org")))
                    .and(Expr::col(("r", "archived_at")).is_null()),
            )
            .and_where(Expr::col(("a", "target")).equals(("t", "learner_id")))
            .and_where(selected_uuid(
                Expr::col(("r", "id")),
                "luminovia.participant_runs",
            ))
            .take(),
    )
}
fn program() -> Expr {
    let run = Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "paths_activation"))
            .and_where(Expr::col("run").equals(("t", "run_id")))
            .take(),
    );
    let learner = Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "paths_person"))
            .and_where(Expr::col("id").equals(("t", "learner_id")))
            .take(),
    );
    let writable = Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "paths_actor"))
            .and_where(Expr::col("writable"))
            .take(),
    );
    run.and(learner).and(writable)
}
pub(super) fn scope() -> SelectStatement {
    let target = Query::select()
        .expr_as(setting_uuid("luminovia.pin_run"), "run_id")
        .expr_as(setting_uuid("luminovia.pin_learner"), "learner_id")
        .expr_as(setting("luminovia.pin_status"), "status")
        .expr_as(setting("luminovia.pin_operation"), "operation")
        .expr_as(path(), "route")
        .from(("private", "reader_identity"))
        .and_where(Expr::col("operational").or(Expr::col("participant")))
        .take();
    let route = Expr::col(("t", "route"));
    let enrolled = Expr::col(("t", "status")).eq("enrolled");
    let direct = route
        .clone()
        .eq("/rpc/manage_course_enrolment")
        .and(enrolment());
    let assigned = route
        .clone()
        .eq("/rpc/assign_company_participant_courses")
        .and(enrolled.clone())
        .and(company());
    let path = route
        .is_in([
            "/rpc/enrol_learning_program",
            "/rpc/start_learning_program_course",
        ])
        .and(Expr::col(("t", "operation")).eq("insert-v1"))
        .and(enrolled)
        .and(program());
    Query::select()
        .columns([("t", "run_id"), ("t", "learner_id"), ("t", "operation")])
        .from_subquery(target, "t")
        .and_where(Expr::col(("t", "status")).is_in(["enrolled", "completed"]))
        .and_where(Expr::col(("t", "operation")).is_in(["insert-v1", "update-v1"]))
        .and_where(direct.or(assigned).or(path))
        .take()
}
pub(super) fn versions() -> SelectStatement {
    let empty = Expr::val(Option::<i32>::None).cast_as("integer");
    let policies = Query::select()
        .expr(empty.clone())
        .column(("p", "version"))
        .from_as(("private", "course_completion_policies"), "p")
        .and_where(Expr::col(("p", "run_id")).equals(("t", "run_id")))
        .and_where(Expr::col(("t", "operation")).eq("insert-v1"))
        .take();
    let revisions = Query::select()
        .expr_as(Expr::col(("c", "version")), "content")
        .expr_as(empty, "completion_policy")
        .from_as(("private", "course_content_revisions"), "c")
        .and_where(Expr::col(("c", "course_run_id")).equals(("t", "run_id")))
        .union(UnionType::All, policies)
        .take();
    Query::select()
        .columns([("v", "content"), ("v", "completion_policy")])
        .from_as(("private", "learning_pin_scope"), "t")
        .join_lateral(LeftJoin, revisions, "v", Expr::val(true))
        .take()
}
