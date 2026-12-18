//! Ported from `scripts/workbench-api-check.mjs`.
//! Actual disposable Auth/REST task privacy, CAS, bulk, workflows and source revocation.

use crate::qa::api::{TestActor, checked, with_api_fixture};
use crate::qa::db::q;
use crate::qa::require_portal_test_mode;
use crate::qa::util::{QaError, random_uuid};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

async fn task_list(who: &TestActor) -> Result<Vec<Value>, QaError> {
    let val = checked(who.client.rpc_empty("work_tasks").await?, "read work_tasks")?;
    Ok(val["items"]
        .as_array()
        .expect("work_tasks.items must be an array")
        .clone())
}

#[tokio::test]
async fn api_workbench() {
    if !require_portal_test_mode("api_workbench") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let owner = fixture.actor("workbench-owner", "lecturer").await?;
        let peer = fixture.actor("workbench-peer", "lecturer").await?;
        let admin = fixture.actor("workbench-admin", "admin").await?;
        let users = [owner.id.clone(), peer.id.clone(), admin.id.clone()];
        let room_slot: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        let topic = random_uuid();

        {
            let cleanup_fixture = fixture.clone();
            let users_cleanup = users.clone();
            let room_cleanup = Arc::clone(&room_slot);
            let topic_cleanup = topic.clone();
            fixture.defer(async move {
                let user_refs: Vec<&str> = users_cleanup.iter().map(String::as_str).collect();
                checked(
                    cleanup_fixture
                        .service
                        .from("notifications")
                        .delete()
                        .in_list("user_id", &user_refs)
                        .execute()
                        .await?,
                    "Remove owned task notices",
                )?;
                let users_sql = users_cleanup
                    .iter()
                    .map(|u| q(u))
                    .collect::<Vec<_>>()
                    .join(",");
                cleanup_fixture
                    .sql(&format!(
                        "delete from private.work_task_history where task_id in(select id from private.work_tasks where creator_id in({users_sql}));delete from private.work_template_runs where user_id in({users_sql});delete from private.work_tasks where creator_id in({users_sql});delete from private.work_task_templates where creator_id in({users_sql});"
                    ))
                    .await?;
                let maybe_room = {
                    let guard = room_cleanup.lock().expect("room mutex");
                    guard.clone()
                };
                if let Some(r) = maybe_room {
                    let rq = q(&r);
                    cleanup_fixture
                        .sql(&format!(
                            "delete from public.chat_message_revisions where message_id in(select id from public.messages where room_id={rq});delete from public.message_reactions where message_id in(select id from public.messages where room_id={rq});delete from public.messages where room_id={rq};delete from public.chat_members where room_id={rq};delete from public.chat_rooms where id={rq}"
                        ))
                        .await?;
                }
                checked(
                    cleanup_fixture
                        .service
                        .from("topics")
                        .delete()
                        .eq("id", &topic_cleanup)
                        .execute()
                        .await?,
                    "Remove exact favourite topic",
                )?;
                Ok(())
            });
        }

        let base_payload = json!({
            "title": "Fictional private follow-up",
            "description": "Authored task text",
            "state": "open",
            "due_at": Value::Null,
            "time_zone": "Australia/Brisbane",
            "scope": "private",
            "assignee_id": owner.id,
            "source_message_id": Value::Null,
        });

        let create_task = |extra: Value, client_id: String| {
            let client = owner.client.clone();
            let mut merged = base_payload.clone();
            if let Some(obj) = extra.as_object() {
                for (k, v) in obj {
                    merged[k] = v.clone();
                }
            }
            async move {
                checked(
                    client
                        .rpc(
                            "save_work_task",
                            json!({
                                "p_id": Value::Null,
                                "p_payload": merged,
                                "p_expected_version": 0,
                                "p_client_id": client_id,
                            }),
                        )
                        .await?,
                    "Create own real task",
                )
            }
        };

        // Operations tasks from other fixtures may be legitimately visible to an admin.
        let (peer_before_res, admin_before_res) =
            tokio::join!(task_list(&peer), task_list(&admin));
        let peer_before = peer_before_res?;
        let admin_before = admin_before_res?;

        let request = random_uuid();
        let task = create_task(json!({}), request.clone()).await?;
        let repeated = create_task(json!({}), request).await?;
        assert_eq!(task["id"], repeated["id"]);
        let task_id = task["id"]
            .as_str()
            .expect("task id must be string")
            .to_owned();

        assert_eq!(
            checked(
                owner
                    .client
                    .rpc("work_task_detail", json!({ "p_id": task_id }))
                    .await?,
                "owner task detail",
            )?["id"],
            task["id"]
        );
        assert_eq!(
            checked(
                peer.client
                    .rpc("work_task_detail", json!({ "p_id": task_id }))
                    .await?,
                "peer task detail",
            )?,
            Value::Null
        );
        assert_eq!(
            checked(
                admin
                    .client
                    .rpc("work_task_detail", json!({ "p_id": task_id }))
                    .await?,
                "admin task detail",
            )?,
            Value::Null
        );

        assert!(
            task_list(&owner)
                .await?
                .iter()
                .any(|item| item["id"] == task["id"])
        );
        assert_eq!(task_list(&peer).await?, peer_before);
        assert_eq!(task_list(&admin).await?, admin_before);

        let mut doing_payload = base_payload.clone();
        doing_payload["state"] = json!("doing");
        let mut done_payload = base_payload.clone();
        done_payload["state"] = json!("done");
        let (s1, s2) = tokio::join!(
            owner.client.rpc(
                "save_work_task",
                json!({
                    "p_id": task_id,
                    "p_payload": doing_payload,
                    "p_expected_version": task["version"],
                    "p_client_id": Value::Null,
                }),
            ),
            owner.client.rpc(
                "save_work_task",
                json!({
                    "p_id": task_id,
                    "p_payload": done_payload,
                    "p_expected_version": task["version"],
                    "p_client_id": Value::Null,
                }),
            ),
        );
        let saves = [s1?, s2?];
        assert_eq!(saves.iter().filter(|r| r.error.is_none()).count(), 1);
        assert_eq!(
            saves
                .iter()
                .find(|r| r.error.is_some())
                .expect("expected CAS conflict")
                .error_code(),
            Some("40001")
        );

        let other = create_task(json!({ "title": "Fictional second task" }), random_uuid()).await?;
        let updated = task_list(&owner)
            .await?
            .into_iter()
            .find(|t| t["id"] == task["id"])
            .expect("updated task in owner list");

        let rejected = owner
            .client
            .rpc(
                "bulk_work_task_state",
                json!({
                    "p_items": [
                        { "id": updated["id"], "version": updated["version"] },
                        { "id": other["id"], "version": 999 },
                    ],
                    "p_state": "done",
                }),
            )
            .await?;
        assert_eq!(rejected.error_code(), Some("40001"));
        assert_eq!(
            task_list(&owner)
                .await?
                .into_iter()
                .find(|t| t["id"] == other["id"])
                .expect("second task in owner list")["state"],
            "open"
        );

        checked(
            owner
                .client
                .rpc(
                    "bulk_work_task_state",
                    json!({
                        "p_items": [
                            { "id": updated["id"], "version": updated["version"] },
                            { "id": other["id"], "version": other["version"] },
                        ],
                        "p_state": "done",
                    }),
                )
                .await?,
            "Commit whole bulk batch",
        )?;

        assert_eq!(
            checked(
                owner
                    .client
                    .rpc("work_task_history", json!({ "p_id": task_id }))
                    .await?,
                "owner task history",
            )?
            .as_array()
            .expect("history must be an array")
            .len(),
            3
        );
        assert_eq!(
            peer.client
                .rpc("work_task_history", json!({ "p_id": task_id }))
                .await?
                .error_code(),
            Some("42501")
        );

        let template = checked(
            owner
                .client
                .rpc(
                    "save_work_template",
                    json!({
                        "p_id": Value::Null,
                        "p_payload": {
                            "title": "Fictional workflow",
                            "shared": false,
                            "archived": false,
                            "items": [
                                { "title": "Check material", "days": 1 },
                                { "title": "Contact client", "days": 2 },
                            ],
                        },
                        "p_expected_version": 0,
                    }),
                )
                .await?,
            "Create workflow rows",
        )?;
        let apply_request = random_uuid();
        let applied = checked(
            owner
                .client
                .rpc(
                    "apply_work_template",
                    json!({
                        "p_id": template["id"],
                        "p_expected_version": template["version"],
                        "p_client_id": apply_request,
                    }),
                )
                .await?,
            "apply work template",
        )?;
        assert_eq!(
            checked(
                owner
                    .client
                    .rpc(
                        "apply_work_template",
                        json!({
                            "p_id": template["id"],
                            "p_expected_version": template["version"],
                            "p_client_id": apply_request,
                        }),
                    )
                    .await?,
                "idempotent apply work template",
            )?,
            applied
        );
        assert_eq!(
            applied
                .as_array()
                .expect("applied tasks must be an array")
                .len(),
            2
        );

        checked(
            fixture
                .service
                .from("topics")
                .insert(json!({
                    "id": topic,
                    "label_de": "Fictional API favourite",
                    "label_en": "Fictional API favourite",
                    "kind": "topic",
                }))
                .execute()
                .await?,
            "insert favourite topic",
        )?;
        checked(
            owner
                .client
                .rpc(
                    "set_favourite",
                    json!({
                        "p_kind": "topic",
                        "p_id": topic,
                        "p_enabled": true,
                    }),
                )
                .await?,
            "set favourite",
        )?;
        assert_eq!(
            checked(
                owner.client.rpc_empty("my_favourites").await?,
                "owner favourites",
            )?["items"][0]["id"]
                .as_str(),
            Some(topic.as_str())
        );
        assert_eq!(
            checked(
                peer.client.rpc_empty("my_favourites").await?,
                "peer favourites",
            )?["items"],
            json!([])
        );

        let room_val = checked(
            owner
                .client
                .rpc("create_dm", json!({ "p_user_id": peer.id }))
                .await?,
            "create_dm",
        )?;
        let room_id = room_val
            .as_str()
            .expect("room id must be string")
            .to_owned();
        *room_slot.lock().expect("room mutex") = Some(room_id.clone());

        let message = checked(
            owner
                .client
                .rpc(
                    "send_message",
                    json!({
                        "p_room_id": room_id,
                        "p_body": "CONFIDENTIAL CHAT TEXT",
                        "p_client_id": random_uuid(),
                    }),
                )
                .await?,
            "send_message",
        )?;
        let source = message
            .as_str()
            .map(str::to_owned)
            .or_else(|| message["id"].as_str().map(str::to_owned))
            .expect("message id must be string");

        let linked = create_task(
            json!({
                "title": "Private linked action",
                "source_message_id": source,
            }),
            random_uuid(),
        )
        .await?;
        assert_eq!(linked["source_message_id"].as_str(), Some(source.as_str()));
        assert_eq!(linked["source_room_id"].as_str(), Some(room_id.as_str()));
        assert!(!linked.to_string().contains("CONFIDENTIAL CHAT TEXT"));

        checked(
            fixture
                .service
                .from("chat_members")
                .update(json!({ "removed_at": jiff::Timestamp::now().to_string() }))
                .eq("room_id", &room_id)
                .eq("user_id", &owner.id)
                .execute()
                .await?,
            "remove owner from chat room",
        )?;
        assert!(
            !task_list(&owner)
                .await?
                .iter()
                .any(|t| t["id"] == linked["id"])
        );
        assert_eq!(
            owner
                .client
                .rpc("work_task_history", json!({ "p_id": linked["id"] }))
                .await?
                .error_code(),
            Some("42501")
        );

        println!(
            "PASS actual Auth/REST private task ownership/admin isolation, stable create retries, CAS, atomic bulk rollback/commit/history, workflow row application, personal favourites and chat-source access revocation"
        );
        Ok(())
    })
    .await
    .expect("api_workbench failed");
}
