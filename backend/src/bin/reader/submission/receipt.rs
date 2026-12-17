use crate::commands::path;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

fn exists(query: SelectStatement) -> Expr {
    Expr::exists(query)
}

pub(super) fn submission_receipt() -> SelectStatement {
    let fences = exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "learning_file_fences"), "f")
            .and_where(Expr::col(("f", "id")).equals(("d", "id")))
            .take(),
    );
    Query::select()
        .columns([("e", "id")])
        .expr_as(Expr::col(("v", "id")), "version_id")
        .columns([
            ("v", "original_name"),
            ("v", "mime_type"),
            ("v", "size_bytes"),
            ("v", "sha256"),
        ])
        .from_as(("private", "lecturer_expenses"), "e")
        .join_as(
            JoinType::InnerJoin,
            ("private", "expense_receipt_reservations"),
            "r",
            Expr::col(("r", "expense_id"))
                .equals(("e", "id"))
                .and(Expr::col(("e", "receipt_version_id")).equals(("r", "version_id"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id")).equals(("r", "version_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id")).equals(("v", "document_id")),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "case_actor"),
            "a",
            Expr::val(true),
        )
        .and_where(path().eq("/rpc/expense_receipt_download"))
        .and_where(Expr::col(("a", "finance")).or(
            Expr::col(("a", "lecturer")).and(Expr::col(("e", "lecturer_id")).equals(("a", "id"))),
        ))
        .and_where(Expr::col(("d", "kind")).eq("expense_receipt"))
        .and_where(Expr::col(("d", "deleted_at")).is_null())
        .and_where(fences.not())
        .and_where(Expr::col(("v", "status")).eq("clean"))
        .and_where(Expr::col(("v", "sha256")).equals(("r", "expected_sha256")))
        .and_where(Expr::col(("v", "scanner_version")).is_not_null())
        .take()
}
