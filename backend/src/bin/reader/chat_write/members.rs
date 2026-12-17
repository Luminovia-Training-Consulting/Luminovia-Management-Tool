//! Fixed recipient projections for chat writes.
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement, extension::postgres::PgFunc};

pub(super) fn chat_write_qualifying_members() -> SelectStatement {
    let general = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "user_roles"), "u")
            .and_where(Expr::col(("u", "user_id")).equals(("m", "user_id")))
            .and_where(Expr::col(("u", "role")).is_in([
                "owner",
                "admin",
                "lecturer",
                "senior_lecturer",
            ]))
            .take(),
    );
    let broad = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "user_roles"), "u")
            .and_where(Expr::col(("u", "user_id")).equals(("m", "user_id")))
            .and_where(Expr::col(("u", "role")).is_in([
                "owner",
                "admin",
                "management",
                "lecturer",
                "senior_lecturer",
            ]))
            .take(),
    );
    Query::select()
        .column(("m", "user_id"))
        .column(("m", "muted"))
        .expr_as(
            Expr::col(("m", "user_id")).eq(PgFunc::any(Expr::col(("s", "targets")))),
            "targeted",
        )
        .expr_as(
            Expr::col(("s", "kind"))
                .is_not_in(["general", "topic", "lecturer_course"])
                .or(Expr::col(("s", "kind")).eq("general").and(general))
                .or(Expr::col(("s", "kind"))
                    .is_in(["topic", "lecturer_course"])
                    .and(broad)),
            "mentionable",
        )
        .from_as(("private", "chat_write_room_scope"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("public", "chat_members"),
            "m",
            Expr::col(("m", "room_id"))
                .equals(("s", "room_id"))
                .and(Expr::col(("m", "removed_at")).is_null()),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id"))
                .equals(("m", "user_id"))
                .and(Expr::col(("p", "active"))),
        )
        .and_where(Expr::col(("m", "user_id")).ne(Expr::col(("s", "actor_id"))))
        .take()
}
pub(super) fn chat_write_mention_facts() -> SelectStatement {
    Query::select()
        .expr_as(Expr::col(("m", "user_id")).is_not_null(), "eligible")
        .from_as(("private", "chat_write_room_scope"), "s")
        .join_as(
            JoinType::LeftJoin,
            ("private", "chat_write_qualifying_members"),
            "m",
            Expr::col(("m", "targeted")).and(Expr::col(("m", "mentionable"))),
        )
        .and_where(Expr::col(("s", "path")).is_in(super::MENTION_ROUTES))
        .take()
}
pub(super) fn chat_write_notification_targets() -> SelectStatement {
    Query::select()
        .column(("m", "user_id"))
        .column(("m", "muted"))
        .expr_as(
            Expr::col(("m", "targeted")).and(Expr::col(("m", "mentionable"))),
            "explicit_mention",
        )
        .from_as(("private", "chat_write_qualifying_members"), "m")
        .take()
}
pub(super) fn chat_write_message_receipt() -> SelectStatement {
    Query::select()
        .columns([
            ("m", "id"),
            ("m", "room_id"),
            ("m", "request_hash"),
            ("m", "content_version"),
        ])
        .from_as(("private", "chat_write_room_scope"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("public", "messages"),
            "m",
            Expr::col(("m", "sender_id"))
                .equals(("s", "actor_id"))
                .and(Expr::col(("m", "client_id")).equals(("s", "request_id"))),
        )
        .and_where(Expr::col(("s", "path")).is_in(super::SEND_ROUTES))
        .take()
}
pub(super) fn chat_write_authored_message() -> SelectStatement {
    Query::select()
        .columns([("m", "id"), ("m", "content_version")])
        .from_as(("private", "chat_write_room_scope"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("public", "messages"),
            "m",
            Expr::col(("m", "id"))
                .equals(("s", "message_id"))
                .and(Expr::col(("m", "room_id")).equals(("s", "room_id")))
                .and(Expr::col(("m", "sender_id")).equals(("s", "actor_id")))
                .and(Expr::col(("m", "deleted_at")).is_null()),
        )
        .and_where(Expr::col(("s", "path")).ne("/rpc/delete_message"))
        .take()
}
