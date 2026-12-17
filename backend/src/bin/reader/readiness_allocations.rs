//! Assignment allocations scoped to readiness management and the current lecturer.
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

fn role(predicate: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "user_roles"), "u")
            .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
            .and_where(predicate)
            .take(),
    )
}

pub(super) fn start_allocations() -> SelectStatement {
    let allowed = Query::select()
        .column("id")
        .from(("private", "start_allowed"))
        .take();
    let request = Expr::from(
        Func::cust("pg_catalog.current_setting")
            .arg("request.path")
            .arg(true),
    );
    let own_preparation = Expr::col(("r", "id"))
        .equals(("a", "target"))
        .and(Expr::col(("c", "lecturer_id")).equals(("a", "id")))
        .and(request.is_in([
            "/rpc/mark_course_day_prepared",
            "/rpc/set_course_access_prepared",
        ]));
    let teacher = role(Expr::col(("u", "role")).is_in(["lecturer", "senior_lecturer"]));
    let admin = role(Expr::col(("u", "role")).eq("admin"))
        .and(crate::training_dao::permission("jobs.manage"));

    Query::select()
        .expr_as(Expr::col(("j", "course_run_id")), "run_id")
        .columns([
            ("c", "lecturer_id"),
            ("s", "id"),
            ("s", "starts_at"),
            ("s", "ends_at"),
            ("r", "time_zone"),
        ])
        .from_as(("public", "jobs"), "j")
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "job_id")).equals(("j", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "assignment_sessions"),
            "s",
            Expr::col(("s", "claim_id")).equals(("c", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id"))
                .equals(("c", "lecturer_id"))
                .and(Expr::col(("p", "active"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id")).equals(("j", "course_run_id")),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "start_actor"),
            "a",
            Expr::val(true),
        )
        .and_where(Expr::col(("a", "internal")))
        .and_where(
            Expr::col(("r", "id"))
                .in_subquery(allowed)
                .or(own_preparation),
        )
        .and_where(Expr::col(("j", "status")).ne("archived"))
        .and_where(Expr::col(("c", "status")).eq("confirmed"))
        .and_where(Expr::col(("s", "released_at")).is_null())
        .and_where(teacher.or(admin))
        .take()
}
