//! Ported from `scripts/calendar-global-api-check.mjs`.
//! Verifies Auth/password-only REST global calendar drafts/publication, idempotent
//! operations, CAS, 105 same-time paged rows, HTTPS/range validation, explicit edit
//! withdrawal, archive/recover, old-token guards, and personal event isolation.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use reqwest::Method;
use serde_json::{Value, json};

use crate::qa;
use crate::qa::api::{SupabaseClient, TestActor, checked, with_api_fixture};
use crate::qa::db::q;
use crate::qa::util::{QaError, random_uuid};

fn manage_args(id: Option<&str>, action: &str, version: i64, payload: Value, key: String) -> Value {
    json!({
        "p_id": id,
        "p_action": action,
        "p_expected_version": version,
        "p_request_id": key,
        "p_payload": payload,
    })
}

async fn list_events(who: &TestActor, suffix: &str, extra: Value) -> Result<Value, QaError> {
    let mut args = json!({
        "p_from": "2060-03-01T00:00Z",
        "p_to": "2060-04-10T00:00Z",
        "p_search": suffix,
    });
    if let (Some(base), Some(ext)) = (args.as_object_mut(), extra.as_object()) {
        for (k, v) in ext {
            base.insert(k.clone(), v.clone());
        }
    }
    checked(
        who.client.rpc("global_calendar_events", args).await?,
        "Current authorized calendar range",
    )
}

async fn mutate_event(who: &TestActor, request: Value) -> Result<Value, QaError> {
    checked(
        who.client.rpc("manage_global_event", request).await?,
        "Actual global calendar operation",
    )
}

/// Calls GoTrue `PUT /auth/v1/user` to update user metadata, mirroring
/// `client.auth.updateUser({ data })` in `@supabase/supabase-js`.
async fn update_user_metadata(client: &SupabaseClient, data: Value) -> Result<Value, QaError> {
    checked(
        client
            .request_json(
                Method::PUT,
                "/auth/v1/user",
                None,
                None,
                Some(json!({ "data": data })),
            )
            .await?,
        "Forge editable metadata",
    )
}

