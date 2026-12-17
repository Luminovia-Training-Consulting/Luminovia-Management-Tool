use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn profile() -> SelectStatement {
    Query::select()
        .column("id")
        .from(("public", "profiles"))
        .and_where(Expr::col("active"))
        .and_where(
            Expr::col("luminovia_user_id").eq(crate::commands::setting("luminovia.ciw_person")),
        )
        .and_where(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "ciw_access"))
                .and_where(Expr::col("purpose").eq("course-enrolment"))
                .take(),
        ))
        .take()
}

pub(super) fn role() -> SelectStatement {
    Query::select()
        .column("user_id")
        .from(("public", "user_roles"))
        .and_where(Expr::col("role").eq("participant"))
        .and_where(
            Expr::col("user_id").in_subquery(
                Query::select()
                    .column("id")
                    .from(("private", "ciw_profile"))
                    .take(),
            ),
        )
        .take()
}

pub(super) fn membership() -> SelectStatement {
    Query::select()
        .column("user_id")
        .from(("private", "company_participant_memberships"))
        .and_where(Expr::col("status").eq("active"))
        .and_where(
            Expr::col("user_id").in_subquery(
                Query::select()
                    .column("user_id")
                    .from(("private", "ciw_role"))
                    .take(),
            ),
        )
        .and_where(
            Expr::col("organisation_id").in_subquery(
                Query::select()
                    .column("organisation_id")
                    .from(("private", "ciw_access"))
                    .and_where(Expr::col("purpose").eq("course-enrolment"))
                    .take(),
            ),
        )
        .take()
}

pub(super) fn target() -> SelectStatement {
    Query::select()
        .expr_as(Expr::col(("a", "course")), "course")
        .columns([("m", "user_id"), ("a", "issued_by")])
        .expr_as(Expr::col(("a", "id")), "key_id")
        .from_as(("private", "ciw_access"), "a")
        .join_as(
            JoinType::CrossJoin,
            ("private", "ciw_membership"),
            "m",
            Expr::val(true),
        )
        .and_where(Expr::col(("a", "purpose")).eq("course-enrolment"))
        .take()
}

pub(super) fn prior() -> SelectStatement {
    Query::select()
        .columns(["course_run_id", "status"])
        .from(("public", "course_enrolments"))
        .and_where(
            Expr::tuple([Expr::col("course_run_id"), Expr::col("user_id")]).in_subquery(
                Query::select()
                    .columns(["course", "user_id"])
                    .from(("private", "ciw_target"))
                    .take(),
            ),
        )
        .take()
}

pub(super) fn enrol() -> SelectStatement {
    Query::select()
        .columns(["course_run_id", "user_id", "status", "enrolled_by"])
        .from(("public", "course_enrolments"))
        .and_where(Expr::col("status").eq("enrolled"))
        .and_where(
            Expr::tuple([
                Expr::col("course_run_id"),
                Expr::col("user_id"),
                Expr::col("enrolled_by"),
            ])
            .in_subquery(
                Query::select()
                    .columns(["course", "user_id", "issued_by"])
                    .from(("private", "ciw_target"))
                    .take(),
            ),
        )
        .take()
}
