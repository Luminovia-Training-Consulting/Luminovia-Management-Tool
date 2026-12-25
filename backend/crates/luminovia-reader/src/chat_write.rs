//! Dedicated chat writer scopes. The online handler receives ciphertext for
//! one requested message, never conversation bodies selected by another actor.
use super::{Projection, commands::Commands};
use std::io::{self, Write};

// Keep receipt lookup, rate limiting, insertion and trigger selection aligned.
pub(super) const SEND_ROUTES: [&str; 6] = [
    "/rpc/send_message",
    "/rpc/send_message_with_mentions",
    "/rpc/send_chat_reply",
    "/rpc/send_course_chat_message",
    "/rpc/send_course_chat_attachment",
    "/rpc/import_chat_message_drafts",
];
const MENTION_ROUTES: [&str; 3] = [
    "/rpc/send_message_with_mentions",
    "/rpc/send_chat_reply",
    "/rpc/edit_message_with_mentions",
];
const CIPHERTEXT: &str = "^chat-v[1-9][0-9]*:[0-9a-f]+:[0-9a-f]{64}$";

mod content {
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
                Expr::col(("p", "organisation_id")).is_null().or(Expr::col((
                    "p",
                    "organisation_id",
                ))
                .equals(("s", "organisation_id"))),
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
}
mod edit {
    use crate::commands::{Commands, filtered_member, member, uid};
    use sea_query::{Expr, ExprTrait, Query, extension::postgres::PgBinOper};

    fn room_tuple<const N: usize>(
        outer: [&'static str; N],
        inner: [&'static str; N],
        routes: &[&'static str],
    ) -> Expr {
        Expr::tuple(outer.map(Expr::col)).in_subquery(
            Query::select()
                .columns(inner)
                .from(("private", "chat_write_room_scope"))
                .and_where(Expr::col("path").is_in(routes.iter().copied()))
                .take(),
        )
    }

    fn deletion() -> Expr {
        let own = Expr::col(("messages", "sender_id")).equals(("s", "actor_id"));
        let moderate = Expr::col(("s", "kind")).ne("dm").and(
            Expr::col(("s", "owner_id"))
                .equals(("s", "actor_id"))
                .or(Expr::col(("s", "moderator"))),
        );
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "chat_write_room_scope"), "s")
                .and_where(Expr::col(("s", "path")).eq("/rpc/delete_message"))
                .and_where(Expr::col(("messages", "id")).equals(("s", "message_id")))
                .and_where(Expr::col(("messages", "room_id")).equals(("s", "room_id")))
                .and_where(own.or(moderate))
                .take(),
        )
    }

    fn revision(action: &'static str, relation: &'static str) -> Expr {
        Expr::col("action").eq(action).and(filtered_member(
            "message_id",
            relation,
            "id",
            Expr::col("deleted_at").is_null(),
        ))
    }

    pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        let has_scope = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "chat_write_room_scope"))
                .take(),
        );
        c.install_built(
        "chat_write_",
        has_scope,
        &[
            (
                "edit_row",
                "id,room_id,sender_id,body,edited_at,content_version,document_id,deleted_at,created_at",
                "public.messages",
                room_tuple(
                    ["id", "room_id", "sender_id"],
                    ["message_id", "room_id", "actor_id"],
                    &["/rpc/edit_message", "/rpc/edit_message_with_mentions"],
                ),
                "select,update(body,edited_at,content_version)",
            ),
            (
                "delete_row",
                "id,room_id,body,document_id,deleted_at,content_version",
                "public.messages",
                deletion(),
                "select,update(body,document_id,deleted_at,content_version)",
            ),
            (
                "deleted_reactions",
                "message_id,removed_at",
                "public.message_reactions",
                filtered_member("message_id", "chat_write_delete_row", "id", Expr::col("deleted_at").is_not_null()),
                "select,update(removed_at)",
            ),
            (
                "revisions",
                "id,message_id,actor_id,action,previous_body",
                "public.chat_message_revisions",
                Expr::col("actor_id")
                    .eq(uid())
                    .and(Expr::col("previous_body").binary(PgBinOper::Regex, super::CIPHERTEXT))
                    .and(revision("edited", "chat_write_edit_row").or(revision("deleted", "chat_write_delete_row"))),
                "insert",
            ),
            (
                "notices",
                "user_id,kind,resource_id,read_at,created_at,id",
                "public.notifications",
                Expr::col("kind").eq("chat_message")
                    .and(member("resource_id", "chat_write_authored_message", "id"))
                    .and(filtered_member("user_id", "chat_write_notification_targets", "user_id", Expr::col("muted").not().or(Expr::col("explicit_mention")))),
                "select,insert(user_id,kind,resource_id),update(read_at,created_at)",
            ),
            (
                "mention_versions",
                "message_id,version,user_id",
                "private.chat_mention_versions",
                member("message_id", "chat_write_authored_message", "id")
                    .and(filtered_member("user_id", "chat_write_qualifying_members", "user_id", Expr::col("targeted").and(Expr::col("mentionable")))),
                "select,insert",
            ),
            (
                "mention_receipt",
                "actor_id,request_id,payload,result",
                "private.chat_mention_requests",
                room_tuple(
                    ["actor_id", "request_id"],
                    ["actor_id", "request_id"],
                    &super::MENTION_ROUTES,
                ),
                "select,insert(actor_id,request_id,payload,result)",
            ),
            (
                "reply_receipt",
                "actor_id,request_id,payload,reply_id",
                "private.chat_reply_requests",
                Expr::tuple([Expr::col("actor_id"), Expr::col("request_id")]).in_subquery(
                    Query::select()
                        .columns(["actor_id", "request_id"])
                        .from(("private", "chat_write_room_scope"))
                        .and_where(Expr::col("path").eq("/rpc/send_chat_reply"))
                        .take(),
                ),
                "select,insert(actor_id,request_id,payload,reply_id)",
            ),
            (
                "reply_links",
                "message_id,reply_to_id",
                "private.chat_message_replies",
                member("message_id", "chat_write_authored_message", "id")
                    .and(member("reply_to_id", "chat_write_lock_parent", "id")),
                "insert",
            ),
        ],
    )
    }
}
mod members {
    //! Fixed recipient projections for chat writes.
    use sea_query::{
        Expr, ExprTrait, JoinType, Query, SelectStatement, extension::postgres::PgFunc,
    };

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
}
mod scope {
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
}
mod send {
    use crate::commands::{Commands, uid};
    use sea_query::{Expr, ExprTrait, Query, extension::postgres::PgBinOper};

    pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        let room_scope = || {
            Query::select()
                .column("room_id")
                .from(("private", "chat_write_room_scope"))
                .take()
        };
        let targeted = || {
            Query::select()
                .column("user_id")
                .from(("private", "chat_write_qualifying_members"))
                .and_where(Expr::col("targeted"))
                .take()
        };
        let lock_permission = Query::select()
            .expr(Expr::val(1))
            .from(("private", "chat_write_room_scope"))
            .take();
        let reply_parent = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "chat_write_room_scope"), "s")
            .and_where(Expr::col(("s", "path")).eq("/rpc/send_chat_reply"))
            .and_where(Expr::col(("messages", "id")).equals(("s", "parent_id")))
            .and_where(Expr::col(("messages", "room_id")).equals(("s", "room_id")))
            .and_where(
                Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "chat_hidden_messages"), "h")
                        .and_where(Expr::col(("h", "user_id")).equals(("s", "actor_id")))
                        .and_where(Expr::col(("h", "message_id")).equals(("messages", "id")))
                        .take(),
                )
                .not(),
            )
            .take();
        c.install_built(
            "chat_write_lock_",
            Expr::exists(lock_permission),
            &[
                (
                    "profiles",
                    "id",
                    "public.profiles",
                    Expr::col("id")
                        .eq(uid())
                        .or(Expr::col("id").in_subquery(targeted())),
                    "select,update(id)",
                ),
                (
                    "roles",
                    "user_id,role",
                    "public.user_roles",
                    Expr::col("user_id")
                        .eq(uid())
                        .or(Expr::col("user_id").in_subquery(targeted())),
                    "select,update(role)",
                ),
                (
                    "room",
                    "id",
                    "public.chat_rooms",
                    Expr::col("id").in_subquery(room_scope()),
                    "select,update(id)",
                ),
                (
                    "members",
                    "room_id,user_id,removed_at",
                    "public.chat_members",
                    Expr::col("room_id").in_subquery(room_scope()).and(
                        Expr::col("user_id")
                            .eq(uid())
                            .or(Expr::col("user_id").in_subquery(targeted())),
                    ),
                    "select,update(user_id)",
                ),
                (
                    "parent",
                    "id",
                    "public.messages",
                    Expr::col("deleted_at")
                        .is_null()
                        .and(Expr::exists(reply_parent)),
                    "select,update(id)",
                ),
            ],
        )?;

        let scope_permission = Query::select()
            .expr(Expr::val(1))
            .from(("private", "chat_write_room_scope"))
            .and_where(Expr::col("path").is_in(super::SEND_ROUTES))
            .take();
        let message_tuple = Expr::tuple([
            Expr::col("id"),
            Expr::col("room_id"),
            Expr::col("sender_id"),
            Expr::col("client_id"),
        ]);
        let scope_rows = Query::select()
            .columns(["message_id", "room_id", "actor_id", "request_id"])
            .from(("private", "chat_write_room_scope"))
            .take();
        let attached = Query::select()
            .column("id")
            .from(("private", "chat_write_attached_document"))
            .take();
        let body = Expr::col("body").binary(PgBinOper::Regex, super::CIPHERTEXT);
        let request_hash = Expr::col("request_hash")
            .binary(PgBinOper::Regex, "^chat-hmac-v[1-9][0-9]*:[0-9a-f]{64}$");
        c.install_built(
            "chat_write_",
            Expr::exists(scope_permission),
            &[(
                "send_row",
                "id,room_id,sender_id,client_id,request_hash,body,document_id",
                "public.messages",
                message_tuple
                    .in_subquery(scope_rows)
                    .and(body)
                    .and(request_hash)
                    .and(
                        Expr::col("document_id")
                            .is_null()
                            .or(Expr::col("document_id").in_subquery(attached)),
                    ),
                "insert",
            )],
        )?;
        Ok(())
    }
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("chat_write_room_scope", scope::chat_write_room_scope()),
    built_view!(
        "chat_write_qualifying_members",
        members::chat_write_qualifying_members()
    ),
    built_view!(
        "chat_write_mention_facts",
        members::chat_write_mention_facts()
    ),
    built_view!(
        "chat_write_notification_targets",
        members::chat_write_notification_targets()
    ),
    built_view!(
        "chat_write_message_receipt",
        members::chat_write_message_receipt()
    ),
    built_view!(
        "chat_write_authored_message",
        members::chat_write_authored_message()
    ),
    built_view!("chat_write_send_times", content::chat_write_send_times()),
    built_view!("chat_write_edit_times", content::chat_write_edit_times()),
    built_view!(
        "chat_write_attached_document",
        content::chat_write_attached_document()
    ),
];

