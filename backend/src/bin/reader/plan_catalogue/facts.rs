//! Selected lecturer and idempotent course import facts.
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn plan_cat_quote() -> SelectStatement {
    Query::select()
        .column(("p", "id"))
        .expr_as(Expr::col(("l", "version")).cast_as("int"), "version")
        .expr_as(
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("public", "user_roles"), "u")
                    .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
                    .and_where(Expr::col(("u", "role")).eq("senior_lecturer"))
                    .take(),
            ),
            "senior",
        )
        .expr_as(
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "company_lecturer_blocks"), "b")
                    .and_where(Expr::col(("b", "organisation_id")).equals(("a", "company")))
                    .and_where(Expr::col(("b", "lecturer_id")).equals(("p", "id")))
                    .and_where(Expr::col(("b", "blocked")))
                    .take(),
            ),
            "blocked",
        )
        .from_as(("public", "profiles"), "p")
        .join_as(
            JoinType::InnerJoin,
            ("private", "plan_cat_actor"),
            "a",
            Expr::col(("a", "jobs")).and(Expr::col(("a", "courses"))),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "lecturer_compensation"),
            "l",
            Expr::col(("l", "user_id")).equals(("p", "id")),
        )
        .and_where(
            Expr::col(("p", "id")).eq(crate::commands::setting_uuid("luminovia.plan_lecturer")),
        )
        .and_where(Expr::col(("p", "active")))
        .take()
}
pub(super) fn plan_cat_previous() -> SelectStatement {
    let exists = |table: &'static str, field: &'static str| {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("public", table), "x")
                .and_where(Expr::col(("x", "id")).equals(("r", field)))
                .take(),
        )
    };
    Query::select()
        .columns([("r", "request_digest"), ("r", "job_id")])
        .expr_as(
            Expr::col(("r", "template_id"))
                .is_null()
                .or(exists("course_templates", "template_id"))
                .and(
                    Expr::col(("r", "course_run_id"))
                        .is_null()
                        .or(exists("course_runs", "course_run_id")),
                )
                .and(
                    Expr::col(("r", "job_id"))
                        .is_null()
                        .or(exists("jobs", "job_id")),
                ),
            "available",
        )
        .columns([
            ("r", "template_id"),
            ("r", "course_run_id"),
            ("r", "published"),
        ])
        .expr_as(
            exists("course_templates", "template_id"),
            "template_present",
        )
        .expr_as(exists("course_runs", "course_run_id"), "run_present")
        .expr_as(exists("jobs", "job_id"), "job_present")
        .from_as(("private", "course_json_import_receipts"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("private", "plan_cat_actor"),
            "a",
            Expr::col(("a", "actor"))
                .equals(("r", "actor_id"))
                .and(Expr::col(("a", "request_id")).equals(("r", "request_id"))),
        )
        .and_where(
            Expr::col(("a", "management"))
                .and(Expr::col(("a", "courses")))
                .and(
                    Expr::col(("r", "job_id"))
                        .is_null()
                        .or(Expr::col(("a", "jobs"))),
                ),
        )
        .take()
}
pub(super) fn plan_cat_assigned() -> SelectStatement {
    Query::select()
        .columns([
            ("j", "id"),
            ("j", "course_run_id"),
            ("c", "lecturer_id"),
            ("p", "display_name"),
        ])
        .from_as(("public", "job_claims"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("c", "job_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("c", "lecturer_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "reader_job_owners"),
            "o",
            Expr::col(("o", "job_id")).equals(("j", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "plan_cat_actor"),
            "a",
            Expr::col(("a", "company"))
                .equals(("o", "organisation_id"))
                .and(
                    Expr::col(("a", "management"))
                        .and(Expr::col(("a", "jobs")).and(Expr::col(("a", "courses")))),
                ),
        )
        .and_where(Expr::col(("c", "status")).eq("confirmed"))
        .and_where(Expr::col(("a", "request_id")).is_not_null())
        .take()
}
