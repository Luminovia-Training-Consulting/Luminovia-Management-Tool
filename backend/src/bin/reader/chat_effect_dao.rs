//! Writer-only facts and mutations for the transaction that changed the message.
use crate::commands::{Commands, filtered_member, member, path, setting, setting_uuid, uid};
use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};
use std::io::{self, Write};

pub(super) fn effect() -> Expr {
    setting("luminovia.chat_effect")
}

pub(super) fn gate(marker: &'static str) -> Expr {
    Expr::custom_keyword("CURRENT_USER")
        .eq("authenticated")
        .and(setting("request.method").eq("POST"))
        .and(setting("luminovia.chat_effect_write").eq(marker))
}

// PostgreSQL gives changes inside savepoints a subtransaction ID.
// Only exclusive transaction locks owned by this backend qualify.
fn current_change() -> Expr {
    let locks = Query::select()
        .column("transactionid")
        .from(("pg_catalog", "pg_locks"))
        .and_where(Expr::col("locktype").eq("transactionid"))
        .and_where(Expr::col("mode").eq("ExclusiveLock"))
        .and_where(Expr::col("granted"))
        .and_where(Expr::col("pid").eq(Func::cust("pg_catalog.pg_backend_pid")))
        .take();
    let xmin = || Expr::col(("m", "xmin"));
    xmin()
        .eq(Expr::from(Func::cust("pg_catalog.pg_current_xact_id")).cast_as("xid"))
        .or(xmin().in_subquery(locks))
}

fn message() -> SelectStatement {
    let course = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "chat_rooms"), "r")
        .and_where(Expr::col(("r", "id")).equals(("m", "room_id")))
        .and_where(Expr::col(("r", "kind")).eq("participant_course"))
        .take();
    let allowed = Expr::case(
        effect().eq("send"),
        member("id", "chat_write_authored_message", "id").and(member(
            "id",
            "chat_write_message_receipt",
            "id",
        )),
    )
    .case(
        effect().eq("edit"),
        filtered_member(
            "id",
            "chat_write_edit_row",
            "id",
            Expr::col("deleted_at").is_null(),
        ),
    )
    .case(
        effect().eq("delete"),
        filtered_member(
            "id",
            "chat_write_delete_row",
            "id",
            Expr::col("deleted_at").is_not_null(),
        ),
    )
    .case(effect().eq("pin"), member("id", "history_pin_target", "id"))
    .finally(false);
    Query::select()
        .columns(["id", "room_id", "content_version"])
        .expr_as(Expr::exists(course), "course")
        .from_as(("public", "messages"), "m")
        .and_where(gate(""))
        .and_where(Expr::col(("m", "id")).eq(setting_uuid("luminovia.chat_effect_target")))
        .and_where(current_change())
        .and_where(allowed.into())
        .take()
}

fn hidden_entries() -> Expr {
    let selected = |route: &'static str, action: &'static str, column: &'static str| {
        path()
            .eq(route)
            .and(effect().eq(action))
            .and(Expr::col(("k", column)).eq(setting_uuid("luminovia.chat_effect_target")))
    };
    let keys = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "messaging_message_keys"), "k")
        .and_where(Expr::col(("k", "id")).equals(("e", "message_id")))
        .and_where(
            selected("/rpc/hide_chat_message", "hide", "id").or(selected(
                "/rpc/clear_personal_chat",
                "clear",
                "room_id",
            )),
        )
        .take();
    filtered_member(
        "archive_id",
        "chat_archives",
        "id",
        Expr::col("owner_id").eq(uid()),
    )
    .and(Expr::exists(keys))
}

pub(crate) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    c.install_writer_read("chat_effect_message", message())?;
    let history = Expr::tuple([Expr::col("message_id"), Expr::col("version")]).in_subquery(
        Query::select()
            .columns(["id", "content_version"])
            .from(("private", "chat_effect_message"))
            .take(),
    );
    let activity = effect()
        .is_in(["send", "edit", "delete"])
        .and(filtered_member(
            "room_id",
            "chat_effect_message",
            "room_id",
            Expr::col("course"),
        ));
    let deleted = effect()
        .eq("delete")
        .and(member("message_id", "chat_effect_message", "id"));
    c.install_built(
        "chat_effect_",
        gate(""),
        &[
            (
                "history",
                "message_id,version",
                "private.chat_content_versions",
                history,
                "insert(message_id,version)",
            ),
            (
                "activity",
                "room_id,revision",
                "public.course_chat_activity",
                activity,
                "select,insert(room_id),update(revision)",
            ),
            (
                "deleted_entries",
                "message_id",
                "private.chat_archive_messages",
                deleted.clone(),
                "delete",
            ),
            (
                "deleted_pins",
                "message_id",
                "private.chat_topic_message_pins",
                deleted,
                "delete",
            ),
        ],
    )?;
    c.install_built(
        "chat_effect_",
        gate("rust-v1"),
        &[(
            "hidden_entries",
            "message_id",
            "private.chat_archive_messages e",
            hidden_entries(),
            "select(message_id),delete",
        )],
    )
}
