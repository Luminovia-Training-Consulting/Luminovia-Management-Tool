//! Typed actor and claim projections for invoice review cases.
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn case_actor() -> SelectStatement {
    Query::select()
        .columns([("a", "id"), ("a", "lecturer"), ("a", "finance")])
        .from_as(("private", "commercial_scope"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("private", "reader_installation"),
            "i",
            Expr::col(("i", "edition")).eq("internal"),
        )
        .and_where(Expr::col(("a", "lecturer")).or(Expr::col(("a", "finance"))))
        .take()
}

pub(super) fn case_claims() -> SelectStatement {
    let invoiced = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "invoice_items"), "it")
            .and_where(Expr::col(("it", "claim_id")).equals(("c", "id")))
            .and_where(Expr::col(("it", "active")))
            .take(),
    );
    Query::select()
        .columns([
            ("c", "id"),
            ("c", "job_id"),
            ("j", "title"),
            ("c", "lecturer_id"),
            ("p", "display_name"),
            ("c", "status"),
            ("c", "created_at"),
            ("c", "total_amount"),
            ("c", "currency"),
        ])
        .expr_as(
            Expr::col(("c", "lecturer_id")).eq(crate::commands::uid()),
            "mine",
        )
        .column(("j", "company_internal"))
        .expr_as(invoiced, "invoiced")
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
            JoinType::CrossJoin,
            ("private", "case_actor"),
            "a",
            Expr::val(true),
        )
        .and_where(Expr::col(("a", "finance")).or(
            Expr::col(("a", "lecturer")).and(Expr::col(("a", "id")).equals(("c", "lecturer_id"))),
        ))
        .take()
}

#[test]
fn case_claims_preserve_actor_access_and_invoiced_fact() {
    use sea_query::PostgresQueryBuilder;
    let actor = case_actor().to_string(PostgresQueryBuilder);
    let claims = case_claims().to_string(PostgresQueryBuilder);
    assert!(actor.contains("commercial_scope") && actor.contains("reader_installation"));
    assert!(actor.contains("lecturer") && actor.contains("finance"));
    for field in [
        "total_amount",
        "currency",
        "mine",
        "company_internal",
        "invoiced",
        "invoice_items",
    ] {
        assert!(claims.contains(field), "missing claim fact {field}");
    }
    assert!(claims.contains("auth.uid"));
    assert!(claims.contains("case_actor"));
}
