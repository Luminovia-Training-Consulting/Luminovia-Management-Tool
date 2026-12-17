//! Discussion actor identity, course eligibility, and room access facts.
use crate::commands::{path, setting, setting_uuid, uid};
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

fn exists(select: SelectStatement) -> Expr {
    Expr::exists(select)
}

fn active_installation() -> Expr {
    Expr::col(("i", "edition"))
        .eq("internal")
        .and(Expr::col(("i", "enabled")))
        .or(Expr::col(("i", "edition")).ne("internal").and(
            Expr::col(("i", "installed_release"))
                .equals(("i", "licensed_release"))
                .and(
                    Expr::col(("i", "starts_at")).lte(Func::cust("pg_catalog.statement_timestamp")),
                )
                .and(
                    Func::cust("pg_catalog.statement_timestamp")
                        .lt(Expr::col(("i", "grace_until"))),
                ),
        ))
}

fn draft_role() -> Expr {
    exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "reader_roles"))
            .and_where(Expr::col("role").is_in(["owner", "admin", "management", "client"]))
            .take(),
    )
}

pub(super) fn discussion_actor() -> SelectStatement {
    let confirmed_email = exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("auth", "users"), "x")
            .and_where(Expr::col(("x", "id")).equals(("a", "id")))
            .and_where(Expr::col(("x", "email_confirmed_at")).is_not_null())
            .take(),
    );
    let course_permission = exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "role_permissions"), "p")
            .and_where(Expr::col(("p", "role")).equals(("u", "role")))
            .and_where(Expr::col(("p", "permission")).eq("courses.manage"))
            .take(),
    );
    let admin = exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "reader_roles"), "u")
            .and_where(Expr::col(("u", "role")).eq("admin"))
            .and_where(
                Expr::col(("i", "edition"))
                    .eq("internal")
                    .or(confirmed_email.and(course_permission)),
            )
            .take(),
    );
    let course_chat = path().is_in([
        "/rpc/course_chat_rooms",
        "/rpc/course_chat_messages",
        "/rpc/send_course_chat_message",
        "/rpc/send_course_chat_attachment",
    ]);
    let import_archive = Expr::col(("i", "edition"))
        .eq("internal")
        .and(Expr::col(("a", "operational")).or(Expr::col(("a", "participant"))))
        .and(path().eq("/rpc/import_chat_archive"));
    let import_drafts = Expr::col(("i", "edition"))
        .eq("internal")
        .and(Expr::col(("a", "operational")))
        .and(draft_role())
        .and(path().eq("/rpc/import_chat_message_drafts"));
    Query::select()
        .column(("a", "id"))
        .column(("a", "participant"))
        .column(("a", "operational"))
        .expr_as(Expr::col(("i", "edition")).eq("internal"), "internal")
        .expr_as(
            Expr::col(("i", "edition"))
                .eq("internal")
                .or(Func::cust("pg_catalog.statement_timestamp").lt(Expr::col(("i", "expires_at")))),
            "writable",
        )
        .expr_as(admin, "admin")
        .expr_as(path(), "route")
        .expr_as(setting_uuid("luminovia.discussion_run"), "run_key")
        .expr_as(setting_uuid("luminovia.discussion_room"), "room_key")
        .expr_as(setting_uuid("luminovia.discussion_org"), "org_key")
        .expr_as(setting_uuid("luminovia.discussion_user"), "user_key")
        .expr_as(setting_uuid("luminovia.discussion_doc"), "doc_key")
        .expr_as(setting_uuid("luminovia.discussion_version"), "version_key")
        .expr_as(
            setting("luminovia.discussion_global").eq("true"),
            "global_write",
        )
        .from_as(("private", "reader_identity"), "a")
        .join_as(
            JoinType::CrossJoin,
            ("private", "reader_installation"),
            "i",
            Expr::val(true),
        )
        .and_where(active_installation())
        .and_where(
            (Expr::col(("a", "operational")).and(path().is_in([
                "/rpc/course_chat_protection",
                "/rpc/set_course_chat_protection",
            ])))
            .or(Expr::col(("a", "operational"))
                .and(Expr::col(("i", "edition")).eq("internal"))
                .and(path().is_in([
                    "/rpc/inspect_company_course_chat",
                    "/rpc/resolve_participant_chat_origin",
                ])))
            .or(import_archive)
            .or(import_drafts)
            .or(Expr::col(("a", "operational"))
                .or(Expr::col(("a", "participant")))
                .and(course_chat)),
        )
        .take()
}

