//! Ported from `scripts/attention-api-check.mjs`.
//! Auth/REST quiet hours change attention only; canonical disposable stack only.

use crate::qa::api::{TestActor, checked, with_api_fixture};
use crate::qa::db::q;
use crate::qa::require_portal_test_mode;
use crate::qa::util::{QaError, random_uuid};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::sync::Arc;

async fn preferences(who: &TestActor) -> Result<Value, QaError> {
    checked(
        who.client.rpc_empty("attention_preferences").await?,
        "Read own actual quiet settings",
    )
}

async fn save_attention(
    who: &TestActor,
    payload: &Value,
    version: i64,
) -> Result<crate::qa::api::ApiResponse<Value>, QaError> {
    who.client
        .rpc(
            "save_attention_preferences",
            json!({
                "p_payload": payload,
                "p_expected_version": version,
            }),
        )
        .await
}

fn clock_hhmm(minute: i64) -> String {
    format!("{:02}:{:02}", minute / 60, minute % 60)
}

#[tokio::test]
async fn api_attention() {
    if !require_portal_test_mode("api_attention") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let owner = fixture.actor("attention-owner", "lecturer").await?;
        let peer = fixture.actor("attention-peer", "lecturer").await?;
        let admin = fixture.actor("attention-admin", "admin").await?;
        let users = vec![owner.id.clone(), peer.id.clone(), admin.id.clone()];
        let room = random_uuid();

        {
            let cleanup_fixture = Arc::clone(&fixture);
            let cleanup_users = users.clone();
            let cleanup_room = room.clone();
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
                    "Remove only own attention notices",
                )?;
                cleanup_fixture
                    .sql(&format!(
                        "delete from public.messages where room_id={r};\n              delete from public.chat_members where room_id={r};\n              delete from public.chat_rooms where id={r};",
                        r = q(&cleanup_room)
                    ))
                    .await?;
                Ok(())
            });
        }

        let categories = checked(
            owner.client.rpc_empty("notification_preferences").await?,
            "Read actual notification categories and delivery defaults",
        )?;
        assert_eq!(
            categories,
            json!({
                "chat": true,
                "forum": true,
                "job_updates": true,
                "reminders": true,
                "events": true,
                "invoices": true,
                "version": 1,
            })
        );
        assert_eq!(preferences(&owner).await?["version"], 0);
        assert_eq!(preferences(&owner).await?["enabled"], false);
        assert_eq!(preferences(&peer).await?["version"], 0);

        let base = json!({
            "enabled": true,
            "start_time": "22:00",
            "end_time": "07:00",
            "time_zone": "UTC",
        });

        let invalid_payloads = [
            json!({ "enabled": true, "start_time": "22:00", "end_time": "07:00", "time_zone": "UTC", "user_id": peer.id }),
            json!({ "enabled": "true", "start_time": "22:00", "end_time": "07:00", "time_zone": "UTC" }),
            json!({ "enabled": true, "start_time": "24:00", "end_time": "07:00", "time_zone": "UTC" }),
            json!({ "enabled": true, "start_time": "22:00", "end_time": "22:00", "time_zone": "UTC" }),
            json!({ "enabled": true, "start_time": "22:00", "end_time": "07:00", "time_zone": "Invalid/Zone" }),
            json!({ "enabled": true, "start_time": "22:00", "end_time": "07:00", "time_zone": Value::Null }),
        ];
        for payload in &invalid_payloads {
            assert_eq!(
                save_attention(&owner, payload, 0).await?.error_code(),
                Some("22023")
            );
        }
        assert_eq!(
            save_attention(&owner, &base, -1).await?.error_code(),
            Some("22023")
        );
        assert_eq!(preferences(&owner).await?["version"], 0);

        let mut alt = base.clone();
        if let Some(obj) = alt.as_object_mut() {
            obj.insert("end_time".to_owned(), json!("06:00"));
        }
        let (r1, r2) = tokio::join!(
            save_attention(&owner, &base, 0),
            save_attention(&owner, &alt, 0),
        );
        let simultaneous = [r1?, r2?];
        assert_eq!(simultaneous.iter().filter(|r| r.is_ok()).count(), 1);
        assert_eq!(
            simultaneous
                .iter()
                .find(|r| r.error.is_some())
                .and_then(|r| r.error_code()),
            Some("PT409")
        );

        let saved = preferences(&owner).await?;
        assert_eq!(saved["version"], 1);
        assert_eq!(preferences(&peer).await?["version"], 0);
        fixture.password_only(&admin.client).await?;
        assert_eq!(preferences(&admin).await?["version"], 0);

        for who in [&owner, &peer, &admin] {
            let direct = who
                .client
                .schema("private")
                .from("attention_preferences")
                .select("*")
                .execute()
                .await?;
            assert!(direct.error.is_some());
            assert!(direct.data.is_none());
        }

        let foreign_argument = admin
            .client
            .rpc("attention_preferences", json!({ "p_user_id": owner.id }))
            .await?;
        assert!(foreign_argument.error.is_some());
        assert!(foreign_argument.data.is_none());

        let mut forged = base.clone();
        if let Some(obj) = forged.as_object_mut() {
            obj.insert("user_id".to_owned(), json!(owner.id));
        }
        assert_eq!(
            save_attention(&admin, &forged, 0).await?.error_code(),
            Some("22023")
        );
        assert_eq!(preferences(&owner).await?, saved);

        // Use the actual database minute without changing any host/server clock.
        let minute: i64 = fixture
            .sql("select extract(hour from now() at time zone 'UTC')::integer*60+extract(minute from now() at time zone 'UTC')::integer")
            .await?
            .trim()
            .parse()
            .map_err(|e| QaError::new(format!("Invalid minute from DB: {e}")))?;
        let current = json!({
            "enabled": true,
            "start_time": clock_hhmm((minute + 1410) % 1440),
            "end_time": clock_hhmm((minute + 30) % 1440),
            "time_zone": "UTC",
        });
        let active = checked(
            save_attention(&owner, &current, 1).await?,
            "Enable actual current quiet window",
        )?;
        assert_eq!(active["version"], 2);
        assert_eq!(
            checked(
                owner.client.rpc_empty("notification_preferences").await?,
                "Notification categories remain unchanged by attention",
            )?,
            categories
        );

        let critical_kinds = ["claim_confirmed", "claim_cancelled", "contract_available"];
        let critical: Vec<Value> = critical_kinds
            .iter()
            .map(|kind| {
                json!({
                    "id": random_uuid(),
                    "user_id": owner.id,
                    "kind": kind,
                    "resource_id": random_uuid(),
                })
            })
            .collect();

        // Keep real chat membership and message visibility in the quiet-hours path.
        checked(
            fixture
                .service
                .from("chat_rooms")
                .insert(json!({
                    "id": room,
                    "title": "Fictional attention room",
                    "kind": "topic",
                    "owner_id": peer.id,
                }))
                .execute()
                .await?,
            "Insert fictional attention room",
        )?;
        checked(
            fixture
                .service
                .from("chat_members")
                .insert(json!([
                    { "room_id": room, "user_id": owner.id },
                    { "room_id": room, "user_id": peer.id },
                ]))
                .execute()
                .await?,
            "Insert fictional attention room members",
        )?;

        let messages: Vec<Value> = (0..18)
            .map(|_| {
                json!({
                    "id": random_uuid(),
                    "room_id": room,
                    "sender_id": peer.id,
                    "client_id": random_uuid(),
                    "request_hash": "fictional-attention-resource",
                    "body": "Fictional chat update",
                })
            })
            .collect();
        checked(
            fixture
                .service
                .from("messages")
                .insert(Value::Array(messages.clone()))
                .execute()
                .await?,
            "Insert fictional attention messages",
        )?;

        let optional: Vec<Value> = messages[..messages.len() - 1]
            .iter()
            .map(|m| {
                json!({
                    "id": random_uuid(),
                    "user_id": owner.id,
                    "kind": "chat_message",
                    "resource_id": m["id"],
                })
            })
            .collect();
        let unavailable = random_uuid();
        let foreign = random_uuid();

        let mut all_notices = Vec::with_capacity(optional.len() + critical.len() + 2);
        all_notices.extend(optional.iter().cloned());
        all_notices.extend(critical.iter().cloned());
        all_notices.push(json!({
            "id": unavailable,
            "user_id": owner.id,
            "kind": "chat_message",
            "resource_id": random_uuid(),
        }));
        all_notices.push(json!({
            "id": foreign,
            "user_id": peer.id,
            "kind": "claim_confirmed",
            "resource_id": random_uuid(),
        }));
        checked(
            fixture
                .service
                .from("notifications")
                .insert(Value::Array(all_notices))
                .execute()
                .await?,
            "Create actual own/foreign notification rows during quiet time",
        )?;

        let inbox = checked(
            owner
                .client
                .rpc("notification_inbox", json!({ "p_limit": 40 }))
                .await?,
            "Read unchanged full quiet inbox",
        )?;
        assert_eq!(inbox["quiet_active"], true);
        assert_eq!(inbox["attention_count"], 3);
        assert_eq!(inbox["unread_count"], 20);
        let inbox_items = inbox["items"]
            .as_array()
            .ok_or_else(|| QaError::new("inbox.items must be an array"))?;
        assert_eq!(inbox_items.len(), 20);
        assert!(inbox_items.iter().all(|item| {
            item["read_at"].is_null()
                && item["id"].as_str() != Some(foreign.as_str())
                && item["id"].as_str() != Some(unavailable.as_str())
        }));
        let actual_ids: BTreeSet<String> = inbox_items
            .iter()
            .filter_map(|item| item["id"].as_str().map(str::to_owned))
            .collect();
        let expected_ids: BTreeSet<String> = optional
            .iter()
            .chain(critical.iter())
            .filter_map(|item| item["id"].as_str().map(str::to_owned))
            .collect();
        assert_eq!(actual_ids, expected_ids);

        assert_eq!(
            checked(
                admin.client.rpc_empty("notification_inbox").await?,
                "Admin retains own inbox",
            )?["unread_count"],
            0
        );
        assert_eq!(
            checked(
                peer.client.rpc_empty("notification_inbox").await?,
                "Foreign receipt remains foreign",
            )?["unread_count"],
            1
        );

        checked(
            owner
                .client
                .rpc(
                    "mark_notifications",
                    json!({
                        "p_ids": [critical[0]["id"]],
                        "p_read": true,
                    }),
                )
                .await?,
            "Explicitly acknowledge one own critical receipt",
        )?;

        let acknowledged = checked(
            owner.client.rpc_empty("notification_inbox").await?,
            "Quiet mode never auto-acknowledges",
        )?;
        assert_eq!(acknowledged["attention_count"], 2);
        assert_eq!(acknowledged["unread_count"], 19);
        assert_eq!(
            acknowledged["items"]
                .as_array()
                .ok_or_else(|| QaError::new("acknowledged.items must be an array"))?
                .iter()
                .filter(|item| !item["read_at"].is_null())
                .count(),
            1
        );

        let before = preferences(&owner).await?;
        let mut disable_payload = current.clone();
        if let Some(obj) = disable_payload.as_object_mut() {
            obj.insert("enabled".to_owned(), json!(false));
        }
        assert_eq!(
            save_attention(&owner, &disable_payload, 1)
                .await?
                .error_code(),
            Some("PT409")
        );
        assert_eq!(preferences(&owner).await?, before);

        checked(
            save_attention(&owner, &disable_payload, 2).await?,
            "Disable quiet mode",
        )?;
        let disabled = checked(
            owner.client.rpc_empty("notification_inbox").await?,
            "Restore complete bell counter",
        )?;
        assert_eq!(disabled["quiet_active"], false);
        assert!(
            !disabled
                .as_object()
                .is_some_and(|m| m.contains_key("attention_count"))
        );
        assert_eq!(disabled["unread_count"], 19);
        assert_eq!(
            disabled["items"].as_array().map_or(0, Vec::len),
            20
        );

        let changed_legacy = checked(
            owner
                .client
                .rpc(
                    "save_notification_preferences",
                    json!({
                        "p_payload": {
                            "chat": false,
                            "forum": true,
                            "job_updates": true,
                            "reminders": true,
                        },
                        "p_expected_version": 1,
                    }),
                )
                .await?,
            "Original four-category API still works",
        )?;
        assert_eq!(changed_legacy["version"], 2);
        assert_eq!(preferences(&owner).await?["version"], 3);

        let last_message_id = messages
            .last()
            .and_then(|m| m["id"].as_str())
            .ok_or_else(|| QaError::new("last message missing id"))?;
        checked(
            fixture
                .service
                .from("notifications")
                .insert(json!({
                    "user_id": owner.id,
                    "kind": "chat_message",
                    "resource_id": last_message_id,
                }))
                .execute()
                .await?,
            "Disabled legacy category suppresses an otherwise authorized message",
        )?;
        assert_eq!(
            checked(
                owner.client.rpc_empty("notification_inbox").await?,
                "Optional suppression unchanged",
            )?["items"]
                .as_array()
                .map_or(0, Vec::len),
            20
        );

        checked(
            fixture
                .service
                .from("profiles")
                .update(json!({ "active": false }))
                .eq("id", &peer.id)
                .execute()
                .await?,
            "Suspend only own active-session fixture",
        )?;
        assert_eq!(
            peer.client
                .rpc_empty("attention_preferences")
                .await?
                .error_code(),
            Some("42501")
        );
        assert_eq!(
            save_attention(&peer, &base, 0).await?.error_code(),
            Some("42501")
        );
        assert_eq!(
            peer.client
                .rpc_empty("notification_inbox")
                .await?
                .error_code(),
            Some("42501")
        );

        let anonymous = fixture.anon_client()?;
        for name in ["attention_preferences", "notification_inbox"] {
            let denied = anonymous.rpc_empty(name).await?;
            assert!(denied.error.is_some());
            assert!(denied.data.is_none());
        }
        let denied_save = anonymous
            .rpc(
                "save_attention_preferences",
                json!({
                    "p_payload": base,
                    "p_expected_version": 0,
                }),
            )
            .await?;
        assert!(denied_save.error.is_some());
        assert!(denied_save.data.is_none());

        println!(
            "PASS actual Auth/password-only authentication/REST: own initial/versioned quiet settings, concurrent CAS, invalid/foreign/admin/anonymous/old-token boundaries, independent legacy four flags, current database-minute quiet counter3 of20, explicit read only, no deleted notifications and full counter after disabling. No email/push/scheduler claim."
        );
        Ok(())
    })
    .await
    .expect("api_attention failed");
}
