use super::super::commands::path;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn archives_attachments() -> SelectStatement {
    Query::select()
        .columns([
            ("m", "id"),
            ("v", "original_name"),
            ("v", "mime_type"),
            ("v", "size_bytes"),
        ])
        .from_as(("private", "archives_live"), "m")
        .join_as(
            JoinType::InnerJoin,
            ("private", "filing_visible"),
            "d",
            Expr::col(("d", "id"))
                .equals(("m", "document_id"))
                .and(Expr::col(("d", "scope")).eq("room"))
                .and(Expr::col(("d", "room_id")).eq(super::room_id())),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id"))
                .equals(("d", "current_version_id"))
                .and(Expr::col(("v", "document_id")).equals(("d", "id")))
                .and(Expr::col(("v", "status")).eq("clean")),
        )
        .and_where(Expr::col(("d", "status")).eq("clean"))
        .and_where(path().is_in(["/rpc/export_chat_archive", "/rpc/read_chat_archive"]))
        .take()
}
pub(super) fn archives_reactions() -> SelectStatement {
    Query::select()
        .columns([("r", "message_id"), ("r", "emoji")])
        .from_as(("private", "archives_live"), "m")
        .join_as(
            JoinType::InnerJoin,
            ("public", "message_reactions"),
            "r",
            Expr::col(("r", "message_id"))
                .equals(("m", "id"))
                .and(Expr::col(("r", "removed_at")).is_null()),
        )
        .and_where(path().eq("/rpc/export_chat_archive"))
        .take()
}
pub(super) fn archives_replies() -> SelectStatement {
    Query::select()
        .columns([("x", "message_id"), ("x", "reply_to_id")])
        .from_as(("private", "archives_live"), "m")
        .join_as(
            JoinType::InnerJoin,
            ("private", "chat_message_replies"),
            "x",
            Expr::col(("x", "message_id")).equals(("m", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "archives_live"),
            "p",
            Expr::col(("p", "id")).equals(("x", "reply_to_id")),
        )
        .and_where(path().eq("/rpc/export_chat_archive"))
        .take()
}
