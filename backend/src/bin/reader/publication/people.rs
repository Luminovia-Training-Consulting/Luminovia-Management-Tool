use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn publication_companies() -> SelectStatement {
    Query::select()
        .columns(["job_id", "organisation_id"])
        .from(("private", "client_course_requests"))
        .and_where(super::access())
        .and_where(Expr::col("job_id").is_not_null())
        .take()
}

pub(super) fn publication_people() -> SelectStatement {
    let senior = Query::select()
        .expr(Expr::val(1))
        .from(("public", "user_roles"))
        .and_where(Expr::col("user_id").equals(("p", "id")))
        .and_where(Expr::col("role").eq("senior_lecturer"))
        .take();
    let exemption = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "lecturer_takeover_exemptions"), "e")
        .and_where(Expr::col(("e", "lecturer_id")).equals(("p", "id")))
        .take();
    let cv = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "documents"), "d")
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "document_id"))
                .equals(("d", "id"))
                .and(Expr::col(("v", "id")).equals(("d", "current_version_id")))
                .and(Expr::col(("v", "status")).eq("clean")),
        )
        .and_where(Expr::col(("d", "owner_id")).equals(("p", "id")))
        .and_where(Expr::col(("d", "kind")).eq("cv"))
        .and_where(Expr::col(("d", "scope")).eq("personal"))
        .and_where(Expr::col(("d", "deleted_at")).is_null())
        .and_where(Expr::col(("d", "status")).eq("clean"))
        .take();
    let role = Query::select()
        .expr(Expr::val(1))
        .from(("public", "user_roles"))
        .and_where(Expr::col("user_id").equals(("p", "id")))
        .and_where(Expr::col("role").is_in(["lecturer", "senior_lecturer"]))
        .take();
    Query::select()
        .expr(Expr::col(("p", "id")))
        .expr_as(Expr::exists(senior), "senior")
        .columns([
            ("c", "mode"),
            ("c", "percent"),
            ("c", "daily_rate"),
            ("c", "currency"),
        ])
        .expr_as(Expr::exists(exemption), "exempt")
        .expr_as(Expr::exists(cv), "cv")
        .column(("p", "display_name"))
        .column(("p", "time_zone"))
        .expr_as(Expr::col(("c", "version")), "compensation_version")
        .columns([
            ("pref", "delivery_formats"),
            ("pref", "teaching_days"),
            ("pref", "teaching_start"),
            ("pref", "teaching_end"),
            ("pref", "urgent_cover"),
        ])
        .from_as(("public", "profiles"), "p")
        .join_as(
            JoinType::LeftJoin,
            ("private", "lecturer_compensation"),
            "c",
            Expr::col(("c", "user_id")).equals(("p", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "lecturer_matching_preferences"),
            "pref",
            Expr::col(("pref", "user_id")).equals(("p", "id")),
        )
        .and_where(Expr::col(("p", "active")))
        .and_where(Expr::exists(role))
        .and_where(super::access())
        .take()
}

pub(super) fn publication_roster() -> SelectStatement {
    Query::select()
        .columns(["organisation_id", "lecturer_id"])
        .from(("private", "company_lecturers"))
        .and_where(super::access())
        .take()
}
