use sea_query::{
    CommonTableExpression, Expr, ExprTrait, JoinType, Query, SelectStatement, UnionType, WithClause,
};

pub(super) fn allocation_restrictions() -> SelectStatement {
    let source = Query::select()
        .column(("c", "job_id"))
        .from_as("ancestry", "x")
        .join_as(
            JoinType::InnerJoin,
            ("private", "emergency_assignment_days"),
            "e",
            Expr::col(("x", "id")).equals(("e", "job_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id")).equals(("e", "source_claim_id")),
        )
        .take();
    // DISTINCT makes revisiting any prior job a no-op, including for a cycle.
    let ancestry = Query::select()
        .column("offer")
        .from(("private", "allocation_scope"))
        .union(UnionType::Distinct, source)
        .take();
    let cte = CommonTableExpression::new()
        .table_name("ancestry")
        .columns(["id"])
        .query(ancestry)
        .to_owned();
    let with = WithClause::new().recursive(true).cte(cte).to_owned();
    let link = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "reader_job_links"), "j")
            .and_where(Expr::col(("j", "job_id")).equals(("a", "offer")))
            .and_where(Expr::col(("j", "organisation_id")).equals(("b", "organisation_id")))
            .take(),
    );
    let original = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "client_course_requests"), "r")
            .join_as(
                JoinType::InnerJoin,
                "ancestry",
                "x",
                Expr::col(("x", "id")).equals(("r", "job_id")),
            )
            .and_where(Expr::col(("r", "organisation_id")).equals(("b", "organisation_id")))
            .take(),
    );
    Query::select()
        .column(("b", "organisation_id"))
        .from_as(("private", "company_lecturer_blocks"), "b")
        .join_as(
            JoinType::InnerJoin,
            ("private", "allocation_scope"),
            "a",
            Expr::col(("a", "teacher")).equals(("b", "lecturer_id")),
        )
        .and_where(Expr::col(("b", "blocked")))
        .and_where(link.or(original))
        .with_cte(with)
        .take()
}
