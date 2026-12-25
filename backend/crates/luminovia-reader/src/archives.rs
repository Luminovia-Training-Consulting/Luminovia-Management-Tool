//! Personal, room-bound archives. Visibility always requires the original
//! message to remain accessible, including current retention and hiding.
use super::{Projection, commands::Commands};

fn room_id() -> sea_query::Expr {
    let source = sea_query::Query::select()
        .column("id")
        .from(("private", "archives_room"))
        .take();
    sea_query::Expr::SubQuery(None, Box::new(source.into()))
}

mod live {
    //! Live archive rows are constrained by the reviewed room and per-message fences.
    use crate::commands::setting;
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

    pub(super) fn archives_live() -> SelectStatement {
        let path = Expr::col(("a", "path")).is_in([
            "/rpc/export_chat_history",
            "/rpc/export_chat_archive",
            "/rpc/import_chat_archive",
        ]);
        let fence = |kind, field| {
            Expr::col(("op", "kind"))
                .eq(kind)
                .and(Expr::col(("op", "target_id")).equals(("m", field)))
        };
        let deletion = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "deletion_operations"), "op")
                .and_where(
                    fence("message", "id").or(Expr::col(("op", "status")).ne("completed").and(
                        fence("account", "sender_id")
                            .or(fence("chat_room", "room_id"))
                            .or(fence("document", "document_id")),
                    )),
                )
                .take(),
        );
        let cutoff = |key| Expr::from(Func::cust("NULLIF").arg(setting(key)).arg(""));
        // A caller-supplied cutoff cannot exceed the database's retention ceiling.
        let ceiling = Expr::from(Func::cust("pg_catalog.now")).sub(
            Func::cust("pg_catalog.make_interval")
                .arg(0)
                .arg(0)
                .arg(0)
                .arg(0)
                .arg(Expr::col(("a", "hours")).cast_as("int")),
        );
        Query::select()
            .column(("m", "id"))
            .expr_as(Expr::case(path, Expr::col(("m", "body"))), "body")
            .columns([
                ("m", "created_at"),
                ("m", "edited_at"),
                ("m", "document_id"),
                ("p", "display_name"),
            ])
            .expr_as(deletion.not(), "unfenced")
            .from_as(("private", "archives_room"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("public", "messages"),
                "m",
                Expr::col(("m", "room_id")).equals(("a", "id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id")).equals(("m", "sender_id")),
            )
            .and_where(Expr::col(("m", "deleted_at")).is_null())
            .and_where(
                Expr::col(("a", "hours")).eq(cutoff("luminovia.archive_hours").cast_as("int")),
            )
            .and_where(
                Expr::col(("m", "created_at"))
                    .gt(cutoff("luminovia.archive_since").cast_as("timestamptz")),
            )
            .and_where(
                Expr::col(("a", "hours"))
                    .lte(0)
                    .or(Expr::col(("m", "created_at")).gt(ceiling)),
            )
            .and_where(
                Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "chat_hidden_messages"), "h")
                        .and_where(Expr::col(("h", "message_id")).equals(("m", "id")))
                        .and_where(Expr::col(("h", "user_id")).equals(("a", "actor")))
                        .take(),
                )
                .not(),
            )
            .and_where(Expr::col(("a", "path")).is_in([
                "/rpc/export_chat_history",
                "/rpc/export_chat_archive",
                "/rpc/import_chat_archive",
                "/rpc/read_chat_archive",
                "/rpc/list_chat_archives",
            ]))
            .take()
    }
}
mod messages {
    use super::super::commands::path;
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn archives_attachments() -> SelectStatement {
        Query::select()
            .columns([
                ("m", "id"),
                ("v", "original_name"),
                ("v", "mime_type"),
                ("v", "size_bytes"),
            ])
            .from_as(("private", "archives_live"), "m")
            .join_as(
                JoinType::InnerJoin,
                ("private", "filing_visible"),
                "d",
                Expr::col(("d", "id"))
                    .equals(("m", "document_id"))
                    .and(Expr::col(("d", "scope")).eq("room"))
                    .and(Expr::col(("d", "room_id")).eq(super::room_id())),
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
            .and_where(Expr::col(("d", "status")).eq("clean"))
            .and_where(path().is_in(["/rpc/export_chat_archive", "/rpc/read_chat_archive"]))
            .take()
    }
    pub(super) fn archives_reactions() -> SelectStatement {
        Query::select()
            .columns([("r", "message_id"), ("r", "emoji")])
            .from_as(("private", "archives_live"), "m")
            .join_as(
                JoinType::InnerJoin,
                ("public", "message_reactions"),
                "r",
                Expr::col(("r", "message_id"))
                    .equals(("m", "id"))
                    .and(Expr::col(("r", "removed_at")).is_null()),
            )
            .and_where(path().eq("/rpc/export_chat_archive"))
            .take()
    }
    pub(super) fn archives_replies() -> SelectStatement {
        Query::select()
            .columns([("x", "message_id"), ("x", "reply_to_id")])
            .from_as(("private", "archives_live"), "m")
            .join_as(
                JoinType::InnerJoin,
                ("private", "chat_message_replies"),
                "x",
                Expr::col(("x", "message_id")).equals(("m", "id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "archives_live"),
                "p",
                Expr::col(("p", "id")).equals(("x", "reply_to_id")),
            )
            .and_where(path().eq("/rpc/export_chat_archive"))
            .take()
    }
}
mod records {
    use crate::commands::path;
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn archives_owned() -> SelectStatement {
        Query::select()
            .columns([
                ("s", "id"),
                ("s", "source"),
                ("s", "source_exported_at"),
                ("s", "imported_at"),
                ("s", "fingerprint"),
                ("s", "request_id"),
            ])
            .from_as(("private", "archives_room"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("private", "chat_archives"),
                "s",
                Expr::col(("s", "owner_id"))
                    .equals(("a", "actor"))
                    .and(Expr::col(("s", "room_id")).equals(("a", "id"))),
            )
            .and_where(Expr::col(("a", "path")).is_in([
                "/rpc/import_chat_archive",
                "/rpc/read_chat_archive",
                "/rpc/list_chat_archives",
            ]))
            .take()
    }

    pub(super) fn archives_quota() -> SelectStatement {
        Query::select()
            .column(("s", "byte_count"))
            .expr_as(Expr::col(("s", "room_id")).equals(("a", "id")), "same_room")
            .column(("s", "request_id"))
            .from_as(("private", "archives_room"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("private", "chat_archives"),
                "s",
                Expr::col(("s", "owner_id")).equals(("a", "actor")),
            )
            .and_where(Expr::col(("a", "path")).eq("/rpc/import_chat_archive"))
            .take()
    }

    pub(super) fn archives_entries() -> SelectStatement {
        let readable = path().eq("/rpc/read_chat_archive");
        Query::select()
            .columns([("e", "archive_id"), ("e", "message_id"), ("e", "position")])
            .expr_as(
                Expr::case(readable, Expr::col(("e", "ciphertext"))),
                "ciphertext",
            )
            .from_as(("private", "archives_owned"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("private", "chat_archive_messages"),
                "e",
                Expr::col(("e", "archive_id")).equals(("s", "id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "archives_live"),
                "m",
                Expr::col(("m", "id")).equals(("e", "message_id")),
            )
            .take()
    }

    pub(super) fn archives_versions() -> SelectStatement {
        Query::select()
            .column("version")
            .from(("private", "chat_encryption_keys"))
            .and_where(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from(("private", "archives_room"))
                    .and_where(Expr::col("path").eq("/rpc/import_chat_archive"))
                    .take(),
            ))
            .take()
    }

    pub(super) fn archives_draft_receipts() -> SelectStatement {
        Query::select()
            .columns([("d", "request_id"), ("d", "request_fingerprint")])
            .from_as(("private", "archives_room"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("private", "chat_message_draft_imports"),
                "d",
                Expr::col(("d", "actor_id")).equals(("a", "actor")),
            )
            .and_where(Expr::col(("a", "path")).eq("/rpc/import_chat_message_drafts"))
            .take()
    }

    pub(super) fn archives_client_ids() -> SelectStatement {
        Query::select()
            .column(("m", "client_id"))
            .from_as(("private", "archives_room"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("public", "messages"),
                "m",
                Expr::col(("m", "sender_id")).equals(("a", "actor")),
            )
            .and_where(Expr::col(("a", "path")).eq("/rpc/import_chat_message_drafts"))
            .and_where(Expr::col(("m", "client_id")).is_not_null())
            .take()
    }
}
mod room {
    //! Room identity and authorization envelope for personal chat archives.
    use crate::commands::{path, setting_uuid};
    use sea_query::{Expr, ExprTrait, Func, JoinType, Order, Query, SelectStatement};

    fn exists(select: SelectStatement) -> Expr {
        Expr::exists(select)
    }

    fn role_any(roles: [&'static str; 4]) -> Expr {
        exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "reader_roles"))
                .and_where(Expr::col("role").is_in(roles))
                .take(),
        )
    }

    pub(super) fn archives_room() -> SelectStatement {
        let task_room = exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "reader_task_rooms"), "x")
                .and_where(Expr::col(("x", "id")).equals(("r", "id")))
                .take(),
        );
        let peer = exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "reader_chat_peers"), "p")
                .and_where(Expr::col(("p", "room_id")).equals(("r", "id")))
                .and_where(Expr::col(("p", "user_id")).equals(("a", "id")))
                .take(),
        );
        let allowed_role = role_any(["owner", "admin", "management", "client"]);
        let protection = exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("public", "course_runs"), "run")
                .join_as(
                    JoinType::InnerJoin,
                    ("private", "course_chat_protection_settings"),
                    "s",
                    Expr::col(("s", "organisation_id")).is_null().or(Expr::col((
                        "s",
                        "organisation_id",
                    ))
                    .equals(("run", "organisation_id"))),
                )
                .and_where(Expr::col(("run", "id")).equals(("r", "course_run_id")))
                .and_where(Expr::col(("s", "enabled")))
                .take(),
        );
        let peer_name = Query::select()
            .column(("m", "display_name"))
            .from_as(("private", "messaging_members"), "m")
            .and_where(Expr::col(("r", "kind")).eq("dm"))
            .and_where(Expr::col(("m", "room_id")).equals(("r", "id")))
            .and_where(Expr::col(("m", "own")).not())
            .and_where(exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "messaging_contacts"), "p")
                    .and_where(Expr::col(("p", "id")).equals(("m", "user_id")))
                    .take(),
            ))
            .order_by(("m", "joined_at"), Order::Asc)
            .order_by(("m", "user_id"), Order::Asc)
            .limit(1)
            .take();
        let job_title = Expr::case(
            Expr::col(("r", "kind")).ne("dm").and(
                Func::cust("NULLIF")
                    .arg(Expr::col(("r", "title")))
                    .arg("")
                    .is_null(),
            ),
            Expr::col(("j", "title")),
        );

        Query::select()
            .column(("r", "id"))
            .column(("r", "kind"))
            .expr_as(Expr::col(("a", "id")), "actor")
            .column(("i", "installation_id"))
            .expr_as(path(), "path")
            .expr_as(
                Func::cust("coalesce")
                    .arg(Expr::col(("r", "retention_hours")))
                    .arg(Expr::col(("d", "hours"))),
                "hours",
            )
            .expr_as(
                Expr::case(
                    Expr::col(("r", "kind")).ne("dm"),
                    Expr::col(("r", "title")).cast_as("text"),
                ),
                "title",
            )
            .expr_as(
                Expr::SubQuery(None, Box::new(peer_name.into())),
                "peer_title",
            )
            .expr_as(job_title, "job_title")
            .from_as(("private", "reader_identity"), "a")
            .join_as(
                JoinType::CrossJoin,
                ("private", "installation_identity"),
                "i",
                Expr::val(true),
            )
            .join_as(
                JoinType::CrossJoin,
                ("private", "chat_retention_default"),
                "d",
                Expr::val(true),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "chat_rooms"),
                "r",
                Expr::col(("r", "id")).eq(setting_uuid("luminovia.archive_room")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id")).equals(("r", "job_id")),
            )
            .and_where(Expr::col(("i", "singleton")))
            .and_where(Expr::col(("i", "edition")).eq("internal"))
            .and_where(
                path()
                    .is_in([
                        "/rpc/export_chat_history",
                        "/rpc/export_chat_archive",
                        "/rpc/import_chat_archive",
                        "/rpc/list_chat_archives",
                        "/rpc/read_chat_archive",
                        "/rpc/delete_chat_archive",
                    ])
                    .or(path()
                        .eq("/rpc/import_chat_message_drafts")
                        .and(Expr::col(("a", "operational")).and(allowed_role))),
            )
            .and_where(
                Expr::col(("a", "operational"))
                    .and(task_room)
                    .or(Expr::col(("a", "participant"))
                        .and(Expr::col(("r", "kind")).eq("participant_course"))
                        .and(peer)),
            )
            .and_where(
                Expr::col(("r", "kind"))
                    .ne("participant_course")
                    .or(protection.not()),
            )
            .take()
    }
}
mod write {
    use super::room_id;
    use crate::commands::{Commands, filtered_member, member, path, uid};
    use sea_query::{Expr, ExprTrait, Query, SelectStatement};

    pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        c.install_built(
            "archives_lock_",
            Expr::exists(
                room_scope()
                    .and_where(Expr::col("path").is_in([
                        "/rpc/import_chat_archive",
                        "/rpc/import_chat_message_drafts",
                    ]))
                    .take(),
            ),
            &[
                (
                    "actor",
                    "id",
                    "public.profiles",
                    Expr::col("id").eq(uid()).and(Expr::col("active")),
                    "select,update(id)",
                ),
                (
                    "role",
                    "user_id,role",
                    "public.user_roles",
                    Expr::col("user_id").eq(uid()),
                    "select,update(user_id)",
                ),
                (
                    "room",
                    "id",
                    "public.chat_rooms",
                    Expr::col("id").eq(room_id()),
                    "select,update(id)",
                ),
                (
                    "member",
                    "room_id,user_id",
                    "public.chat_members",
                    Expr::col("room_id")
                        .eq(room_id())
                        .and(Expr::col("user_id").eq(uid()))
                        .and(Expr::col("removed_at").is_null()),
                    "select,update(user_id)",
                ),
                (
                    "message",
                    "id",
                    "public.messages",
                    filtered_member("id", "archives_live", "id", Expr::col("unfenced")),
                    "select,update(id)",
                ),
            ],
        )?;
        c.install_built("archives_write_", archive_route("/rpc/import_chat_archive"), &[
        ("archive", "id,owner_id,room_id,request_id,fingerprint,byte_count,source,source_exported_at", "private.chat_archives", Expr::col("owner_id").eq(uid()).and(Expr::col("room_id").eq(room_id())), "select,insert(owner_id,room_id,request_id,fingerprint,byte_count,source,source_exported_at)"),
        ("entry", "archive_id,position,message_id,ciphertext", "private.chat_archive_messages", member("archive_id", "archives_owned", "id").and(filtered_member("message_id", "archives_live", "id", Expr::col("unfenced"))), "insert"),
    ])?;
        c.install_built(
            "archives_write_",
            archive_route("/rpc/import_chat_message_drafts"),
            &[(
                "draft",
                "actor_id,request_id,first_message_id,request_fingerprint",
                "private.chat_message_draft_imports",
                Expr::col("actor_id").eq(uid()),
                "insert",
            )],
        )?;
        c.install_built(
            "archives_write_",
            archive_route("/rpc/delete_chat_archive"),
            &[(
                "remove",
                "id",
                "private.chat_archives",
                Expr::col("owner_id")
                    .eq(uid())
                    .and(Expr::col("room_id").eq(room_id())),
                "select,delete",
            )],
        )?;
        c.install_built(
            "archives_write_",
            Expr::exists(room_scope()),
            &[(
                "audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                Expr::col("actor_id").eq(uid()).and(
                    path()
                        .eq("/rpc/import_chat_archive")
                        .and(Expr::col("action").eq("chat.archive.imported"))
                        .or(path()
                            .eq("/rpc/delete_chat_archive")
                            .and(Expr::col("action").eq("chat.archive.removed"))),
                ),
                "insert",
            )],
        )?;
        Ok(())
    }

    fn room_scope() -> SelectStatement {
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "archives_room"))
            .take()
    }

    fn archive_route(route: &'static str) -> Expr {
        Expr::exists(room_scope().and_where(Expr::col("path").eq(route)).take())
    }
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("archives_room", room::archives_room()),
    built_view!("archives_live", live::archives_live()),
    built_view!("archives_attachments", messages::archives_attachments()),
    built_view!("archives_reactions", messages::archives_reactions()),
    built_view!("archives_replies", messages::archives_replies()),
    built_view!("archives_owned", records::archives_owned()),
    built_view!("archives_quota", records::archives_quota()),
    built_view!("archives_entries", records::archives_entries()),
    built_view!("archives_versions", records::archives_versions()),
    built_view!(
        "archives_draft_receipts",
        records::archives_draft_receipts()
    ),
    built_view!("archives_client_ids", records::archives_client_ids()),
];
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    write::commands(c)
}
