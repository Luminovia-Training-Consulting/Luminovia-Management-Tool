//! Finance gross commission views.
use super::gross;
use sea_query::{
    Expr, ExprTrait, Func,
    JoinType::{InnerJoin, LeftJoin},
    Query, SelectStatement,
    extension::postgres::PgBinOper,
};

pub(super) fn commission_base() -> SelectStatement {
    Query::select()
        .expr_as(Expr::col(("j", "id")), "job_id")
        .columns([
            ("j", "title"),
            ("j", "status"),
            ("j", "capacity"),
            ("j", "time_zone"),
            ("j", "rate_unit"),
        ])
        .expr_as(Expr::col(("j", "currency")), "job_currency")
        .expr_as(Expr::col(("j", "amount")), "job_rate")
        .expr_as(Expr::col(("j", "total_amount")), "job_total")
        .expr_as(Expr::col(("f", "job_id")), "offer_id")
        .column(("f", "organisation_id"))
        .expr_as(Expr::col(("o", "name")), "organisation_name")
        .expr_as(Expr::col(("f", "currency")), "offer_currency")
        .expr_as(Expr::col(("f", "gross_amount")), "offer_rate")
        .expr_as(Expr::col(("f", "gross_total_amount")), "offer_total")
        .expr_as(Expr::col(("f", "platform_percent")), "offer_percent")
        .expr_as(Expr::col(("f", "platform_total_amount")), "offer_platform")
        .expr_as(Expr::col(("f", "lecturer_net_amount")), "offer_net")
        .expr_as(
            Expr::col(("f", "lecturer_net_total_amount")),
            "offer_net_total",
        )
        .expr_as(Expr::col(("f", "platform_share_per_teaching_day")), "daily")
        .expr_as(Expr::col(("c", "id")), "claim_id")
        .expr_as(Expr::col(("c", "currency")), "claim_currency")
        .expr_as(Expr::col(("c", "amount")), "claim_rate")
        .expr_as(Expr::col(("c", "total_amount")), "claim_total")
        .column(("l", "lecturer_id"))
        .expr_as(Expr::col(("p", "display_name")), "lecturer_name")
        .column(("l", "accepted_at"))
        .expr_as(Expr::col(("l", "currency")), "ledger_currency")
        .expr_as(Expr::col(("l", "gross_amount")), "ledger_rate")
        .expr_as(Expr::col(("l", "gross_total_amount")), "ledger_total")
        .expr_as(Expr::col(("l", "platform_percent")), "ledger_percent")
        .expr_as(Expr::col(("l", "platform_total_amount")), "ledger_platform")
        .expr_as(Expr::col(("l", "lecturer_net_amount")), "ledger_net")
        .expr_as(
            Expr::col(("l", "lecturer_net_total_amount")),
            "ledger_net_total",
        )
        .expr_as(Expr::col(("r", "organisation_id")), "run_organisation_id")
        .expr_as(Expr::col(("j", "customer_name")), "job_customer_name")
        .expr_as(Expr::col(("c", "lecturer_id")), "claim_lecturer_id")
        .expr_as(Expr::col(("c", "created_at")), "claimed_at")
        .from_as(("public", "jobs"), "j")
        .join_as(
            LeftJoin,
            ("private", "job_commission_offers"),
            "f",
            Expr::col(("f", "job_id")).equals(("j", "id")),
        )
        .join_as(
            LeftJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id")).equals(("j", "course_run_id")),
        )
        .join_as(
            LeftJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id")).eq(Func::coalesce([
                Expr::col(("f", "organisation_id")),
                Expr::col(("r", "organisation_id")),
            ])),
        )
        .join_as(
            LeftJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "job_id"))
                .equals(("j", "id"))
                .and(Expr::col(("c", "status")).eq("confirmed")),
        )
        .join_as(
            LeftJoin,
            ("private", "claim_revenue_ledger"),
            "l",
            Expr::col(("l", "claim_id"))
                .equals(("c", "id"))
                .and(Expr::col(("l", "job_id")).equals(("j", "id"))),
        )
        .join_as(
            LeftJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).eq(Func::coalesce([
                Expr::col(("l", "lecturer_id")),
                Expr::col(("c", "lecturer_id")),
            ])),
        )
        .and_where(Expr::col(("j", "company_internal")).eq(false))
        .and_where(gross())
        .take()
}

