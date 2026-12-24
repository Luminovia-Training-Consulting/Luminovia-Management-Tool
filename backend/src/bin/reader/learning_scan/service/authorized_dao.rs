use super::{column, existence_query};
use sea_query::JoinType::InnerJoin;
use sea_query::{Asterisk, Expr, ExprTrait, Query, SelectStatement};

fn package(table: &'static str) -> Expr {
    let source = existence_query("private", table, "x")
        .and_where(column("x", "version_id").equals(("w", "version_id")))
        .and_where(column("x", "withdrawn_at").is_null())
        .take();
    column("w", "manager")
        .or(column("w", "teacher"))
        .and(Expr::exists(source))
}
fn portfolio() -> Expr {
    let actor_roles = existence_query("public", "user_roles", "u")
        .and_where(column("u", "user_id").equals(("w", "actor")))
        .take();
    let role = |predicate| Expr::exists(actor_roles.clone().and_where(predicate).take());
    column("w", "verified").and(
        role(column("u", "role").is_in([
            "owner",
            "admin",
            "management",
            "lecturer",
            "senior_lecturer",
            "client",
        ]))
        .or(role(column("u", "role").eq("participant"))
            .and(role(column("u", "role").ne("participant")).not())),
    )
}
fn chat() -> Expr {
    let member = existence_query("public", "chat_rooms", "r")
        .join_as(
            InnerJoin,
            ("public", "chat_members"),
            "m",
            column("m", "room_id").equals(("r", "id")),
        )
        .and_where(column("r", "id").equals(("w", "room_id")))
        .and_where(column("r", "course_run_id").equals(("w", "run_id")))
        .and_where(column("r", "kind").eq("participant_course"))
        .and_where(column("m", "user_id").equals(("w", "actor")))
        .and_where(column("m", "removed_at").is_null())
        .take();
    column("w", "premium")
        .and(
            column("w", "manager")
                .or(column("w", "teacher"))
                .or(column("w", "verified").and(column("w", "learner"))),
        )
        .and(Expr::exists(member))
}
fn material() -> Expr {
    let purpose = column("w", "purpose");
    let session = existence_query("public", "course_sessions", "s")
        .and_where(column("s", "id").equals(("w", "session_id")))
        .and_where(column("s", "course_run_id").equals(("w", "run_id")))
        .take();
    let exam = existence_query("private", "course_exam_settings", "e")
        .and_where(column("e", "run_id").equals(("w", "run_id")))
        .and_where(column("e", "required"))
        .take();
    let allowed_purpose: Expr = Expr::case(
        purpose.clone().eq("attendance_evidence"),
        Expr::exists(session),
    )
    .finally(
        purpose
            .clone()
            .is_in(["student_exam", "exam_staff"])
            .and(Expr::exists(exam)),
    )
    .into();
    let premium = column("w", "premium")
        .and(
            column("w", "manager").or(column("w", "teacher")).or(purpose
                .clone()
                .ne("exam_staff")
                .and(column("w", "client"))
                .and(column("w", "mixed").not())),
        )
        .and(allowed_purpose);
    Expr::case(
        purpose.eq("material"),
        column("w", "manager")
            .or(column("w", "teacher"))
            .or(column("w", "client")),
    )
    .finally(premium)
    .into()
}
pub(super) fn statement() -> SelectStatement {
    let kind = column("w", "kind");
    let allowed: Expr = Expr::case(kind.clone().eq("portfolio_evidence"), portfolio())
        .case(
            kind.clone().eq("h5p_package"),
            package("course_h5p_packages"),
        )
        .case(
            kind.clone().eq("scorm_package"),
            package("course_scorm_packages"),
        )
        .case(kind.clone().eq("chat"), chat())
        .case(kind.clone().eq("material"), material())
        .case(
            kind.eq("participant_submission"),
            super::submission_gate::allowed(),
        )
        .finally(false)
        .into();
    Query::select()
        .column(("w", Asterisk))
        .from_as(("private", "learning_worker_facts"), "w")
        .and_where(allowed)
        .take()
}
