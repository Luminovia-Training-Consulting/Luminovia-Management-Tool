use sea_query::JoinType::InnerJoin;
use sea_query::{Expr, ExprTrait, Query, SelectStatement};

use super::column;
fn origin() -> SelectStatement {
    Query::select()
        .expr(1)
        .from_as(("private", "file_worker_origin"), "a")
        .take()
}
fn complete() -> SelectStatement {
    origin()
        .and_where(column("a", "route").eq("complete_document_upload"))
        .and_where(column("a", "kind").eq("organisation_contract"))
        .take()
}
pub(super) fn writes() -> Vec<(&'static str, SelectStatement, &'static str)> {
    let contract = complete()
        .and_where(
            column("a", "document_id").equals(("organisation_contract_files", "document_id")),
        )
        .and_where(column("a", "version_id").equals(("organisation_contract_files", "version_id")))
        .take();
    let role = complete()
        .and_where(column("a", "uploader_id").equals(("user_roles", "user_id")))
        .take();
    let permission = Query::select()
        .expr(1)
        .from_as(("private", "file_worker_contract_roles"), "r")
        .and_where(column("r", "role").equals(("role_permissions", "role")))
        .take();
    let membership = origin()
        .join_as(
            InnerJoin,
            ("private", "file_worker_contract"),
            "b",
            column("b", "document_id")
                .equals(("a", "document_id"))
                .and(column("b", "version_id").equals(("a", "version_id"))),
        )
        .and_where(
            column("a", "uploader_id").equals(("client_organisation_memberships", "user_id")),
        )
        .and_where(column("b", "shared_with_company"))
        .and_where(
            column("b", "organisation_id")
                .equals(("client_organisation_memberships", "organisation_id")),
        )
        .take();
    let company = Query::select()
        .expr(1)
        .from(("private", "file_worker_contract"))
        .and_where(Expr::col("organisation_id").equals(("organisations", "id")))
        .take();
    let deletion = Query::select()
        .expr(1)
        .from_as(("private", "deletion_operations"), "op")
        .and_where(column("op", "target_id").equals(("organisations", "id")))
        .and_where(column("op", "kind").eq("organisation"))
        .take();
    vec![
        (
            "contract",
            Query::select()
                .columns([
                    "document_id",
                    "version_id",
                    "organisation_id",
                    "expected_sha256",
                    "retained_at",
                    "shared_with_company",
                ])
                .from(("private", "organisation_contract_files"))
                .and_where(Expr::exists(contract))
                .take(),
            "select,update(retained_at)",
        ),
        (
            "contract_roles",
            Query::select()
                .column("role")
                .from(("public", "user_roles"))
                .and_where(Expr::exists(role))
                .take(),
            "select,update(role)",
        ),
        (
            "contract_permissions",
            Query::select()
                .columns(["role", "permission"])
                .from(("public", "role_permissions"))
                .and_where(
                    Expr::col("permission").is_in(["organisations.manage", "contracts.manage"]),
                )
                .and_where(Expr::exists(permission))
                .take(),
            "select,update(role)",
        ),
        (
            "contract_membership",
            Query::select()
                .column("user_id")
                .from(("public", "client_organisation_memberships"))
                .and_where(Expr::col("removed_at").is_null())
                .and_where(Expr::exists(membership))
                .take(),
            "select,update(user_id)",
        ),
        (
            "contract_company",
            Query::select()
                .column("id")
                .from(("public", "organisations"))
                .and_where(Expr::col("archived_at").is_null())
                .and_where(Expr::exists(company))
                .and_where(Expr::exists(deletion).not())
                .take(),
            "select,update(id)",
        ),
    ]
}
