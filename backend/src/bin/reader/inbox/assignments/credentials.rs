use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn notice_credentials() -> SelectStatement {
    let evidence = Expr::exists(
        Query::select()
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
            .take(),
    );
    Query::select()
        .columns([("t", "topic_id"), ("t", "verified"), ("t", "valid_until")])
        .expr_as(evidence, "evidence")
        .from_as(("public", "lecturer_topics"), "t")
        .and_where(Expr::col(("t", "user_id")).eq(crate::commands::uid()))
        .take()
}

#[test]
fn credential_evidence_pins_attestation_version_hash_and_document_owner() {
    let sql = notice_credentials().to_string(sea_query::PostgresQueryBuilder);
    for marker in [
        r#""a"."version" = "s"."version""#,
        r#""a"."evidence_id" = "s"."evidence_id""#,
        r#""v"."sha256" = "e"."sha256""#,
        r#""d"."owner_id" = "t"."user_id""#,
        "'attest'",
        "'document_evidence'",
    ] {
        assert!(sql.contains(marker), "{sql}");
    }
}
