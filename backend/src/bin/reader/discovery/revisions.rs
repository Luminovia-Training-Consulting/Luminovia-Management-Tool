use crate::{commands::uid, reader_scope::grant};
use sea_query::{
    Expr, ExprTrait, Func, JoinType, Query, SelectStatement, extension::postgres::PgBinOper,
};

fn accepted(key: &'static str) -> Expr {
    Expr::col(("m", "accepted")).binary(PgBinOper::CastJsonField, key)
}

fn amendment() -> Expr {
    Expr::col(("m", "claim_id")).equals(("c", "id"))
}

pub(super) fn discovery_versions() -> SelectStatement {
    Query::select()
        .columns([("a", "id"), ("m", "version")])
        .from_as(("private", "discovery_assignment"), "a")
        .join_as(
            JoinType::LeftJoin,
            ("private", "assignment_amendments"),
            "m",
            Expr::col(("m", "claim_id")).equals(("a", "id")),
        )
        .take()
}

pub(super) fn discovery_revision_terms() -> SelectStatement {
    Query::select()
        .column(("c", sea_query::Asterisk))
        .column(("m", "version"))
        .expr_as(Expr::col(("m", "created_at")), "amended")
        .expr_as(accepted("title"), "accepted_title")
        .expr_as(accepted("scope"), "accepted_scope")
        .expr_as(accepted("time_zone"), "accepted_zone")
        .expr_as(accepted("delivery_type"), "accepted_mode")
        .from_as(("private", "discovery_assignment"), "c")
        .join_as(
            JoinType::LeftJoin,
            ("private", "assignment_amendments"),
            "m",
            amendment(),
        )
        .take()
}

pub(super) fn internal_fee() -> Expr {
    Expr::col(("r", "calculation"))
        .binary(PgBinOper::GetJsonField, "fee")
        .binary(PgBinOper::CastJsonField, "total")
}

pub(super) fn internal_revenue_scope() -> Expr {
    let internal = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "jobs"), "internal")
            .and_where(Expr::col(("internal", "id")).equals(("c", "job_id")))
            .and_where(Expr::col(("internal", "company_internal")))
            .take(),
    );
    Expr::col(("r", "job_id"))
        .equals(("c", "job_id"))
        .and(Expr::col(("c", "status")).eq("confirmed"))
        .and(internal)
}

pub(super) fn discovery_revision_fee() -> SelectStatement {
    let unit =
        Expr::case(internal_fee().is_not_null(), "fixed_total").finally(accepted("rate_unit"));
    Query::select()
        .columns([
            ("c", "id"),
            ("c", "amount"),
            ("c", "total_amount"),
            ("c", "rate_unit"),
            ("c", "currency"),
            ("c", "terms"),
        ])
        .expr_as(
            Func::coalesce([internal_fee(), accepted("amount")]),
            "revised_amount",
        )
        .expr_as(
            Func::coalesce([internal_fee(), accepted("total_amount")]),
            "revised_total",
        )
        .expr_as(unit, "revised_unit")
        .expr_as(accepted("terms"), "revised_terms")
        .columns([("l", "training_snapshot"), ("m", "version")])
        .expr_as(accepted("currency"), "revised_currency")
        .from_as(("private", "discovery_assignment"), "v")
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id")).equals(("v", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "internal_course_revenue"),
            "r",
            internal_revenue_scope(),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "assignment_amendments"),
            "m",
            amendment(),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "claim_revenue_ledger"),
            "l",
            Expr::col(("l", "claim_id")).equals(("c", "id")),
        )
        .and_where(
            Expr::col(("c", "lecturer_id"))
                .eq(uid())
                .or(grant("finance.manage")),
        )
        .take()
}

pub(super) fn discovery_revision_place() -> SelectStatement {
    Query::select()
        .columns([("c", "id"), ("j", "customer_name"), ("j", "location")])
        .expr_as(accepted("location"), "revised")
        .column(("m", "version"))
        .from_as(("private", "discovery_assignment"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("private", "reader_customer_jobs"),
            "x",
            Expr::col(("x", "id")).equals(("c", "job_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("x", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "assignment_amendments"),
            "m",
            amendment(),
        )
        .take()
}

pub(super) fn discovery_confirmation_times() -> SelectStatement {
    Query::select()
        .columns([
            ("s", "id"),
            ("s", "claim_id"),
            ("s", "starts_at"),
            ("s", "ends_at"),
            ("s", "released_at"),
        ])
        .from_as(("public", "assignment_sessions"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "discovery_assignment"),
            "c",
            Expr::col(("c", "id")).equals(("s", "claim_id")),
        )
        .take()
}
