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
        .and_where(super::manage().or(
            crate::reader_scope::teaching_role().and(Expr::col(("c", "lecturer_id")).eq(caller)),
        ))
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
