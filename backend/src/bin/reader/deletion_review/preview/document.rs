use crate::commands::distinct;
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

fn no_attachments(pending_intake_only: bool) -> Expr {
    let absent = |table, pending| {
        let mut reference = Query::select();
        reference
            .expr(1)
            .from_as(("private", table), "ref")
            .and_where(Expr::col(("ref", "document_id")).equals(("d", "id")));
        if pending {
            reference.and_where(Expr::col(("ref", "status")).eq("pending"));
        }
        Expr::exists(reference).not()
    };
    absent("company_invoice_intakes", pending_intake_only)
        .and(absent("support_attachments", false))
        .and(absent("file_worker_website_attachments", false))
        .and(absent("accounting_customer_invoices", false))
        .and(absent("accounting_customer_credit_notes", false))
}

fn job_material_kind() -> Expr {
    let job = Query::select()
        .expr(1)
        .from_as(("public", "jobs"), "j")
        .and_where(Expr::col(("j", "id")).equals(("d", "job_id")))
        .take();
    Expr::col(("d", "scope"))
        .is_in(["job_before", "job_after"])
        .and(Expr::col(("d", "kind")).eq("material"))
        .and(Expr::col(("d", "message_only")).not())
        .and(Expr::exists(job))
        .and(permission("users.manage", true))
        .and(permission("jobs.manage", false))
        .and(no_attachments(false))
}

fn no_conflicting_removal() -> Expr {
    let fence = Query::select()
        .expr(1)
        .from_as(("public", "document_versions"), "v")
        .join_as(
            JoinType::InnerJoin,
            ("private", "deletion_storage_fences"),
            "f",
            Expr::col(("f", "path")).equals(("v", "object_path")),
        )
        .and_where(Expr::col(("v", "document_id")).equals(("d", "id")))
        .take();
    let kind = || Expr::col(("o", "kind"));
    let target = || Expr::col(("o", "target_id"));
    let related = kind()
        .eq("account")
        .and(target().is_in([
            Expr::col(("d", "owner_id")),
            Expr::col(("d", "uploaded_by")),
        ]))
        .or(kind().eq("job").and(target().equals(("d", "job_id"))))
        .or(kind()
            .eq("chat_room")
            .and(target().equals(("d", "room_id"))))
        .or(Expr::exists(fence));
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "deletion_operations"), "o")
            .and_where(
                kind()
                    .eq("document")
                    .and(target().equals(("d", "id")))
                    .or(Expr::col(("o", "status")).ne("completed").and(related)),
            )
            .take(),
    )
    .not()
}

pub(super) fn document_target() -> SelectStatement {
    let owned = Expr::col(("d", "owner_id")).equals(("a", "id"));
    let retired_material = owned
        .clone()
        .and(Expr::col(("d", "uploaded_by")).equals(("a", "id")))
        .and(Expr::col(("d", "scope")).eq("personal"))
        .and(Expr::col(("d", "kind")).eq("material"))
        .and(no_attachments(true));
    let live_job_material = job_material_kind()
        .and(Expr::col(("d", "deleted_at")).is_null())
        .and(no_conflicting_removal());
    Query::select()
        .column(("d", "id"))
        .expr_as(
            distinct(Expr::col(("d", "owner_id")), Expr::col(("a", "id"))).not(),
            "owned",
        )
        .expr_as(retired_material, "retired_material")
        .from_as(("public", "documents"), "d")
        .join_as(
            JoinType::InnerJoin,
            ("private", "deletion_other_actor"),
            "a",
            Expr::col(("d", "id"))
                .equals(("a", "target"))
                .and(Expr::col(("a", "kind")).eq("document")),
        )
        .and_where(Expr::col(("d", "kind")).is_not_in([
            "organisation_contract",
            "portfolio_evidence",
            "expense_receipt",
        ]))
        .and_where(owned.or(live_job_material))
        .take()
}

#[test]
fn document_preview_keeps_distinct_ownership_and_independent_reference_fences() {
    let sql = document_target().to_string(sea_query::PostgresQueryBuilder);
    for marker in [
        "IS DISTINCT FROM",
        "retired_material",
        "users.manage",
        "jobs.manage",
        "deletion_storage_fences",
        "portfolio_evidence",
        "'pending'",
    ] {
        assert!(sql.contains(marker), "{sql}");
    }
    assert_eq!(sql.matches("company_invoice_intakes").count(), 2);
}
