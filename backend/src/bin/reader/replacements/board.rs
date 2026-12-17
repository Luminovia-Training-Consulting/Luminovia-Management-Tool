//! Typed marketplace board and proposed replacement time projections.
use sea_query::extension::postgres::PgBinOper;
use sea_query::{Asterisk, Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn swap_board() -> SelectStatement {
    Query::select()
        .column(("n", Asterisk))
        .columns([("o", "created_at")])
        .expr_as(Expr::col(("o", "emergency")), "urgent")
        .columns([("o", "version"), ("o", "mode"), ("o", "reason")])
        .expr_as(
            Expr::col(("c", "lecturer_id")).eq(crate::commands::uid()),
            "own",
        )
        .expr_as(Expr::col(("j", "id")), "job_id")
        .columns([
            ("j", "time_zone"),
            ("j", "terms"),
            ("j", "terms_version"),
            ("j", "rate_unit"),
            ("j", "delivery_type"),
            ("j", "amount"),
            ("j", "total_amount"),
            ("j", "currency"),
            ("f", "pricing_mode"),
            ("f", "gross_amount"),
            ("f", "gross_total_amount"),
            ("f", "platform_percent_override"),
            ("f", "platform_share_fixed_total"),
            ("f", "platform_share_per_teaching_day"),
            ("f", "regular_percent"),
            ("f", "senior_percent"),
            ("f", "training_components"),
            ("j", "capacity"),
        ])
        .from_as(("private", "notice_replacements"), "n")
        .join_as(
            JoinType::InnerJoin,
            ("private", "replacement_offers"),
            "o",
            Expr::col(("o", "id")).equals(("n", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id")).equals(("o", "original_claim_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("c", "job_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "job_commission_offers"),
            "f",
            Expr::col(("f", "job_id")).equals(("j", "id")),
        )
        .and_where(
            crate::commands::path()
                .is_in(["/rpc/replacement_marketplace", "/rpc/claim_replacement"]),
        )
        .take()
}

pub(super) fn swap_times() -> SelectStatement {
    Query::select()
        .expr_as(Expr::col(("a", "id")), "offer_id")
        .columns([("t", "id"), ("t", "starts_at"), ("t", "ends_at")])
        .expr_as(
            Expr::col(("d", "defaults")).binary(PgBinOper::CastJsonField, "mode"),
            "mode",
        )
        .column(("d", "overrides_enabled"))
        .expr_as(
            Expr::col(("ov", "config")).binary(PgBinOper::CastJsonField, "mode"),
            "override_mode",
        )
        .from_as(("private", "swap_board"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_sessions"),
            "t",
            Expr::col(("t", "job_id")).equals(("a", "job_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("t", "job_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "training_course_delivery"),
            "d",
            Expr::col(("d", "course_run_id")).equals(("j", "course_run_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "training_session_delivery"),
            "ov",
            Expr::col(("ov", "course_session_id")).equals(("t", "course_session_id")),
        )
        .take()
}

#[test]
fn replacement_board_keeps_notice_columns_and_path_scope() {
    use sea_query::PostgresQueryBuilder;
    let board = swap_board().to_string(PostgresQueryBuilder);
    let times = swap_times().to_string(PostgresQueryBuilder);
    assert!(board.contains("\"n\".*"));
    assert!(board.contains("replacement_offers") && board.contains("job_commission_offers"));
    assert!(board.contains("replacement_marketplace") && board.contains("claim_replacement"));
    for field in [
        "platform_percent_override",
        "training_components",
        "urgent",
        "own",
    ] {
        assert!(board.contains(field), "missing board field {field}");
    }
    assert!(times.contains("training_course_delivery"));
    assert!(times.contains("training_session_delivery"));
    assert!(times.contains("override_mode") && times.contains("defaults"));
}
