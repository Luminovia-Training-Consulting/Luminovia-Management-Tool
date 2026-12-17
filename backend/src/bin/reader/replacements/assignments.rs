use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn swap_assignments_v2() -> SelectStatement {
    let open_offer = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "replacement_offers"), "o")
            .and_where(Expr::col(("o", "original_claim_id")).equals(("c", "id")))
            .and_where(Expr::col(("o", "status")).eq("open"))
            .take(),
    );
    Query::select()
        .columns([("c", "id"), ("c", "job_id"), ("c", "title"), ("c", "own")])
        .column(("p", "display_name"))
        .from_as(("private", "release_claims_v2"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("c", "lecturer_id")),
        )
        .and_where(Expr::col(("c", "status")).eq("confirmed"))
        .and_where(Expr::col(("c", "invoiced")).not())
        .and_where(Expr::col(("c", "emergency")).not())
        .and_where(open_offer.not())
        .take()
}

pub(super) fn swap_job_times() -> SelectStatement {
    let assign = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "swap_assignments_v2"), "a")
            .and_where(Expr::col(("a", "job_id")).equals(("s", "job_id")))
            .take(),
    );
    Query::select()
        .columns([("s", "job_id"), ("s", "starts_at")])
        .from_as(("public", "job_sessions"), "s")
        .and_where(assign)
        .take()
}

#[test]
fn assignments_exclude_open_offers_for_the_same_claim() {
    let sql = swap_assignments_v2().to_string(sea_query::PostgresQueryBuilder);
    assert!(sql.contains(r#""o"."original_claim_id" = "c"."id""#));
    assert!(sql.contains(r#""o"."status" = 'open'"#));
    assert!(sql.contains(r#"NOT "c"."invoiced""#));
    assert!(sql.contains(r#"NOT "c"."emergency""#));
}
