//! Topic invitation projections preserve distinct sent, received, and pending inbox views.
use crate::commands::uid;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn topics_sent() -> SelectStatement {
    Query::select()
        .columns([
            ("i", "id"),
            ("i", "room_id"),
            ("i", "invitee_id"),
            ("p", "display_name"),
            ("i", "created_at"),
        ])
        .from_as(("private", "chat_topic_invitations"), "i")
        .join_as(
            JoinType::InnerJoin,
            ("private", "reader_chat_topic_managed"),
            "r",
            Expr::col(("r", "id"))
                .equals(("i", "room_id"))
                .and(Expr::col(("r", "kind")).eq("topic")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "reader_chat_topic_staff"),
            "p",
            Expr::col(("p", "id")).equals(("i", "invitee_id")),
        )
        .and_where(Expr::col(("i", "status")).eq("pending"))
        .and_where(Expr::col(("i", "inviter_id")).eq(uid()))
        .take()
}

pub(super) fn reader_chat_topic_received() -> SelectStatement {
    Query::select()
        .columns([
            ("i", "id"),
            ("i", "room_id"),
            ("i", "inviter_id"),
            ("i", "status"),
            ("r", "title"),
            ("p", "display_name"),
            ("i", "created_at"),
        ])
        .from_as(("private", "chat_topic_invitations"), "i")
        .join_as(
            JoinType::InnerJoin,
            ("public", "chat_rooms"),
            "r",
            Expr::col(("r", "id"))
                .equals(("i", "room_id"))
                .and(Expr::col(("r", "kind")).eq("topic"))
                .and(Expr::col(("r", "owner_id")).equals(("i", "inviter_id"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "reader_chat_topic_staff"),
            "p",
            Expr::col(("p", "id")).equals(("i", "inviter_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "chat_members"),
            "m",
            Expr::col(("m", "room_id"))
                .equals(("r", "id"))
                .and(Expr::col(("m", "user_id")).equals(("p", "id")))
                .and(Expr::col(("m", "removed_at")).is_null()),
        )
        .and_where(Expr::col(("i", "invitee_id")).eq(uid()))
        .and_where(Expr::SubQuery(
            None,
            Box::new(
                Query::select()
                    .column("staff")
                    .from(("private", "topics_actor"))
                    .take()
                    .into(),
            ),
        ))
        .take()
}

pub(super) fn topics_inbox() -> SelectStatement {
    Query::select()
        .columns(["id", "room_id", "title", "display_name", "created_at"])
        .from(("private", "reader_chat_topic_received"))
        .and_where(Expr::col("status").eq("pending"))
        .take()
}
