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
    let request_hash =
        Expr::col("request_hash").binary(PgBinOper::Regex, "^chat-hmac-v[1-9][0-9]*:[0-9a-f]{64}$");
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
