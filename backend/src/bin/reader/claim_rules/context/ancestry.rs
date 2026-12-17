use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement, UnionType};

pub(super) fn ancestry() -> SelectStatement {
    let mut seed = Query::select().column("job").from("a").take();
    let recursive = Query::select()
        .expr(Expr::col(("c", "job_id")))
        .from_as("ancestry", "x")
        .join_as(
            JoinType::InnerJoin,
            ("private", "emergency_assignment_days"),
            "e",
            Expr::col(("e", "job_id")).equals(("x", "job")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id")).equals(("e", "source_claim_id")),
        )
        .take();
    seed.union(UnionType::Distinct, recursive).take()
}
