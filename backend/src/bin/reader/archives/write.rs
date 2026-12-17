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
