//! Every ciphertext is tied to a visible message and its real room. A
//! hidden or deleted reply parent contributes no identifier or body.
use super::{Projection, commands::Commands};

mod activity {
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
}
mod extras {
    //! Mention, reply parent, and pinned topic message projections.
    use crate::commands::path;
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn history_mentions() -> SelectStatement {
        Query::select()
            .columns([("m", "id"), ("v", "user_id"), ("p", "display_name")])
            .from_as(("private", "history_messages"), "m")
            .join_as(
                JoinType::InnerJoin,
                ("private", "chat_mention_versions"),
                "v",
                Expr::col(("v", "message_id"))
                    .equals(("m", "id"))
                    .and(Expr::col(("v", "version")).equals(("m", "content_version"))),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "messaging_members"),
                "p",
                Expr::col(("p", "room_id"))
                    .equals(("m", "room_id"))
                    .and(Expr::col(("p", "user_id")).equals(("v", "user_id")))
                    .and(Expr::col(("p", "active"))),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "history_room"),
                "r",
                Expr::col(("r", "id")).equals(("m", "room_id")),
            )
            .and_where(Expr::col(("m", "deleted_at")).is_null())
            .and_where(
                Expr::col(("r", "kind"))
                    .is_not_in(["general", "topic", "lecturer_course"])
                    .or(Expr::col(("p", "general_staff")))
                    .or(Expr::col(("r", "kind"))
                        .is_in(["topic", "lecturer_course"])
                        .and(Expr::col(("p", "management")))),
            )
            .take()
    }
    pub(super) fn history_parents() -> SelectStatement {
        Query::select()
            .expr_as(Expr::col(("child", "id")), "child_id")
            .columns([
                ("parent", "id"),
                ("parent", "room_id"),
                ("parent", "sender_name"),
                ("parent", "ciphertext"),
            ])
            .from_as(("private", "history_messages"), "child")
            .join_as(
                JoinType::InnerJoin,
                ("private", "chat_message_replies"),
                "e",
                Expr::col(("e", "message_id")).equals(("child", "id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "history_messages"),
                "parent",
                Expr::col(("parent", "id"))
                    .equals(("e", "reply_to_id"))
                    .and(
                        Expr::col(("parent", "room_id"))
                            .equals(("child", "room_id"))
                            .and(Expr::col(("parent", "deleted_at")).is_null()),
                    ),
            )
            .and_where(Expr::col(("child", "deleted_at")).is_null())
            .and_where(path().is_in([
                "/rpc/chat_reply_previews",
                "/rpc/chat_history_context",
                "/rpc/chat_history_page",
            ]))
            .take()
    }
    pub(super) fn history_topic_pins() -> SelectStatement {
        Query::select()
            .columns([
                ("m", "id"),
                ("m", "room_id"),
                ("m", "sender_name"),
                ("m", "ciphertext"),
                ("m", "created_at"),
                ("p", "pinned_at"),
            ])
            .from_as(("private", "history_room"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("private", "history_messages"),
                "m",
                Expr::col(("m", "room_id")).equals(("r", "id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "chat_topic_message_pins"),
                "p",
                Expr::col(("p", "message_id")).equals(("m", "id")),
            )
            .and_where(Expr::col(("r", "kind")).eq("topic"))
            .and_where(Expr::col(("m", "deleted_at")).is_null())
            .and_where(path().eq("/rpc/chat_topic_pinned_messages"))
            .take()
    }
}
mod messages {
    //! Room-scoped message and reaction facts used by chat history.
    use crate::commands::{path, setting_uuid, uid};
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

    fn hidden(message: Expr) -> Expr {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "chat_hidden_messages"), "h")
                .and_where(Expr::col(("h", "user_id")).eq(uid()))
                .and_where(Expr::col(("h", "message_id")).eq(message))
                .take(),
        )
    }

    pub(super) fn history_room() -> SelectStatement {
        let moderator = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "reader_grants"))
                .and_where(Expr::col("permission").eq("chat.moderate"))
                .take(),
        );
        Query::select()
            .column(("r", "id"))
            .column(("r", "kind"))
            .expr_as(
                Func::cust("coalesce")
                    .arg(Expr::col(("r", "owner_id")).eq(uid()))
                    .arg(false),
                "owned",
            )
            .expr_as(moderator, "moderator")
            .from_as(("private", "reader_chat_scope"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("public", "chat_rooms"),
                "r",
                Expr::col(("r", "id")).equals(("s", "id")),
            )
            .and_where(Expr::col(("s", "id")).eq(setting_uuid("luminovia.history_room")))
            .and_where(path().is_in([
                "/rpc/chat_history_context",
                "/rpc/chat_history_page",
                "/rpc/chat_messages",
                "/rpc/chat_messages_with_mentions",
                "/rpc/chat_reply_previews",
                "/rpc/chat_topic_pinned_messages",
            ]))
            .take()
    }

    pub(super) fn history_messages() -> SelectStatement {
        Query::select()
            .column(("m", "id"))
            .column(("m", "room_id"))
            .column(("m", "sender_id"))
            .expr_as(Expr::col(("p", "display_name")), "sender_name")
            .expr_as(
                Expr::case(
                    Expr::col(("m", "deleted_at")).is_null(),
                    Expr::col(("m", "body")),
                ),
                "ciphertext",
            )
            .columns([
                ("m", "document_id"),
                ("m", "created_at"),
                ("m", "edited_at"),
                ("m", "deleted_at"),
                ("m", "content_version"),
            ])
            .from_as(("private", "history_room"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("public", "messages"),
                "m",
                Expr::col(("m", "room_id")).equals(("r", "id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id")).equals(("m", "sender_id")),
            )
            .and_where(hidden(Expr::col(("m", "id"))).not())
            .take()
    }

    pub(super) fn history_reaction_facts() -> SelectStatement {
        Query::select()
            .column(("m", "id"))
            .column(("x", "emoji"))
            .expr_as(Expr::col(("x", "user_id")).eq(uid()), "mine")
            .from_as(("private", "history_messages"), "m")
            .join_as(
                JoinType::InnerJoin,
                ("public", "message_reactions"),
                "x",
                Expr::col(("x", "message_id"))
                    .equals(("m", "id"))
                    .and(Expr::col(("x", "removed_at")).is_null()),
            )
            .take()
    }
}
mod pins {
    use crate::commands::{path, setting_uuid, uid};
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn history_unread_facts() -> SelectStatement {
        let hidden = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "chat_hidden_messages"), "h")
            .and_where(Expr::col(("h", "user_id")).eq(uid()))
            .and_where(Expr::col(("h", "message_id")).equals(("x", "id")))
            .take();
        Query::select()
            .column(("x", "room_id"))
            .from_as(("private", "reader_chat_scope"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("public", "chat_members"),
                "me",
                Expr::col(("me", "room_id"))
                    .equals(("s", "id"))
                    .and(Expr::col(("me", "user_id")).eq(uid()))
                    .and(Expr::col(("me", "removed_at")).is_null()),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "messages"),
                "x",
                Expr::col(("x", "room_id"))
                    .equals(("s", "id"))
                    .and(Expr::col(("x", "sender_id")).ne(uid()))
                    .and(Expr::col(("x", "deleted_at")).is_null())
                    .and(
                        Expr::tuple([Expr::col(("x", "created_at")), Expr::col(("x", "id"))]).gt(
                            Expr::tuple([
                                Expr::col(("me", "last_read_at")),
                                Expr::col(("me", "last_read_message_id")),
                            ]),
                        ),
                    ),
            )
            .and_where(path().is_in(["/rpc/chat_rooms_with_manual_unread", "/rpc/chat_rooms_list"]))
            .and_where(Expr::exists(hidden).not())
            .take()
    }

    pub(super) fn history_pin_target() -> SelectStatement {
        let hidden = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "chat_hidden_messages"), "h")
            .and_where(Expr::col(("h", "user_id")).eq(uid()))
            .and_where(Expr::col(("h", "message_id")).equals(("m", "id")))
            .take();
        let moderator = Query::select()
            .expr(Expr::val(1))
            .from(("private", "reader_grants"))
            .and_where(Expr::col("permission").eq("chat.moderate"))
            .take();
        Query::select()
            .columns([("m", "id"), ("m", "room_id")])
            .from_as(("private", "reader_chat_scope"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("public", "chat_rooms"),
                "r",
                Expr::col(("r", "id"))
                    .equals(("s", "id"))
                    .and(Expr::col(("r", "kind")).eq("topic")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "messages"),
                "m",
                Expr::col(("m", "room_id"))
                    .equals(("r", "id"))
                    .and(Expr::col(("m", "id")).eq(setting_uuid("luminovia.history_pin"))),
            )
            .and_where(path().eq("/rpc/set_chat_topic_message_pin"))
            .and_where(Expr::col(("m", "deleted_at")).is_null())
            .and_where(
                Expr::col(("r", "owner_id"))
                    .eq(uid())
                    .or(Expr::exists(moderator)),
            )
            .and_where(Expr::exists(hidden).not())
            .take()
    }

    pub(super) fn history_pin_facts() -> SelectStatement {
        Query::select()
            .expr_as(Expr::val(true), "present")
            .from_as(("private", "history_pin_target"), "t")
            .join_as(
                JoinType::InnerJoin,
                ("public", "messages"),
                "m",
                Expr::col(("m", "room_id")).equals(("t", "room_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "chat_topic_message_pins"),
                "x",
                Expr::col(("x", "message_id")).equals(("m", "id")),
            )
            .take()
    }
}
mod write {
    use crate::commands::{Commands, path, uid};
    use sea_query::{Expr, ExprTrait, Query};

    fn target(column: &'static str) -> Expr {
        Expr::SubQuery(
            None,
            Box::new(
                Query::select()
                    .column(column)
                    .from(("private", "history_pin_target"))
                    .take()
                    .into(),
            ),
        )
    }

    pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        let allowed = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "history_pin_target"))
                .take(),
        );
        c.install_built(
            "history_write_",
            path().eq("/rpc/set_chat_topic_message_pin").and(allowed),
            &[
                (
                    "profile",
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
                    "room",
                    "id",
                    "public.chat_rooms",
                    Expr::col("id")
                        .eq(target("room_id"))
                        .and(Expr::col("kind").eq("topic")),
                    "select,update(id)",
                ),
                (
                    "member",
                    "room_id",
                    "public.chat_members",
                    Expr::col("room_id")
                        .eq(target("room_id"))
                        .and(Expr::col("user_id").eq(uid()))
                        .and(Expr::col("removed_at").is_null()),
                    "select,update(room_id)",
                ),
                (
                    "message",
                    "id,pin_generation",
                    "public.messages",
                    Expr::col("id")
                        .eq(target("id"))
                        .and(Expr::col("deleted_at").is_null()),
                    "select,update(pin_generation)",
                ),
                (
                    "pin",
                    "message_id",
                    "private.chat_topic_message_pins",
                    Expr::col("message_id").eq(target("id")),
                    "select,insert(message_id),delete",
                ),
                (
                    "audit",
                    "actor_id,action,resource_id,details",
                    "public.audit_events",
                    Expr::col("actor_id")
                        .eq(uid())
                        .and(
                            Expr::col("action")
                                .is_in(["chat.message_pinned", "chat.message_unpinned"]),
                        )
                        .and(Expr::col("resource_id").eq(target("id"))),
                    "insert",
                ),
            ],
        )
    }

    #[test]
    fn pin_writes_use_the_same_route_and_scalar_target() {
        let mut output = Vec::new();
        commands(&mut Commands::new(&mut output, Some("history_fixture"))).unwrap();
        let sql = String::from_utf8(output).unwrap();
        let views = sql
            .split("create or replace view private.history_write_")
            .skip(1);
        let mut count = 0;
        for view in views {
            let projection = view.split_once(';').unwrap().0;
            assert!(projection.contains(
            "pg_catalog.current_setting('request.path', TRUE) = '/rpc/set_chat_topic_message_pin'"
        ));
            count += 1;
        }
        assert_eq!(count, 7);
        for column in ["room_id", "id"] {
            let scalar = format!(r#"(SELECT "{column}" FROM "private"."history_pin_target")"#);
            assert!(sql.contains(&scalar), "missing pin target {column}");
        }
    }
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("history_room", messages::history_room()),
    built_view!("history_messages", messages::history_messages()),
    built_view!("history_reaction_facts", messages::history_reaction_facts()),
    built_view!("history_mentions", extras::history_mentions()),
    built_view!("history_parents", extras::history_parents()),
    built_view!("history_topic_pins", extras::history_topic_pins()),
    // A personal clear also hides the physical activity time from sorting.
    // The compact list needs a visibility lookup only after such a clear.
    built_view!("history_room_activity", activity::history_room_activity()),
    built_view!("history_unread_facts", pins::history_unread_facts()),
    built_view!("history_pin_target", pins::history_pin_target()),
    built_view!("history_pin_facts", pins::history_pin_facts()),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    write::commands(c)
}

// Invoke only after all serving instances have switched to the new views.
// Fail if any external dependency still needs an obsolete projection.
pub(super) fn retire_aggregates(out: &mut impl std::io::Write) -> std::io::Result<()> {
    writeln!(
        out,
        "drop view if exists private.history_reactions, private.history_rooms,
 private.history_pin_totals, private.chat_write_mention_count, private.chat_write_send_rate,
 private.chat_write_edit_rate, private.forum_summary, private.comment_actor_rate restrict;"
    )
}
