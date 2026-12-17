use crate::reader_scope::lecturer;
use sea_query::JoinType::InnerJoin;
use sea_query::{Asterisk, Expr, ExprTrait, Query, SelectStatement};

pub(super) fn statement() -> SelectStatement {
    let finance = Query::select()
        .expr(1)
        .from_as(("public", "user_roles"), "u")
        .join_as(
            InnerJoin,
            ("public", "role_permissions"),
            "r",
            Expr::col(("r", "role")).equals(("u", "role")),
        )
        .and_where(Expr::col(("u", "user_id")).equals(("w", "actor")))
        .and_where(Expr::col(("r", "permission")).eq("finance.manage"))
        .take();
    let target = Expr::col(("op", "target_id"));
    let deletion = Query::select()
        .expr(1)
        .from_as(("private", "deletion_operations"), "op")
        .and_where(
            Expr::col(("op", "kind"))
                .eq("document")
                .and(target.clone().equals(("w", "document_id")))
                .or(Expr::col(("op", "kind"))
                    .eq("account")
                    .and(Expr::col(("op", "status")).ne("completed"))
                    .and(target.is_in([Expr::col(("w", "owner_id")), Expr::col(("w", "actor"))]))),
        )
        .take();
    let storage = Query::select()
        .expr(1)
        .from_as(("public", "document_versions"), "v")
        .join_as(
            InnerJoin,
            ("private", "deletion_storage_fences"),
            "f",
            Expr::col(("f", "path")).equals(("v", "object_path")),
        )
        .and_where(Expr::col(("v", "document_id")).equals(("w", "document_id")))
        .and_where(Expr::col(("f", "bucket")).is_in(["portal-clean", "portal-quarantine"]))
        .take();
    Query::select()
        .column(("w", Asterisk))
        .from_as(("private", "billing_worker_scope"), "w")
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id"))
                .equals(("w", "actor"))
                .and(Expr::col(("p", "active"))),
        )
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "o",
            Expr::col(("o", "id"))
                .equals(("w", "owner_id"))
                .and(Expr::col(("o", "active"))),
        )
        .and_where(
            Expr::col(("w", "kind"))
                .eq("expense_receipt")
                .or(lecturer(("o", "id")).and(
                    Expr::col(("w", "actor"))
                        .equals(("w", "owner_id"))
                        .or(Expr::exists(finance)),
                )),
        )
        .and_where(Expr::exists(deletion).not())
        .and_where(Expr::exists(storage).not())
        .take()
}
