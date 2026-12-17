use crate::commands::path;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn chat_search_rows() -> SelectStatement {
    let task_room = Query::select()
        .column("id")
        .from(("private", "reader_task_rooms"))
        .and_where(Expr::col("id").equals(("m", "room_id")))
        .take();
    let peer = Query::select()
        .column("room_id")
        .from_as(("private", "reader_chat_peers"), "p")
        .and_where(Expr::col(("p", "room_id")).equals(("m", "room_id")))
        .and_where(Expr::col(("p", "user_id")).equals(("a", "id")))
        .take();
    let installation = Query::select()
        .column("edition")
        .from(("private", "reader_installation"))
        .and_where(Expr::col("edition").eq("internal"))
        .take();
    let hidden = Query::select()
        .column("message_id")
        .from_as(("private", "chat_hidden_messages"), "h")
        .and_where(Expr::col(("h", "message_id")).equals(("m", "id")))
        .and_where(Expr::col(("h", "user_id")).equals(("a", "id")))
        .take();
    Query::select()
        .columns([
            ("m", "id"),
            ("m", "room_id"),
            ("m", "body"),
            ("m", "created_at"),
            ("room", "course_run_id"),
            ("a", "operational"),
        ])
        .from_as(("private", "reader_identity"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "chat_members"),
            "cm",
            Expr::col(("cm", "user_id"))
                .equals(("a", "id"))
                .and(Expr::col(("cm", "removed_at")).is_null()),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "chat_rooms"),
            "room",
            Expr::col(("room", "id")).equals(("cm", "room_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "messages"),
            "m",
            Expr::col(("m", "room_id")).equals(("room", "id")),
        )
        .and_where(path().eq("/rpc/unified_search"))
        .and_where(Expr::exists(installation))
        .and_where(
            Expr::col(("a", "operational"))
                .and(Expr::exists(task_room))
                .or(Expr::col(("a", "participant"))
                    .and(Expr::col(("room", "kind")).eq("participant_course"))
                    .and(Expr::exists(peer))),
        )
        .and_where(Expr::col(("m", "deleted_at")).is_null())
        .and_where(Expr::exists(hidden).not())
        .take()
}
