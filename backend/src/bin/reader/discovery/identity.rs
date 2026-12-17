//! Core discovery identity, visibility, customer, pricing, schedule, and topic facts.
use sea_query::{
    Expr, ExprTrait, JoinType, Query, SelectStatement, extension::postgres::PgBinOper,
};

pub(super) fn discovery_identity() -> SelectStatement {
    let admin = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "reader_roles"))
            .and_where(Expr::col("role").eq("admin"))
            .take(),
    );
    let senior = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "reader_roles"))
            .and_where(Expr::col("role").eq("senior_lecturer"))
            .take(),
    );
    let policy = crate::commands::scalar_field("compensation_policy", "version");
    Query::select()
        .column(("a", sea_query::Asterisk))
        .expr_as(admin, "admin")
        .expr_as(senior, "senior")
        .columns([
            ("c", "mode"),
            ("c", "percent"),
            ("c", "daily_rate"),
            ("c", "currency"),
        ])
        .expr_as(Expr::col(("c", "version")), "compensation_version")
        .expr_as(policy, "policy_version")
        .from_as(("private", "market_actor"), "a")
        .join_as(
            JoinType::LeftJoin,
            ("private", "lecturer_compensation"),
            "c",
            Expr::col(("c", "user_id")).equals(("a", "id")),
        )
        .take()
}

pub(super) fn discovery_jobs() -> SelectStatement {
    Query::select()
        .columns([
            ("j", "id"),
            ("j", "title"),
            ("j", "description"),
            ("j", "delivery_type"),
            ("j", "time_zone"),
            ("j", "status"),
            ("j", "currency"),
            ("j", "capacity"),
            ("j", "capacity_basis"),
            ("j", "rate_unit"),
            ("j", "created_at"),
            ("j", "terms_version"),
            ("j", "lifecycle_version"),
            ("j", "company_internal"),
            ("a", "visible"),
            ("a", "released"),
            ("a", "assigned"),
            ("a", "company"),
            ("a", "manager"),
            ("a", "teacher"),
        ])
        .from_as(("private", "dispatch_scope"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("a", "id")),
        )
        .take()
}

pub(super) fn discovery_customers() -> SelectStatement {
    Query::select()
        .columns([
            ("j", "id"),
            ("j", "customer_name"),
            ("j", "location"),
            ("j", "course_run_id"),
            ("j", "created_by"),
        ])
        .from_as(("private", "dispatch_scope"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("a", "id")),
        )
        .and_where(
            Expr::col(("a", "released"))
                .or(Expr::col(("a", "company")).and(Expr::col(("a", "visible")).not())),
        )
        .take()
}

pub(super) fn discovery_terms() -> SelectStatement {
    Query::select()
        .columns([
            ("j", "id"),
            ("j", "terms"),
            ("j", "requires_contract"),
            ("j", "claim_deadline"),
            ("j", "urgent_reopened_at"),
            ("j", "amount"),
            ("j", "total_amount"),
            ("o", "pricing_mode"),
            ("o", "gross_amount"),
            ("o", "gross_total_amount"),
            ("o", "regular_percent"),
            ("o", "senior_percent"),
            ("o", "platform_percent_override"),
            ("o", "platform_share_fixed_total"),
            ("o", "platform_share_per_teaching_day"),
            ("o", "training_components"),
        ])
        .from_as(("private", "dispatch_scope"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("a", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "job_commission_offers"),
            "o",
            Expr::col(("o", "job_id")).equals(("j", "id")),
        )
        .and_where(Expr::col(("a", "visible")))
        .take()
}

pub(super) fn discovery_times() -> SelectStatement {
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
        .column(("d", "overrides_enabled"))
        .expr_as(
            Expr::col(("o", "config")).binary(PgBinOper::CastJsonField, "mode"),
            "override_mode",
        )
        .column(("s", "course_session_id"))
        .from_as(("public", "job_sessions"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "dispatch_scope"),
            "a",
            Expr::col(("a", "id")).equals(("s", "job_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "course_sessions"),
            "c",
            Expr::col(("a", "visible"))
                .and(Expr::col(("c", "id")).equals(("s", "course_session_id")))
                .and(Expr::col(("c", "course_run_id")).equals(("a", "course_run_id"))),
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
        .take()
}

pub(super) fn discovery_subjects() -> SelectStatement {
    Query::select()
        .columns([
            ("r", "job_id"),
            ("r", "topic_id"),
            ("t", "label_de"),
            ("t", "label_en"),
            ("t", "aliases"),
        ])
        .from_as(("public", "job_requirements"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("private", "dispatch_scope"),
            "a",
            Expr::col(("a", "id"))
                .equals(("r", "job_id"))
                .and(Expr::col(("a", "visible"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "topics"),
            "t",
            Expr::col(("t", "id")).equals(("r", "topic_id")),
        )
        .take()
}
