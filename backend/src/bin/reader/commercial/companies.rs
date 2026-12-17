//! Company scoped spend, request and offer projections.
use sea_query::extension::postgres::PgBinOper;
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

pub(super) fn spend_companies() -> SelectStatement {
    Query::select()
        .columns([("o", "id"), ("o", "name")])
        .from_as(("public", "organisations"), "o")
        .join_as(
            JoinType::CrossJoin,
            ("private", "commercial_scope"),
            "a",
            Expr::val(true),
        )
        .and_where(
            Expr::col(("a", "gross")).or(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "dashboard_memberships"), "m")
                    .and_where(Expr::col(("m", "organisation_id")).equals(("o", "id")))
                    .take(),
            )),
        )
        .take()
}
pub(super) fn spend_requests() -> SelectStatement {
    Query::select()
        .column(("r", "organisation_id"))
        .expr_as(
            Expr::col(("r", "payload")).binary(PgBinOper::CastJsonField, "currency"),
            "currency",
        )
        .columns([("r", "job_id"), ("r", "status")])
        .expr_as(Expr::col(("j", "status")), "job_status")
        .expr_as(
            Func::cust("pg_catalog.jsonb_exists")
                .arg(Expr::col(("r", "payload")))
                .arg("own_lecturers_only"),
            "internal",
        )
        .expr_as(
            Expr::col(("r", "payload")).binary(PgBinOper::CastJsonField, "gross_total_amount"),
            "requested",
        )
        .columns([
            ("o", "gross_total_amount"),
            ("j", "capacity"),
            ("r", "id"),
            ("r", "created_at"),
            ("r", "payload"),
            ("o", "gross_amount"),
        ])
        .from_as(("private", "client_course_requests"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("private", "spend_companies"),
            "a",
            Expr::col(("a", "id")).equals(("r", "organisation_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("r", "job_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "job_commission_offers"),
            "o",
            Expr::col(("o", "job_id"))
                .equals(("r", "job_id"))
                .and(Expr::col(("o", "organisation_id")).equals(("r", "organisation_id"))),
        )
        .take()
}
pub(super) fn spend_offers() -> SelectStatement {
    Query::select()
        .columns([
            ("o", "organisation_id"),
            ("o", "currency"),
            ("o", "job_id"),
            ("j", "status"),
            ("o", "gross_total_amount"),
            ("j", "capacity"),
        ])
        .from_as(("private", "job_commission_offers"), "o")
        .join_as(
            JoinType::InnerJoin,
            ("private", "spend_companies"),
            "a",
            Expr::col(("a", "id")).equals(("o", "organisation_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("o", "job_id")),
        )
        .and_where(
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "client_course_requests"), "r")
                    .and_where(Expr::col(("r", "job_id")).equals(("j", "id")))
                    .take(),
            )
            .not(),
        )
        .take()
}