pub(super) fn discussion_course() -> SelectStatement {
    let room_for_run = exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "chat_rooms"), "r")
            .and_where(Expr::col(("r", "id")).equals(("a", "room_key")))
            .and_where(Expr::col(("r", "kind")).eq("participant_course"))
            .and_where(Expr::col(("r", "course_run_id")).equals(("c", "id")))
            .take(),
    );
    let learner_access = Expr::col(("c", "learner")).and(
        Expr::col(("a", "internal"))
            .and(Expr::col(("a", "participant")))
            .or(Expr::col(("a", "internal")).not().and(exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("auth", "users"), "u")
                    .and_where(Expr::col(("u", "id")).equals(("a", "id")))
                    .and_where(Expr::col(("u", "email_confirmed_at")).is_not_null())
                    .take(),
            ))),
    );
    let eligible = Expr::col(("c", "manager"))
        .or(Expr::col(("c", "teacher")))
        .or(Expr::col(("a", "internal")).and(Expr::col(("c", "client"))))
        .or(learner_access);
    Query::select()
        .columns([
            ("c", "id"),
            ("c", "organisation_id"),
            ("c", "manager"),
            ("c", "client"),
            ("c", "teacher"),
            ("c", "learner"),
            ("c", "edition"),
            ("c", "installed_release"),
            ("a", "internal"),
            ("a", "writable"),
            ("a", "route"),
            ("a", "room_key"),
            ("a", "user_key"),
            ("a", "doc_key"),
            ("a", "version_key"),
        ])
        .expr_as(eligible, "eligible")
        .from_as(("private", "learning_file_context"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("private", "discussion_actor"),
            "a",
            (Expr::col(("a", "route"))
                .eq("/rpc/course_chat_rooms")
                .and(Expr::col(("c", "id")).equals(("a", "run_key"))))
            .or(Expr::col(("a", "route"))
                .is_in([
                    "/rpc/course_chat_messages",
                    "/rpc/send_course_chat_message",
                    "/rpc/send_course_chat_attachment",
                    "/rpc/resolve_participant_chat_origin",
                    "/rpc/import_chat_archive",
                    "/rpc/import_chat_message_drafts",
                ])
                .and(room_for_run)),
        )
        .and_where(Expr::col(("c", "premium")))
        .and_where(
            Expr::col(("c", "manager"))
                .or(Expr::col(("c", "teacher")))
                .or(Expr::col(("c", "client")))
                .or(Expr::col(("c", "learner"))),
        )
        .take()
}

pub(super) fn discussion_rooms() -> SelectStatement {
    Query::select()
        .columns([
            ("r", "id"),
            ("r", "title"),
            ("r", "course_run_id"),
            ("r", "owner_id"),
            ("c", "organisation_id"),
            ("c", "route"),
            ("c", "internal"),
            ("c", "edition"),
            ("c", "installed_release"),
            ("c", "manager"),
            ("c", "user_key"),
            ("c", "doc_key"),
            ("c", "version_key"),
        ])
        .expr_as(
            Expr::col(("c", "writable"))
                .and(Expr::col(("c", "eligible")))
                .and(Expr::col(("m", "user_id")).is_not_null()),
            "can_post",
        )
        .from_as(("private", "discussion_course"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("public", "chat_rooms"),
            "r",
            Expr::col(("r", "kind"))
                .eq("participant_course")
                .and(Expr::col(("r", "course_run_id")).equals(("c", "id"))),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "chat_members"),
            "m",
            Expr::col(("m", "room_id"))
                .equals(("r", "id"))
                .and(Expr::col(("m", "user_id")).eq(uid()))
                .and(Expr::col(("m", "removed_at")).is_null()),
        )
        .and_where(
            Expr::col(("c", "route"))
                .eq("/rpc/course_chat_rooms")
                .or(Expr::col(("r", "id")).equals(("c", "room_key"))),
        )
        .and_where(
            (Expr::col(("c", "internal"))
                .and(Expr::col(("c", "client")))
                .and(
                    Expr::col(("c", "route"))
                        .is_in(["/rpc/course_chat_rooms", "/rpc/course_chat_messages"]),
                ))
            .or(Expr::col(("c", "eligible")).and(Expr::col(("m", "user_id")).is_not_null())),
        )
        .take()
}
