use super::super::{Scope, key_filter::Key};
use super::{archive, compatibility, predicate};
use crate::invoice_repository::{
    builder::statement,
    dao_fixture::{self, Kind},
};
use sea_query::{Expr, ExprTrait, Order, Query};
use sqlx::PgConnection;

async fn selected(db: &mut PgConnection, table: &'static str, filter: Expr) -> Vec<String> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col(("x", "id")).cast_as("text"))
            .from_as(("private", table), "x")
            .and_where(filter)
            .order_by(("x", "id"), Order::Asc),
    );
    sqlx::query_scalar_with(sql, args)
        .fetch_all(db)
        .await
        .unwrap()
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL DAO fixture"]
async fn archives_keep_room_and_message_ownership_independent() {
    let mut tx = dao_fixture::begin().await;
    for (table, columns) in [
        ("chat_rooms", &[("id", Kind::Uuid)][..]),
        ("messages", &[("id", Kind::Uuid), ("room_id", Kind::Uuid)]),
        (
            "chat_archives",
            &[("id", Kind::Uuid), ("room_id", Kind::Uuid)],
        ),
        (
            "chat_message_draft_imports",
            &[("id", Kind::Uuid), ("first_message_id", Kind::Uuid)],
        ),
        (
            "chat_archive_messages",
            &[
                ("id", Kind::Uuid),
                ("archive_id", Kind::Uuid),
                ("message_id", Kind::Uuid),
            ],
        ),
    ] {
        dao_fixture::table(&mut tx, table, columns).await;
    }
    let id = |n: u8| format!("00000000-0000-4000-8000-{n:012}");
    let target_room = id(1);
    // The independently selected message belongs to the other room.
    let target_message = id(12);
    for room in [1, 2] {
        dao_fixture::row(&mut tx, "chat_rooms", &[("id", &id(room))]).await;
    }
    for (table, link, rows) in [
        (
            "messages",
            "room_id",
            &[(11, Some(1)), (12, Some(2)), (13, Some(2))][..],
        ),
        (
            "chat_archives",
            "room_id",
            &[(21, Some(1)), (22, Some(2)), (23, None), (24, Some(99))],
        ),
        (
            "chat_message_draft_imports",
            "first_message_id",
            &[(31, Some(12)), (32, Some(11)), (33, None), (34, Some(99))],
        ),
    ] {
        for &(key, target) in rows {
            let row_id = id(key);
            let target = target.map(id);
            let mut fields = vec![("id", row_id.as_str())];
            if let Some(value) = target.as_deref() {
                fields.push((link, value));
            }
            dao_fixture::row(&mut tx, table, &fields).await;
        }
    }
    for (key, archive, message) in [
        (41, Some(21), Some(13)),
        (42, Some(22), Some(12)),
        (43, Some(21), Some(12)),
        (44, Some(22), Some(13)),
        (45, Some(21), None),
        (46, None, Some(12)),
        (47, None, None),
        (48, Some(99), Some(99)),
        (49, Some(22), Some(11)),
    ] {
        let row_id = id(key);
        let archive = archive.map(id);
        let message = message.map(id);
        let mut fields = vec![("id", row_id.as_str())];
        if let Some(value) = archive.as_deref() {
            fields.push(("archive_id", value));
        }
        if let Some(value) = message.as_deref() {
            fields.push(("message_id", value));
        }
        dao_fixture::row(&mut tx, "chat_archive_messages", &fields).await;
    }
    for (room, message_key, drafts, links) in [
        (true, None, &[][..], &[41, 43, 45][..]),
        (false, Some(Key::Id), &[31], &[42, 43, 46]),
        (true, Some(Key::Id), &[31], &[41, 42, 43, 45, 46]),
        (false, Some(Key::Room), &[32], &[49]),
    ] {
        let mut scope = Scope::default();
        if room {
            scope.add("public.chat_rooms", Key::Id.one(&target_room));
        }
        if let Some(key) = message_key {
            let target = if key == Key::Room {
                &target_room
            } else {
                &target_message
            };
            scope.add("public.messages", key.one(target));
        }
        scope.archives();
        for (table, expected) in [
            ("chat_archives", if room { &[21][..] } else { &[][..] }),
            ("chat_message_draft_imports", drafts),
            ("chat_archive_messages", links),
        ] {
            let filter = scope.selector(&format!("private.{table}"));
            assert_eq!(filter.is_some(), !expected.is_empty(), "{table}");
            let Some(input) = filter else { continue };
            assert!(archive::lower(&input).unwrap().is_some(), "{input}");
            let typed = selected(&mut tx, table, predicate(&input).unwrap()).await;
            let old = selected(&mut tx, table, compatibility(&input).unwrap()).await;
            assert_eq!(typed, old, "{input}");
            assert_eq!(
                typed,
                expected.iter().copied().map(id).collect::<Vec<_>>(),
                "{input}"
            );
        }
    }
}
