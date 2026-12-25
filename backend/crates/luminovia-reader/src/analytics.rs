//! Internal edition only. The session gate is applied to every view by the installer.
//! Customer and teacher amounts have separate visibility boundaries.
use super::Projection;

mod projections {
    //! Published job and money projections for the analytics reader.
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

    pub(super) fn analytics_jobs_v2() -> SelectStatement {
        Query::select()
            .columns([("j", "id"), ("j", "capacity"), ("j", "claim_deadline")])
            .expr_as(
                Func::cust("coalesce")
                    .arg(Expr::col(("r", "organisation_id")))
                    .arg(Expr::col(("f", "organisation_id")))
                    .arg(Expr::col(("req", "organisation_id"))),
                "organisation_id",
            )
            .from_as(("public", "jobs"), "j")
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
            .and_where(Expr::col(("j", "status")).eq("published"))
            .and_where(Expr::col(("a", "jobs")))
            .take()
    }
    pub(super) fn analytics_job_times() -> SelectStatement {
        Query::select()
            .columns([("s", "job_id"), ("s", "starts_at")])
            .from_as(("public", "job_sessions"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("private", "analytics_jobs_v2"),
                "j",
                Expr::col(("j", "id")).equals(("s", "job_id")),
            )
            .take()
    }
    pub(super) fn analytics_taken() -> SelectStatement {
        Query::select()
            .column(("c", "job_id"))
            .from_as(("public", "job_claims"), "c")
            .join_as(
                JoinType::CrossJoin,
                ("private", "analytics_actor"),
                "a",
                Expr::val(true),
            )
            .and_where(Expr::col(("c", "status")).eq("confirmed"))
            .and_where(Expr::col(("a", "jobs")))
            .take()
    }
    pub(super) fn analytics_payments() -> SelectStatement {
        Query::select()
            .columns([
                ("i", "user_id"),
                ("p", "currency"),
                ("p", "paid_at"),
                ("p", "amount"),
            ])
            .from_as(("public", "payment_records"), "p")
            .join_as(
                JoinType::InnerJoin,
                ("public", "invoices"),
                "i",
                Expr::col(("i", "id")).equals(("p", "invoice_id")),
            )
            .join_as(
                JoinType::CrossJoin,
                ("private", "analytics_actor"),
                "a",
                Expr::val(true),
            )
            .and_where(Expr::col(("p", "voided_at")).is_null())
            .and_where(Expr::col(("a", "finance")).or(
                Expr::col(("a", "personal")).and(Expr::col(("i", "user_id")).equals(("a", "id"))),
            ))
            .take()
    }
    pub(super) fn analytics_repayments() -> SelectStatement {
        Query::select()
            .columns([
                ("c", "lecturer_id"),
                ("x", "currency"),
                ("r", "received_on"),
                ("r", "amount"),
            ])
            .from_as(("private", "invoice_series_repayments"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("private", "invoice_series_corrections"),
                "x",
                Expr::col(("x", "id")).equals(("r", "correction_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "id")).equals(("x", "claim_id")),
            )
            .join_as(
                JoinType::CrossJoin,
                ("private", "analytics_actor"),
                "a",
                Expr::val(true),
            )
            .and_where(Expr::col(("r", "voided_at")).is_null())
            .and_where(
                Expr::col(("a", "finance")).or(Expr::col(("a", "personal"))
                    .and(Expr::col(("c", "lecturer_id")).equals(("a", "id")))),
            )
            .take()
    }
    pub(super) fn analytics_receipts() -> SelectStatement {
        customer_adjustments("accounting_customer_payments", "paid_at", false)
    }
    pub(super) fn analytics_refunds() -> SelectStatement {
        customer_adjustments("accounting_customer_refunds", "refunded_at", true)
    }
    fn customer_adjustments(
        table: &'static str,
        date: &'static str,
        refund: bool,
    ) -> SelectStatement {
        let mut q = Query::select();
        q.columns([("i", "organisation_id"), ("i", "currency"), ("p", date)]);
        if refund {
            q.column(("p", "created_at"));
        }
        q.columns([("p", "amount"), ("p", "reverses_id")])
            .from_as(("private", table), "p")
            .join_as(
                JoinType::InnerJoin,
                ("private", "accounting_customer_invoices"),
                "i",
                Expr::col(("i", "id")).equals(("p", "invoice_id")),
            )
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
                Expr::col(("m", "organisation_id")).equals(("i", "organisation_id")),
            )
            .and_where(
                Expr::col(("a", "finance"))
                    .or(Expr::col(("a", "jobs")))
                    .and(Expr::col(("a", "gross")))
                    .or(Expr::col(("m", "organisation_id")).is_not_null()),
            )
            .take()
    }
}
mod scope {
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
        let revised =
            Expr::col(("am", "accepted")).binary(PgBinOper::CastJsonField, "total_amount");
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
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("analytics_actor", scope::analytics_actor()),
    built_view!("analytics_organisations", scope::analytics_organisations()),
    built_view!("analytics_claim_scope", scope::analytics_claim_scope()),
    built_view!("analytics_sessions", scope::analytics_sessions()),
    built_view!("analytics_revisions", scope::analytics_revisions()),
    built_view!("analytics_terms", scope::analytics_terms()),
    built_view!("analytics_jobs_v2", projections::analytics_jobs_v2()),
    built_view!("analytics_job_times", projections::analytics_job_times()),
    built_view!("analytics_taken", projections::analytics_taken()),
    built_view!("analytics_payments", projections::analytics_payments()),
    built_view!("analytics_repayments", projections::analytics_repayments()),
    built_view!("analytics_receipts", projections::analytics_receipts()),
    built_view!("analytics_refunds", projections::analytics_refunds()),
];

#[test]
fn analytics_terms_reuse_the_outer_claim_and_keep_margin_separate() {
    use sea_query::PostgresQueryBuilder;
    let terms = scope::analytics_terms().to_string(PostgresQueryBuilder);
    assert!(terms.contains(r#"LATERAL (SELECT "c"."total_amount" WHERE "a"."net")"#));
    assert!(terms.contains(r#"CASE WHEN ("a"."margin") THEN "internal"."amount""#));
    let receipts = projections::analytics_receipts().to_string(PostgresQueryBuilder);
    assert!(receipts.contains(r#"("a"."finance" OR "a"."jobs") AND "a"."gross""#));
}