pub(super) fn commission_versions() -> SelectStatement {
    Query::select()
        .columns([
            ("c", "claim_id"),
            ("c", "job_id"),
            ("c", "organisation_id"),
            ("c", "run_organisation_id"),
            ("v", "version"),
        ])
        .expr_as(Expr::col(("m", "amendment_id")).is_not_null(), "financial")
        .from_as(("private", "commission_base"), "c")
        .join_as(
            LeftJoin,
            ("private", "assignment_amendments"),
            "v",
            Expr::col(("v", "claim_id")).equals(("c", "claim_id")),
        )
        .join_as(
            LeftJoin,
            ("private", "assignment_financial_amendments"),
            "m",
            Expr::col(("m", "amendment_id"))
                .equals(("v", "id"))
                .and(Expr::col(("m", "claim_id")).equals(("c", "claim_id"))),
        )
        .and_where(Expr::col(("c", "claim_id")).is_not_null())
        .take()
}

pub(super) fn commission_terms() -> SelectStatement {
    Query::select()
        .expr_as(Expr::col(("c", "claim_id")), "amended_claim")
        .column(("v", "version"))
        .expr_as(
            Expr::col(("v", "accepted")).binary(PgBinOper::CastJsonField, "amount"),
            "revised_rate",
        )
        .expr_as(
            Expr::col(("v", "accepted")).binary(PgBinOper::CastJsonField, "total_amount"),
            "revised_total",
        )
        .from_as(("private", "commission_base"), "c")
        .join_as(
            InnerJoin,
            ("private", "assignment_amendments"),
            "v",
            Expr::col(("v", "claim_id")).equals(("c", "claim_id")),
        )
        .take()
}

pub(super) fn commission_prices() -> SelectStatement {
    Query::select()
        .expr_as(Expr::col(("c", "claim_id")), "priced_claim")
        .column(("v", "version"))
        .expr_as(Expr::col(("m", "platform_percent")), "revised_percent")
        .expr_as(
            Expr::col(("m", "platform_total_amount")),
            "revised_platform",
        )
        .expr_as(Expr::col(("m", "lecturer_net_amount")), "revised_net")
        .expr_as(
            Expr::col(("m", "lecturer_net_total_amount")),
            "revised_net_total",
        )
        .from_as(("private", "commission_base"), "c")
        .join_as(
            InnerJoin,
            ("private", "assignment_financial_amendments"),
            "m",
            Expr::col(("m", "claim_id")).equals(("c", "claim_id")),
        )
        .join_as(
            InnerJoin,
            ("private", "assignment_amendments"),
            "v",
            Expr::col(("v", "id"))
                .equals(("m", "amendment_id"))
                .and(Expr::col(("v", "claim_id")).equals(("c", "claim_id"))),
        )
        .take()
}

pub(super) fn commission_slot_inputs() -> SelectStatement {
    Query::select()
        .columns([
            ("s", "job_id"),
            ("s", "id"),
            ("s", "starts_at"),
            ("s", "ends_at"),
        ])
        .from_as(("public", "job_sessions"), "s")
        .join_as(
            InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("s", "job_id")),
        )
        .and_where(Expr::col(("j", "company_internal")).eq(false))
        .and_where(gross())
        .take()
}

#[test]
fn commission_views_keep_gross_scope_and_amendment_linkage() {
    use sea_query::PostgresQueryBuilder;
    let base = commission_base().to_string(PostgresQueryBuilder);
    let versions = commission_versions().to_string(PostgresQueryBuilder);
    let terms = commission_terms().to_string(PostgresQueryBuilder);
    let prices = commission_prices().to_string(PostgresQueryBuilder);
    let slots = commission_slot_inputs().to_string(PostgresQueryBuilder);
    assert!(base.contains("finance.gross.read"));
    assert!(base.contains(r#""j"."company_internal" = FALSE"#));
    assert!(base.contains(r#""l"."claim_id" = "c"."id""#));
    assert!(versions.contains(r#""m"."claim_id" = "c"."claim_id""#));
    assert!(terms.contains("->>"));
    assert!(terms.contains(r#""v"."accepted" ->> 'amount' AS "revised_rate""#));
    assert!(prices.contains(r#""v"."id" = "m"."amendment_id""#));
    assert!(slots.contains("finance.gross.read"));
}
