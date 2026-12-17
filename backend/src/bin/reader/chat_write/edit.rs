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
