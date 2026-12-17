//! Mention, reply parent, and pinned topic message projections.
use crate::commands::path;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn history_mentions() -> SelectStatement {
    Query::select()
        .columns([("m", "id"), ("v", "user_id"), ("p", "display_name")])
        .from_as(("private", "history_messages"), "m")
        .join_as(
            JoinType::InnerJoin,
            ("private", "chat_mention_versions"),
            "v",
            Expr::col(("v", "message_id"))
                .equals(("m", "id"))
                .and(Expr::col(("v", "version")).equals(("m", "content_version"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "messaging_members"),
            "p",
            Expr::col(("p", "room_id"))
                .equals(("m", "room_id"))
                .and(Expr::col(("p", "user_id")).equals(("v", "user_id")))
                .and(Expr::col(("p", "active"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "history_room"),
            "r",
            Expr::col(("r", "id")).equals(("m", "room_id")),
        )
        .and_where(Expr::col(("m", "deleted_at")).is_null())
        .and_where(
            Expr::col(("r", "kind"))
                .is_not_in(["general", "topic", "lecturer_course"])
                .or(Expr::col(("p", "general_staff")))
                .or(Expr::col(("r", "kind"))
                    .is_in(["topic", "lecturer_course"])
                    .and(Expr::col(("p", "management")))),
        )
        .take()
}
pub(super) fn history_parents() -> SelectStatement {
    Query::select()
        .expr_as(Expr::col(("child", "id")), "child_id")
        .columns([
            ("parent", "id"),
            ("parent", "room_id"),
            ("parent", "sender_name"),
            ("parent", "ciphertext"),
        ])
        .from_as(("private", "history_messages"), "child")
        .join_as(
            JoinType::InnerJoin,
            ("private", "chat_message_replies"),
            "e",
            Expr::col(("e", "message_id")).equals(("child", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "history_messages"),
            "parent",
            Expr::col(("parent", "id"))
                .equals(("e", "reply_to_id"))
                .and(
                    Expr::col(("parent", "room_id"))
                        .equals(("child", "room_id"))
                        .and(Expr::col(("parent", "deleted_at")).is_null()),
                ),
        )
        .and_where(Expr::col(("child", "deleted_at")).is_null())
        .and_where(path().is_in([
            "/rpc/chat_reply_previews",
            "/rpc/chat_history_context",
            "/rpc/chat_history_page",
        ]))
        .take()
}
pub(super) fn history_topic_pins() -> SelectStatement {
    Query::select()
        .columns([
            ("m", "id"),
            ("m", "room_id"),
            ("m", "sender_name"),
            ("m", "ciphertext"),
            ("m", "created_at"),
            ("p", "pinned_at"),
        ])
        .from_as(("private", "history_room"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("private", "history_messages"),
            "m",
            Expr::col(("m", "room_id")).equals(("r", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "chat_topic_message_pins"),
            "p",
            Expr::col(("p", "message_id")).equals(("m", "id")),
        )
        .and_where(Expr::col(("r", "kind")).eq("topic"))
        .and_where(Expr::col(("m", "deleted_at")).is_null())
        .and_where(path().eq("/rpc/chat_topic_pinned_messages"))
        .take()
}
