//! Analytics actor, organisation, claim, session, revision, and terms scope.
use crate::commands::{scalar_field, uid};
use crate::reader_scope::{grant, teaching_role};
use sea_query::{
    Expr, ExprTrait, Func, JoinType, Query, SelectStatement, extension::postgres::PgBinOper,
};

fn exists(select: SelectStatement) -> Expr {
    Expr::exists(select)
}

pub(super) fn analytics_actor() -> SelectStatement {
    Query::select()
        .columns([("p", "id"), ("p", "time_zone")])
        .expr_as(teaching_role(), "personal")
        .expr_as(grant("jobs.manage"), "jobs")
        .expr_as(grant("finance.manage"), "finance")
        .expr_as(grant("finance.gross.read"), "gross")
        .column(("p", "display_name"))
        .from_as(("public", "profiles"), "p")
        .and_where(Expr::col(("p", "id")).eq(uid()))
        .and_where(scalar_field("reader_identity", "operational"))
        .and_where(exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "installation_identity"))
                .and_where(Expr::col("singleton"))
                .and_where(Expr::col("edition").eq("internal"))
                .take(),
        ))
        .take()
}

pub(super) fn analytics_organisations() -> SelectStatement {
    Query::select()
        .columns([("o", "id"), ("o", "name"), ("o", "time_zone")])
        .expr_as(Expr::col(("m", "organisation_id")), "membership")
        .from_as(("public", "organisations"), "o")
        .join_as(
            JoinType::CrossJoin,
            ("private", "analytics_actor"),
            "a",
            Expr::val(true),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "dashboard_memberships"),
            "m",
            Expr::col(("m", "organisation_id")).equals(("o", "id")),
        )
        .and_where(
            Expr::col(("a", "jobs"))
                .or(Expr::col(("a", "finance")))
                .or(Expr::col(("m", "organisation_id")).is_not_null()),
        )
        .take()
}

pub(super) fn analytics_claim_scope() -> SelectStatement {
    let organisation = Func::cust("coalesce")
        .arg(Expr::col(("l", "organisation_id")))
        .arg(Expr::col(("r", "organisation_id")))
        .arg(Expr::col(("f", "organisation_id")))
        .arg(Expr::col(("req", "organisation_id")));
    let session = exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "assignment_sessions"), "x")
            .and_where(Expr::col(("x", "claim_id")).equals(("c", "id")))
            .and_where(Expr::col(("x", "released_at")).is_null())
            .take(),
    );
    Query::select()
        .columns([
            ("c", "id"),
            ("c", "lecturer_id"),
            ("c", "job_id"),
            ("j", "company_internal"),
        ])
        .expr_as(organisation.clone(), "organisation_id")
        .expr_as(
            Expr::col(("a", "finance")).or(Expr::col(("a", "personal"))
                .and(Expr::col(("c", "lecturer_id")).equals(("a", "id")))),
            "net",
        )
        .expr_as(
            Expr::col(("a", "finance"))
                .or(Expr::col(("a", "jobs")))
                .and(Expr::col(("a", "gross")))
                .or(Expr::col(("m", "organisation_id")).is_not_null()),
            "gross",
        )
        .expr_as(
            Expr::col(("a", "finance")).and(Expr::col(("a", "gross"))),
            "margin",
        )
        .from_as(("public", "job_claims"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("c", "job_id")),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "analytics_actor"),
            "a",
            Expr::val(true),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id")).equals(("j", "course_run_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "claim_revenue_ledger"),
            "l",
            Expr::col(("l", "claim_id")).equals(("c", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "job_commission_offers"),
            "f",
            Expr::col(("f", "job_id")).equals(("j", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "client_course_requests"),
            "req",
            Expr::col(("req", "job_id")).equals(("j", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "dashboard_memberships"),
            "m",
            Expr::col(("m", "organisation_id")).eq(organisation),
        )
        .and_where(Expr::col(("c", "status")).eq("confirmed"))
        .and_where(session)
        .and_where(
            Expr::col(("a", "finance"))
                .or(Expr::col(("a", "jobs")))
                .or(Expr::col(("m", "organisation_id")).is_not_null())
                .or(Expr::col(("a", "personal"))
                    .and(Expr::col(("c", "lecturer_id")).equals(("a", "id")))),
        )
        .take()
}

pub(super) fn analytics_sessions() -> SelectStatement {
    Query::select()
        .columns([
            ("c", "id"),
            ("c", "lecturer_id"),
            ("c", "organisation_id"),
            ("s", "starts_at"),
            ("s", "ends_at"),
        ])
        .from_as(("private", "analytics_claim_scope"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("public", "assignment_sessions"),
            "s",
            Expr::col(("s", "claim_id"))
                .equals(("c", "id"))
                .and(Expr::col(("s", "released_at")).is_null()),
        )
        .take()
}

pub(super) fn analytics_revisions() -> SelectStatement {
    Query::select()
        .columns([("a", "id"), ("a", "lecturer_id"), ("a", "organisation_id")])
        .column(("am", "version"))
        .from_as(("private", "analytics_claim_scope"), "a")
        .join_as(
            JoinType::LeftJoin,
            ("private", "assignment_amendments"),
            "am",
            Expr::col(("a", "net")).and(Expr::col(("am", "claim_id")).equals(("a", "id"))),
        )
        .take()
}

pub(super) fn analytics_terms() -> SelectStatement {
    let net = Query::select()
        .column(("c", "total_amount"))
        .and_where(Expr::col(("a", "net")))
        .take();
    let revised = Expr::col(("am", "accepted")).binary(PgBinOper::CastJsonField, "total_amount");
    let internal_fee = Expr::col(("internal", "calculation"))
        .binary(PgBinOper::GetJsonField, "fee")
        .binary(PgBinOper::CastJsonField, "total");
    Query::select()
        .columns([
            ("a", "id"),
            ("a", "lecturer_id"),
            ("c", "currency"),
            ("a", "job_id"),
            ("a", "company_internal"),
            ("a", "organisation_id"),
        ])
        .column(("net", "total_amount"))
        .column(("am", "version"))
        .expr_as(revised, "revised_total")
        .column(("price", "gross_total_amount"))
        .expr_as(
            Expr::case(
                Expr::col(("a", "margin")),
                Expr::col(("internal", "amount")),
            ),
            "internal_amount",
        )
        .expr_as(internal_fee, "internal_fee")
        .from_as(("private", "analytics_claim_scope"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id")).equals(("a", "id")),
        )
        .join_lateral(JoinType::LeftJoin, net, "net", Expr::val(true))
        .join_as(
            JoinType::LeftJoin,
            ("private", "assignment_amendments"),
            "am",
            Expr::col(("a", "net")).and(Expr::col(("am", "claim_id")).equals(("a", "id"))),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "claim_revenue_ledger"),
            "price",
            Expr::col(("price", "claim_id"))
                .equals(("a", "id"))
                .and(Expr::col(("a", "gross"))),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "internal_course_revenue"),
            "internal",
            Expr::col(("a", "company_internal"))
                .and(Expr::col(("internal", "job_id")).equals(("a", "job_id")))
                .and(Expr::col(("a", "net"))),
        )
        .take()
}
