//! Room-scoped message and reaction facts used by chat history.
use crate::commands::{path, setting_uuid, uid};
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

fn hidden(message: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "chat_hidden_messages"), "h")
            .and_where(Expr::col(("h", "user_id")).eq(uid()))
            .and_where(Expr::col(("h", "message_id")).eq(message))
            .take(),
    )
}

pub(super) fn history_room() -> SelectStatement {
    let moderator = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "reader_grants"))
            .and_where(Expr::col("permission").eq("chat.moderate"))
            .take(),
    );
    Query::select()
        .column(("r", "id"))
        .column(("r", "kind"))
        .expr_as(
            Func::cust("coalesce")
                .arg(Expr::col(("r", "owner_id")).eq(uid()))
                .arg(false),
            "owned",
        )
        .expr_as(moderator, "moderator")
        .from_as(("private", "reader_chat_scope"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("public", "chat_rooms"),
            "r",
            Expr::col(("r", "id")).equals(("s", "id")),
        )
        .and_where(Expr::col(("s", "id")).eq(setting_uuid("luminovia.history_room")))
        .and_where(path().is_in([
            "/rpc/chat_history_context",
            "/rpc/chat_history_page",
            "/rpc/chat_messages",
            "/rpc/chat_messages_with_mentions",
            "/rpc/chat_reply_previews",
            "/rpc/chat_topic_pinned_messages",
        ]))
        .take()
}

pub(super) fn history_messages() -> SelectStatement {
    Query::select()
        .column(("m", "id"))
        .column(("m", "room_id"))
        .column(("m", "sender_id"))
        .expr_as(Expr::col(("p", "display_name")), "sender_name")
        .expr_as(
            Expr::case(
                Expr::col(("m", "deleted_at")).is_null(),
                Expr::col(("m", "body")),
            ),
            "ciphertext",
        )
        .columns([
            ("m", "document_id"),
            ("m", "created_at"),
            ("m", "edited_at"),
            ("m", "deleted_at"),
            ("m", "content_version"),
        ])
        .from_as(("private", "history_room"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("public", "messages"),
            "m",
            Expr::col(("m", "room_id")).equals(("r", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("m", "sender_id")),
        )
        .and_where(hidden(Expr::col(("m", "id"))).not())
        .take()
}

pub(super) fn history_reaction_facts() -> SelectStatement {
    Query::select()
        .column(("m", "id"))
        .column(("x", "emoji"))
        .expr_as(Expr::col(("x", "user_id")).eq(uid()), "mine")
        .from_as(("private", "history_messages"), "m")
        .join_as(
            JoinType::InnerJoin,
            ("public", "message_reactions"),
            "x",
            Expr::col(("x", "message_id"))
                .equals(("m", "id"))
                .and(Expr::col(("x", "removed_at")).is_null()),
        )
        .take()
}
