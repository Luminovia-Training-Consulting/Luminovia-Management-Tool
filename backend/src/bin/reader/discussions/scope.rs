use super::super::commands::uid;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn discussion_protection() -> SelectStatement {
    Query::select()
        .columns([
            ("a", "run_key"),
            ("c", "organisation_id"),
            ("a", "admin"),
            ("a", "internal"),
            ("a", "route"),
            ("a", "writable"),
            ("a", "global_write"),
        ])
        .from_as(("private", "discussion_actor"), "a")
        .join_as(
            JoinType::LeftJoin,
            ("private", "learning_file_context"),
            "c",
            Expr::col(("c", "id"))
                .equals(("a", "run_key"))
                .and(Expr::col(("c", "premium")).eq(true)),
        )
        .and_where(Expr::col(("a", "route")).is_in([
            "/rpc/course_chat_protection",
            "/rpc/set_course_chat_protection",
        ]))
        .and_where(
            Expr::col(("a", "run_key"))
                .is_null()
                .and(Expr::col(("a", "admin")).eq(true))
                .or(Expr::col(("c", "id")).is_not_null().and(
                    Expr::col(("a", "admin"))
                        .eq(true)
                        .or(Expr::col(("c", "client")).eq(true)),
                )),
        )
        .and_where(
            Expr::col(("a", "route"))
                .eq("/rpc/course_chat_protection")
                .or(Expr::col(("a", "writable")).and(
                    Expr::col(("a", "global_write"))
                        .and(Expr::col(("a", "admin")))
                        .or(Expr::col(("a", "global_write"))
                            .not()
                            .and(Expr::col(("c", "id")).is_not_null())),
                )),
        )
        .take()
}
pub(super) fn discussion_settings() -> SelectStatement {
    Query::select()
        .expr_as(Expr::col(("s", "organisation_id")).is_null(), "platform")
        .columns([("s", "enabled"), ("s", "version")])
        .from_as(("private", "course_chat_protection_settings"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "discussion_protection"),
            "p",
            Expr::col(("s", "organisation_id"))
                .is_null()
                .or(Expr::col(("s", "organisation_id")).equals(("p", "organisation_id"))),
        )
        .take()
}
pub(super) fn discussion_managed() -> SelectStatement {
    Query::select()
        .columns([
            ("r", "id"),
            ("r", "course_run_id"),
            ("r", "owner_id"),
            ("r", "user_key"),
        ])
        .from_as(("private", "discussion_rooms"), "r")
        .and_where(Expr::col(("r", "internal")).eq(true))
        .and_where(Expr::col(("r", "route")).eq("/rpc/resolve_participant_chat_origin"))
        .and_where(Expr::col(("r", "can_post")).eq(true))
        .and_where(
            Expr::col(("r", "manager"))
                .eq(true)
                .or(Expr::col(("r", "owner_id")).eq(uid())),
        )
        .take()
}
pub(super) fn discussion_assignment() -> SelectStatement {
    let assigned = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "jobs"), "j")
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "job_id")).equals(("j", "id")),
        )
        .and_where(Expr::col(("j", "course_run_id")).equals(("r", "course_run_id")))
        .and_where(Expr::col(("c", "lecturer_id")).equals(("m", "user_id")))
        .and_where(Expr::col(("c", "status")).eq("confirmed"))
        .take();
    let enrolled = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "course_enrolments"), "e")
        .and_where(Expr::col(("e", "course_run_id")).equals(("r", "course_run_id")))
        .and_where(Expr::col(("e", "user_id")).equals(("m", "user_id")))
        .and_where(Expr::col(("e", "status")).is_in(["enrolled", "completed"]))
        .take();
    Query::select()
        .expr_as(
            Expr::col(("r", "owner_id")).equals(("m", "user_id")),
            "owned",
        )
        .expr_as(Expr::exists(assigned), "assigned")
        .expr_as(Expr::exists(enrolled), "enrolled")
        .from_as(("private", "discussion_managed"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("public", "chat_members"),
            "m",
            Expr::col(("m", "room_id"))
                .equals(("r", "id"))
                .and(Expr::col(("m", "user_id")).equals(("r", "user_key")))
                .and(Expr::col(("m", "removed_at")).is_null()),
        )
        .take()
}
pub(super) fn discussion_poster() -> SelectStatement {
    Query::select()
        .column(sea_query::Asterisk)
        .from(("private", "discussion_rooms"))
        .and_where(Expr::col("can_post").eq(true))
        .and_where(Expr::col("route").is_in([
            "/rpc/send_course_chat_message",
            "/rpc/send_course_chat_attachment",
            "/rpc/import_chat_archive",
            "/rpc/import_chat_message_drafts",
        ]))
        .take()
}
pub(super) fn course_chat_write_scope() -> SelectStatement {
    Query::select()
        .expr_as(Expr::col("id"), "room_id")
        .from_as(("private", "discussion_poster"), "p")
        .and_where(
            Expr::col("route")
                .is_in([
                    "/rpc/send_course_chat_message",
                    "/rpc/import_chat_message_drafts",
                ])
                .or(Expr::col("route")
                    .eq("/rpc/send_course_chat_attachment")
                    .and(Expr::exists(
                        Query::select()
                            .expr(Expr::val(1))
                            .from(("private", "discussion_upload"))
                            .take(),
                    ))),
        )
        .take()
}
