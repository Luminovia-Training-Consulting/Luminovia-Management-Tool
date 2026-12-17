//! Contract actor capability and scoped account/contract records.
use crate::commands::{scalar_field, uid};
use crate::reader_scope::{grant, teaching_role};
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

fn exists(select: SelectStatement) -> Expr {
    Expr::exists(select)
}

pub(super) fn commercial_scope() -> SelectStatement {
    Query::select()
        .column(("p", "id"))
        .expr_as(grant("contracts.manage"), "manage")
        .expr_as(grant("contracts.read"), "records")
        .expr_as(grant("finance.manage"), "finance")
        .expr_as(grant("finance.gross.read"), "gross")
        .expr_as(teaching_role(), "lecturer")
        .from_as(("public", "profiles"), "p")
        .and_where(Expr::col(("p", "id")).eq(uid()))
        .and_where(scalar_field("reader_identity", "operational"))
        .take()
}

pub(super) fn commercial_accounts() -> SelectStatement {
    let eligible_role = exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "user_roles"), "u")
            .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
            .and_where(Expr::col(("u", "role")).is_in([
                "lecturer",
                "senior_lecturer",
                "admin",
                "owner",
            ]))
            .take(),
    );
    let staff_access = Expr::col(("a", "manage"))
        .or(Expr::col(("a", "records")))
        .or(Expr::col(("a", "finance")))
        .and(Expr::col(("p", "active")))
        .and(eligible_role);
    Query::select()
        .columns([("p", "id"), ("p", "display_name")])
        .from_as(("public", "profiles"), "p")
        .join_as(
            JoinType::CrossJoin,
            ("private", "commercial_scope"),
            "a",
            Expr::val(true),
        )
        .and_where(Expr::col(("a", "id")).equals(("p", "id")).or(staff_access))
        .take()
}

pub(super) fn commercial_contracts() -> SelectStatement {
    Query::select()
        .columns([("c", "id"), ("c", "user_id")])
        .expr_as(Expr::col(("p", "display_name")), "user_name")
        .columns([
            ("c", "title"),
            ("c", "kind"),
            ("c", "parent_contract_id"),
            ("c", "status"),
            ("c", "effective_from"),
            ("c", "expires_at"),
            ("c", "version"),
            ("c", "document_version_id"),
        ])
        .column(("v", "document_id"))
        .columns([("c", "document_sha256")])
        .expr_as(Expr::col(("x", "created_at")), "acknowledged_at")
        .column(("c", "created_at"))
        .from_as(("public", "contracts"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("c", "user_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id")).equals(("c", "document_version_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "contract_acceptances"),
            "x",
            Expr::col(("x", "contract_id"))
                .equals(("c", "id"))
                .and(Expr::col(("x", "user_id")).equals(("c", "user_id"))),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "commercial_scope"),
            "a",
            Expr::val(true),
        )
        .and_where(
            Expr::col(("a", "manage"))
                .or(Expr::col(("a", "records")))
                .or(Expr::col(("c", "user_id")).equals(("a", "id"))),
        )
        .take()
}
