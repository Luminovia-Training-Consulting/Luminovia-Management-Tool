use super::super::commands::{path, uid};
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn reader_chat_scope() -> SelectStatement {
    Query::select()
        .column("id")
        .from(("private", "reader_task_rooms"))
        .and_where(Expr::exists(
            Query::select()
                .column("edition")
                .from(("private", "installation_identity"))
                .and_where(Expr::col("edition").eq("internal"))
                .take(),
        ))
        .take()
}
pub(super) fn messaging_message_keys() -> SelectStatement {
    Query::select()
        .columns([("m", "id"), ("m", "room_id"), ("m", "deleted_at")])
        .from_as(("public", "messages"), "m")
        .join_as(
            JoinType::InnerJoin,
            ("private", "reader_chat_scope"),
            "s",
            Expr::col(("s", "id")).equals(("m", "room_id")),
        )
        .and_where(path().is_in([
            "/rpc/hide_chat_message",
            "/rpc/clear_personal_chat",
            "/rpc/react_to_message",
        ]))
        .take()
}
pub(super) fn messaging_rooms() -> SelectStatement {
    Query::select()
        .columns([
            ("r", "id"),
            ("r", "kind"),
            ("r", "title"),
            ("r", "description"),
            ("r", "settings_version"),
        ])
        .expr_as(Expr::col(("r", "owner_id")).eq(uid()), "owned")
        .columns([
            ("r", "retention_hours"),
            ("r", "retention_version"),
            ("m", "pinned"),
            ("m", "pinned_rank"),
            ("m", "personal_archived"),
        ])
        .from_as(("private", "reader_chat_scope"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("public", "chat_rooms"),
            "r",
            Expr::col(("r", "id")).equals(("s", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "chat_members"),
            "m",
            Expr::col(("m", "room_id"))
                .equals(("r", "id"))
                .and(Expr::col(("m", "user_id")).eq(uid()))
                .and(Expr::col(("m", "removed_at")).is_null()),
        )
        .take()
}
pub(super) fn messaging_retention() -> SelectStatement {
    let admin = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "reader_roles"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("public", "role_permissions"),
            "rp",
            Expr::col(("rp", "role")).equals(("r", "role")),
        )
        .and_where(Expr::col(("r", "role")).is_in(["owner", "admin"]))
        .and_where(Expr::col(("rp", "permission")).eq("users.manage"))
        .take();
    let moderator = Query::select()
        .column("permission")
        .from(("private", "reader_grants"))
        .and_where(Expr::col("permission").eq("chat.moderate"))
        .take();
    Query::select()
        .columns([("d", "hours"), ("d", "version")])
        .expr_as(Expr::exists(admin), "administrator")
        .expr_as(Expr::exists(moderator), "moderator")
        .from_as(("private", "chat_retention_default"), "d")
        .and_where(super::operational())
        .take()
}
pub(super) fn messaging_positions() -> SelectStatement {
    Query::select()
        .columns([("m", "room_id"), ("m", "id"), ("m", "created_at")])
        .from_as(("public", "messages"), "m")
        .join_as(
            JoinType::InnerJoin,
            ("private", "reader_chat_scope"),
            "s",
            Expr::col(("s", "id")).equals(("m", "room_id")),
        )
        .and_where(path().eq("/rpc/mark_chat_read"))
        .take()
}
pub(super) fn messaging_pin_ranks() -> SelectStatement {
    Query::select()
        .column("pinned_rank")
        .from(("public", "chat_members"))
        .and_where(Expr::col("user_id").eq(uid()))
        .and_where(Expr::col("pinned").eq(true))
        .and_where(path().eq("/rpc/set_chat_pin"))
        .take()
}
