use sea_query::{Expr, ExprTrait, Query, SelectStatement};

pub(super) fn profile() -> SelectStatement {
    let scope = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "billing_worker_scope"), "w")
        .and_where(
            Expr::col(("profiles", "id"))
                .is_in([Expr::col(("w", "owner_id")), Expr::col(("w", "actor"))]),
        )
        .take();
    Query::select()
        .column(("profiles", "id"))
        .from(("public", "profiles"))
        .and_where(Expr::exists(scope))
        .take()
}

pub(super) fn lease() -> SelectStatement {
    Query::select()
        .column(("deletion_upload_leases", "id"))
        .from(("private", "deletion_upload_leases"))
        .and_where(
            Expr::col(("deletion_upload_leases", "id")).in_subquery(
                Query::select()
                    .column("lease_id")
                    .from(("private", "billing_worker_scope"))
                    .take(),
            ),
        )
        .take()
}

pub(super) fn document() -> SelectStatement {
    let authorized = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "billing_worker_authorized"), "w")
        .and_where(Expr::col(("w", "document_id")).equals(("documents", "id")))
        .and_where(Expr::col(("w", "owner_id")).equals(("documents", "owner_id")))
        .and_where(Expr::col(("w", "version_id")).equals(("documents", "current_version_id")))
        .take();
    Query::select()
        .columns([
            ("documents", "id"),
            ("documents", "owner_id"),
            ("documents", "current_version_id"),
            ("documents", "status"),
        ])
        .from(("public", "documents"))
        .and_where(Expr::col(("documents", "deleted_at")).is_null())
        .and_where(Expr::exists(authorized))
        .take()
}
