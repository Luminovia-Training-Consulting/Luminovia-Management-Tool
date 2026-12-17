use crate::commands::{path, setting_uuid, uid};
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn history_unread_facts() -> SelectStatement {
    let hidden = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "chat_hidden_messages"), "h")
        .and_where(Expr::col(("h", "user_id")).eq(uid()))
        .and_where(Expr::col(("h", "message_id")).equals(("x", "id")))
        .take();
    Query::select()
        .column(("x", "room_id"))
        .from_as(("private", "reader_chat_scope"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("public", "chat_members"),
            "me",
            Expr::col(("me", "room_id"))
                .equals(("s", "id"))
                .and(Expr::col(("me", "user_id")).eq(uid()))
                .and(Expr::col(("me", "removed_at")).is_null()),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "messages"),
            "x",
            Expr::col(("x", "room_id"))
                .equals(("s", "id"))
                .and(Expr::col(("x", "sender_id")).ne(uid()))
                .and(Expr::col(("x", "deleted_at")).is_null())
                .and(
                    Expr::tuple([Expr::col(("x", "created_at")), Expr::col(("x", "id"))]).gt(
                        Expr::tuple([
                            Expr::col(("me", "last_read_at")),
                            Expr::col(("me", "last_read_message_id")),
                        ]),
                    ),
                ),
        )
        .and_where(path().is_in(["/rpc/chat_rooms_with_manual_unread", "/rpc/chat_rooms_list"]))
        .and_where(Expr::exists(hidden).not())
        .take()
}

pub(super) fn history_pin_target() -> SelectStatement {
    let hidden = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "chat_hidden_messages"), "h")
        .and_where(Expr::col(("h", "user_id")).eq(uid()))
        .and_where(Expr::col(("h", "message_id")).equals(("m", "id")))
        .take();
    let moderator = Query::select()
        .expr(Expr::val(1))
        .from(("private", "reader_grants"))
        .and_where(Expr::col("permission").eq("chat.moderate"))
        .take();
    Query::select()
        .columns([("m", "id"), ("m", "room_id")])
        .from_as(("private", "reader_chat_scope"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("public", "chat_rooms"),
            "r",
            Expr::col(("r", "id"))
                .equals(("s", "id"))
                .and(Expr::col(("r", "kind")).eq("topic")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "messages"),
            "m",
            Expr::col(("m", "room_id"))
                .equals(("r", "id"))
                .and(Expr::col(("m", "id")).eq(setting_uuid("luminovia.history_pin"))),
        )
        .and_where(path().eq("/rpc/set_chat_topic_message_pin"))
        .and_where(Expr::col(("m", "deleted_at")).is_null())
        .and_where(
            Expr::col(("r", "owner_id"))
                .eq(uid())
                .or(Expr::exists(moderator)),
        )
        .and_where(Expr::exists(hidden).not())
        .take()
}

pub(super) fn history_pin_facts() -> SelectStatement {
    Query::select()
        .expr_as(Expr::val(true), "present")
        .from_as(("private", "history_pin_target"), "t")
        .join_as(
            JoinType::InnerJoin,
            ("public", "messages"),
            "m",
            Expr::col(("m", "room_id")).equals(("t", "room_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "chat_topic_message_pins"),
            "x",
            Expr::col(("x", "message_id")).equals(("m", "id")),
        )
        .take()
}
