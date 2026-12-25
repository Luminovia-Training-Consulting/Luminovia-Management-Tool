//! Staff finance visibility is restricted to internal installations. Keep
//! historical subjects visible even if the lecturer is no longer active.
use super::{assignment, gross, manage};
use crate::commands::{scalar_field, uid};
use sea_query::{
    Expr, ExprTrait,
    JoinType::{InnerJoin, LeftJoin},
    Query, SelectStatement, UnionType,
};

fn staff() -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "staff_finance_reader"))
            .take(),
    )
}

pub(super) fn reader() -> SelectStatement {
    let managers = Query::select()
        .expr(1)
        .from(("private", "reader_roles"))
        .and_where(Expr::col("role").is_in(["admin", "management"]))
        .take();
    let internal = Query::select()
        .expr(1)
        .from(("private", "installation_identity"))
        .and_where(Expr::col("singleton"))
        .and_where(Expr::col("edition").eq("internal"))
        .take();
    Query::select()
        .column("time_zone")
        .from(("public", "profiles"))
        .and_where(Expr::col("id").eq(uid()))
        .and_where(scalar_field("dashboard_reader", "authorized"))
        .and_where(Expr::exists(managers))
        .and_where(manage())
        .and_where(Expr::exists(internal))
        .take()
}

pub(super) fn subjects() -> SelectStatement {
    let related = |table: &'static str, field: &'static str, filter: Expr| {
        Expr::exists(
            Query::select()
                .expr(1)
                .from(("public", table))
                .and_where(Expr::col(field).equals(("p", "id")))
                .and_where(filter)
                .take(),
        )
    };
    let lecturer = related(
        "user_roles",
        "user_id",
        Expr::col("role").is_in(["lecturer", "senior_lecturer"]),
    );
    let claim = related(
        "job_claims",
        "lecturer_id",
        Expr::col("status").eq("confirmed"),
    );
    let invoice = related(
        "invoices",
        "user_id",
        Expr::col("status").is_in(["submitted", "approved", "paid"]),
    );
    Query::select()
        .columns([("p", "id"), ("p", "display_name")])
        .from_as(("public", "profiles"), "p")
        .and_where(staff())
        .and_where(
            Expr::col(("p", "active"))
                .and(lecturer)
                .or(claim)
                .or(invoice),
        )
        .take()
}

pub(super) fn sessions() -> SelectStatement {
    let planned = Query::select()
        .columns([
            ("c", "lecturer_id"),
            ("f", "claim_id"),
            ("s", "starts_at"),
            ("s", "ends_at"),
        ])
        .from_as(("private", "forecast_confirmed"), "f")
        .join_as(
            InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id")).equals(("f", "claim_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "job_sessions"),
            "s",
            Expr::col(("s", "job_id")).equals(("f", "job_id")),
        )
        .and_where(staff())
        .and_where(Expr::exists(assignment(Expr::col(("f", "claim_id")))).not())
        .take();
    Query::select()
        .column(("c", "lecturer_id"))
        .expr_as(Expr::col(("c", "id")), "claim_id")
        .columns([("s", "starts_at"), ("s", "ends_at")])
        .from_as(("public", "job_claims"), "c")
        .join_as(
            InnerJoin,
            ("public", "assignment_sessions"),
            "s",
            Expr::col(("s", "claim_id"))
                .equals(("c", "id"))
                .and(Expr::col(("s", "lecturer_id")).equals(("c", "lecturer_id"))),
        )
        .and_where(Expr::col(("c", "status")).eq("confirmed"))
        .and_where(Expr::col(("s", "released_at")).is_null())
        .and_where(staff())
        .union(UnionType::All, planned)
        .take()
}

pub(super) fn base() -> SelectStatement {
    let visible = Query::select()
        .expr(1)
        .from(("private", "reader_visible_jobs"))
        .and_where(Expr::col("id").equals(("f", "job_id")))
        .take();
    Query::select()
        .columns([
            ("c", "lecturer_id"),
            ("f", "claim_id"),
            ("f", "job_id"),
            ("f", "company_internal"),
            ("f", "currency"),
            ("f", "total_amount"),
            ("f", "gross_total_amount"),
            ("f", "internal_amount"),
            ("j", "title"),
        ])
        .expr_as(Expr::exists(visible), "visible")
        .expr_as(Expr::col(("l", "currency")), "ledger_currency")
        .columns([("l", "platform_total_amount"), ("f", "internal_fee")])
        .from_as(("private", "forecast_base_v2"), "f")
        .join_as(
            InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id")).equals(("f", "claim_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("f", "job_id")),
        )
        .join_as(
            LeftJoin,
            ("private", "claim_revenue_ledger"),
            "l",
            Expr::col(("l", "claim_id"))
                .equals(("c", "id"))
                .and(gross()),
        )
        .and_where(staff())
        .take()
}

pub(super) fn versions() -> SelectStatement {
    Query::select()
        .columns([("c", "claim_id"), ("c", "lecturer_id"), ("v", "version")])
        .from_as(("private", "staff_finance_base_v2"), "c")
        .join_as(
            InnerJoin,
            ("private", "assignment_financial_amendments"),
            "m",
            Expr::col(("m", "claim_id"))
                .equals(("c", "claim_id"))
                .and(Expr::col(("m", "currency")).equals(("c", "ledger_currency"))),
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

pub(super) fn terms() -> SelectStatement {
    versions().column(("m", "platform_total_amount")).take()
}

pub(super) fn repayments() -> SelectStatement {
    Query::select()
        .columns([
            ("c", "lecturer_id"),
            ("r", "received_on"),
            ("x", "currency"),
            ("r", "amount"),
        ])
        .from_as(("private", "invoice_series_repayments"), "r")
        .join_as(
            InnerJoin,
            ("private", "invoice_series_corrections"),
            "x",
            Expr::col(("x", "id")).equals(("r", "correction_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id")).equals(("x", "claim_id")),
        )
        .and_where(Expr::col(("r", "voided_at")).is_null())
        .and_where(staff())
        .take()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;
    #[test]
    fn both_sources_require_staff_and_only_plan_without_history() {
        let sql = sessions().to_string(PostgresQueryBuilder);
        assert_eq!(sql.matches("staff_finance_reader").count(), 2);
        assert_eq!(sql.matches("assignment_sessions").count(), 2);
        assert!(sql.contains("NOT EXISTS"));
    }
    #[test]
    fn platform_terms_use_the_same_currency_and_claim_as_versions() {
        for query in [terms(), versions()] {
            let sql = query.to_string(PostgresQueryBuilder);
            assert!(sql.contains(r#""m"."currency" = "c"."ledger_currency""#));
            assert!(sql.contains(r#""v"."claim_id" = "c"."claim_id""#));
        }
    }
}
