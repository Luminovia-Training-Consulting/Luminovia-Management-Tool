use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn statement() -> SelectStatement {
    let authorized = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "billing_worker_authorized"), "w")
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id"))
                .equals(("w", "document_id"))
                .and(Expr::col(("d", "current_version_id")).equals(("w", "version_id")))
                .and(Expr::col(("d", "deleted_at")).is_null()),
        )
        .and_where(Expr::col(("w", "document_id")).equals(("document_versions", "document_id")))
        .and_where(Expr::col(("w", "version_id")).equals(("document_versions", "id")))
        .and_where(
            Expr::col(("document_versions", "status"))
                .eq("scanning")
                .or(Expr::col(("document_versions", "status"))
                    .eq("clean")
                    .and(Expr::col(("document_versions", "sha256")).equals(("w", "digest")))
                    .and(Expr::col(("document_versions", "scanner_version")).is_not_null())),
        )
        .take();

    Query::select()
        .columns(["id", "document_id", "status", "sha256", "scanner_version"])
        .from(("public", "document_versions"))
        .and_where(Expr::exists(authorized))
        .take()
}
