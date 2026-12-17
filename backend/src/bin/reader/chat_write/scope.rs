//! Request pins and room authorization scope for chat writes.
use crate::commands::{path, setting, setting_uuid};
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

fn edit_path() -> Expr {
    path().is_in([
        "/rpc/edit_message",
        "/rpc/edit_message_with_mentions",
        "/rpc/delete_message",
    ])
}

pub(super) fn chat_write_room_scope() -> SelectStatement {
    let targets = Func::coalesce([
        Expr::from(
            Func::cust("NULLIF")
                .arg(setting("luminovia.chat_write_mentions"))
                .arg(""),
        )
        .cast_as("uuid[]"),
        Expr::val("{}").cast_as("uuid[]"),
    ]);
    let requested = Query::select()
        .expr_as(Expr::col(("a", "id")), "actor_id")
        .expr_as(path(), "path")
        .expr_as(setting_uuid("luminovia.chat_write_request"), "request_id")
        .expr_as(setting_uuid("luminovia.chat_write_message"), "message_id")
        .expr_as(setting_uuid("luminovia.chat_write_parent"), "parent_id")
        .expr_as(setting_uuid("luminovia.chat_write_document"), "document_id")
        .expr_as(targets, "targets")
        .expr_as(
            Expr::case(edit_path(), Expr::col(("m", "room_id")))
                .finally(setting_uuid("luminovia.chat_write_room")),
            "room_id",
        )
        .from_as(("private", "reader_identity"), "a")
        .join_as(
            JoinType::LeftJoin,
            ("public", "messages"),
            "m",
            edit_path()
                .and(Expr::col(("m", "id")).eq(setting_uuid("luminovia.chat_write_message"))),
        )
        .and_where(Expr::col(("a", "operational")).or(Expr::col(("a", "participant"))))
        .take();
    let moderator = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "reader_grants"))
            .and_where(Expr::col("permission").eq("chat.moderate"))
            .take(),
    );
    let normal_scope = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "reader_chat_scope"), "s")
            .and_where(Expr::col(("s", "id")).equals(("r", "id")))
            .take(),
    );
    let course_scope = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "course_chat_write_scope"), "s")
            .and_where(Expr::col(("s", "room_id")).equals(("r", "id")))
            .take(),
    );

    Query::select()
        .columns([
            ("a", "actor_id"),
            ("a", "path"),
            ("a", "request_id"),
            ("a", "message_id"),
            ("a", "parent_id"),
            ("a", "document_id"),
            ("a", "targets"),
            ("a", "room_id"),
            ("r", "kind"),
            ("r", "owner_id"),
            ("c", "organisation_id"),
        ])
        .expr_as(moderator, "moderator")
        .from_subquery(requested, "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "chat_rooms"),
            "r",
            Expr::col(("r", "id")).equals(("a", "room_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "course_runs"),
            "c",
            Expr::col(("r", "kind"))
                .eq("participant_course")
                .and(Expr::col(("c", "id")).equals(("r", "course_run_id"))),
        )
        .and_where(
            Expr::col(("a", "path"))
                .is_in([
                    "/rpc/send_message",
                    "/rpc/edit_message",
                    "/rpc/send_message_with_mentions",
                    "/rpc/send_chat_reply",
                    "/rpc/edit_message_with_mentions",
                    "/rpc/delete_message",
                ])
                .or(Expr::col(("a", "path"))
                    .eq("/rpc/import_chat_message_drafts")
                    .and(Expr::col(("r", "kind")).ne("participant_course")))
                .and(normal_scope)
                .or(Expr::col(("a", "path"))
                    .is_in([
                        "/rpc/send_course_chat_message",
                        "/rpc/send_course_chat_attachment",
                        "/rpc/import_chat_message_drafts",
                    ])
                    .and(course_scope)),
        )
        .take()
}
