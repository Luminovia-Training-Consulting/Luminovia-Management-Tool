use sea_query::JoinType::InnerJoin;
use sea_query::{Expr, ExprTrait, Query, SelectStatement};

pub(super) fn statement() -> SelectStatement {
    let saved = Query::select()
        .expr(1)
        .from_as(("private", "billing_worker_authorized"), "w")
        .join_as(
            InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id"))
                .equals(("w", "document_id"))
                .and(Expr::col(("d", "current_version_id")).equals(("w", "version_id")))
                .and(Expr::col(("d", "status")).eq("clean"))
                .and(Expr::col(("d", "deleted_at")).is_null()),
        )
        .join_as(
            InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id"))
                .equals(("w", "version_id"))
                .and(Expr::col(("v", "status")).eq("clean"))
                .and(Expr::col(("v", "sha256")).equals(("w", "digest")))
                .and(Expr::col(("v", "scanner_version")).equals(("w", "scanner"))),
        )
        .and_where(Expr::col(("w", "document_id")).equals(("audit_events", "resource_id")))
        .and_where(Expr::col(("w", "actor")).equals(("audit_events", "actor_id")))
        .take();
    Query::select()
        .columns(["actor_id", "action", "resource_id"])
        .from(("public", "audit_events"))
        .and_where(Expr::col("action").is_in(["document.format_validated", "document.scan_clean"]))
        .and_where(Expr::exists(saved))
        .take()
}
