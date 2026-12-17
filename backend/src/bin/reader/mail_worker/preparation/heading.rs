use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement, UnionType};

pub(super) fn statement() -> SelectStatement {
    let mut assignment_change = Query::select()
        .column(("j", "title"))
        .expr_as(Expr::val(None::<String>).cast_as("uuid"), "job_id")
        .from_as(("private", "relay_recipient"), "n")
        .join_as(
            JoinType::InnerJoin,
            ("private", "assignment_change_requests"),
            "x",
            Expr::col(("x", "id")).equals(("n", "resource_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id")).equals(("x", "claim_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("c", "job_id")),
        )
        .and_where(Expr::col(("n", "kind")).eq("assignment_change"))
        .and_where(Expr::col(("n", "assignment_change_state")).is_not_null())
        .take();
    let enrolled_course = Query::select()
        .column(("t", "title"))
        .expr(Expr::val(None::<String>).cast_as("uuid"))
        .from_as(("private", "relay_recipient"), "n")
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id"))
                .equals(("n", "resource_id"))
                .and(Expr::col(("r", "archived_at")).is_null()),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_templates"),
            "t",
            Expr::col(("t", "id")).equals(("r", "template_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_enrolments"),
            "e",
            Expr::col(("e", "course_run_id"))
                .equals(("r", "id"))
                .and(Expr::col(("e", "user_id")).equals(("n", "user_id")))
                .and(Expr::col(("e", "status")).eq("enrolled")),
        )
        .and_where(
            Expr::col(("n", "kind")).is_in(["academy_course_enrolled", "course_schedule_changed"]),
        )
        .take();
    let claim_job = Query::select()
        .column(("j", "title"))
        .column(("j", "id"))
        .from_as(("private", "relay_recipient"), "n")
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "lecturer_id")).equals(("n", "user_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("c", "job_id")),
        )
        .and_where(
            Expr::col(("n", "kind"))
                .is_in(["claim_confirmed", "claim_cancelled"])
                .and(Expr::col(("c", "id")).equals(("n", "resource_id")))
                .or(Expr::col(("n", "kind"))
                    .eq("session_reminder")
                    .and(Expr::exists(
                        Query::select()
                            .expr(Expr::val(1))
                            .from_as(("public", "assignment_sessions"), "a")
                            .and_where(Expr::col(("a", "id")).equals(("n", "resource_id")))
                            .and_where(Expr::col(("a", "claim_id")).equals(("c", "id")))
                            .take(),
                    ))),
        )
        .take();
    let matching_job = Query::select()
        .column(("j", "title"))
        .column(("j", "id"))
        .from_as(("private", "relay_recipient"), "n")
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("n", "resource_id")),
        )
        .and_where(Expr::col(("n", "kind")).is_in(["job_matching", "job_reopened"]))
        .take();
    assignment_change
        .union(UnionType::All, enrolled_course)
        .union(UnionType::All, claim_job)
        .union(UnionType::All, matching_job)
        .take()
}
