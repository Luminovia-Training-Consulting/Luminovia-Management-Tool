use crate::{commands::allowed, reader_scope::grant};
use sea_query::{
    Expr, ExprTrait, JoinType, Query, SelectStatement, extension::postgres::PgBinOper,
};

pub(super) fn pricing_internal() -> SelectStatement {
    let confirmed = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "job_claims"), "c")
        .and_where(Expr::col(("c", "job_id")).equals(("j", "id")))
        .and_where(Expr::col(("c", "status")).eq("confirmed"))
        .take();
    let multiple = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "job_claims"), "c")
        .and_where(Expr::col(("c", "job_id")).equals(("j", "id")))
        .and_where(Expr::col(("c", "status")).eq("confirmed"))
        .offset(1)
        .take();
    let visible = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "reader_visible_jobs"), "vj")
        .and_where(Expr::col(("vj", "id")).equals(("j", "id")))
        .take();
    Query::select()
        .columns([
            ("j", "id"),
            ("j", "currency"),
            ("j", "company_internal"),
            ("j", "time_zone"),
            ("p", "amount"),
            ("p", "calculation"),
        ])
        .expr_as(Expr::exists(confirmed), "confirmed")
        .expr_as(Expr::exists(multiple), "multiple_claims")
        .from_as(("public", "jobs"), "j")
        .join_as(
            JoinType::LeftJoin,
            ("private", "internal_course_revenue"),
            "p",
            Expr::col(("p", "job_id")).equals(("j", "id")),
        )
        .and_where(allowed("pricing_admin"))
        .and_where(grant("finance.manage"))
        .and_where(Expr::exists(visible))
        .take()
}
pub(super) fn pricing_jobs() -> SelectStatement {
    let claimed = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "job_claims"), "c")
        .and_where(Expr::col(("c", "job_id")).equals(("j", "id")))
        .take();
    Query::select()
        .columns([
            ("j", "id"),
            ("j", "capacity"),
            ("j", "currency"),
            ("j", "time_zone"),
            ("j", "status"),
            ("j", "rate_unit"),
            ("j", "terms_version"),
            ("j", "delivery_type"),
            ("o", "organisation_id"),
            ("o", "gross_amount"),
            ("o", "gross_total_amount"),
            ("o", "regular_percent"),
            ("o", "training_components"),
        ])
        .expr_as(Expr::exists(claimed), "claimed")
        .columns([
            ("o", "platform_share_fixed_total"),
            ("o", "platform_share_per_teaching_day"),
        ])
        .from_as(("public", "jobs"), "j")
        .join_as(
            JoinType::InnerJoin,
            ("private", "job_commission_offers"),
            "o",
            Expr::col(("j", "id")).equals(("o", "job_id")),
        )
        .and_where(Expr::col(("o", "pricing_mode")).eq("role_split"))
        .and_where(allowed("pricing_admin"))
        .take()
}
pub(super) fn pricing_slots() -> SelectStatement {
    Query::select()
        .columns([
            ("s", "id"),
            ("s", "job_id"),
            ("s", "starts_at"),
            ("s", "ends_at"),
        ])
        .expr_as(
            Expr::col(("d", "defaults")).binary(PgBinOper::CastJsonField, "mode"),
            "mode",
        )
        .columns([("d", "overrides_enabled")])
        .expr_as(
            Expr::col(("o", "config")).binary(PgBinOper::CastJsonField, "mode"),
            "override_mode",
        )
        .from_as(("public", "job_sessions"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("s", "job_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "course_sessions"),
            "c",
            Expr::col(("c", "id"))
                .equals(("s", "course_session_id"))
                .and(Expr::col(("c", "course_run_id")).equals(("j", "course_run_id"))),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "training_course_delivery"),
            "d",
            Expr::col(("d", "course_run_id")).equals(("c", "course_run_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "training_session_delivery"),
            "o",
            Expr::col(("o", "course_session_id")).equals(("c", "id")),
        )
        .and_where(allowed("pricing_admin"))
        .take()
}
pub(super) fn pricing_accepted() -> SelectStatement {
    Query::select()
        .columns(["job_id", "claim_id", "training_snapshot"])
        .from(("private", "claim_revenue_ledger"))
        .and_where(Expr::col("training_snapshot").is_not_null())
        .and_where(allowed("pricing_admin"))
        .take()
}
pub(super) fn pricing_clients() -> SelectStatement {
    Query::select()
        .column("id")
        .from(("public", "organisations"))
        .and_where(Expr::col("archived_at").is_null())
        .and_where(allowed("pricing_admin"))
        .take()
}
pub(super) fn pricing_presets() -> SelectStatement {
    Query::select()
        .columns([
            "id",
            "organisation_id",
            "name",
            "currency",
            "revision",
            "base_rate",
            "rate_unit",
            "configuration",
            "updated_at",
            "archived_at",
        ])
        .from(("private", "training_commercial_presets"))
        .and_where(Expr::col("archived_at").is_null())
        .and_where(allowed("pricing_admin"))
        .take()
}
