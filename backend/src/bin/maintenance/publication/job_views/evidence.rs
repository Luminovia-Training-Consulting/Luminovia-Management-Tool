use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn contract_facts() -> SelectStatement {
    Query::select()
        .columns([
            ("c", "user_id"),
            ("c", "id"),
            ("c", "parent_contract_id"),
            ("c", "version"),
            ("c", "status"),
            ("c", "effective_from"),
            ("c", "expires_at"),
        ])
        .expr_as(Expr::col(("c", "revoked_at")).is_not_null(), "revoked")
        .from_as(("public", "contracts"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("portal_publication", "candidates"),
            "p",
            Expr::col(("p", "id")).equals(("c", "user_id")),
        )
        .and_where(Expr::col(("p", "cv")))
        .and_where(Expr::col(("p", "exempt")).not())
        .take()
}

pub(super) fn credentials() -> SelectStatement {
    let attested = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "qualification_states"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "qualification_events"),
            "a",
            Expr::col(("a", "user_id"))
                .equals(("s", "user_id"))
                .and(Expr::col(("a", "topic_id")).equals(("s", "topic_id")))
                .and(Expr::col(("a", "version")).equals(("s", "version")))
                .and(Expr::col(("a", "evidence_id")).equals(("s", "evidence_id")))
                .and(Expr::col(("a", "action")).eq("attest"))
                .and(Expr::col(("a", "verified")))
                .and(Expr::col(("a", "basis")).eq("document_evidence")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "qualification_evidence"),
            "e",
            Expr::col(("e", "id"))
                .equals(("s", "evidence_id"))
                .and(Expr::col(("e", "withdrawn_at")).is_null()),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id"))
                .equals(("e", "document_version_id"))
                .and(Expr::col(("v", "status")).eq("clean"))
                .and(Expr::col(("v", "sha256")).equals(("e", "sha256"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id"))
                .equals(("v", "document_id"))
                .and(Expr::col(("d", "deleted_at")).is_null())
                .and(Expr::col(("d", "owner_id")).equals(("t", "user_id")))
                .and(Expr::col(("d", "kind")).eq("certificate"))
                .and(Expr::col(("d", "scope")).eq("personal")),
        )
        .and_where(Expr::col(("s", "user_id")).equals(("t", "user_id")))
        .and_where(Expr::col(("s", "topic_id")).equals(("t", "topic_id")))
        .take();
    Query::select()
        .columns([
            ("t", "user_id"),
            ("t", "topic_id"),
            ("t", "verified"),
            ("t", "valid_until"),
        ])
        .expr_as(Expr::exists(attested), "evidence")
        .from_as(("public", "lecturer_topics"), "t")
        .join_as(
            JoinType::InnerJoin,
            ("portal_publication", "candidates"),
            "p",
            Expr::col(("p", "id")).equals(("t", "user_id")),
        )
        .take()
}

pub(super) fn notices() -> SelectStatement {
    Query::select()
        .columns([("n", "user_id"), ("n", "kind"), ("n", "resource_id")])
        .from_as(("public", "notifications"), "n")
        .and_where(Expr::col(("n", "kind")).eq("job_matching"))
        .and_where(
            Expr::col(("n", "resource_id")).in_subquery(
                Query::select()
                    .column("id")
                    .from(("portal_publication", "job"))
                    .and_where(Expr::col("stage").eq("close"))
                    .and_where(Expr::col("status").eq("published"))
                    .take(),
            ),
        )
        .and_where(
            Expr::col(("n", "user_id")).in_subquery(
                Query::select()
                    .column("id")
                    .from(("portal_publication", "candidates"))
                    .take(),
            ),
        )
        .take()
}

#[test]
fn credential_facts_bind_attestation_hash_and_document_owner() {
    let sql = credentials().to_string(sea_query::PostgresQueryBuilder);
    assert!(sql.contains(r#""a"."evidence_id" = "s"."evidence_id""#));
    assert!(sql.contains(r#""v"."sha256" = "e"."sha256""#));
    assert!(sql.contains(r#""d"."owner_id" = "t"."user_id""#));
}
