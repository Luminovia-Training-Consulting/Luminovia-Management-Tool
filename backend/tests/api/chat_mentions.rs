//! Ported from `scripts/chat-mentions-api-check.mjs`.
//! Actual password sessions, password-only authentication and HTTP APIs. Only the canonical disposable stack.

use crate::qa::api::{ApiResponse, TestActor, checked, with_api_fixture};
use crate::qa::db::q;
use crate::qa::require_portal_test_mode;
use crate::qa::util::{QaError, random_uuid};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::str::FromStr;
use std::sync::{Arc, Mutex};

fn quoted_csv<'a>(ids: impl IntoIterator<Item = &'a str>) -> String {
    ids.into_iter().map(q).collect::<Vec<_>>().join(",")
}

fn required_str<'a>(val: &'a Value, label: &str) -> Result<&'a str, QaError> {
    val.as_str()
        .ok_or_else(|| QaError::new(format!("{label}: expected string, got {val}")))
}

fn maybe_single(resp: ApiResponse<Value>, label: &str) -> Result<Option<Value>, QaError> {
    let data = checked(resp, label)?;
    let arr = data
        .as_array()
        .ok_or_else(|| QaError::new(format!("{label}: expected array, got {data}")))?;
    match arr.len() {
        0 => Ok(None),
        1 => Ok(Some(arr[0].clone())),
        n => Err(QaError::new(format!(
            "{label}: expected at most 1 row, got {n}"
        ))),
    }
}

fn parse_timestamp_ns(raw: &str) -> Result<i128, QaError> {
    jiff::Timestamp::from_str(raw)
        .map(|ts| ts.as_nanosecond())
        .map_err(|err| QaError::new(format!("Invalid timestamp {raw:?}: {err}")))
}

