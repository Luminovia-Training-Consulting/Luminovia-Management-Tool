//! Course, assignment, round and actor are bound independently. Learner views
//! never expose peer identities, draft reviews or internal review notes.
use super::Projection;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

fn coursework_attachments() -> SelectStatement {
    Query::select()
        .columns([("v", "id"), ("d", "owner_id"), ("v", "mime_type")])
        .from_as(("private", "learning_portfolio_uploads"), "u")
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id"))
                .equals(("u", "version_id"))
                .and(Expr::col(("v", "sha256")).equals(("u", "expected_sha256")))
                .and(Expr::col(("v", "status")).eq("clean")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id"))
                .equals(("v", "document_id"))
                .and(Expr::col(("d", "current_version_id")).equals(("v", "id")))
                .and(Expr::col(("v", "uploaded_by")).equals(("d", "owner_id"))),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "coursework_scope"),
            "s",
            Expr::val(true),
        )
        .and_where(Expr::col(("d", "kind")).eq("portfolio_evidence"))
        .and_where(Expr::col(("d", "status")).eq("clean"))
        .and_where(Expr::col(("d", "deleted_at")).is_null())
        .and_where(Expr::col(("v", "mime_type")).is_in(["application/pdf", "text/plain"]))
        .and_where(crate::file_receipts::unfenced())
        .and_where(crate::file_receipts::accepted(Expr::col(("s", "edition"))))
        .take()
}

#[path = "coursework/reads.rs"]
mod reads;
#[path = "coursework/write.rs"]
mod write;

pub(super) use write::commands;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("coursework_scope", reads::coursework_scope()),
    built_view!("coursework_roster", reads::coursework_roster()),
    built_view!("coursework_actor", reads::coursework_actor()),
    built_view!("coursework_cursor", reads::coursework_cursor()),
    built_view!("coursework_files", reads::coursework_files()),
    built_view!("coursework_definitions", reads::coursework_definitions()),
    built_view!("coursework_extensions", reads::coursework_extensions()),
    built_view!("coursework_teams", reads::coursework_teams()),
    built_view!("coursework_members", reads::coursework_members()),
    built_view!("coursework_attempts", reads::coursework_attempts()),
    built_view!("coursework_reviews", reads::coursework_reviews()),
    built_view!("coursework_rounds", reads::coursework_rounds()),
    built_view!("coursework_attachments", coursework_attachments()),
    built_view!("coursework_entries", reads::coursework_entries()),
    built_view!("coursework_outgoing", reads::coursework_outgoing()),
    built_view!("coursework_incoming", reads::coursework_incoming()),
    built_view!("coursework_moderation", reads::coursework_moderation()),
];
