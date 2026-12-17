use super::super::commands::{path, uid};
use sea_query::{BinOper, Expr, ExprTrait, Func, JoinType, Order, Query, SelectStatement};

pub(super) fn history_room_activity() -> SelectStatement {
    let physical = Query::select()
        .column(("x", "created_at"))
        .from_as(("public", "messages"), "x")
        .and_where(Expr::col(("x", "room_id")).equals(("r", "id")))
        .and_where(Expr::col(("me", "personal_history_cleared")).binary(BinOper::IsNot, true))
        .order_by(("x", "created_at"), Order::Desc)
        .order_by(("x", "id"), Order::Desc)
        .limit(1)
        .take();
    let hidden = Query::select()
        .column("message_id")
        .from_as(("private", "chat_hidden_messages"), "h")
        .and_where(Expr::col(("h", "user_id")).eq(uid()))
        .and_where(Expr::col(("h", "message_id")).equals(("x", "id")))
        .take();
    let latest = Query::select()
        .columns([
            ("x", "id"),
            ("x", "created_at"),
            ("x", "deleted_at"),
            ("x", "body"),
        ])
        .from_as(("public", "messages"), "x")
        .and_where(Expr::col(("x", "room_id")).equals(("r", "id")))
        .and_where(
            Expr::col(("me", "personal_history_cleared"))
                .or(path().eq("/rpc/chat_rooms_with_manual_unread")),
        )
        .and_where(Expr::exists(hidden).not())
        .order_by(("x", "created_at"), Order::Desc)
        .order_by(("x", "id"), Order::Desc)
        .limit(1)
        .take();
    let peer = Query::select()
        .column(("p", "display_name"))
        .from_as(("public", "chat_members"), "peer")
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("peer", "user_id")),
        )
        .and_where(Expr::col(("r", "kind")).eq("dm"))
        .and_where(Expr::col(("peer", "room_id")).equals(("r", "id")))
        .and_where(Expr::col(("peer", "user_id")).ne(uid()))
        .and_where(Expr::col(("peer", "removed_at")).is_null())
        .order_by(("peer", "user_id"), Order::Asc)
        .limit(1)
        .take();
    Query::select()
        .expr_as(Expr::col(("r", "id")), "room_id")
        .columns([("r", "kind"), ("r", "job_id"), ("r", "owner_id")])
        .expr_as(
            Expr::case(
                Expr::col(("r", "kind")).ne("dm"),
                Expr::col(("r", "title")).cast_as("text"),
            ),
            "title",
        )
        .expr_as(Expr::col(("physical", "created_at")), "physical_at")
        .expr_as(
            Expr::case(
                Expr::col(("me", "personal_history_cleared")).eq(true),
                Expr::col(("latest", "created_at")),
            ),
            "visible_at",
        )
        .columns([("me", "muted")])
        .expr_as(
            Expr::col(("me", "manual_unread_at")).is_not_null(),
            "marked",
        )
        .columns([("me", "personal_history_cleared"), ("latest", "id")])
        .expr_as(
            Expr::case(
                Expr::col(("latest", "deleted_at"))
                    .is_null()
                    .and(path().eq("/rpc/chat_rooms_with_manual_unread")),
                Expr::col(("latest", "body")),
            ),
            "ciphertext",
        )
        .expr_as(
            Expr::case(
                Expr::col(("r", "kind")).ne("dm").and(
                    Expr::from(Func::cust("NULLIF").arg(Expr::col(("r", "title"))).arg(""))
                        .is_null(),
                ),
                Expr::col(("j", "title")),
            ),
            "job_title",
        )
        .expr_as(Expr::SubQuery(None, Box::new(peer.into())), "peer_title")
        .expr_as(
            Expr::case(
                Expr::col(("physical", "created_at"))
                    .is_null()
                    .and(Expr::col(("latest", "created_at")).is_null()),
                Expr::col(("r", "created_at")),
            ),
            "empty_room_created_at",
        )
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
            "me",
            Expr::col(("me", "room_id"))
                .equals(("r", "id"))
                .and(Expr::col(("me", "user_id")).eq(uid()))
                .and(Expr::col(("me", "removed_at")).is_null()),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("r", "job_id")),
        )
        .join_lateral(JoinType::LeftJoin, physical, "physical", Expr::val(true))
        .join_lateral(JoinType::LeftJoin, latest, "latest", Expr::val(true))
        .and_where(path().is_in(["/rpc/chat_rooms_with_manual_unread", "/rpc/chat_rooms_list"]))
        .take()
}
