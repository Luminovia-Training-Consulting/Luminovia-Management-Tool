use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

fn permission(name: &'static str, admin: bool) -> Expr {
    let mut roles = Query::select();
    roles
        .expr(1)
        .from_as(("public", "user_roles"), "u")
        .join_as(
            JoinType::InnerJoin,
            ("public", "role_permissions"),
            "r",
            Expr::col(("r", "role")).equals(("u", "role")),
        )
        .and_where(Expr::col(("u", "user_id")).equals(("a", "id")))
        .and_where(Expr::col(("r", "permission")).eq(name));
    if admin {
        roles.and_where(Expr::col(("u", "role")).is_in(["owner", "admin"]));
    }
    Expr::exists(roles)
}

pub(super) fn statement() -> SelectStatement {
    let job = Query::select()
        .expr(1)
        .from_as(("public", "jobs"), "j")
        .and_where(Expr::col(("j", "id")).equals(("d", "job_id")))
        .take();
    let mut query = Query::select();
    query
        .column(("d", "id"))
        .expr(false)
        .expr(false)
        .from_as(("public", "documents"), "d")
        .join_as(
            JoinType::InnerJoin,
            ("private", "deletion_other_actor"),
            "a",
            Expr::col(("a", "kind"))
                .eq("document")
                .and(Expr::col(("a", "target")).equals(("d", "id"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "deletion_execution_context"),
            "e",
            Expr::col(("e", "id"))
                .equals(("a", "id"))
                .and(Expr::col(("e", "target")).equals(("d", "id"))),
        )
        .and_where(Expr::col(("e", "applied")).not())
        .and_where(Expr::col(("e", "kind")).eq("document"))
        .and_where(Expr::col(("e", "admin")))
        .and_where(crate::commands::distinct(
            Expr::col(("d", "owner_id")),
            Expr::col(("a", "id")),
        ))
        .and_where(Expr::col(("d", "scope")).is_in(["job_before", "job_after"]))
        .and_where(Expr::col(("d", "kind")).eq("material"))
        .and_where(Expr::col(("d", "message_only")).not())
        .and_where(Expr::col(("d", "deleted_at")).is_not_null())
        .and_where(Expr::exists(job))
        .and_where(permission("users.manage", true))
        .and_where(permission("jobs.manage", false));
    for relation in [
        "support_attachments",
        "file_worker_website_attachments",
        "company_invoice_intakes",
        "accounting_customer_invoices",
        "accounting_customer_credit_notes",
    ] {
        query.and_where(
            Expr::exists(
                Query::select()
                    .expr(1)
                    .from_as(("private", relation), "b")
                    .and_where(Expr::col(("b", "document_id")).equals(("d", "id")))
                    .take(),
            )
            .not(),
        );
    }
    query
}

#[test]
fn confirmed_material_still_requires_job_access_and_all_attachment_fences() {
    let sql = statement().to_string(sea_query::PostgresQueryBuilder);
    for marker in [
        "IS DISTINCT FROM",
        "deleted_at",
        "IS NOT NULL",
        "users.manage",
        "jobs.manage",
        "accounting_customer_credit_notes",
        "file_worker_website_attachments",
    ] {
        assert!(sql.contains(marker), "{sql}");
    }
}
