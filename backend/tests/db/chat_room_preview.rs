//! Ported from `scripts/chat-room-preview-db-tests.mjs`.
//! Verifies that room previews follow current membership and per-actor message visibility.

use serde_json::Value;

use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::require_portal_test_mode;
use crate::qa::util::random_uuid;

async fn previews(db: &TestDatabase, who: &str) -> Result<Vec<Value>, QaError> {
    let val = db
        .actor_json(
            who,
            "select coalesce(json_agg(row_to_json(room)),'[]'::json) from public.chat_rooms_with_manual_unread() room",
        )
        .await?;
    val.as_array()
        .cloned()
        .ok_or_else(|| QaError::new("expected JSON array from chat_rooms_with_manual_unread()"))
}

async fn read_room(db: &TestDatabase, who: &str, room: &str) -> Result<Value, QaError> {
    previews(db, who)
        .await?
        .into_iter()
        .find(|entry| entry["id"].as_str() == Some(room))
        .ok_or_else(|| QaError::new(format!("room {room} not visible for {who}")))
}

#[tokio::test]
async fn db_chat_room_preview() {
    if !require_portal_test_mode("db_chat_room_preview") {
        return;
    }

    with_default_test_database("chat_room_preview", |db| async move {
        let owner = random_uuid();
        let peer = random_uuid();
        let stranger = random_uuid();

        let users_values = [&owner, &peer, &stranger]
            .into_iter()
            .map(|id| format!("({},{})", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "insert into auth.users(id, email)
         values {users_values};
     insert into public.user_roles(user_id,role) values
       ({},'lecturer'),({},'lecturer'),({},'lecturer');",
            q(&owner),
            q(&peer),
            q(&stranger),
        ))
        .await?;

        let room = db
            .actor(
                &owner,
                &format!(
                    "select public.create_chat_group('Fictional preview room',array[{}::uuid],'topic',null)",
                    q(&peer),
                ),
            )
            .await?;

        let older = db
            .actor(
                &owner,
                &format!(
                    "select public.send_message({},'Older visible message',{},null)",
                    q(&room),
                    q(&random_uuid()),
                ),
            )
            .await?;

        let newest = db
            .actor(
                &peer,
                &format!(
                    "select public.send_message({},'Newest visible message',{},null)",
                    q(&room),
                    q(&random_uuid()),
                ),
            )
            .await?;

        // A room with no messages sorts using its creation time, while the message
        // room keeps its base timestamp through personal hiding and soft deletion.
        let empty_room = db
            .actor(
                &owner,
                "select public.create_chat_group('Fictional empty room',array[]::uuid[],'topic',null)",
            )
            .await?;

        let listed_rooms = previews(&db, &owner).await?;
        let listed_ids: Vec<&str> = listed_rooms
            .iter()
            .map(|entry| {
                entry["id"]
                    .as_str()
                    .ok_or_else(|| QaError::new("expected room id string"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        assert_eq!(listed_ids, vec![empty_room.as_str(), room.as_str()]);
        assert_eq!(listed_rooms[0]["last_message_at"], Value::Null);
        let newest_at = listed_rooms[1]["last_message_at"].clone();
        assert!(
            newest_at.as_str().is_some_and(|s| !s.is_empty()),
            "expected non-empty last_message_at, got {newest_at}"
        );
        assert_eq!(
            read_room(&db, &owner, &room).await?["last_message_preview"],
            "Newest visible message"
        );
        assert_eq!(
            read_room(&db, &peer, &room).await?["last_message_preview"],
            "Newest visible message"
        );

        db.actor(
            &owner,
            &format!("select public.hide_chat_message({})", q(&newest)),
        )
        .await?;
        assert_eq!(
            read_room(&db, &owner, &room).await?["last_message_preview"],
            "Older visible message"
        );
        assert_eq!(
            read_room(&db, &peer, &room).await?["last_message_preview"],
            "Newest visible message"
        );

        db.sql(&format!(
            "update public.messages set body='',deleted_at=clock_timestamp() where id={}",
            q(&newest),
        ))
        .await?;
        assert_eq!(
            read_room(&db, &peer, &room).await?["last_message_preview"],
            Value::Null
        );
        assert_eq!(
            read_room(&db, &peer, &room).await?["last_message_at"],
            newest_at
        );
        assert_eq!(
            read_room(&db, &owner, &room).await?["last_message_at"],
            newest_at
        );
        assert_eq!(
            read_room(&db, &owner, &room).await?["last_message_preview"],
            "Older visible message"
        );
        assert_eq!(previews(&db, &stranger).await?.len(), 0);

        db.sql(&format!(
            "update public.chat_members set removed_at=clock_timestamp() where room_id={} and user_id={}",
            q(&room),
            q(&peer),
        ))
        .await?;
        assert_eq!(previews(&db, &peer).await?.len(), 0);
        assert_eq!(read_room(&db, &owner, &room).await?["id"], room.as_str());
        assert_ne!(older, newest);

        println!(
            "PASS authorized preview, personal hidden-message scope, tombstone and membership revocation"
        );
        Ok(())
    })
    .await
    .expect("db_chat_room_preview failed");
}
