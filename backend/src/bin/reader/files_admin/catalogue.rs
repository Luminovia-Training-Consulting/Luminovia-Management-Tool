//! Searchable document catalogue and version projections for file administration.
use crate::commands::{path, uid};
use sea_query::{Asterisk, Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn filing_catalog() -> SelectStatement {
    Query::select()
        .columns([
            ("d", "id"),
            ("d", "owner_id"),
            ("d", "uploaded_by"),
            ("d", "scope"),
            ("d", "kind"),
            ("d", "room_id"),
            ("d", "job_id"),
            ("d", "original_name"),
            ("d", "mime_type"),
            ("d", "size_bytes"),
            ("d", "status"),
            ("d", "current_version_id"),
            ("d", "created_at"),
            ("d", "deleted_at"),
            ("d", "client_id"),
        ])
        .expr_as(Expr::col(("own", "id")).is_null(), "current_only")
        .from_as(("public", "documents"), "d")
        .join_as(
            JoinType::LeftJoin,
            ("private", "filing_visible"),
            "own",
            Expr::col(("own", "id")).equals(("d", "id")),
        )
        .and_where(path().eq("/rpc/document_index"))
        .and_where(
            Expr::col(("own", "id")).is_not_null().or(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "filing_shared"), "x")
                    .and_where(Expr::col(("x", "id")).equals(("d", "id")))
                    .take(),
            )),
        )
        .take()
}

pub(super) fn filing_versions() -> SelectStatement {
    Query::select()
        .columns([
            ("v", "id"),
            ("v", "document_id"),
            ("v", "version"),
            ("v", "status"),
            ("v", "created_at"),
            ("v", "original_name"),
            ("v", "mime_type"),
            ("v", "size_bytes"),
            ("v", "sha256"),
            ("d", "owner_id"),
            ("d", "kind"),
            ("d", "scope"),
            ("d", "job_id"),
        ])
        .expr_as(Expr::col(("d", "status")), "document_status")
        .column(("d", "current_version_id"))
        .from_as(("private", "filing_catalog"), "d")
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "document_id")).equals(("d", "id")),
        )
        .and_where(
            Expr::col(("d", "current_only"))
                .not()
                .or(Expr::col(("v", "id")).equals(("d", "current_version_id"))),
        )
        .take()
}

pub(super) fn filing_search() -> SelectStatement {
    Query::select()
        .column(("d", Asterisk))
        .expr_as(Expr::col(("o", "tags")), "personal_tags")
        .expr_as(Expr::col(("o", "folder")), "personal_folder")
        .expr_as(Expr::col(("o", "version")), "personal_version")
        .from_as(("private", "filing_visible"), "d")
        .join_as(
            JoinType::LeftJoin,
            ("private", "document_organisation"),
            "o",
            Expr::col(("o", "document_id"))
                .equals(("d", "id"))
                .and(Expr::col(("o", "user_id")).eq(uid())),
        )
        .and_where(path().eq("/rpc/document_discovery"))
        .take()
}