#[tokio::test]
async fn api_calendar_global() {
    if !qa::require_portal_test_mode("api_calendar_global") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let admin = fixture.actor("calendar-global-admin", "admin").await?;
        let manager = fixture.actor("calendar-global-manager", "management").await?;
        let teacher = fixture.actor("calendar-global-teacher", "lecturer").await?;
        let client = fixture.actor("calendar-global-client", "client").await?;
        let ids: Arc<Mutex<BTreeSet<String>>> = Arc::new(Mutex::new(BTreeSet::new()));

        let cleanup_fixture = Arc::clone(&fixture);
        let cleanup_ids = Arc::clone(&ids);
        let cleanup_teacher_id = teacher.id.clone();
        fixture.defer(async move {
            let seeded: Vec<String> = {
                cleanup_ids
                    .lock()
                    .expect("ids mutex")
                    .iter()
                    .cloned()
                    .collect()
            };
            if !seeded.is_empty() {
                let quoted = seeded.iter().map(|id| q(id)).collect::<Vec<_>>().join(",");
                cleanup_fixture
                    .sql(&format!(
                        "delete\n                     from public.global_events\n                     where id in ({quoted})"
                    ))
                    .await?;
            }
            checked(
                cleanup_fixture
                    .service
                    .from("personal_events")
                    .delete()
                    .eq("user_id", &cleanup_teacher_id)
                    .execute()
                    .await?,
                "Remove own private fixture",
            )?;
            Ok(())
        });

        let body = json!({
            "title": format!("Fictional calendar {}", fixture.suffix),
            "description": "Fictional <script> plain text",
            "link_url": "https://example.invalid/lesson",
            "starts_at": "2060-03-28T00:30:45Z",
            "ends_at": "2060-03-28T02:30:45Z",
            "time_zone": "Europe/Berlin",
        });

        // The current admin permission works on the password-only session below;
        // no MFA assurance gate is part of this API boundary.
        assert_eq!(
            teacher
                .client
                .rpc(
                    "manage_global_event",
                    manage_args(None, "save", 0, body.clone(), random_uuid()),
                )
                .await?
                .error_code(),
            Some("42501")
        );

        fixture.password_only(&admin.client).await?;
        fixture.password_only(&manager.client).await?;

        let create = manage_args(None, "save", 0, body.clone(), random_uuid());
        let mut event = mutate_event(&admin, create.clone()).await?;
        let event_id = event["id"]
            .as_str()
            .ok_or_else(|| QaError::new("created global event missing id"))?
            .to_owned();
        {
            ids.lock().expect("ids mutex").insert(event_id.clone());
        }
        assert_eq!(mutate_event(&admin, create.clone()).await?, event);
        assert_eq!(event["version"], json!(1));
        assert_eq!(event["published"], json!(false));

        assert_eq!(
            list_events(&teacher, &fixture.suffix, json!({}))
                .await?
                .get("items")
                .and_then(Value::as_array)
                .map(Vec::len),
            Some(0)
        );
        assert_eq!(
            list_events(&client, &fixture.suffix, json!({}))
                .await?
                .get("items")
                .and_then(Value::as_array)
                .map(Vec::len),
            Some(0)
        );
        assert_eq!(
            list_events(&admin, &fixture.suffix, json!({ "p_manage": true })).await?["items"][0]
                ["id"],
            json!(event_id)
        );

        assert_eq!(
            teacher
                .client
                .rpc(
                    "global_calendar_events",
                    json!({
                        "p_from": body["starts_at"],
                        "p_to": body["ends_at"],
                        "p_manage": true,
                    }),
                )
                .await?
                .error_code(),
            Some("42501")
        );
        assert_eq!(
            checked(
                teacher
                    .client
                    .from("global_events")
                    .select("id")
                    .eq("id", &event_id)
                    .execute()
                    .await?,
                "Direct RLS draft read",
            )?
            .as_array()
            .map(Vec::len),
            Some(0)
        );

        for link in [
            "http://example.invalid",
            "javascript:alert(1)",
            "https://secret@example.invalid",
            "https://example.invalid\\@evil.invalid",
            "https://example.invalid:99999",
            "https://example..invalid",
            "https://999.999.999.999",
        ] {
            let mut bad_body = body.clone();
            bad_body["link_url"] = json!(link);
            assert_eq!(
                admin
                    .client
                    .rpc(
                        "manage_global_event",
                        manage_args(Some(&event_id), "save", 1, bad_body, random_uuid()),
                    )
                    .await?
                    .error_code(),
                Some("22023")
            );
        }

        let event_version = event["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("event missing version"))?;
        let publication = manage_args(
            Some(&event_id),
            "publish",
            event_version,
            json!({}),
            random_uuid(),
        );
        event = mutate_event(&admin, publication.clone()).await?;
        assert_eq!(mutate_event(&admin, publication).await?, event);
        assert_eq!(
            list_events(&teacher, &fixture.suffix, json!({})).await?["items"][0]["description"],
            body["description"]
        );
        assert_eq!(
            list_events(&client, &fixture.suffix, json!({})).await?["items"][0]["id"],
            json!(event_id)
        );

        let v_before_race = event["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("event missing version before race"))?;
        let mut body_a = body.clone();
        body_a["description"] = json!("Fictional competing A");
        let mut body_b = body.clone();
        body_b["description"] = json!("Fictional competing B");
        let (comp_a, comp_b) = tokio::join!(
            admin.client.rpc(
                "manage_global_event",
                manage_args(
                    Some(&event_id),
                    "save",
                    v_before_race,
                    body_a,
                    random_uuid()
                ),
            ),
            manager.client.rpc(
                "manage_global_event",
                manage_args(
                    Some(&event_id),
                    "save",
                    v_before_race,
                    body_b,
                    random_uuid()
                ),
            ),
        );
        let competing = [comp_a?, comp_b?];
        assert_eq!(competing.iter().filter(|r| r.error.is_none()).count(), 1);
        let conflict = competing
            .iter()
            .find(|r| r.error.is_some())
            .ok_or_else(|| QaError::new("expected one competing conflict"))?;
        assert_eq!(conflict.error_code(), Some("40001"));
        event = competing
            .into_iter()
            .find(|r| r.error.is_none())
            .and_then(|r| r.data)
            .ok_or_else(|| QaError::new("expected one competing winner"))?;

        assert_eq!(
            list_events(&teacher, &fixture.suffix, json!({})).await?["items"]
                .as_array()
                .map(Vec::len),
            Some(0),
            "Edits explicitly withdraw publication"
        );

        let v = event["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("missing version"))?;
        event = mutate_event(
            &admin,
            manage_args(Some(&event_id), "publish", v, json!({}), random_uuid()),
        )
        .await?;
        let v = event["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("missing version"))?;
        event = mutate_event(
            &admin,
            manage_args(Some(&event_id), "unpublish", v, json!({}), random_uuid()),
        )
        .await?;
        assert_eq!(
            list_events(&teacher, &fixture.suffix, json!({})).await?["items"]
                .as_array()
                .map(Vec::len),
            Some(0)
        );
        let v = event["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("missing version"))?;
        event = mutate_event(
            &admin,
            manage_args(Some(&event_id), "archive", v, json!({}), random_uuid()),
        )
        .await?;
        assert!(
            event["archived_at"].as_str().is_some_and(|s| !s.is_empty()),
            "archived_at must be populated"
        );

        let v = event["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("missing version"))?;
        assert_eq!(
            admin
                .client
                .rpc(
                    "manage_global_event",
                    manage_args(Some(&event_id), "publish", v, json!({}), random_uuid()),
                )
                .await?
                .error_code(),
            Some("22023")
        );

        event = mutate_event(
            &admin,
            manage_args(Some(&event_id), "recover", v, json!({}), random_uuid()),
        )
        .await?;
        assert_eq!(event["published"], json!(false));
        assert_eq!(event["archived_at"], Value::Null);

        let mut rows = Vec::with_capacity(105);
        for n in 0..105 {
            let row_id = random_uuid();
            rows.push(json!({
                "id": row_id,
                "title": format!("Page {} {n}", fixture.suffix),
                "starts_at": body["starts_at"],
                "ends_at": body["ends_at"],
                "time_zone": "Europe/Berlin",
                "published": true,
                "updated_at": "2040-01-01T00:00Z",
            }));
        }
        {
            let mut guard = ids.lock().expect("ids mutex");
            for row in &rows {
                if let Some(id) = row["id"].as_str() {
                    guard.insert(id.to_owned());
                }
            }
        }
        checked(
            fixture
                .service
                .from("global_events")
                .insert(Value::Array(rows.clone()))
                .execute()
                .await?,
            "Seed own same-time native pages",
        )?;

        let mut seen: Vec<String> = Vec::new();
        let mut cursor: Value = Value::Null;
        loop {
            let page = list_events(
                &teacher,
                &fixture.suffix,
                json!({
                    "p_search": format!("Page {}", fixture.suffix),
                    "p_limit": 50,
                    "p_before_at": cursor.get("at").cloned().unwrap_or(Value::Null),
                    "p_before_id": cursor.get("id").cloned().unwrap_or(Value::Null),
                }),
            )
            .await?;
            let items = page["items"]
                .as_array()
                .ok_or_else(|| QaError::new("calendar page items must be array"))?;
            assert!(items.len() <= 50);
            for row in items {
                let id = row["id"]
                    .as_str()
                    .ok_or_else(|| QaError::new("calendar item missing id"))?;
                seen.push(id.to_owned());
            }
            assert_eq!(page["has_more"], json!(!page["next_cursor"].is_null()));
            cursor = page["next_cursor"].clone();
            if cursor.is_null() {
                break;
            }
        }
        let mut expected_ids: Vec<String> = rows
            .iter()
            .filter_map(|row| row["id"].as_str().map(str::to_owned))
            .collect();
        expected_ids.sort();
        expected_ids.reverse();
        assert_eq!(seen, expected_ids);

        assert_eq!(
            teacher
                .client
                .rpc(
                    "global_calendar_events",
                    json!({
                        "p_from": "2060-01-01T00:00Z",
                        "p_to": "2061-01-01T00:00Z",
                    }),
                )
                .await?
                .error_code(),
            Some("22023")
        );

        checked(
            teacher
                .client
                .from("personal_events")
                .insert(json!({
                    "user_id": teacher.id,
                    "title": format!("PRIVATE {}", fixture.suffix),
                    "starts_at": body["starts_at"],
                    "ends_at": body["ends_at"],
                }))
                .execute()
                .await?,
            "Own private appointment",
        )?;
        assert_eq!(
            checked(
                admin
                    .client
                    .from("personal_events")
                    .select("id")
                    .eq("user_id", &teacher.id)
                    .execute()
                    .await?,
                "password-only authentication admin cannot read foreign personal event",
            )?,
            json!([])
        );
        assert!(
            !list_events(&admin, &fixture.suffix, json!({ "p_manage": true })).await?["items"]
                .as_array()
                .ok_or_else(|| QaError::new("admin manage items must be array"))?
                .iter()
                .any(|row| {
                    row["title"]
                        .as_str()
                        .is_some_and(|title| title.starts_with("PRIVATE"))
                })
        );

        checked(
            admin
                .client
                .rpc(
                    "set_account_roles",
                    json!({
                        "p_user_id": manager.id,
                        "p_roles": ["guest"],
                    }),
                )
                .await?,
            "Revoke own manager role",
        )?;
        let v = event["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("missing event version"))?;
        assert_eq!(
            manager
                .client
                .rpc(
                    "manage_global_event",
                    manage_args(Some(&event_id), "publish", v, json!({}), random_uuid()),
                )
                .await?
                .error_code(),
            Some("42501")
        );

        update_user_metadata(
            &teacher.client,
            json!({ "role": "admin", "roles": ["admin"] }),
        )
        .await?;
        assert_eq!(
            teacher
                .client
                .rpc(
                    "manage_global_event",
                    manage_args(Some(&event_id), "publish", v, json!({}), random_uuid()),
                )
                .await?
                .error_code(),
            Some("42501")
        );

        checked(
            fixture
                .service
                .from("profiles")
                .update(json!({ "active": false }))
                .eq("id", &client.id)
                .execute()
                .await?,
            "Suspend own active session",
        )?;
        assert_eq!(
            client
                .client
                .rpc(
                    "global_calendar_events",
                    json!({
                        "p_from": body["starts_at"],
                        "p_to": body["ends_at"],
                    }),
                )
                .await?
                .error_code(),
            Some("42501")
        );

        let anonymous = fixture.anon_client()?;
        assert!(
            anonymous
                .rpc(
                    "global_calendar_events",
                    json!({
                        "p_from": body["starts_at"],
                        "p_to": body["ends_at"],
                    }),
                )
                .await?
                .error
                .is_some()
        );
        assert!(
            anonymous
                .rpc("manage_global_event", create)
                .await?
                .error
                .is_some()
        );
        assert!(
            teacher
                .client
                .schema("private")
                .from("global_event_requests")
                .select("*")
                .execute()
                .await?
                .error
                .is_some()
        );

        println!(
            "PASS actual Auth/password-only authentication/REST global calendar: private drafts/current publication, idempotent operations, CAS,105same-time paged rows, HTTPS/range validation, explicit edit withdrawal, archive/recover, old-token role/suspension/metadata/anonymous guards and no foreign private calendar bypass."
        );
        Ok(())
    })
    .await
    .expect("api_calendar_global failed");
}
