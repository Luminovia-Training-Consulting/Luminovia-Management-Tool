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
                        Expr::col("action").is_in(["chat.message_pinned", "chat.message_unpinned"]),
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
