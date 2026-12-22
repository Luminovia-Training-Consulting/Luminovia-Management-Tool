//! Course chat has distinct read-only company access and active poster
//! membership. Inspection is a separate, audited administrative path.
use super::{Projection, commands::Commands};
mod identity {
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
                        Expr::col(("i", "starts_at"))
                            .lte(Func::cust("pg_catalog.statement_timestamp")),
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
                    .or(Func::cust("pg_catalog.statement_timestamp")
                        .lt(Expr::col(("i", "expires_at")))),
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
}
mod inspection {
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
}
mod scope {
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
                Expr::col(("s", "organisation_id")).is_null().or(Expr::col((
                    "s",
                    "organisation_id",
                ))
                .equals(("p", "organisation_id"))),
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
}
mod upload {
    use crate::commands::uid;
    use sea_query::{
        Expr, ExprTrait, JoinType, Query, SelectStatement, extension::postgres::PgBinOper,
    };

    pub(super) fn discussion_upload() -> SelectStatement {
        let intake = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "academy_course_material_intake"), "x")
                .and_where(Expr::col(("x", "version_id")).equals(("v", "id")))
                .and_where(Expr::col(("x", "room_id")).equals(("r", "id")))
                .and_where(Expr::col(("x", "run_id")).equals(("r", "course_run_id")))
                .and_where(Expr::col(("x", "purpose")).eq("course_chat"))
                .and_where(Expr::col(("x", "expected_sha256")).equals(("v", "sha256")))
                .and_where(Expr::col(("x", "release_commit")).equals(("r", "installed_release")))
                .take(),
        );
        let receipt = crate::file_receipts::accepted(Expr::col(("r", "edition")));
        Query::select()
            .column(("d", "id"))
            .expr_as(Expr::col(("v", "id")), "version_id")
            .from_as(("private", "discussion_poster"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("public", "documents"),
                "d",
                Expr::col(("d", "id"))
                    .equals(("r", "doc_key"))
                    .and(Expr::col(("d", "room_id")).equals(("r", "id"))),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "document_versions"),
                "v",
                Expr::col(("v", "id"))
                    .equals(("r", "version_key"))
                    .and(Expr::col(("v", "document_id")).equals(("d", "id")))
                    .and(Expr::col(("d", "current_version_id")).equals(("v", "id")))
                    .and(Expr::col(("v", "version")).eq(1)),
            )
            .and_where(Expr::col(("r", "route")).eq("/rpc/send_course_chat_attachment"))
            .and_where(Expr::col(("d", "owner_id")).eq(uid()))
            .and_where(Expr::col(("d", "uploaded_by")).eq(uid()))
            .and_where(Expr::col(("d", "scope")).eq("room"))
            .and_where(Expr::col(("d", "kind")).eq("chat"))
            .and_where(Expr::col(("d", "message_only")))
            .and_where(Expr::col(("d", "deleted_at")).is_null())
            .and_where(crate::file_receipts::unfenced())
            .and_where(Expr::col(("d", "status")).eq("clean"))
            .and_where(Expr::col(("v", "status")).eq("clean"))
            .and_where(Expr::col(("v", "sha256")).is_not_null())
            .and_where(
                Expr::col(("r", "internal")).or(Expr::col(("v", "uploaded_by"))
                    .eq(uid())
                    .and(Expr::col(("v", "sha256")).binary(PgBinOper::Regex, "^[0-9a-f]{64}$"))
                    .and(receipt)
                    .and(intake)),
            )
            .take()
    }
}
mod write {
    use crate::commands::{Commands, uid};
    use sea_query::{Expr, ExprTrait, Query};

    pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        let inspection = Query::select()
            .expr(Expr::col("id"))
            .from(("private", "discussion_inspection"))
            .take();
        let managed = Query::select()
            .expr(Expr::col("id"))
            .from(("private", "discussion_managed"))
            .take();
        let protection = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "discussion_protection"), "p")
            .and_where(Expr::col(("p", "route")).eq("/rpc/set_course_chat_protection"))
            .and_where(
                Expr::col(("p", "global_write"))
                    .and(Expr::col("resource_id").is_null())
                    .or(Expr::col(("p", "global_write"))
                        .not()
                        .and(Expr::col("resource_id").equals(("p", "organisation_id")))),
            )
            .take();
        let audit = Expr::col("actor_id").eq(uid()).and(
            (Expr::col("action")
                .eq("course.chat_inspected")
                .and(Expr::col("resource_id").in_subquery(inspection)))
            .or(Expr::col("action")
                .eq("chat.membership_origin_resolved")
                .and(Expr::col("resource_id").in_subquery(managed)))
            .or(Expr::col("action")
                .eq("course_chat.protection_changed")
                .and(Expr::exists(protection))),
        );
        let writable = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "discussion_actor"))
                .and_where(Expr::col("writable"))
                .take(),
        );
        c.install_built(
            "discussion_",
            writable,
            &[(
                "audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                audit,
                "insert",
            )],
        )?;

        let poster = || {
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from(("private", "discussion_poster"))
                    .take(),
            )
        };
        let route_protection = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "discussion_protection"))
                .and_where(Expr::col("route").eq("/rpc/set_course_chat_protection"))
                .take(),
        );
        let write_gate = poster().or(route_protection);
        let run_ids = Query::select()
            .expr(Expr::col("course_run_id"))
            .from(("private", "discussion_poster"))
            .union(
                sea_query::UnionType::All,
                Query::select()
                    .expr(Expr::col("run_key"))
                    .from(("private", "discussion_protection"))
                    .take(),
            )
            .take();
        let organisation_ids = Query::select()
            .expr(Expr::col("organisation_id"))
            .from(("private", "discussion_poster"))
            .union(
                sea_query::UnionType::All,
                Query::select()
                    .expr(Expr::col("organisation_id"))
                    .from(("private", "discussion_protection"))
                    .take(),
            )
            .take();
        c.install_built(
            "discussion_",
            write_gate,
            &[
                (
                    "identity",
                    "singleton",
                    "private.installation_identity",
                    Expr::col("singleton").and(Expr::col("edition").ne("internal")),
                    "select,update(singleton)",
                ),
                (
                    "actor_lock",
                    "id",
                    "public.profiles",
                    Expr::col("id").eq(uid()).and(Expr::col("active")),
                    "select,update(id)",
                ),
                (
                    "roles",
                    "role",
                    "public.user_roles",
                    Expr::col("user_id").eq(uid()),
                    "select,update(role)",
                ),
                (
                    "platform",
                    "singleton",
                    "private.platform_lms_settings",
                    Expr::col("singleton").and(Expr::col("enabled")),
                    "select,update(singleton)",
                ),
                (
                    "run",
                    "id",
                    "public.course_runs",
                    Expr::col("archived_at")
                        .is_null()
                        .and(Expr::col("id").in_subquery(run_ids)),
                    "select,update(id)",
                ),
                (
                    "company",
                    "id",
                    "public.organisations",
                    Expr::col("archived_at")
                        .is_null()
                        .and(Expr::col("id").in_subquery(organisation_ids.clone())),
                    "select,update(id)",
                ),
                (
                    "premium",
                    "organisation_id",
                    "private.company_premium_settings",
                    Expr::col("enabled")
                        .and(Expr::col("activation"))
                        .and(Expr::col("organisation_id").in_subquery(organisation_ids)),
                    "select,update(organisation_id)",
                ),
            ],
        )?;

        let p = || {
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from(("private", "discussion_poster"))
                    .take(),
            )
        };
        c.install_built(
            "discussion_",
            p(),
            &[
                (
                    "learner",
                    "user_id",
                    "private.company_participant_memberships",
                    Expr::col("user_id")
                        .eq(uid())
                        .and(Expr::col("status").eq("active"))
                        .and(
                            Expr::col("organisation_id")
                                .eq(scalar("discussion_poster", "organisation_id")),
                        ),
                    "select,update(user_id)",
                ),
                (
                    "enrolment",
                    "user_id",
                    "public.course_enrolments",
                    Expr::col("user_id")
                        .eq(uid())
                        .and(Expr::col("status").is_in(["enrolled", "completed"]))
                        .and(
                            Expr::col("course_run_id")
                                .eq(scalar("discussion_poster", "course_run_id")),
                        ),
                    "select,update(user_id)",
                ),
                (
                    "room",
                    "id",
                    "public.chat_rooms",
                    Expr::col("id")
                        .eq(scalar("discussion_poster", "id"))
                        .and(Expr::col("kind").eq("participant_course")),
                    "select,update(id)",
                ),
                (
                    "member",
                    "room_id",
                    "public.chat_members",
                    Expr::col("room_id")
                        .eq(scalar("discussion_poster", "id"))
                        .and(Expr::col("user_id").eq(uid()))
                        .and(Expr::col("removed_at").is_null()),
                    "select,update(room_id)",
                ),
                (
                    "document",
                    "id",
                    "public.documents",
                    Expr::col("id").eq(scalar("discussion_upload", "id")),
                    "select,update(id)",
                ),
                (
                    "version",
                    "id",
                    "public.document_versions",
                    Expr::col("id").eq(scalar("discussion_upload", "version_id")),
                    "select,update(id)",
                ),
            ],
        )?;

        let protection_gate = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "discussion_protection"))
                .and_where(Expr::col("route").eq("/rpc/set_course_chat_protection"))
                .take(),
        );
        c.install_built(
            "discussion_",
            protection_gate,
            &[
                (
                    "client",
                    "user_id",
                    "public.client_organisation_memberships",
                    Expr::col("user_id")
                        .eq(uid())
                        .and(Expr::col("removed_at").is_null())
                        .and(
                            Expr::col("organisation_id")
                                .eq(scalar("discussion_protection", "organisation_id")),
                        ),
                    "select,update(user_id)",
                ),
                (
                    "change",
                    "organisation_id,enabled,version",
                    "private.course_chat_protection_settings",
                    protection_target(),
                    "select,insert(organisation_id),update(enabled,version)",
                ),
            ],
        )?;

        let managed_gate = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "discussion_managed"))
                .take(),
        );
        c.install_built(
            "discussion_",
            managed_gate,
            &[
                (
                    "manage",
                    "id",
                    "public.chat_rooms",
                    Expr::col("kind")
                        .eq("participant_course")
                        .and(Expr::col("id").eq(scalar("discussion_managed", "id"))),
                    "select,update(id)",
                ),
                (
                    "origin",
                    "room_id,user_id,manual,assignment,unknown",
                    "private.participant_chat_origins",
                    Expr::tuple([Expr::col("room_id"), Expr::col("user_id")])
                        .in_subquery(
                            Query::select()
                                .columns(["id", "user_key"])
                                .from(("private", "discussion_managed"))
                                .take(),
                        )
                        .and(Expr::exists(
                            Query::select()
                                .expr(Expr::val(1))
                                .from(("private", "discussion_assignment"))
                                .take(),
                        )),
                    "select,insert,update(manual,assignment,unknown)",
                ),
            ],
        )?;
        Ok(())
    }

    fn scalar(relation: &'static str, field: &'static str) -> Expr {
        Expr::SubQuery(
            None,
            Box::new(
                Query::select()
                    .column(field)
                    .from(("private", relation))
                    .take()
                    .into(),
            ),
        )
    }

    fn protection_target() -> Expr {
        let own = || Expr::col(("course_chat_protection_settings", "organisation_id"));
        let global = || Expr::col(("p", "global_write"));
        let permitted = global()
            .and(own().is_null())
            .or(global().not().and(own().equals(("p", "organisation_id"))));
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "discussion_protection"), "p")
                .and_where(permitted)
                .take(),
        )
    }
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("discussion_actor", identity::discussion_actor()),
    built_view!("discussion_course", identity::discussion_course()),
    built_view!("discussion_rooms", identity::discussion_rooms()),
    built_view!("discussion_inspection", inspection::discussion_inspection()),
    built_view!("discussion_messages", inspection::discussion_messages()),
    built_view!("discussion_files", inspection::discussion_files()),
    built_view!("discussion_protection", scope::discussion_protection()),
    built_view!("discussion_settings", scope::discussion_settings()),
    built_view!("discussion_managed", scope::discussion_managed()),
    built_view!("discussion_assignment", scope::discussion_assignment()),
    built_view!("discussion_poster", scope::discussion_poster()),
    built_view!("discussion_upload", upload::discussion_upload()),
    built_view!("course_chat_write_scope", scope::course_chat_write_scope()),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    write::commands(c)
}
#[cfg(test)]
mod tests {
    use super::*;
    use luminovia_backend::file_verification::{
        ACADEMY_FORMAT, FILE_VALIDATION_RECEIPT, SCANNER_PREFIX,
    };
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn actor_keeps_route_gates_and_nullable_scope_keys() {
        let sql = identity::discussion_actor().to_string(PostgresQueryBuilder);
        for (setting, field) in [
            ("run", "run"),
            ("room", "room"),
            ("org", "org"),
            ("user", "user"),
            ("doc", "doc"),
            ("version", "version"),
        ] {
            assert!(sql.contains(&format!("'luminovia.discussion_{setting}'")));
            assert!(sql.contains(&format!(r#"AS "{field}_key""#)));
        }
        for route in [
            "/rpc/course_chat_protection",
            "/rpc/import_chat_archive",
            "/rpc/import_chat_message_drafts",
            "/rpc/course_chat_rooms",
        ] {
            assert!(sql.contains(route));
        }
    }

    #[test]
    fn file_projections_require_customer_receipts_in_the_external_branch() {
        for sql in [inspection::discussion_files(), upload::discussion_upload()]
            .map(|query| query.to_string(PostgresQueryBuilder))
        {
            for fence in [
                "learning_file_fences",
                "academy_course_material_intake",
                "expected_sha256",
                SCANNER_PREFIX,
                FILE_VALIDATION_RECEIPT,
                ACADEMY_FORMAT,
            ] {
                assert!(sql.contains(fence), "{fence} missing from {sql}");
            }
        }
    }
}
