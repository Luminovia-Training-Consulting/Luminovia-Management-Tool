use sea_query::{Expr, ExprTrait, JoinType, Order, Query, SelectStatement, UnionType};

pub(super) fn chat_write_send_times() -> SelectStatement {
    let messages = Query::select()
        .columns([("msg", "created_at"), ("msg", "room_id")])
        .from_as(("public", "messages"), "msg")
        .and_where(Expr::col(("msg", "sender_id")).equals(("s", "actor_id")))
        .order_by(("msg", "created_at"), Order::Desc)
        .limit(30)
        .take();
    let protection = Query::select()
        .column(("p", "enabled"))
        .from_as(("private", "course_chat_protection_settings"), "p")
        .and_where(Expr::col(("p", "enabled")).eq(true))
        .and_where(Expr::col(("s", "organisation_id")).is_not_null())
        .and_where(
            Expr::col(("p", "organisation_id"))
                .is_null()
                .or(Expr::col(("p", "organisation_id")).equals(("s", "organisation_id"))),
        )
        .take();
    Query::select()
        .expr(Expr::col(("m", "created_at")))
        .expr_as(Expr::exists(protection), "protected")
        .expr_as(Expr::col(("run", "id")).is_not_null(), "same_company")
        .from_as(("private", "chat_write_room_scope"), "s")
        .join_lateral(JoinType::LeftJoin, messages, "m", Expr::val(true))
        .join_as(
            JoinType::LeftJoin,
            ("public", "chat_rooms"),
            "r",
            Expr::col(("r", "id"))
                .equals(("m", "room_id"))
                .and(Expr::col(("r", "kind")).eq("participant_course")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "course_runs"),
            "run",
            Expr::col(("run", "id"))
                .equals(("r", "course_run_id"))
                .and(Expr::col(("run", "organisation_id")).equals(("s", "organisation_id"))),
        )
        .and_where(Expr::col(("s", "path")).is_in(super::SEND_ROUTES))
        .take()
}
pub(super) fn chat_write_edit_times() -> SelectStatement {
    let mentions = Query::select()
        .column(("r", "created_at"))
        .from_as(("private", "chat_mention_requests"), "r")
        .and_where(Expr::col(("r", "actor_id")).equals(("s", "actor_id")))
        .order_by(("r", "created_at"), Order::Desc)
        .limit(30)
        .take();
    let revisions = Query::select()
        .column(("rev", "created_at"))
        .from_as(("public", "chat_message_revisions"), "rev")
        .and_where(Expr::col(("rev", "actor_id")).equals(("s", "actor_id")))
        .and_where(Expr::col(("rev", "action")).eq("edited"))
        .order_by(("rev", "created_at"), Order::Desc)
        .limit(30)
        .take();
    let mut left = Query::select()
        .expr(Expr::col(("r", "created_at")))
        .from_as(("private", "chat_write_room_scope"), "s")
        .join_lateral(JoinType::LeftJoin, mentions, "r", Expr::val(true))
        .and_where(Expr::col(("s", "path")).eq("/rpc/edit_message_with_mentions"))
        .take();
    let right = Query::select()
        .expr(Expr::col(("r", "created_at")))
        .from_as(("private", "chat_write_room_scope"), "s")
        .join_lateral(JoinType::LeftJoin, revisions, "r", Expr::val(true))
        .and_where(Expr::col(("s", "path")).eq("/rpc/edit_message"))
        .take();
    left.union(UnionType::All, right).take()
}
pub(super) fn chat_write_attached_document() -> SelectStatement {
    let fenced = Query::select()
        .column("id")
        .from(("private", "learning_file_fences"))
        .and_where(Expr::col("id").equals(("d", "id")))
        .take();
    Query::select()
        .column(("d", "id"))
        .from_as(("private", "chat_write_room_scope"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id"))
                .equals(("s", "document_id"))
                .and(Expr::col(("d", "owner_id")).equals(("s", "actor_id")))
                .and(Expr::col(("d", "scope")).eq("room"))
                .and(Expr::col(("d", "room_id")).equals(("s", "room_id")))
                .and(Expr::col(("d", "status")).eq("clean"))
                .and(Expr::col(("d", "deleted_at")).is_null()),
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
        .and_where(Expr::col(("s", "path")).is_in([
            "/rpc/send_message",
            "/rpc/send_message_with_mentions",
            "/rpc/send_chat_reply",
            "/rpc/send_course_chat_attachment",
        ]))
        .and_where(Expr::not(Expr::exists(fenced)))
        .take()
}
