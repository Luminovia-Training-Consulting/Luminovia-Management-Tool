use crate::commands::uid;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn reader_fenced_runs() -> SelectStatement {
    let active = Expr::col(("op", "status")).ne("completed").and(
        Expr::col(("op", "kind"))
            .eq("organisation")
            .and(Expr::col(("op", "target_id")).equals(("r", "organisation_id")))
            .or(Expr::col(("op", "kind"))
                .eq("course_template")
                .and(Expr::col(("op", "target_id")).equals(("r", "template_id")))),
    );
    Query::select()
        .column(("r", "id"))
        .from_as(("public", "course_runs"), "r")
        .and_where(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "deletion_operations"), "op")
                .and_where(
                    Expr::col(("op", "kind"))
                        .eq("course_run")
                        .and(Expr::col(("op", "target_id")).equals(("r", "id")))
                        .or(active),
                )
                .take(),
        ))
        .take()
}

pub(super) fn feedback_people() -> SelectStatement {
    Query::select()
        .columns([("p", "id"), ("p", "display_name")])
        .from_as(("public", "profiles"), "p")
        .and_where(Expr::col(("p", "active")))
        .and_where(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "dashboard_memberships"))
                .take(),
        ))
        .and_where(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("public", "user_roles"))
                .and_where(
                    Expr::col("user_id")
                        .equals(("p", "id"))
                        .and(Expr::col("role").is_in(["lecturer", "senior_lecturer"])),
                )
                .take(),
        ))
        .take()
}

pub(super) fn feedback_topics() -> SelectStatement {
    Query::select()
        .columns([
            ("q", "user_id"),
            ("t", "id"),
            ("t", "label_de"),
            ("t", "label_en"),
            ("q", "valid_until"),
        ])
        .from_as(("public", "lecturer_topics"), "q")
        .join_as(
            JoinType::InnerJoin,
            ("private", "feedback_people"),
            "p",
            Expr::col(("p", "id")).equals(("q", "user_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "topics"),
            "t",
            Expr::col(("t", "id")).equals(("q", "topic_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "staff_contact_visibility"),
            "v",
            Expr::col(("v", "user_id")).equals(("q", "user_id")),
        )
        .and_where(Expr::col(("q", "verified")))
        .and_where(
            Expr::col(("q", "user_id"))
                .eq(uid())
                .or(Expr::col(("v", "topics_visible")).binary(sea_query::BinOper::IsNot, false)),
        )
        .take()
}

pub(super) fn feedback_delivery() -> SelectStatement {
    let mut first = Query::select()
        .columns([("a", "lecturer_id")])
        .expr_as(Expr::col(("s", "actual_start")), "starts_at")
        .expr_as(Expr::col(("s", "actual_end")), "ends_at")
        .column(("t", "break_minutes"))
        .from_as(("public", "assignment_sessions"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("private", "feedback_people"),
            "p",
            Expr::col(("p", "id")).equals(("a", "lecturer_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "delivery_records"),
            "r",
            Expr::col(("r", "session_id"))
                .equals(("a", "id"))
                .and(Expr::col(("r", "status")).eq("confirmed")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "delivery_submissions"),
            "s",
            Expr::col(("s", "id"))
                .equals(("r", "latest_submission_id"))
                .and(
                    Expr::col(("s", "session_id"))
                        .equals(("a", "id"))
                        .and(Expr::col(("s", "lecturer_id")).equals(("a", "lecturer_id"))),
                ),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "teaching_timesheets"),
            "t",
            Expr::col(("t", "session_id")).equals(("a", "id")).and(
                Expr::col(("t", "lecturer_id"))
                    .equals(("a", "lecturer_id"))
                    .and(Expr::col(("t", "state")).eq("approved"))
                    .and(
                        Expr::col(("t", "starts_at"))
                            .equals(("s", "actual_start"))
                            .and(Expr::col(("t", "ends_at")).equals(("s", "actual_end"))),
                    ),
            ),
        )
        .take();
    let second = Query::select()
        .columns([
            ("t", "lecturer_id"),
            ("t", "starts_at"),
            ("t", "ends_at"),
            ("t", "break_minutes"),
        ])
        .from_as(("private", "teaching_timesheets"), "t")
        .join_as(
            JoinType::InnerJoin,
            ("private", "feedback_people"),
            "p",
            Expr::col(("p", "id")).equals(("t", "lecturer_id")),
        )
        .and_where(Expr::col(("t", "state")).eq("approved"))
        .and_where(
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "delivery_records"), "r")
                    .and_where(Expr::col(("r", "session_id")).equals(("t", "session_id")))
                    .take(),
            )
            .not(),
        )
        .take();
    first.union(sea_query::UnionType::All, second).take()
}

pub(super) fn feedback_runs() -> SelectStatement {
    Query::select()
        .expr(Expr::col(("r", "id")))
        .from_as(("public", "course_runs"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("private", "dashboard_memberships"),
            "m",
            Expr::col(("m", "organisation_id")).equals(("r", "organisation_id")),
        )
        .and_where(Expr::col(("r", "archived_at")).is_null())
        .and_where(
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "reader_fenced_runs"), "f")
                    .and_where(Expr::col(("f", "id")).equals(("r", "id")))
                    .take(),
            )
            .not(),
        )
        .take()
}

pub(super) fn feedback_scores() -> SelectStatement {
    let mut first = Query::select()
        .columns([("e", "id")])
        .expr_as(Expr::col(("e", "subject_id")), "lecturer_id")
        .columns([("e", "run_id"), ("e", "rater_role"), ("e", "score")])
        .from_as(("private", "course_evaluations"), "e")
        .join_as(
            JoinType::InnerJoin,
            ("private", "feedback_runs"),
            "r",
            Expr::col(("r", "id")).equals(("e", "run_id")),
        )
        .and_where(Expr::col(("e", "subject_kind")).eq("lecturer"))
        .take();
    let prior = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "course_evaluations"), "e")
        .and_where(Expr::col(("e", "run_id")).equals(("v", "course_run_id")))
        .and_where(Expr::col(("e", "user_id")).equals(("v", "reviewer_id")))
        .and_where(Expr::col(("e", "rater_role")).eq("learner"))
        .and_where(Expr::col(("e", "subject_kind")).eq("lecturer"))
        .and_where(Expr::col(("e", "subject_id")).equals(("v", "lecturer_id")))
        .take();
    let second = Query::select()
        .columns([("v", "id"), ("v", "lecturer_id"), ("v", "course_run_id")])
        .expr_as(Expr::val("learner"), "rater_role")
        .expr_as(Expr::col(("v", "rating")), "score")
        .from_as(("public", "course_reviews"), "v")
        .join_as(
            JoinType::InnerJoin,
            ("private", "feedback_runs"),
            "r",
            Expr::col(("r", "id")).equals(("v", "course_run_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_enrolments"),
            "c",
            Expr::col(("c", "course_run_id"))
                .equals(("v", "course_run_id"))
                .and(
                    Expr::col(("c", "user_id"))
                        .equals(("v", "reviewer_id"))
                        .and(Expr::col(("c", "status")).eq("completed")),
                ),
        )
        .and_where(Expr::col(("v", "deleted_at")).is_null())
        .and_where(Expr::exists(prior).not())
        .take();
    first.union(sea_query::UnionType::All, second).take()
}

pub(super) fn feedback_sessions() -> SelectStatement {
    Query::select()
        .columns([("s", "course_run_id"), ("s", "ends_at")])
        .from_as(("public", "course_sessions"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "feedback_runs"),
            "r",
            Expr::col(("r", "id")).equals(("s", "course_run_id")),
        )
        .take()
}
