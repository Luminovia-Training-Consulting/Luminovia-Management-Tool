use super::{chat, compatibility, predicate};
use crate::invoice_repository::{
    builder::statement,
    dao_fixture::{self, Kind},
};
use sea_query::{Expr, ExprTrait, Order, Query};
use sqlx::PgConnection;

async fn selected(db: &mut PgConnection, room: &str, filter: Expr) -> Vec<String> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col(("x", "id")).cast_as("text"))
            .from_as(("private", "selector_chat_fixture"), "x")
            .and_where(filter)
            .and_where(
                Expr::col(("x", "room_id")).eq(crate::invoice_repository::builder::uuid(room)),
            )
            .and_where(Expr::col(("x", "active")).eq(true))
            .order_by(("x", "id"), Order::Asc),
    );
    sqlx::query_scalar_with(sql, args)
        .fetch_all(db)
        .await
        .unwrap()
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL DAO fixture"]
async fn chat_message_selectors_preserve_room_ownership() {
    let mut tx = dao_fixture::begin().await;
    dao_fixture::table(
        &mut tx,
        "messages",
        &[("id", Kind::Uuid), ("room_id", Kind::Uuid)],
    )
    .await;
    dao_fixture::table(
        &mut tx,
        "selector_chat_fixture",
        &[
            ("id", Kind::Uuid),
            ("room_id", Kind::Uuid),
            ("message_id", Kind::Uuid),
            ("reply_id", Kind::Uuid),
            ("reply_to_id", Kind::Uuid),
            ("active", Kind::Boolean),
        ],
    )
    .await;

    let id = |n: u8| format!("00000000-0000-4000-8000-{n:012}");
    let room = id(1);
    let foreign_room = id(2);
    let message_a = id(11);
    let message_b = id(12);
    let message_foreign = id(13);
    for (message, owner) in [
        (message_a.as_str(), room.as_str()),
        (message_b.as_str(), room.as_str()),
        (message_foreign.as_str(), foreign_room.as_str()),
    ] {
        dao_fixture::row(&mut tx, "messages", &[("id", message), ("room_id", owner)]).await;
    }

    let rows = [
        (21, Some(11), None, None, 1, "true"),
        (22, None, Some(11), None, 1, "true"),
        (23, None, None, Some(12), 1, "true"),
        (24, Some(13), None, None, 1, "true"),
        (25, None, Some(13), None, 1, "true"),
        (26, None, None, Some(13), 1, "true"),
        (27, None, None, None, 1, "true"),
        (28, Some(12), None, None, 2, "true"),
        (29, Some(12), None, None, 1, "false"),
        (30, Some(13), Some(13), Some(13), 1, "true"),
    ];
    for (n, message, reply, reply_to, owner, active) in rows {
        let mut fields = vec![
            ("id", id(n)),
            (
                "room_id",
                if owner == 1 {
                    room.clone()
                } else {
                    foreign_room.clone()
                },
            ),
            ("active", active.to_owned()),
        ];
        if let Some(value) = message {
            fields.push(("message_id", id(value)));
        }
        if let Some(value) = reply {
            fields.push(("reply_id", id(value)));
        }
        if let Some(value) = reply_to {
            fields.push(("reply_to_id", id(value)));
        }
        let borrowed: Vec<(&str, &str)> = fields
            .iter()
            .map(|(key, value)| (*key, value.as_str()))
            .collect();
        dao_fixture::row(&mut tx, "selector_chat_fixture", &borrowed).await;
    }

    let message_subquery = |column: &str| {
        format!("x.{column} in(select id from public.messages where room_id='{room}'::uuid)")
    };
    let replies = format!(
        "{} or {}",
        message_subquery("message_id"),
        message_subquery("reply_to_id")
    );
    for (link, exact, expected) in [
        (
            chat::Link::Message,
            message_subquery("message_id"),
            vec![id(21)],
        ),
        (
            chat::Link::ReplyRequest,
            message_subquery("reply_id"),
            vec![id(22)],
        ),
        (chat::Link::Reply, replies.clone(), vec![id(21), id(23)]),
    ] {
        assert_eq!(link.fingerprint(&room), exact);
        let input = format!("(({exact}))");
        assert!(chat::lower(&input).unwrap().is_some(), "{input}");
        let typed = selected(&mut tx, &room, predicate(&input).unwrap()).await;
        let old = selected(&mut tx, &room, compatibility(&input).unwrap()).await;
        assert_eq!(typed, old, "{input}");
        assert_eq!(typed, expected, "{input}");
    }
    for (message, expected) in [(id(11), id(21)), (id(12), id(23))] {
        let rule = chat::direct_reply(&message);
        assert_eq!(
            rule,
            format!("x.message_id='{message}'::uuid or x.reply_to_id='{message}'::uuid")
        );
        assert!(chat::lower(&rule).unwrap().is_some());
        let typed = selected(&mut tx, &room, predicate(&rule).unwrap()).await;
        assert_eq!(
            typed,
            selected(&mut tx, &room, compatibility(&rule).unwrap()).await
        );
        assert_eq!(typed, [expected]);
    }
    let input = format!("(({replies}))");
    let typed = selected(&mut tx, &room, predicate(&input).unwrap().not()).await;
    let old = selected(&mut tx, &room, compatibility(&input).unwrap().not()).await;
    assert_eq!(typed, old);
    assert_eq!(typed, [id(30)]);
}