pub(super) fn commands(c: &mut Commands<'_, impl io::Write>) -> io::Result<()> {
    send::commands(c)?;
    edit::commands(c)
}

// Only the already encrypted Rust writes bypass these hooks. Content history,
// moderation, deletion fences and older writer connections keep their triggers.
pub(super) fn hooks(out: &mut impl Write, login: &str) -> io::Result<()> {
    use crate::commands::{distinct, path, setting};
    use sea_query::{Expr, ExprTrait, Func};

    // Missing route or version pins must always use the stock encryption hook.
    let guard = Expr::custom_keyword("SESSION_USER")
        .ne(Expr::val(login.to_owned()).cast_as("name"))
        .or(distinct(
            setting("luminovia.chat_write"),
            Expr::val("rust-v1"),
        ))
        .or(
            Expr::from(Func::coalesce([path(), Expr::val("")])).is_not_in([
                "/rpc/send_message",
                "/rpc/edit_message",
                "/rpc/send_message_with_mentions",
                "/rpc/send_chat_reply",
                "/rpc/edit_message_with_mentions",
                "/rpc/delete_message",
                "/rpc/send_course_chat_message",
                "/rpc/send_course_chat_attachment",
                "/rpc/import_chat_message_drafts",
            ]),
        );
    for (table, event, name, func) in [
        (
            "public.messages",
            "BEFORE INSERT OR UPDATE OF body, room_id, deleted_at",
            "protect_chat_message_body",
            "protect_chat_message_body",
        ),
        (
            "public.chat_message_revisions",
            "BEFORE INSERT OR UPDATE OF previous_body, message_id",
            "protect_chat_revision_body",
            "protect_chat_revision_body",
        ),
    ] {
        crate::chat_trigger::ChatTrigger {
            table,
            name,
            event,
            func,
            marker: "Luminovia Rust chat ciphertext v1",
        }
        .install(out, login, &guard)?;
    }
    Ok(())
}

#[test]
fn ciphertext_hooks_cover_all_native_sends_and_fail_closed_when_unmarked() {
    let mut buffer = Vec::new();
    hooks(&mut buffer, "fixture_writer").unwrap();
    let ddl = String::from_utf8(buffer).unwrap();
    let conditions = ddl
        .lines()
        .filter(|line| line.starts_with(" when ("))
        .collect::<Vec<_>>();
    assert_eq!(conditions.len(), 2);
    for condition in conditions {
        for route in SEND_ROUTES {
            assert!(condition.contains(route), "{route}");
        }
        assert!(condition.contains("IS DISTINCT FROM 'rust-v1'"));
        assert!(condition.contains("SESSION_USER"));
        assert!(condition.contains("COALESCE("));
    }
}
