//! Company course chat inspection and scoped message/file projections.
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn discussion_inspection() -> SelectStatement {
    let premium = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "company_premium_settings"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id"))
                .equals(("s", "organisation_id"))
                .and(Expr::col(("o", "archived_at")).is_null()),
        )
        .and_where(Expr::col(("o", "id")).equals(("r", "organisation_id")))
        .and_where(Expr::col(("s", "enabled")))
        .and_where(Expr::col(("s", "activation")))
        .take();
    Query::select()
        .columns([("r", "id"), ("r", "organisation_id")])
        .expr_as(Expr::exists(premium), "premium")
        .from_as(("private", "discussion_actor"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id"))
                .equals(("a", "run_key"))
                .and(Expr::col(("r", "organisation_id")).equals(("a", "org_key"))),
        )
        .and_where(Expr::col(("a", "route")).eq("/rpc/inspect_company_course_chat"))
        .and_where(Expr::col(("a", "internal")))
        .and_where(Expr::col(("a", "admin")))
        .take()
}
pub(super) fn discussion_messages() -> SelectStatement {
    let room_path = Expr::col(("a", "route"))
        .eq("/rpc/course_chat_messages")
        .and(
            Expr::col(("m", "room_id")).in_subquery(
                Query::select()
                    .column("id")
                    .from(("private", "discussion_rooms"))
                    .take(),
            ),
        )
        .and(
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "chat_hidden_messages"), "h")
                    .and_where(Expr::col(("h", "message_id")).equals(("m", "id")))
                    .and_where(Expr::col(("h", "user_id")).equals(("a", "id")))
                    .take(),
            )
            .not(),
        );
    let inspect = Expr::col(("a", "route"))
        .eq("/rpc/inspect_company_course_chat")
        .and(
            Expr::col(("r", "course_run_id")).in_subquery(
                Query::select()
                    .column("id")
                    .from(("private", "discussion_inspection"))
                    .take(),
            ),
        )
        .and(Expr::col(("m", "deleted_at")).is_null())
        .and(Expr::col(("m", "body")).ne(""));
    Query::select()
        .columns([("m", "id"), ("m", "room_id"), ("m", "sender_id")])
        .expr_as(Expr::col(("p", "display_name")), "sender_name")
        .expr_as(Expr::col(("r", "title")), "room_title")
        .columns([("m", "created_at"), ("m", "deleted_at")])
        .expr_as(
            Expr::case(
                Expr::col(("m", "deleted_at")).is_null(),
                Expr::col(("m", "body")),
            ),
            "body",
        )
        .expr_as(
            Expr::case(
                Expr::col(("m", "deleted_at")).is_null(),
                Expr::col(("m", "document_id")),
            ),
            "document_id",
        )
        .columns([("r", "course_run_id"), ("a", "internal")])
        .from_as(("public", "messages"), "m")
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("m", "sender_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "chat_rooms"),
            "r",
            Expr::col(("r", "id"))
                .equals(("m", "room_id"))
                .and(Expr::col(("r", "kind")).eq("participant_course")),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "discussion_actor"),
            "a",
            Expr::val(true),
        )
        .and_where(room_path.or(inspect))
        .take()
}
pub(super) fn discussion_files() -> SelectStatement {
    Query::select()
        .expr_as(Expr::col(("m", "id")), "message_id")
        .expr_as(Expr::col(("v", "id")), "version_id")
        .expr_as(Expr::col(("v", "original_name")), "name")
        .column(("v", "size_bytes"))
        .from_as(("private", "discussion_messages"), "m")
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id"))
                .equals(("m", "document_id"))
                .and(Expr::col(("d", "room_id")).equals(("m", "room_id"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id"))
                .equals(("d", "current_version_id"))
                .and(Expr::col(("v", "document_id")).equals(("d", "id"))),
        )
        .and_where(crate::file_receipts::chat_attachment(
            Expr::col(("m", "internal")),
            Expr::col(("m", "course_run_id")),
            crate::file_receipts::installed(),
        ))
        .take()
}
