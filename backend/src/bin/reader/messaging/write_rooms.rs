use crate::commands::{Commands, member, path, setting, setting_uuid, uid};
use sea_query::extension::postgres::PgExpr;
use sea_query::{Expr, ExprTrait, Query};

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let peer = setting_uuid("luminovia.chat_peer");
    let pair_key = uid()
        .cast_as("text")
        .concatenate(":")
        .concatenate(Expr::col(("p", "id")).cast_as("text"));
    let reverse_pair = Expr::col(("p", "id"))
        .cast_as("text")
        .concatenate(":")
        .concatenate(uid().cast_as("text"));
    let dm_key = setting("luminovia.chat_pair");
    let dm = Expr::col("kind")
        .eq("dm")
        .and(Expr::col("dm_key").eq(dm_key))
        .and(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "messaging_contacts"), "p")
                .and_where(Expr::col(("p", "id")).eq(peer.clone()))
                .and_where(Expr::col(("chat_rooms", "dm_key")).is_in([pair_key, reverse_pair]))
                .take(),
        ));
    c.install_built(
        "messaging_write_",
        path().eq("/rpc/create_dm"),
        &[
            (
                "dm",
                "id,kind,dm_key",
                "public.chat_rooms",
                dm,
                "select,insert(kind,dm_key)",
            ),
            (
                "pair",
                "room_id,user_id",
                "public.chat_members",
                member("room_id", "messaging_write_dm", "id")
                    .and(Expr::col("user_id").is_in([uid(), peer])),
                "insert",
            ),
        ],
    )?;

    let roles = Query::select()
        .column("role")
        .from(("private", "reader_roles"))
        .and_where(Expr::col("role").is_in(["owner", "admin", "lecturer", "senior_lecturer"]))
        .take();
    c.install_built(
        "messaging_write_",
        path()
            .eq("/rpc/ensure_general_chat")
            .and(Expr::exists(roles)),
        &[
            (
                "general",
                "id,kind,title",
                "public.chat_rooms",
                Expr::col("kind").eq("general"),
                "select,insert(kind,title)",
            ),
            (
                "lounge",
                "room_id,user_id,removed_at",
                "public.chat_members",
                Expr::col("user_id").eq(uid()).and(member(
                    "room_id",
                    "messaging_write_general",
                    "id",
                )),
                "select,insert(room_id,user_id),update(removed_at)",
            ),
        ],
    )?;

    let scope = member("id", "reader_chat_scope", "id");
    let grant = Query::select()
        .expr(Expr::val(1))
        .from(("private", "reader_grants"))
        .and_where(Expr::col("permission").eq("courses.manage"))
        .take();
    c.install_built(
        "messaging_write_",
        path().eq("/rpc/update_chat_group_settings"),
        &[
            (
                "manager",
                "id",
                "public.profiles",
                Expr::col("id").eq(uid()).and(Expr::col("active")),
                "select,update(id)",
            ),
            (
                "settings",
                "id,title,description,settings_version",
                "public.chat_rooms",
                scope
                    .clone()
                    .and(Expr::col("kind").is_in([
                        "topic",
                        "participant_course",
                        "lecturer_course",
                    ]))
                    .and(
                        Expr::col("owner_id").eq(uid()).or(Expr::col("kind")
                            .is_in(["participant_course", "lecturer_course"])
                            .and(Expr::exists(grant))),
                    ),
                "select,update(title,description,settings_version)",
            ),
            (
                "settings_log",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                Expr::col("actor_id")
                    .eq(uid())
                    .and(Expr::col("action").eq("chat.settings_updated"))
                    .and(member("resource_id", "messaging_write_settings", "id")),
                "insert",
            ),
        ],
    )?;

    let administrator = Query::select()
        .expr(Expr::val(1))
        .from(("private", "messaging_retention"))
        .and_where(Expr::col("administrator"))
        .take();
    let retention_allowed = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "messaging_retention"), "a")
        .and_where(
            Expr::col(("a", "administrator")).or(Expr::col(("chat_rooms", "kind")).ne("dm").and(
                Expr::col(("chat_rooms", "owner_id"))
                    .eq(uid())
                    .or(Expr::col(("a", "moderator"))),
            )),
        )
        .take();
    c.install_built(
        "messaging_write_",
        path().eq("/rpc/set_chat_retention_policy"),
        &[
            (
                "default",
                "hours,version",
                "private.chat_retention_default",
                Expr::exists(administrator),
                "select,update(hours,version)",
            ),
            (
                "retention",
                "id,retention_hours,retention_version",
                "public.chat_rooms",
                scope.and(Expr::exists(retention_allowed)),
                "select,update(retention_hours,retention_version)",
            ),
            (
                "retention_log",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                Expr::col("actor_id")
                    .eq(uid())
                    .and(Expr::col("action").eq("chat.retention.updated"))
                    .and(
                        Expr::col("resource_id")
                            .is_null()
                            .and(Expr::exists(
                                Query::select()
                                    .expr(Expr::val(1))
                                    .from(("private", "messaging_write_default"))
                                    .take(),
                            ))
                            .or(member("resource_id", "messaging_write_retention", "id")),
                    ),
                "insert",
            ),
        ],
    )?;
    Ok(())
}
