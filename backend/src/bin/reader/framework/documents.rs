//! Retained contract evidence and unregistered personal contract candidates.
use sea_query::{
    Expr, ExprTrait,
    JoinType::{InnerJoin, LeftJoin},
    Query, SelectStatement,
};

pub(super) fn framework_evidence() -> SelectStatement {
    Query::select()
        .column(("f", "organisation_id"))
        .columns([("d", "id"), ("d", "created_at"), ("d", "original_name")])
        .column(("f", "shared_with_company"))
        .column(("v", "scanner_version"))
        .columns([("r", "approved"), ("r", "valid_until")])
        .from_as(("private", "organisation_contract_files"), "f")
        .join_as(
            InnerJoin,
            ("private", "framework_companies"),
            "c",
            Expr::col(("c", "id")).equals(("f", "organisation_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id"))
                .equals(("f", "document_id"))
                .and(Expr::col(("d", "current_version_id")).equals(("f", "version_id"))),
        )
        .join_as(
            InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id"))
                .equals(("f", "version_id"))
                .and(Expr::col(("v", "document_id")).equals(("d", "id"))),
        )
        .join_as(
            LeftJoin,
            ("private", "organisation_contract_reviews"),
            "r",
            Expr::col(("r", "document_id")).equals(("d", "id")),
        )
        .and_where(Expr::col(("f", "retained_at")).is_not_null())
        .and_where(Expr::col(("d", "kind")).eq("organisation_contract"))
        .and_where(Expr::col(("d", "deleted_at")).is_null())
        .and_where(Expr::col(("d", "status")).eq("clean"))
        .and_where(Expr::col(("v", "status")).eq("clean"))
        .and_where(Expr::col(("v", "mime_type")).eq("application/pdf"))
        .and_where(Expr::col(("v", "version")).eq(1))
        .and_where(Expr::col(("v", "sha256")).equals(("f", "expected_sha256")))
        .and_where(super::document_guard(Some(Expr::col((
            "f",
            "organisation_id",
        )))))
        .take()
}

pub(super) fn contract_candidates() -> SelectStatement {
    Query::select()
        .column(("d", "owner_id"))
        .expr_as(Expr::col(("d", "id")), "document_id")
        .column(("d", "created_at"))
        .expr_as(Expr::col(("v", "id")), "version_id")
        .columns([("v", "original_name"), ("v", "sha256")])
        .from_as(("public", "documents"), "d")
        .join_as(
            InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "document_id"))
                .equals(("d", "id"))
                .and(Expr::col(("v", "id")).equals(("d", "current_version_id"))),
        )
        .and_where(crate::commands::scalar_field("contract_staff", "allowed"))
        .and_where(Expr::col(("d", "scope")).eq("personal"))
        .and_where(Expr::col(("d", "kind")).eq("contract"))
        .and_where(Expr::col(("d", "deleted_at")).is_null())
        .and_where(Expr::col(("d", "status")).eq("clean"))
        .and_where(Expr::col(("v", "status")).eq("clean"))
        .and_where(Expr::col(("v", "mime_type")).eq("application/pdf"))
        .and_where(Expr::col(("v", "sha256")).is_not_null())
        .and_where(
            Expr::exists(
                Query::select()
                    .expr(1)
                    .from_as(("public", "contracts"), "registered")
                    .and_where(Expr::col(("registered", "document_version_id")).equals(("v", "id")))
                    .take(),
            )
            .not(),
        )
        .and_where(super::document_guard(None))
        .take()
}

#[test]
fn framework_document_views_keep_receipt_scope_and_current_version_checks() {
    use sea_query::PostgresQueryBuilder;
    let evidence = framework_evidence().to_string(PostgresQueryBuilder);
    let candidates = contract_candidates().to_string(PostgresQueryBuilder);
    assert!(evidence.contains("organisation_contract"));
    assert!(evidence.contains("expected_sha256"));
    assert!(evidence.contains("deletion_operations"));
    assert!(candidates.contains("deletion_operations"));
    assert!(evidence.contains("object_path"));
    assert!(candidates.contains("contract_staff"));
    assert!(candidates.contains("registered"));
    assert!(candidates.contains("object_path"));
    assert!(candidates.contains("document_version_id"));
    assert!(candidates.contains("version_id"));
}
