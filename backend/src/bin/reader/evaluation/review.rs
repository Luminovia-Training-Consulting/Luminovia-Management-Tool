//! Course review projections for enrolled clients and course staff.
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn review_courses() -> SelectStatement {
    let lms = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "reader_lms_clients"), "c")
        .and_where(Expr::col(("c", "organisation_id")).equals(("r", "organisation_id")))
        .take();
    let completed = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "course_enrolments"), "e")
        .join_as(
            JoinType::InnerJoin,
            ("public", "user_roles"),
            "u",
            Expr::col(("u", "user_id"))
                .equals(("e", "user_id"))
                .and(Expr::col(("u", "role")).eq("participant")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("auth", "users"),
            "a",
            Expr::col(("a", "id"))
                .equals(("e", "user_id"))
                .and(Expr::col(("a", "email_confirmed_at")).is_not_null()),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "company_participant_memberships"),
            "l",
            Expr::col(("l", "user_id"))
                .equals(("e", "user_id"))
                .and(Expr::col(("l", "organisation_id")).equals(("r", "organisation_id")))
                .and(Expr::col(("l", "status")).eq("active")),
        )
        .and_where(Expr::col(("e", "user_id")).eq(crate::commands::uid()))
        .and_where(Expr::col(("e", "course_run_id")).equals(("r", "id")))
        .and_where(Expr::col(("e", "status")).eq("completed"))
        .take();
    Query::select()
        .column(("r", "id"))
        .column(("t", "title"))
        .from_as(("public", "course_runs"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_templates"),
            "t",
            Expr::col(("t", "id")).equals(("r", "template_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "profile_premium"),
            "m",
            Expr::col(("m", "id")).equals(("r", "organisation_id")),
        )
        .and_where(Expr::col(("r", "archived_at")).is_null())
        .and_where(Expr::exists(lms).or(Expr::exists(completed)))
        .take()
}
pub(super) fn review_teachers() -> SelectStatement {
    Query::select()
        .expr_as(Expr::col(("r", "id")), "run_id")
        .column(("p", "id"))
        .column(("p", "display_name"))
        .expr_as(
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("public", "user_roles"), "u")
                    .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
                    .and_where(Expr::col(("u", "role")).is_in([
                        "lecturer",
                        "senior_lecturer",
                        "admin",
                        "owner",
                        "management",
                    ]))
                    .take(),
            ),
            "staff",
        )
        .from_as(("private", "review_courses"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "course_run_id")).equals(("r", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "job_id"))
                .equals(("j", "id"))
                .and(Expr::col(("c", "status")).eq("confirmed")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("c", "lecturer_id")).and(
                Expr::col(("p", "active")).and(Expr::col(("p", "id")).ne(crate::commands::uid())),
            ),
        )
        .take()
}
pub(super) fn review_dates() -> SelectStatement {
    Query::select()
        .columns([("s", "course_run_id"), ("s", "ends_at")])
        .from_as(("public", "course_sessions"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "review_courses"),
            "c",
            Expr::col(("c", "id")).equals(("s", "course_run_id")),
        )
        .take()
}
pub(super) fn review_mine() -> SelectStatement {
    Query::select()
        .columns([
            ("v", "id"),
            ("v", "course_run_id"),
            ("v", "lecturer_id"),
            ("v", "rating"),
            ("v", "comment"),
            ("v", "version"),
            ("v", "deleted_at"),
        ])
        .from_as(("public", "course_reviews"), "v")
        .join_as(
            JoinType::InnerJoin,
            ("private", "review_courses"),
            "c",
            Expr::col(("c", "id")).equals(("v", "course_run_id")),
        )
        .and_where(Expr::col(("v", "reviewer_id")).eq(crate::commands::uid()))
        .take()
}
