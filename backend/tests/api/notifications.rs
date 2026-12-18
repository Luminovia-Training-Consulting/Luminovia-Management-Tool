//! Ported from `scripts/notifications-api-check.mjs`.
//! Verifies actual Auth/REST notification preferences, ownership, cursor, and revocation.

use std::collections::BTreeSet;
use std::str::FromStr;
use std::sync::{Arc, Mutex};

use jiff::{Timestamp, tz::TimeZone};
use serde_json::{Value, json};

use crate::qa;
use crate::qa::academy::{format_utc_millis, now_ms};
use crate::qa::api::{checked, with_api_fixture};
use crate::qa::contracts::assert_zod_schema;
use crate::qa::db::q;
use crate::qa::util::{QaError, random_uuid};

/// Enforces `src/features/notifications/schema.ts` `.refine()` invariants that JSON Schema
/// cannot represent (`time_zone` validity and `start_time != end_time`).
fn assert_attention_refinements(value: &Value) -> Result<(), QaError> {
    let start_time = value["start_time"]
        .as_str()
        .ok_or_else(|| QaError::new("attention payload missing start_time"))?;
    let end_time = value["end_time"]
        .as_str()
        .ok_or_else(|| QaError::new("attention payload missing end_time"))?;
    if start_time == end_time {
        return Err(QaError::new(format!(
            "attention start_time ({start_time}) must differ from end_time ({end_time})"
        )));
    }
    let time_zone = value["time_zone"]
        .as_str()
        .ok_or_else(|| QaError::new("attention payload missing time_zone"))?;
    TimeZone::get(time_zone)
        .map_err(|err| QaError::new(format!("invalid attention time_zone {time_zone}: {err}")))?;
    Ok(())
}

