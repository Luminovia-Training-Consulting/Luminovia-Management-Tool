//! Actor route pins and role constrained certificate target scope.
use crate::commands::{path, setting_uuid};
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

fn exists(select: SelectStatement) -> Expr {
    Expr::exists(select)
}

fn grant(permission: &'static str) -> Expr {
    exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "reader_grants"))
            .and_where(Expr::col("permission").eq(permission))
            .take(),
    )
}

fn role(role_name: &'static str) -> Expr {
    exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "reader_roles"))
            .and_where(Expr::col("role").eq(role_name))
            .take(),
    )
}

pub(super) fn filing_actor() -> SelectStatement {
    let internal_routes = path().is_in([
        "/rpc/document_discovery",
        "/rpc/unified_search",
        "/rpc/export_chat_archive",
        "/rpc/read_chat_archive",
        "/rpc/rename_document",
        "/rpc/save_document_organisation",
        "/rpc/save_course_teaching_outline",
    ]);
    let shared_routes = path().is_in([
        "/rpc/attach_course_session_evidence",
        "/rpc/file_delivery_metadata",
        "/rpc/document_index",
    ]);
    Query::select()
        .column(("a", "id"))
        .expr_as(Expr::col(("i", "edition")).eq("internal"), "internal")
        .expr_as(path(), "route")
        .expr_as(setting_uuid("luminovia.filing_target"), "target")
        .expr_as(setting_uuid("luminovia.filing_version"), "version_key")
        .expr_as(setting_uuid("luminovia.filing_session"), "session_key")
        .expr_as(grant("jobs.manage"), "jobs")
        .expr_as(
            exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from(("private", "reader_roles"))
                    .and_where(Expr::col("role").is_in(["lecturer", "senior_lecturer"]))
                    .take(),
            ),
            "teacher",
        )
        .expr_as(grant("finance.gross.read"), "gross")
        .expr_as(grant("support.manage"), "support")
        .expr_as(grant("users.manage"), "users")
        .from_as(("private", "reader_identity"), "a")
        .join_as(
            JoinType::CrossJoin,
            ("private", "reader_installation"),
            "i",
            Expr::val(true),
        )
        .and_where(Expr::col(("a", "operational")))
        .and_where(
            Expr::col(("i", "edition"))
                .eq("internal")
                .and(internal_routes)
                .or(shared_routes),
        )
        .take()
}

pub(super) fn filing_certificate_targets() -> SelectStatement {
    let lecturer = exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "user_roles"), "u")
            .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
            .and_where(Expr::col(("u", "role")).is_in(["lecturer", "senior_lecturer"]))
            .take(),
    );
    let admin_or_manager = role("admin").or(role("management").and(
        exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("public", "user_roles"), "u")
                .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
                .and_where(Expr::col(("u", "role")).is_in(["admin", "management"]))
                .take(),
        )
        .not(),
    ));
    Query::select()
        .column(("p", "id"))
        .from_as(("public", "profiles"), "p")
        .join_as(
            JoinType::CrossJoin,
            ("private", "filing_actor"),
            "a",
            Expr::val(true),
        )
        .and_where(Expr::col(("a", "internal")))
        .and_where(Expr::col(("a", "users")))
        .and_where(Expr::col(("p", "active")))
        .and_where(Expr::col(("p", "id")).ne(Expr::col(("a", "id"))))
        .and_where(grant("qualifications.verify"))
        .and_where(grant("users.roles.manage"))
        .and_where(lecturer)
        .and_where(admin_or_manager)
        .take()
}
