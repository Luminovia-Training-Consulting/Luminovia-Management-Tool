use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn platform() -> SelectStatement {
    let scope = Query::select()
        .expr(Expr::val(1))
        .from(("private", "ciw_scope"))
        .and_where(Expr::col("edition").eq("internal"))
        .take();
    Query::select()
        .column(("platform_lms_settings", "singleton"))
        .from(("private", "platform_lms_settings"))
        .and_where(Expr::col(("platform_lms_settings", "singleton")))
        .and_where(Expr::col(("platform_lms_settings", "enabled")))
        .and_where(Expr::exists(scope))
        .take()
}

pub(super) fn premium() -> SelectStatement {
    let scope = Query::select()
        .expr(Expr::val(1))
        .from(("private", "ciw_scope"))
        .and_where(Expr::col("edition").eq("internal"))
        .take();
    Query::select()
        .column(("company_premium_settings", "organisation_id"))
        .from(("private", "company_premium_settings"))
        .and_where(Expr::col(("company_premium_settings", "enabled")))
        .and_where(Expr::col(("company_premium_settings", "activation")))
        .and_where(
            Expr::col(("company_premium_settings", "organisation_id")).in_subquery(
                Query::select()
                    .column("organisation_id")
                    .from(("private", "ciw_scope"))
                    .and_where(Expr::col("edition").eq("internal"))
                    .take(),
            ),
        )
        .and_where(Expr::exists(scope))
        .take()
}

pub(super) fn access() -> SelectStatement {
    let platform = Query::select()
        .expr(Expr::val(1))
        .from(("private", "ciw_platform"))
        .take();
    let premium = Query::select()
        .expr(Expr::val(1))
        .from(("private", "ciw_premium"))
        .take();
    Query::select()
        .column(("s", sea_query::Asterisk))
        .from_as(("private", "ciw_scope"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "ciw_run"),
            "r",
            Expr::col(("r", "id"))
                .equals(("s", "course"))
                .and(Expr::col(("r", "organisation_id")).equals(("s", "organisation_id"))),
        )
        .and_where(
            Expr::col(("s", "edition"))
                .ne("internal")
                .or(Expr::exists(platform).and(Expr::exists(premium))),
        )
        .take()
}

pub(super) fn sessions() -> SelectStatement {
    Query::select()
        .column(("course_sessions", "course_run_id"))
        .from(("public", "course_sessions"))
        .and_where(
            Expr::col(("course_sessions", "course_run_id")).in_subquery(
                Query::select()
                    .column("course")
                    .from(("private", "ciw_access"))
                    .and_where(Expr::col("purpose").eq("course-report"))
                    .take(),
            ),
        )
        .take()
}

pub(super) fn report() -> SelectStatement {
    let participant = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "user_roles"), "u")
        .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
        .and_where(Expr::col(("u", "role")).eq("participant"))
        .take();
    let membership = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "company_participant_memberships"), "m")
        .and_where(Expr::col(("m", "user_id")).equals(("p", "id")))
        .and_where(Expr::col(("m", "organisation_id")).equals(("a", "organisation_id")))
        .and_where(Expr::col(("m", "status")).eq("active"))
        .take();
    Query::select()
        .column(("e", "status"))
        .from_as(("private", "ciw_access"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_enrolments"),
            "e",
            Expr::col(("e", "course_run_id")).equals(("a", "course")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id"))
                .equals(("e", "user_id"))
                .and(Expr::col(("p", "active"))),
        )
        .and_where(Expr::col(("a", "purpose")).eq("course-report"))
        .and_where(Expr::col(("e", "status")).is_in(["enrolled", "completed"]))
        .and_where(Expr::exists(participant))
        .and_where(Expr::exists(membership))
        .take()
}