#[tokio::test]
async fn api_notifications() {
    if !qa::require_portal_test_mode("api_notifications") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let owner = fixture.actor("inbox-owner", "lecturer").await?;
        let peer = fixture.actor("inbox-peer", "lecturer").await?;
        let administrator = fixture.actor("inbox-admin", "admin").await?;
        let users = vec![owner.id.clone(), peer.id.clone(), administrator.id.clone()];
        let room_state: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));

        let cleanup_fixture = Arc::clone(&fixture);
        let cleanup_room = Arc::clone(&room_state);
        let cleanup_users = users.clone();
        fixture.defer(async move {
            let user_refs: Vec<&str> = cleanup_users.iter().map(String::as_str).collect();
            checked(
                cleanup_fixture
                    .service
                    .from("notifications")
                    .delete()
                    .in_list("user_id", &user_refs)
                    .execute()
                    .await?,
                "Remove only own notification fixtures",
            )?;
            let maybe_room = { cleanup_room.lock().expect("room mutex").clone() };
            if let Some(room) = maybe_room {
                cleanup_fixture
                    .sql(&format!(
                        "delete\n                 from public.chat_message_revisions\n                 where message_id in (select id from public.messages where room_id = {r});\n                delete\n                from public.message_reactions\n                where message_id in (select id from public.messages where room_id = {r});\n                delete\n                from public.messages\n                where room_id = {r};\n                delete\n                from public.chat_members\n                where room_id = {r};\n                delete\n                from public.chat_rooms\n                where id = {r};",
                        r = q(&room),
                    ))
                    .await?;
            }
            Ok(())
        });

        // Another actor's inbox and more records than fit on one page make isolation and cursor errors observable.
        let mut rows: Vec<Value> = (0..45)
            .map(|_| {
                json!({
                    "id": random_uuid(),
                    "user_id": owner.id,
                    "kind": "activity",
                    "resource_id": random_uuid(),
                })
            })
            .collect();
        let first_row_id = rows[0]["id"]
            .as_str()
            .ok_or_else(|| QaError::new("row missing id"))?
            .to_owned();
        let foreign = random_uuid();
        let mut all_inserts = Vec::with_capacity(46);
        all_inserts.append(&mut rows);
        all_inserts.push(json!({
            "id": foreign,
            "user_id": peer.id,
            "kind": "activity",
            "resource_id": random_uuid(),
        }));
        checked(
            fixture
                .service
                .from("notifications")
                .insert(Value::Array(all_inserts))
                .execute()
                .await?,
            "Create scoped fictional inboxes",
        )?;

        let page = checked(
            owner
                .client
                .rpc("notification_inbox", json!({ "p_limit": 20 }))
                .await?,
            "Read actual notification page",
        )?;
        assert_zod_schema("inboxWireSchema", &page)?;
        assert_eq!(page["quiet_active"], json!(false));
        assert!(
            page.as_object()
                .is_some_and(|obj| !obj.contains_key("attention_count")),
            "inactive quiet mode must omit attention_count"
        );
        let page_items = page["items"]
            .as_array()
            .ok_or_else(|| QaError::new("page items must be array"))?;
        assert_eq!(page_items.len(), 20);
        assert_eq!(page["unread_count"], json!(45));
        assert!(
            !page_items
                .iter()
                .any(|item| item["id"].as_str() == Some(foreign.as_str()))
        );

        let last = page_items
            .last()
            .ok_or_else(|| QaError::new("page must have last item"))?;
        let broken_cursor = owner
            .client
            .rpc(
                "notification_inbox",
                json!({ "p_before_at": last["created_at"] }),
            )
            .await?;
        assert_eq!(broken_cursor.status, 400);
        assert_eq!(broken_cursor.error_code(), Some("22023"));

        let next = checked(
            owner
                .client
                .rpc(
                    "notification_inbox",
                    json!({
                        "p_limit": 20,
                        "p_before_at": last["created_at"],
                        "p_before_id": last["id"],
                    }),
                )
                .await?,
            "Read stable next cursor",
        )?;
        assert_zod_schema("inboxWireSchema", &next)?;
        let next_items = next["items"]
            .as_array()
            .ok_or_else(|| QaError::new("next items must be array"))?;
        let unique_ids: BTreeSet<&str> = page_items
            .iter()
            .chain(next_items.iter())
            .filter_map(|item| item["id"].as_str())
            .collect();
        assert_eq!(unique_ids.len(), 40);

        // A mixed batch of own and foreign records must fail entirely without partially changing the actor's own notifications.
        let forged = owner
            .client
            .rpc(
                "mark_notifications",
                json!({
                    "p_ids": [first_row_id, foreign],
                    "p_read": true,
                }),
            )
            .await?;
        assert_eq!(forged.status, 403);
        assert_eq!(forged.error_code(), Some("42501"));
        assert_eq!(
            checked(
                owner.client.rpc_empty("notification_inbox").await?,
                "Check rejected batch",
            )?["unread_count"],
            json!(45)
        );
        assert_eq!(
            checked(
                administrator.client.rpc_empty("notification_inbox").await?,
                "Admin still has personal inbox only",
            )?["items"]
                .as_array()
                .ok_or_else(|| QaError::new("admin inbox items must be array"))?
                .len(),
            0
        );

        // Notices arriving after the recorded as_of must not disappear in a later bulk mark-read action.
        let late = random_uuid();
        checked(
            fixture
                .service
                .from("notifications")
                .insert(json!({
                    "id": late,
                    "user_id": owner.id,
                    "kind": "activity",
                    "resource_id": random_uuid(),
                }))
                .execute()
                .await?,
            "Create later arrival",
        )?;
        checked(
            owner
                .client
                .rpc(
                    "mark_notifications",
                    json!({
                        "p_all_before": page["as_of"],
                        "p_read": true,
                    }),
                )
                .await?,
            "Mark only snapshot read",
        )?;
        let unread = checked(
            owner
                .client
                .rpc("notification_inbox", json!({ "p_unread_only": true }))
                .await?,
            "Preserve later arrival unread",
        )?;
        let unread_ids: Vec<&str> = unread["items"]
            .as_array()
            .ok_or_else(|| QaError::new("unread items must be array"))?
            .iter()
            .filter_map(|item| item["id"].as_str())
            .collect();
        assert_eq!(unread_ids, vec![late.as_str()]);

        checked(
            owner
                .client
                .rpc(
                    "mark_notifications",
                    json!({
                        "p_ids": [first_row_id],
                        "p_read": false,
                    }),
                )
                .await?,
            "Mark own notice unread again",
        )?;

        let preferences = checked(
            owner.client.rpc_empty("notification_preferences").await?,
            "Actual own defaults",
        )?;
        assert_zod_schema("notificationPreferencesSchema", &preferences)?;
        let payload = json!({
            "chat": false,
            "forum": false,
            "job_updates": false,
            "reminders": true,
        });

        // Two real simultaneous updates use the same version: exactly one must succeed.
        let (save_a, save_b) = tokio::join!(
            owner.client.rpc(
                "save_notification_preferences",
                json!({
                    "p_payload": payload,
                    "p_expected_version": preferences["version"],
                }),
            ),
            owner.client.rpc(
                "save_notification_preferences",
                json!({
                    "p_payload": payload,
                    "p_expected_version": preferences["version"],
                }),
            ),
        );
        let saves = [save_a?, save_b?];
        assert_eq!(saves.iter().filter(|result| result.error.is_none()).count(), 1);
        let conflict = saves
            .iter()
            .find(|result| result.error.is_some())
            .ok_or_else(|| QaError::new("expected one conflicting save"))?;
        assert_eq!(conflict.status, 409);
        assert_eq!(conflict.error_code(), Some("PT409"));
        let winner = saves
            .iter()
            .find(|result| result.error.is_none())
            .and_then(|result| result.data.as_ref())
            .ok_or_else(|| QaError::new("expected one winning save"))?;
        assert_zod_schema("notificationPreferencesSchema", winner)?;
        assert_eq!(
            checked(
                peer.client.rpc_empty("notification_preferences").await?,
                "Other account remains unchanged",
            )?["chat"],
            json!(true)
        );
        let current = checked(
            owner.client.rpc_empty("notification_preferences").await?,
            "Read updated version",
        )?;
        assert_eq!(
            owner
                .client
                .rpc(
                    "save_notification_preferences",
                    json!({
                        "p_payload": {
                            "chat": false,
                            "forum": false,
                            "job_updates": false,
                            "reminders": true,
                            "user_id": peer.id,
                        },
                        "p_expected_version": current["version"],
                    }),
                )
                .await?
                .error_code(),
            Some("22023")
        );

        let room = checked(
            owner
                .client
                .rpc("create_dm", json!({ "p_user_id": peer.id }))
                .await?,
            "Create actual private chat",
        )?
        .as_str()
        .ok_or_else(|| QaError::new("create_dm must return room UUID string"))?
        .to_owned();
        {
            *room_state.lock().expect("room mutex") = Some(room.clone());
        }

        let suppressed_message = checked(
            peer.client
                .rpc(
                    "send_message",
                    json!({
                        "p_room_id": room,
                        "p_body": "Fictional optional message after opting out",
                        "p_client_id": random_uuid(),
                    }),
                )
                .await?,
            "Send a current event to the opted-out recipient",
        )?
        .as_str()
        .ok_or_else(|| QaError::new("send_message must return message UUID string"))?
        .to_owned();
        assert_eq!(
            fixture
                .sql(&format!(
                    "select count(*) from public.notifications where kind='chat_message'\n           and user_id={} and resource_id={}",
                    q(&owner.id),
                    q(&suppressed_message),
                ))
                .await?,
            "0",
            "Notice suppression applies even to a real current message"
        );
        assert!(
            !checked(
                owner.client.rpc_empty("notification_inbox").await?,
                "Read filtered future events",
            )?["items"]
                .as_array()
                .ok_or_else(|| QaError::new("filtered inbox items must be array"))?
                .iter()
                .any(|item| item["kind"].as_str() == Some("chat_message"))
        );

        let message = checked(
            owner
                .client
                .rpc(
                    "send_message",
                    json!({
                        "p_room_id": room,
                        "p_body": "Fictional notification message",
                        "p_client_id": random_uuid(),
                    }),
                )
                .await?,
            "Send actual chat event",
        )?
        .as_str()
        .ok_or_else(|| QaError::new("send_message must return message UUID string"))?
        .to_owned();

        let peer_inbox = checked(
            peer.client.rpc_empty("notification_inbox").await?,
            "Current chat link",
        )?;
        let message_notice = peer_inbox["items"]
            .as_array()
            .ok_or_else(|| QaError::new("peer inbox items must be array"))?
            .iter()
            .find(|item| item["kind"].as_str() == Some("chat_message"))
            .ok_or_else(|| QaError::new("expected chat_message notification for peer"))?
            .clone();
        assert_eq!(message_notice["href"], json!(format!("/chats?room={room}")));
        let message_notice_id = message_notice["id"]
            .as_str()
            .ok_or_else(|| QaError::new("message notice missing id"))?
            .to_owned();

        checked(
            fixture
                .service
                .from("chat_members")
                .update(json!({ "removed_at": format_utc_millis(now_ms())? }))
                .eq("room_id", &room)
                .eq("user_id", &peer.id)
                .execute()
                .await?,
            "Revoke own fixture chat access",
        )?;
        let revoked = checked(
            peer.client.rpc_empty("notification_inbox").await?,
            "Revalidate old chat notification",
        )?["items"]
            .as_array()
            .ok_or_else(|| QaError::new("revalidated inbox items must be array"))?
            .iter()
            .find(|item| item["id"].as_str() == Some(message_notice_id.as_str()))
            .cloned();
        assert!(revoked.is_none());
        assert_eq!(
            fixture
                .sql(&format!(
                    "select count(*) from public.notifications where id={}\n           and user_id={} and resource_id={}",
                    q(&message_notice_id),
                    q(&peer.id),
                    q(&message),
                ))
                .await?,
            "1",
            "The inbox hides the revoked receipt while its row remains retained"
        );

        let initial_attention = checked(
            owner.client.rpc_empty("attention_preferences").await?,
            "Read quiet-hours defaults",
        )?;
        assert_zod_schema("attentionWireSchema", &initial_attention)?;
        assert_attention_refinements(&initial_attention)?;

        let as_of_str = page["as_of"]
            .as_str()
            .ok_or_else(|| QaError::new("page missing as_of timestamp"))?;
        let as_of_ts = Timestamp::from_str(as_of_str)
            .map_err(|err| QaError::new(format!("invalid as_of timestamp {as_of_str}: {err}")))?;
        let utc_hour = i32::from(TimeZone::UTC.to_datetime(as_of_ts).hour());
        let hour = |delta: i32| format!("{:02}:00", (utc_hour + 24 + delta) % 24);
        let quiet_window = json!({
            "enabled": true,
            "start_time": hour(-2),
            "end_time": hour(3),
            "time_zone": "UTC",
        });

        let initial_attention_version = initial_attention["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("initial attention missing integer version"))?;
        let saved_attention = checked(
            owner
                .client
                .rpc(
                    "save_attention_preferences",
                    json!({
                        "p_payload": quiet_window,
                        "p_expected_version": initial_attention_version,
                    }),
                )
                .await?,
            "Save the active quiet-hours window through REST",
        )?;
        assert_zod_schema("savedAttentionSchema", &saved_attention)?;
        assert_attention_refinements(&saved_attention)?;
        assert_eq!(saved_attention["version"], json!(initial_attention_version + 1));

        let stale_attention = owner
            .client
            .rpc(
                "save_attention_preferences",
                json!({
                    "p_payload": quiet_window,
                    "p_expected_version": initial_attention_version,
                }),
            )
            .await?;
        assert_eq!(stale_attention.status, 409);
        assert_eq!(stale_attention.error_code(), Some("PT409"));

        let quiet = checked(
            owner.client.rpc_empty("notification_inbox").await?,
            "Read the quiet-mode wire projection",
        )?;
        assert_zod_schema("inboxWireSchema", &quiet)?;
        assert_eq!(quiet["quiet_active"], json!(true));
        assert_eq!(quiet["attention_count"], json!(0));

        let refreshed = checked(
            owner.client.rpc_empty("refresh_my_notifications").await?,
            "Run actual scoped reminder check",
        )?;
        assert!(
            refreshed.as_i64().is_some(),
            "refresh_my_notifications must return integer, got {refreshed}"
        );
        assert_eq!(
            checked(
                owner.client.rpc_empty("refresh_my_notifications").await?,
                "Reminder retry is idempotent",
            )?,
            json!(0)
        );

        checked(
            fixture
                .service
                .from("profiles")
                .update(json!({ "active": false }))
                .eq("id", &peer.id)
                .execute()
                .await?,
            "Suspend only own API fixture",
        )?;
        assert_eq!(
            peer.client
                .rpc_empty("notification_inbox")
                .await?
                .error_code(),
            Some("42501")
        );

        let anonymous = fixture.anon_client()?;
        let denied = anonymous.rpc_empty("notification_inbox").await?;
        assert!(denied.error.is_some());
        assert!(denied.data.is_none());

        println!(
            "PASS: actual Auth/REST notification inbox, total count/cursor, personal admin boundary, atomic forged-batch denial, snapshot read state, concurrent preferences, optional categories, current/revoked chat links, reminder retry and old-token/anonymous denial."
        );
        Ok(())
    })
    .await
    .expect("api_notifications failed");
}
