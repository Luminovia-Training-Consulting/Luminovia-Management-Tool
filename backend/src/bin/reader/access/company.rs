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