#[tokio::test]
async fn api_chat_mentions() {
    if !require_portal_test_mode("api_chat_mentions") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let author = fixture.actor("mention-author", "lecturer").await?;
        let target = fixture.actor("mention-target", "lecturer").await?;
        let peer = fixture.actor("mention-peer", "lecturer").await?;
        let outsider = fixture.actor("mention-outsider", "lecturer").await?;
        let admin = fixture.actor("mention-admin", "admin").await?;

        let users = vec![
            author.id.clone(),
            target.id.clone(),
            peer.id.clone(),
            outsider.id.clone(),
            admin.id.clone(),
        ];
        let rooms: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));

        {
            let cleanup_fixture = Arc::clone(&fixture);
            let cleanup_users = users.clone();
            let rooms_ref = Arc::clone(&rooms);
            fixture.defer(async move {
                let local_rooms = { rooms_ref.lock().expect("rooms mutex").clone() };
                let people = quoted_csv(cleanup_users.iter().map(String::as_str));
                cleanup_fixture
                    .sql(&format!(
                        "delete\n                   from public.notifications\n                   where user_id in ({people});"
                    ))
                    .await?;
                if !local_rooms.is_empty() {
                    let owned = quoted_csv(local_rooms.iter().map(String::as_str));
                    cleanup_fixture
                        .sql(&format!(
                            "begin;delete from public.message_reactions where message_id in(select id from public.messages where room_id in({owned}));delete from public.chat_message_revisions where message_id in(select id from public.messages where room_id in({owned}));delete from public.messages where room_id in({owned});delete from public.chat_members where room_id in({owned});delete from public.chat_rooms where id in({owned});commit;"
                        ))
                        .await?;
                }
                Ok(())
            });
        }

        let room_val = checked(
            author
                .client
                .rpc(
                    "create_chat_group",
                    json!({
                        "p_title": "Fictional actual mention team",
                        "p_member_ids": [target.id, peer.id],
                        "p_kind": "topic",
                    }),
                )
                .await?,
            "Create real member-owned group",
        )?;
        let room = required_str(&room_val, "create_chat_group")?.to_owned();
        rooms.lock().expect("rooms mutex").push(room.clone());

        let args = |body: &str, ids: &[&str], key: String| {
            json!({
                "p_room_id": room,
                "p_body": body,
                "p_document_id": Value::Null,
                "p_client_id": key,
                "p_mention_ids": ids,
            })
        };
        let history = |who: &TestActor| {
            let client = who.client.clone();
            let room_id = room.clone();
            async move {
                checked(
                    client
                        .rpc(
                            "chat_messages_with_mentions",
                            json!({ "p_room_id": room_id }),
                        )
                        .await?,
                    "Read current authorized structured history",
                )
            }
        };
        let inbox = |who: &TestActor| {
            let client = who.client.clone();
            async move {
                checked(
                    client
                        .rpc("notification_inbox", json!({ "p_limit": 100 }))
                        .await?,
                    "Read actual recipient inbox",
                )
            }
        };
        // Select by scoped message resource through the recipient's own RLS, not by a
        // title that may be redacted or collide with another committed group message.
        let notification = |who: &TestActor, message: &str| {
            let client = who.client.clone();
            let msg_id = message.to_owned();
            async move {
                maybe_single(
                    client
                        .from("notifications")
                        .select("*")
                        .eq("resource_id", &msg_id)
                        .eq("kind", "chat_message")
                        .execute()
                        .await?,
                    "Read own exact message notice",
                )
            }
        };

        let mut checks = 0_u32;
        let mut pass = |name: &str| {
            checks += 1;
            println!("PASS {name}");
        };

        let candidates = checked(
            author
                .client
                .rpc("chat_mention_candidates", json!({ "p_room_id": room }))
                .await?,
            "Actual current-member picker",
        )?;
        let candidate_ids: BTreeSet<String> = candidates
            .as_array()
            .ok_or_else(|| QaError::new("candidates must be an array"))?
            .iter()
            .filter_map(|m| m["user_id"].as_str().map(str::to_owned))
            .collect();
        assert_eq!(
            candidate_ids,
            BTreeSet::from([target.id.clone(), peer.id.clone()])
        );

        assert_eq!(
            outsider
                .client
                .rpc("chat_mention_candidates", json!({ "p_room_id": room }))
                .await?
                .error_code(),
            Some("42501")
        );
        assert_eq!(
            author
                .client
                .rpc(
                    "send_message_with_mentions",
                    args("Forbidden foreign target", &[&outsider.id], random_uuid()),
                )
                .await?
                .error_code(),
            Some("42501")
        );
        assert_eq!(
            author
                .client
                .rpc(
                    "send_message_with_mentions",
                    args(
                        "Forbidden duplicate",
                        &[&target.id, &target.id],
                        random_uuid()
                    ),
                )
                .await?
                .error_code(),
            Some("22023")
        );

        let send_args = args("Fictional actual <script> mention", &[&target.id], random_uuid());
        let first_val = checked(
            author
                .client
                .rpc("send_message_with_mentions", send_args.clone())
                .await?,
            "Actually send structured mention",
        )?;
        let first = required_str(&first_val, "first mention message")?.to_owned();
        assert_eq!(
            checked(
                author
                    .client
                    .rpc("send_message_with_mentions", send_args.clone())
                    .await?,
                "Retry actual send",
            )?,
            first_val
        );
        let mut tampered_send = send_args.clone();
        if let Some(obj) = tampered_send.as_object_mut() {
            obj.insert("p_mention_ids".to_owned(), json!([peer.id]));
        }
        assert_eq!(
            author
                .client
                .rpc("send_message_with_mentions", tampered_send)
                .await?
                .error_code(),
            Some("22023")
        );

        let history_rows = history(&author).await?;
        let mut row = history_rows
            .as_array()
            .and_then(|arr| arr.iter().find(|m| m["id"].as_str() == Some(&first)))
            .cloned()
            .ok_or_else(|| QaError::new("Sent message missing from history"))?;
        assert_eq!(row["content_version"], 1);
        let row_mention_ids: Vec<&str> = row["mentions"]
            .as_array()
            .ok_or_else(|| QaError::new("mentions must be an array"))?
            .iter()
            .filter_map(|m| m["user_id"].as_str())
            .collect();
        assert_eq!(row_mention_ids, vec![target.id.as_str()]);

        let first_notice = notification(&target, &first)
            .await?
            .ok_or_else(|| QaError::new("firstNotice must exist"))?;
        let first_notice_id = required_str(&first_notice["id"], "firstNotice.id")?.to_owned();
        let inbox_page = inbox(&target).await?;
        let visible_notice = inbox_page["items"]
            .as_array()
            .and_then(|arr| {
                arr.iter()
                    .find(|item| item["id"].as_str() == Some(&first_notice_id))
            });
        assert_eq!(
            visible_notice.and_then(|n| n["href"].as_str()),
            Some(format!("/chats?room={room}").as_str())
        );
        pass("actual Auth/current-member picker, structured send and exact retry binding");

        let ordinary_val = checked(
            author
                .client
                .rpc(
                    "send_message",
                    json!({
                        "p_room_id": room,
                        "p_body": "Fictional ordinary before first mention",
                        "p_client_id": random_uuid(),
                    }),
                )
                .await?,
            "Existing headless send remains functional",
        )?;
        let ordinary = required_str(&ordinary_val, "ordinary message")?.to_owned();
        let initial = notification(&target, &ordinary)
            .await?
            .ok_or_else(|| QaError::new("initial notification must exist"))?;
        let initial_id = required_str(&initial["id"], "initial.id")?.to_owned();
        checked(
            target
                .client
                .rpc(
                    "mark_notifications",
                    json!({
                        "p_ids": [initial_id],
                        "p_read": true,
                    }),
                )
                .await?,
            "Actually read general chat notice",
        )?;
        let read = notification(&target, &ordinary)
            .await?
            .ok_or_else(|| QaError::new("read notification must exist"))?;
        assert!(!read["read_at"].is_null());

        checked(
            target
                .client
                .rpc(
                    "mark_chat_read",
                    json!({ "p_room_id": room, "p_muted": true }),
                )
                .await?,
            "Mute room through actual API",
        )?;

        let edit_args = json!({
            "p_message_id": ordinary,
            "p_body": "Fictional first explicit revision mention",
            "p_expected_version": 1,
            "p_client_id": random_uuid(),
            "p_mention_ids": [target.id],
        });
        let edited = checked(
            author
                .client
                .rpc("edit_message_with_mentions", edit_args.clone())
                .await?,
            "First mention renews read notice in muted room",
        )?;
        let renewed = notification(&target, &ordinary)
            .await?
            .ok_or_else(|| QaError::new("renewed notification must exist"))?;
        assert_eq!(renewed["id"], initial["id"]);
        assert_eq!(renewed["read_at"], Value::Null);
        let renewed_ts =
            parse_timestamp_ns(required_str(&renewed["created_at"], "renewed.created_at")?)?;
        let initial_ts =
            parse_timestamp_ns(required_str(&initial["created_at"], "initial.created_at")?)?;
        assert!(renewed_ts >= initial_ts);

        checked(
            target
                .client
                .rpc(
                    "mark_notifications",
                    json!({
                        "p_ids": [initial["id"]],
                        "p_read": true,
                    }),
                )
                .await?,
            "Read first actual mention once",
        )?;
        let once = notification(&target, &ordinary)
            .await?
            .ok_or_else(|| QaError::new("once notification must exist"))?;
        assert_eq!(
            checked(
                author
                    .client
                    .rpc("edit_message_with_mentions", edit_args.clone())
                    .await?,
                "Retry exact edit",
            )?,
            edited
        );
        assert_eq!(notification(&target, &ordinary).await?, Some(once.clone()));

        let mut version = 2_i64;
        for ids in [vec![target.id.clone()], Vec::new(), vec![target.id.clone()]] {
            let result = checked(
                author
                    .client
                    .rpc(
                        "edit_message_with_mentions",
                        json!({
                            "p_message_id": ordinary,
                            "p_body": format!("Fictional revision {version}"),
                            "p_expected_version": version,
                            "p_client_id": random_uuid(),
                            "p_mention_ids": ids,
                        }),
                    )
                    .await?,
                "Committed repeat/removal/re-add never renews again",
            )?;
            version = result["version"]
                .as_i64()
                .ok_or_else(|| QaError::new("edited result missing version"))?;
            assert_eq!(notification(&target, &ordinary).await?, Some(once.clone()));
        }

        let mut stale_edit = edit_args.clone();
        if let Some(obj) = stale_edit.as_object_mut() {
            obj.insert("p_client_id".to_owned(), json!(random_uuid()));
        }
        assert_eq!(
            author
                .client
                .rpc("edit_message_with_mentions", stale_edit.clone())
                .await?
                .error_code(),
            Some("40001")
        );
        assert_eq!(
            peer.client
                .rpc("edit_message_with_mentions", stale_edit)
                .await?
                .error_code(),
            Some("42501")
        );
        pass(
            "real first-general-read to first-mention renewal, preserved read state on retry/edit/remove-readd and exact CAS/ownership denials",
        );

        let preferences = checked(
            target.client.rpc_empty("notification_preferences").await?,
            "Read actual category preferences",
        )?;
        checked(
            target
                .client
                .rpc(
                    "save_notification_preferences",
                    json!({
                        "p_expected_version": preferences["version"],
                        "p_payload": {
                            "chat": false,
                            "forum": preferences["forum"],
                            "job_updates": preferences["job_updates"],
                            "reminders": preferences["reminders"],
                        },
                    }),
                )
                .await?,
            "Disable global optional chat notices",
        )?;
        let suppressed_val = checked(
            author
                .client
                .rpc(
                    "send_message_with_mentions",
                    args(
                        "Fictional suppressed explicit mention",
                        &[&target.id],
                        random_uuid(),
                    ),
                )
                .await?,
            "Send is persisted while recipient notices are disabled",
        )?;
        let suppressed = required_str(&suppressed_val, "suppressed message")?.to_owned();
        assert_eq!(notification(&target, &suppressed).await?, None);
        let suppressed_row = history(&author)
            .await?
            .as_array()
            .and_then(|arr| {
                arr.iter()
                    .find(|m| m["id"].as_str() == Some(&suppressed))
                    .cloned()
            })
            .ok_or_else(|| QaError::new("Suppressed message missing from history"))?;
        assert_eq!(
            suppressed_row["mentions"].as_array().map_or(0, Vec::len),
            1
        );
        pass("room mute does not suppress explicit mention but global chat opt-out suppresses notice");

        checked(
            author
                .client
                .rpc(
                    "manage_chat_member",
                    json!({
                        "p_room_id": room,
                        "p_user_id": target.id,
                        "p_remove": true,
                    }),
                )
                .await?,
            "Remove current mention recipient",
        )?;
        assert_eq!(
            target
                .client
                .rpc(
                    "chat_messages_with_mentions",
                    json!({ "p_room_id": room }),
                )
                .await?
                .error_code(),
            Some("42501")
        );
        assert_eq!(
            author
                .client
                .rpc("send_message_with_mentions", send_args)
                .await?
                .error_code(),
            Some("42501")
        );
        let fresh_candidates = checked(
            author
                .client
                .rpc("chat_mention_candidates", json!({ "p_room_id": room }))
                .await?,
            "Fresh candidates after removal",
        )?;
        assert!(
            !fresh_candidates
                .as_array()
                .is_some_and(|arr| arr.iter().any(|m| m["user_id"].as_str() == Some(&target.id)))
        );
        row = history(&author)
            .await?
            .as_array()
            .and_then(|arr| arr.iter().find(|m| m["id"].as_str() == Some(&first)).cloned())
            .ok_or_else(|| QaError::new("First message missing from history"))?;
        assert_eq!(row["mentions"], json!([]));

        let dm_val = checked(
            author
                .client
                .rpc("create_dm", json!({ "p_user_id": peer.id }))
                .await?,
            "Existing profile-DM API remains connected",
        )?;
        let dm = required_str(&dm_val, "create_dm")?.to_owned();
        rooms.lock().expect("rooms mutex").push(dm.clone());
        checked(
            author
                .client
                .rpc(
                    "send_message_with_mentions",
                    json!({
                        "p_room_id": dm,
                        "p_body": "Fictional private mention",
                        "p_document_id": Value::Null,
                        "p_client_id": random_uuid(),
                        "p_mention_ids": [peer.id],
                    }),
                )
                .await?,
            "Real private direct message mention",
        )?;
        fixture.password_only(&admin.client).await?;
        assert_eq!(
            admin
                .client
                .rpc("chat_messages_with_mentions", json!({ "p_room_id": dm }))
                .await?
                .error_code(),
            Some("42501")
        );
        let dm_history = checked(
            author
                .client
                .rpc("chat_messages_with_mentions", json!({ "p_room_id": dm }))
                .await?,
            "Private DM has no moderation bypass",
        )?;
        assert!(
            dm_history
                .as_array()
                .is_some_and(|arr| arr.iter().all(|m| m["can_moderate"] == json!(false)))
        );
        pass(
            "actual old-token revocation and password-only authentication administrator isolation from foreign direct messages",
        );

        let peer_msg_val = checked(
            peer.client
                .rpc(
                    "send_message_with_mentions",
                    args(
                        "Fictional moderator-removable group contribution",
                        &[],
                        random_uuid(),
                    ),
                )
                .await?,
            "Peer posts to owned group",
        )?;
        let peer_message = required_str(&peer_msg_val, "peerMessage")?.to_owned();
        let peer_row = history(&author)
            .await?
            .as_array()
            .and_then(|arr| {
                arr.iter()
                    .find(|m| m["id"].as_str() == Some(&peer_message))
                    .cloned()
            })
            .ok_or_else(|| QaError::new("peerMessage missing from history"))?;
        assert_eq!(peer_row["can_moderate"], true);

        checked(
            author
                .client
                .rpc("delete_message", json!({ "p_message_id": peer_message }))
                .await?,
            "Existing authorized owner moderation API",
        )?;
        let deleted = history(&author)
            .await?
            .as_array()
            .and_then(|arr| {
                arr.iter()
                    .find(|m| m["id"].as_str() == Some(&peer_message))
                    .cloned()
            })
            .ok_or_else(|| QaError::new("deleted peerMessage missing from history"))?;
        assert_eq!(deleted["body"], "");
        assert_eq!(deleted["mentions"], json!([]));
        assert!(!deleted["deleted_at"].is_null());
        assert!(
            outsider
                .client
                .schema("private")
                .from("chat_mention_versions")
                .select("*")
                .execute()
                .await?
                .error
                .is_some()
        );

        // The live inbox filters resources the recipient can no longer open; the stored notice remains auditably retained.
        let stale_notice = inbox(&target)
            .await?
            ["items"]
            .as_array()
            .and_then(|arr| {
                arr.iter()
                    .find(|item| item["id"].as_str() == Some(&first_notice_id))
                    .cloned()
            });
        assert_eq!(stale_notice, None);
        assert_eq!(
            fixture
                .sql(&format!(
                    "select count(*) from public.notifications where id={}\n               and user_id={} and resource_id={}",
                    q(&first_notice_id),
                    q(&target.id),
                    q(&first),
                ))
                .await?,
            "1",
            "The source notice remains retained while its removed chat target is hidden"
        );
        pass("removed chat notices are hidden without deleting retained rows; private mention history stays inaccessible");
        println!("{checks} actual Auth/password-only authentication/REST structured mention groups passed.");
        Ok(())
    })
    .await
    .expect("api_chat_mentions failed");
}
