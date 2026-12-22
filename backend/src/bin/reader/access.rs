//! Read-only facts shared by the direct finance repositories.
use super::Projection;
use sea_query::{Expr, ExprTrait, Query, SelectStatement};
mod book {
    //! Typed direct finance invoice and payment projections.
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    use super::manage;

    pub(super) fn book_invoices() -> SelectStatement {
        Query::select()
            .columns([
                ("i", "id"),
                ("i", "user_id"),
                ("i", "number"),
                ("i", "status"),
                ("i", "currency"),
                ("i", "issued_on"),
                ("i", "due_on"),
                ("i", "created_at"),
                ("i", "note"),
                ("i", "labels"),
                ("i", "total_amount"),
                ("i", "document_version_id"),
                ("p", "display_name"),
            ])
            .from_as(("public", "invoices"), "i")
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id")).equals(("i", "user_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "reader_identity"),
                "a",
                Expr::col(("a", "operational")),
            )
            .and_where(Expr::col(("i", "user_id")).equals(("a", "id")).or(manage()))
            .take()
    }

    pub(super) fn book_items() -> SelectStatement {
        Query::select()
            .columns([("x", "invoice_id"), ("x", "claim_id")])
            .from_as(("public", "invoice_items"), "x")
            .join_as(
                JoinType::InnerJoin,
                ("private", "book_invoices"),
                "i",
                Expr::col(("i", "id")).equals(("x", "invoice_id")),
            )
            .take()
    }

    pub(super) fn book_receipts() -> SelectStatement {
        Query::select()
            .columns([
                ("p", "id"),
                ("p", "invoice_id"),
                ("p", "amount"),
                ("p", "currency"),
                ("p", "paid_at"),
                ("p", "reference"),
                ("p", "created_at"),
                ("p", "voided_at"),
                ("p", "void_reason"),
            ])
            .from_as(("public", "payment_records"), "p")
            .join_as(
                JoinType::InnerJoin,
                ("private", "book_invoices"),
                "i",
                Expr::col(("i", "id")).equals(("p", "invoice_id")),
            )
            .take()
    }

    pub(super) fn invoice_payment_recorders() -> SelectStatement {
        let operational = crate::commands::scalar_field("reader_identity", "operational");
        Query::select()
            .expr_as(Expr::col(("r", "id")), "payment_id")
            .column(("p", "display_name"))
            .from_as(("public", "payment_records"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id")).equals(("r", "recorded_by")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "invoices"),
                "i",
                Expr::col(("i", "id")).equals(("r", "invoice_id")),
            )
            .and_where(operational)
            .and_where(
                Expr::col(("i", "user_id"))
                    .eq(crate::commands::uid())
                    .or(manage()),
            )
            .take()
    }

    #[test]
    fn book_views_keep_invoice_ownership_and_payment_recorder_gates() {
        use sea_query::PostgresQueryBuilder;
        let invoices = book_invoices().to_string(PostgresQueryBuilder);
        let items = book_items().to_string(PostgresQueryBuilder);
        let receipts = book_receipts().to_string(PostgresQueryBuilder);
        let recorders = invoice_payment_recorders().to_string(PostgresQueryBuilder);
        for field in [
            "number",
            "status",
            "total_amount",
            "document_version_id",
            "display_name",
        ] {
            assert!(invoices.contains(field), "missing invoice field {field}");
        }
        assert!(invoices.contains("finance.manage"));
        assert!(items.contains("book_invoices") && items.contains("claim_id"));
        assert!(receipts.contains("payment_records") && receipts.contains("void_reason"));
        assert!(recorders.contains("recorded_by") && recorders.contains("payment_id"));
        assert!(recorders.contains("finance.manage") && recorders.contains("auth.uid"));
    }
}
mod commission {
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
}
mod company {
    use sea_query::extension::postgres::PgBinOper;
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement, UnionType};

    fn entry() -> SelectStatement {
        let payload = || Expr::col(("r", "payload"));
        let mut requests = Query::select()
            .column(("r", "organisation_id"))
            .expr_as(
                payload().binary(PgBinOper::CastJsonField, "currency"),
                "currency",
            )
            .column(("r", "job_id"))
            .expr_as(
                Func::cust("pg_catalog.jsonb_exists")
                    .arg(payload())
                    .arg("own_lecturers_only"),
                "own_only",
            )
            .expr_as(
                payload().binary(PgBinOper::CastJsonField, "gross_total_amount"),
                "requested_total",
            )
            .from_as(("private", "client_course_requests"), "r")
            .and_where(Expr::col(("r", "status")).ne("cancelled"))
            .take();
        let any_request = Query::select()
            .expr(1)
            .from_as(("private", "client_course_requests"), "r")
            .and_where(Expr::col(("r", "job_id")).equals(("f", "job_id")))
            .take();
        let offers = Query::select()
            .columns([("f", "organisation_id"), ("f", "currency"), ("f", "job_id")])
            .expr(false)
            .expr(Expr::val(Option::<String>::None).cast_as("text"))
            .from_as(("private", "job_commission_offers"), "f")
            .and_where(Expr::exists(any_request).not())
            .take();
        requests.union(UnionType::All, offers).take()
    }

    pub(super) fn dashboard_company_inputs() -> SelectStatement {
        let accepted = Query::select()
            .columns([("l", "job_id"), ("l", "gross_total_amount")])
            .from_as(("private", "claim_revenue_ledger"), "l")
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "id"))
                    .equals(("l", "claim_id"))
                    .and(Expr::col(("c", "status")).eq("confirmed")),
            )
            .take();
        let memberships = Query::select()
            .column("organisation_id")
            .from(("private", "dashboard_memberships"))
            .take();
        Query::select()
            .expr_as(Expr::col(("o", "id")), "organisation_id")
            .expr_as(Expr::col(("o", "name")), "organisation_name")
            .columns([
                ("entry", "currency"),
                ("accepted", "gross_total_amount"),
                ("entry", "own_only"),
                ("entry", "requested_total"),
            ])
            .from_subquery(entry(), "entry")
            .join_as(
                JoinType::InnerJoin,
                ("public", "organisations"),
                "o",
                Expr::col(("o", "id")).equals(("entry", "organisation_id")),
            )
            .join_subquery(
                JoinType::LeftJoin,
                accepted,
                "accepted",
                Expr::col(("accepted", "job_id")).equals(("entry", "job_id")),
            )
            .and_where(Expr::col(("o", "id")).in_subquery(memberships))
            .take()
    }

    #[test]
    fn offer_fallback_is_suppressed_by_any_matching_request() {
        let sql = dashboard_company_inputs().to_string(sea_query::PostgresQueryBuilder);
        for marker in [
            "UNION ALL",
            "jsonb_exists",
            "own_lecturers_only",
            "dashboard_memberships",
            "'confirmed'",
        ] {
            assert!(sql.contains(marker), "{sql}");
        }
        assert_eq!(sql.matches("'cancelled'").count(), 1);
        assert!(sql.contains(r#""r"."job_id" = "f"."job_id""#));
    }
}
mod earning {
    use crate::commands::{scalar_field, uid};
    use sea_query::extension::postgres::PgBinOper;
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    fn internal_fee() -> Expr {
        Expr::col(("internal", "calculation"))
            .binary(PgBinOper::GetJsonField, "fee")
            .binary(PgBinOper::CastJsonField, "total")
    }

    pub(super) fn earning_base() -> SelectStatement {
        let customer = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "reader_customer_jobs"), "cj")
            .and_where(Expr::col(("cj", "id")).equals(("j", "id")))
            .take();
        let internal_access = super::manage().or(Expr::col(("c", "lecturer_id")).eq(uid()));
        let caller = Expr::from(Query::select().expr(uid()).take());
        Query::select()
            .expr_as(Expr::col(("c", "id")), "claim_id")
            .columns([("c", "job_id"), ("c", "lecturer_id")])
            .expr_as(Expr::col(("p", "display_name")), "lecturer_name")
            .column(("j", "title"))
            .column(("customer", "customer_name"))
            .columns([
                ("c", "created_at"),
                ("c", "status"),
                ("c", "amount"),
                ("c", "rate_unit"),
                ("c", "total_amount"),
                ("c", "currency"),
            ])
            .expr_as(Expr::col(("i", "id")), "invoice_id")
            .expr_as(Expr::col(("i", "status")), "invoice_status")
            .expr_as(Expr::col(("i", "total_amount")), "invoice_total")
            .expr_as(
                Expr::col(("i", "series_approval_id")).is_not_null(),
                "series",
            )
            .column(("a", "gross_amount"))
            .expr_as(
                Expr::col(("i", "exception_approval_id")).is_not_null(),
                "exceptional",
            )
            .columns([
                ("i", "series_approval_id"),
                ("i", "exception_approval_id"),
                ("j", "company_internal"),
            ])
            .expr_as(internal_fee(), "internal_fee")
            .from_as(("public", "job_claims"), "c")
            .join_as(
                JoinType::InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id")).equals(("c", "job_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id")).equals(("c", "lecturer_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "jobs"),
                "customer",
                Expr::col(("customer", "id"))
                    .equals(("j", "id"))
                    .and(Expr::exists(customer)),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "invoice_items"),
                "item",
                Expr::col(("item", "claim_id"))
                    .equals(("c", "id"))
                    .and(Expr::col(("item", "active")))
                    .and(Expr::col(("item", "interim")).not()),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "invoices"),
                "i",
                Expr::col(("i", "id")).equals(("item", "invoice_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "invoice_series_approvals"),
                "a",
                Expr::col(("a", "id")).equals(("i", "series_approval_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "internal_course_revenue"),
                "internal",
                Expr::col(("internal", "job_id"))
                    .equals(("j", "id"))
                    .and(Expr::col(("j", "company_internal")))
                    .and(internal_access),
            )
            .and_where(Expr::col(("c", "status")).is_in(["confirmed", "cancelled"]))
            .and_where(scalar_field("reader_identity", "operational"))
            .and_where(
                Expr::col(("j", "company_internal"))
                    .not()
                    .or(Expr::col(("c", "status"))
                        .eq("confirmed")
                        .and(internal_fee().is_not_null())),
            )
            .and_where(
                super::manage().or(crate::reader_scope::teaching_role()
                    .and(Expr::col(("c", "lecturer_id")).eq(caller))),
            )
            .take()
    }

    pub(super) fn earning_versions() -> SelectStatement {
        Query::select()
            .columns([("c", "claim_id"), ("c", "lecturer_id"), ("m", "version")])
            .from_as(("private", "earning_base"), "c")
            .join_as(
                JoinType::LeftJoin,
                ("private", "assignment_amendments"),
                "m",
                Expr::col(("m", "claim_id"))
                    .equals(("c", "claim_id"))
                    .and(Expr::col(("c", "status")).eq("confirmed")),
            )
            .take()
    }

    pub(super) fn earning_terms() -> SelectStatement {
        Query::select()
            .expr_as(Expr::col(("c", "claim_id")), "amended_claim")
            .column(("m", "version"))
            .expr_as(
                Expr::col(("m", "accepted")).binary(PgBinOper::CastJsonField, "amount"),
                "revised_amount",
            )
            .expr_as(
                Expr::col(("m", "accepted")).binary(PgBinOper::CastJsonField, "rate_unit"),
                "revised_unit",
            )
            .expr_as(
                Expr::col(("m", "accepted")).binary(PgBinOper::CastJsonField, "total_amount"),
                "revised_total",
            )
            .from_as(("private", "earning_base"), "c")
            .join_as(
                JoinType::InnerJoin,
                ("private", "assignment_amendments"),
                "m",
                Expr::col(("m", "claim_id"))
                    .equals(("c", "claim_id"))
                    .and(Expr::col(("c", "status")).eq("confirmed")),
            )
            .take()
    }

    pub(super) fn earning_reviews() -> SelectStatement {
        Query::select()
            .expr_as(Expr::col(("c", "claim_id")), "reviewed_claim")
            .expr_as(Expr::col(("r", "id")), "review_id")
            .column(("r", "requested_at"))
            .expr_as(Expr::col(("r", "status")), "review_status")
            .column(("r", "resolution_note"))
            .from_as(("private", "earning_base"), "c")
            .join_as(
                JoinType::InnerJoin,
                ("private", "invoice_review_requests"),
                "r",
                Expr::col(("r", "claim_id"))
                    .equals(("c", "claim_id"))
                    .and(Expr::col(("r", "requested_by")).equals(("c", "lecturer_id"))),
            )
            .take()
    }

    pub(super) fn earning_session_inputs() -> SelectStatement {
        Query::select()
            .columns([
                ("c", "claim_id"),
                ("s", "starts_at"),
                ("s", "ends_at"),
                ("s", "released_at"),
            ])
            .expr_as(Expr::col(("x", "session_id")), "superseded")
            .from_as(("private", "earning_base"), "c")
            .join_as(
                JoinType::InnerJoin,
                ("public", "assignment_sessions"),
                "s",
                Expr::col(("s", "claim_id")).equals(("c", "claim_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "assignment_session_supersessions"),
                "x",
                Expr::col(("x", "session_id")).equals(("s", "id")),
            )
            .take()
    }

    pub(super) fn earning_plan_inputs() -> SelectStatement {
        Query::select()
            .column(("c", "claim_id"))
            .expr_as(Expr::col(("s", "id")), "session_id")
            .from_as(("private", "earning_base"), "c")
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_sessions"),
                "s",
                Expr::col(("s", "job_id")).equals(("c", "job_id")),
            )
            .take()
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use sea_query::PostgresQueryBuilder;

        #[test]
        fn earning_base_keeps_finance_and_internal_course_guards() {
            let sql = earning_base().to_string(PostgresQueryBuilder);
            assert!(sql.contains(r#""c"."status" IN ('confirmed', 'cancelled')"#));
            assert!(sql.contains(r#""internal"."calculation" -> 'fee'"#));
            assert!(sql.contains("->> 'total'"));
            assert!(sql.contains("finance.manage"));
            assert!(sql.contains("reader_customer_jobs"));
            assert!(sql.contains(r#""item"."active" AND (NOT "item"."interim")"#));
            let versions = earning_versions().to_string(PostgresQueryBuilder);
            assert!(versions.contains("LEFT JOIN"));
            assert!(versions.contains("assignment_amendments"));
        }
    }
}
#[path = "access/staff.rs"]
mod staff;

fn permission(name: &'static str) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "reader_grants"))
            .and_where(Expr::col("permission").eq(name))
            .take(),
    )
}
fn manage() -> Expr {
    permission("finance.manage")
}
fn gross() -> Expr {
    permission("finance.gross.read")
}

fn assignment(claim: Expr) -> SelectStatement {
    Query::select()
        .expr(1)
        .from(("public", "assignment_sessions"))
        .and_where(Expr::col("claim_id").eq(claim))
        .take()
}

#[path = "access/forecast.rs"]
mod forecast;

pub(super) const GATE: &str = "dashboard_reader";

// Build once from the validated installation logins, before any consumer.
pub(super) fn install_gate(
    out: &mut impl std::io::Write,
    login: &str,
    writer: Option<&str>,
) -> std::io::Result<()> {
    let rows = authorized(login, writer);
    writeln!(
        out,
        "create or replace view private.{GATE} with (security_barrier=true) as
{rows};
revoke all on private.{GATE} from public, anon, service_role, authenticated;
grant select on private.{GATE} to authenticated;"
    )
}

fn authorized(login: &str, writer: Option<&str>) -> String {
    use sea_query::PostgresQueryBuilder;
    let identity = |value: &str| Expr::val(value.to_owned()).cast_as("name");
    let session = Expr::custom_keyword("SESSION_USER");
    let gate = match writer {
        Some(writer) => session.is_in([identity(login), identity(writer)]),
        None => session.eq(identity(login)),
    };
    Query::select()
        .expr_as(gate, "authorized")
        .to_string(PostgresQueryBuilder)
}

mod memberships {
    //! Identical membership rules for the dashboard and isolated deletion preview.
    //! Only the source of reader-scoped relations changes.
    use crate::{commands::uid, reader_scope::Source};
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    fn actor() -> Expr {
        Expr::from(Query::select().expr(uid()).take())
    }
    fn flag(source: Source, table: &'static str, column: &'static str) -> Expr {
        Expr::from(
            Query::select()
                .column(column)
                .from(source.table(table))
                .take(),
        )
    }

    pub(super) fn roles(source: Source) -> SelectStatement {
        Query::select()
            .column(("u", "role"))
            .from_as(("public", "user_roles"), "u")
            .and_where(Expr::col(("u", "user_id")).eq(actor()))
            .and_where(flag(source, "reader_identity", "operational"))
            .take()
    }

    pub(super) fn grants(source: Source) -> SelectStatement {
        Query::select()
            .column(("p", "permission"))
            .from_as(("public", "role_permissions"), "p")
            .join_as(
                JoinType::InnerJoin,
                source.table("reader_roles"),
                "r",
                Expr::col(("r", "role")).equals(("p", "role")),
            )
            .take()
    }

    pub(super) fn organisations(source: Source) -> SelectStatement {
        let client = Query::select()
            .expr(1)
            .from(source.table("reader_roles"))
            .and_where(Expr::col("role").eq("client"))
            .take();
        Query::select()
            .column(("m", "organisation_id"))
            .from_as(("public", "client_organisation_memberships"), "m")
            .join_as(
                JoinType::InnerJoin,
                ("public", "organisations"),
                "o",
                Expr::col(("o", "id")).equals(("m", "organisation_id")),
            )
            .and_where(flag(source, "dashboard_reader", "authorized"))
            .and_where(Expr::exists(client))
            .and_where(Expr::col(("m", "user_id")).eq(actor()))
            .and_where(Expr::col(("m", "removed_at")).is_null())
            .and_where(Expr::col(("o", "archived_at")).is_null())
            .take()
    }

    pub(super) fn clients(source: Source) -> SelectStatement {
        let internal = Query::select()
            .expr(1)
            .from(("private", "installation_identity"))
            .and_where(Expr::col("edition").eq("internal"))
            .take();
        let another = Query::select()
            .expr(1)
            .from_as(source.table("dashboard_memberships"), "other")
            .and_where(Expr::col(("other", "organisation_id")).not_equals(("m", "organisation_id")))
            .take();
        Query::select()
            .column(("m", "organisation_id"))
            .from_as(source.table("dashboard_memberships"), "m")
            .and_where(Expr::exists(internal).not().or(Expr::exists(another).not()))
            .take()
    }
}
room_registry!(MEMBERSHIPS, {
    "reader_roles" => memberships::roles,
    "reader_grants" => memberships::grants,
    "dashboard_memberships" => memberships::organisations,
    "reader_lms_clients" => memberships::clients,
});

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!(
        "dashboard_company_inputs",
        company::dashboard_company_inputs()
    ),
    built_view!("book_invoices", book::book_invoices()),
    built_view!("book_items", book::book_items()),
    built_view!("book_receipts", book::book_receipts()),
    built_view!(
        "invoice_payment_recorders",
        book::invoice_payment_recorders()
    ),
    built_view!("earning_base", earning::earning_base()),
    built_view!("earning_versions", earning::earning_versions()),
    built_view!("earning_terms", earning::earning_terms()),
    built_view!("earning_reviews", earning::earning_reviews()),
    built_view!("earning_session_inputs", earning::earning_session_inputs()),
    built_view!("earning_plan_inputs", earning::earning_plan_inputs()),
    built_view!("commission_base", commission::commission_base()),
    built_view!("commission_versions", commission::commission_versions()),
    built_view!("commission_terms", commission::commission_terms()),
    built_view!("commission_prices", commission::commission_prices()),
    built_view!(
        "commission_slot_inputs",
        commission::commission_slot_inputs()
    ),
    built_view!("forecast_confirmed", forecast::confirmed()),
    built_view!("forecast_active_sessions", forecast::sessions()),
    built_view!("forecast_base_v2", forecast::base()),
    built_view!("forecast_payment_inputs", forecast::payments()),
    built_view!("forecast_offer_inputs_v2", forecast::offers()),
    built_view!("forecast_positions", forecast::positions()),
    built_view!("forecast_schedule", forecast::schedule()),
    built_view!("forecast_request_inputs", forecast::requests()),
    built_view!("staff_finance_reader", staff::reader()),
    built_view!("staff_finance_subjects", staff::subjects()),
    built_view!("staff_finance_sessions", staff::sessions()),
    built_view!("forecast_versions_v2", forecast::versions()),
    built_view!("forecast_terms", forecast::terms()),
    built_view!("staff_finance_base_v2", staff::base()),
    built_view!("staff_platform_versions", staff::versions()),
    built_view!("staff_platform_terms", staff::terms()),
    built_view!("staff_finance_repayments", staff::repayments()),
];
