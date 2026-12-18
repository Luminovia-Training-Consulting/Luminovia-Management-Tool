//! Ported from `scripts/notification-delivery-api-check.mjs`.
//! Actual Auth/REST: email channel ownership, compare-and-swap and worker ACLs.

use reqwest::Method;
use serde_json::{Map, Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::api::{SupabaseClient, TestActor, checked, with_api_fixture};
use crate::qa::db::q;
use crate::qa::util::random_uuid;

fn is_lower_uuid_pattern(value: &str) -> bool {
    value.len() == 36
        && value
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f' | b'-'))
}

/// Private helper mirroring `client.auth.updateUser({ data })` via `PUT /auth/v1/user`.
async fn update_user_metadata(actor: &TestActor, data: Value) -> Result<Value, QaError> {
    checked(
        actor
            .client
            .request_json(
                Method::PUT,
                "/auth/v1/user",
                None,
                None,
                Some(json!({ "data": data })),
            )
            .await?,
        "Set deliberately untrusted fixture metadata",
    )
}

/// Private helper mirroring `service.auth.admin.updateUserById(id, body)` via `PUT /auth/v1/admin/users/{id}`.
async fn admin_update_user_by_id(
    service: &SupabaseClient,
    user_id: &str,
    body: Value,
) -> Result<Value, QaError> {
    checked(
        service
            .request_json(
                Method::PUT,
                &format!("/auth/v1/admin/users/{user_id}"),
                None,
                None,
                Some(body),
            )
            .await?,
        "Update fictional current Auth recipient",
    )
}

fn merge_object(base: &Value, patch: Value) -> Result<Value, QaError> {
    let mut obj = base
        .as_object()
        .cloned()
        .ok_or_else(|| QaError::new("expected JSON object"))?;
    if let Some(patch_obj) = patch.as_object() {
        for (k, v) in patch_obj {
            obj.insert(k.clone(), v.clone());
        }
    }
    Ok(Value::Object(obj))
}

async fn channel_preferences(client: &SupabaseClient) -> Result<Value, QaError> {
    checked(
        client.rpc_empty("notification_channel_preferences").await?,
        "Read own notification delivery matrix",
    )
}

async fn read_prefs(client: &SupabaseClient) -> Result<Value, QaError> {
    checked(
        client.rpc_empty("delivery_preferences").await?,
        "Read own email delivery preferences",
    )
}

async fn save_prefs(client: &SupabaseClient, updates: Value) -> Result<Value, QaError> {
    let mut prev = read_prefs(client).await?;
    let obj = prev
        .as_object_mut()
        .ok_or_else(|| QaError::new("delivery_preferences must return an object"))?;
    let version = obj
        .remove("version")
        .ok_or_else(|| QaError::new("delivery_preferences missing version"))?;
    if let Some(patch) = updates.as_object() {
        for (k, v) in patch {
            obj.insert(k.clone(), v.clone());
        }
    }
    checked(
        client
            .rpc(
                "save_delivery_preferences",
                json!({
                    "p_payload": Value::Object(obj.clone()),
                    "p_expected_version": version,
                }),
            )
            .await?,
        "Save own email channel",
    )
}

#[tokio::test]
async fn api_notification_delivery() {
    if !qa::require_portal_test_mode("api_notification_delivery") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let owner = fixture.actor("delivery-owner", "lecturer").await?;
        let peer = fixture.actor("delivery-peer", "lecturer").await?;
        let administrator = fixture.actor("delivery-admin", "admin").await?;
        let ids = vec![owner.id.clone(), peer.id.clone(), administrator.id.clone()];

        {
            let service = fixture.service.clone();
            let ids = ids.clone();
            fixture.defer(async move {
                let id_refs: Vec<&str> = ids.iter().map(String::as_str).collect();
                checked(
                    service
                        .from("notifications")
                        .delete()
                        .in_list("user_id", &id_refs)
                        .execute()
                        .await?,
                    "Remove only fictional delivery notifications and their private outbox",
                )?;
                Ok(())
            });
        }

        let initial_channels = channel_preferences(&owner.client).await?;
        assert_eq!(initial_channels["version"], 0);
        assert_eq!(initial_channels["channels"]["email"]["chat"], true);
        assert_eq!(initial_channels["channels"]["push"]["chat"], true);

        let mut changed_channels = initial_channels["channels"]
            .as_object()
            .cloned()
            .ok_or_else(|| QaError::new("channels must be object"))?;
        let mut email_channels = changed_channels
            .get("email")
            .and_then(Value::as_object)
            .cloned()
            .ok_or_else(|| QaError::new("channels.email must be object"))?;
        email_channels.insert("chat".to_owned(), json!(false));
        changed_channels.insert("email".to_owned(), Value::Object(email_channels));
        let changed_channels_val = Value::Object(changed_channels);

        let saved_channels = checked(
            owner
                .client
                .rpc(
                    "save_notification_channel_preferences",
                    json!({
                        "p_payload": changed_channels_val,
                        "p_expected_version": 0,
                    }),
                )
                .await?,
            "Save only the email choice for chat",
        )?;
        assert_eq!(
            saved_channels,
            json!({
                "channels": changed_channels_val,
                "version": 1,
            })
        );
        assert_eq!(
            channel_preferences(&peer.client).await?["channels"]["email"]["chat"],
            true
        );
        assert_eq!(
            channel_preferences(&owner.client).await?["channels"]["push"]["chat"],
            true
        );
        assert_eq!(
            owner
                .client
                .rpc(
                    "save_notification_channel_preferences",
                    json!({
                        "p_payload": initial_channels["channels"],
                        "p_expected_version": 0,
                    }),
                )
                .await?
                .error_code(),
            Some("PT409"),
            "Stale settings must not re-enable a channel"
        );

        let initial = read_prefs(&owner.client).await?;
        assert_eq!(
            initial,
            json!({
                "email_enabled": true,
                "quiet_start": null,
                "quiet_end": null,
                "time_zone": "Europe/Berlin",
                "version": 1,
            })
        );

        let payload = json!({
            "email_enabled": true,
            "quiet_start": "22:00",
            "quiet_end": "07:00",
            "time_zone": "Australia/Brisbane",
        });
        let expected_version = initial["version"].clone();
        let (save_1, save_2) = tokio::join!(
            owner.client.rpc(
                "save_delivery_preferences",
                json!({
                    "p_payload": payload,
                    "p_expected_version": expected_version,
                }),
            ),
            owner.client.rpc(
                "save_delivery_preferences",
                json!({
                    "p_payload": payload,
                    "p_expected_version": expected_version,
                }),
            ),
        );
        let saves = [save_1?, save_2?];
        assert_eq!(saves.iter().filter(|r| r.is_ok()).count(), 1);
        assert_eq!(
            saves.iter().find(|r| !r.is_ok()).and_then(|r| r.error_code()),
            Some("PT409")
        );

        let expected_v2 = merge_object(&payload, json!({ "version": 2 }))?;
        assert_eq!(read_prefs(&owner.client).await?, expected_v2);
        assert_eq!(read_prefs(&peer.client).await?["email_enabled"], true);
        assert_eq!(
            read_prefs(&administrator.client).await?["email_enabled"],
            true
        );

        save_prefs(&peer.client, json!({ "email_enabled": false })).await?;
        assert_eq!(read_prefs(&peer.client).await?["email_enabled"], false);
        assert_eq!(read_prefs(&owner.client).await?["email_enabled"], true);

        assert_eq!(
            owner
                .client
                .rpc(
                    "save_delivery_preferences",
                    json!({
                        "p_payload": merge_object(&payload, json!({ "user_id": peer.id }))?,
                        "p_expected_version": 2,
                    }),
                )
                .await?
                .error_code(),
            Some("22023")
        );

        for invalid in [
            json!({ "quiet_start": "24:00" }),
            json!({ "quiet_start": null }),
            json!({ "quiet_end": "22:00" }),
            json!({ "time_zone": "Invalid/Unknown" }),
            json!({ "email_enabled": "true" }),
        ] {
            assert_eq!(
                owner
                    .client
                    .rpc(
                        "save_delivery_preferences",
                        json!({
                            "p_payload": merge_object(&payload, invalid)?,
                            "p_expected_version": 2,
                        }),
                    )
                    .await?
                    .error_code(),
                Some("22023")
            );
        }
        assert_eq!(read_prefs(&owner.client).await?["version"], 2);

        // A browser may edit its own user metadata, but that cannot grant worker
        // rights, choose another recipient or impersonate the actual service role.
        update_user_metadata(
            &owner,
            json!({
                "role": "service_role",
                "user_id": administrator.id,
            }),
        )
        .await?;

        for client in [&owner.client, &administrator.client] {
            let calls = [
                ("lease_notification_emails", json!({ "p_limit": 1 })),
                ("refresh_notification_reminders", json!({ "p_limit": 1 })),
                (
                    "prepare_notification_email",
                    json!({
                        "p_id": random_uuid(),
                        "p_lease_token": random_uuid(),
                    }),
                ),
                (
                    "finish_notification_email",
                    json!({
                        "p_id": random_uuid(),
                        "p_lease_token": random_uuid(),
                        "p_outcome": "accepted",
                    }),
                ),
            ];
            for (name, args) in calls {
                let denied = client.rpc(name, args).await?;
                assert_eq!(
                    denied.error_code(),
                    Some("42501"),
                    "{name} must be service-role only"
                );
                assert!(denied.data.is_none());
            }
        }

        let anonymous = fixture.anon_client()?;
        assert_eq!(
            anonymous
                .rpc_empty("notification_channel_preferences")
                .await?
                .error_code(),
            Some("42501")
        );
        assert_eq!(
            anonymous
                .rpc_empty("delivery_preferences")
                .await?
                .error_code(),
            Some("42501")
        );
        assert_eq!(
            anonymous
                .rpc_empty("lease_notification_emails")
                .await?
                .error_code(),
            Some("42501")
        );

        save_prefs(
            &owner.client,
            json!({ "quiet_start": null, "quiet_end": null }),
        )
        .await?;
        let notification = random_uuid();
        checked(
            fixture
                .service
                .from("notifications")
                .insert(json!({
                    "id": notification,
                    "user_id": owner.id,
                    "kind": "claim_cancelled",
                    "resource_id": random_uuid(),
                }))
                .execute()
                .await?,
            "Insert fictional committed cancellation receipt",
        )?;
        let outbox_id = fixture
            .sql(&format!(
                "select id
             from private.notification_email_outbox
             where notification_id = {}",
                q(&notification)
            ))
            .await?;
        assert!(is_lower_uuid_pattern(&outbox_id));
        fixture
            .sql(&format!(
                "update private.notification_email_outbox
             set available_at = '1970-01-01T00:00:00Z'::timestamptz
             where id = {}",
                q(&outbox_id)
            ))
            .await?;

        let leases = checked(
            fixture
                .service
                .rpc("lease_notification_emails", json!({ "p_limit": 1 }))
                .await?,
            "Lease real committed email delivery through REST",
        )?;
        let leases_arr = leases
            .as_array()
            .ok_or_else(|| QaError::new("lease_notification_emails must return array"))?;
        assert_eq!(leases_arr.len(), 1);
        assert_eq!(leases_arr[0]["id"], outbox_id);
        let lease = leases_arr[0].clone();
        let lease_id = lease["id"]
            .as_str()
            .ok_or_else(|| QaError::new("lease.id must be string"))?
            .to_owned();

        let address = format!("delivery-updated-{}@example.invalid", fixture.suffix);
        admin_update_user_by_id(
            &fixture.service,
            &owner.id,
            json!({
                "email": address,
                "email_confirm": true,
            }),
        )
        .await?;

        let forged = checked(
            fixture
                .service
                .rpc(
                    "prepare_notification_email",
                    json!({
                        "p_id": lease["id"],
                        "p_lease_token": random_uuid(),
                    }),
                )
                .await?,
            "Reject forged worker fencing token",
        )?;
        assert_eq!(forged, Value::Null);

        let prepared = checked(
            fixture
                .service
                .rpc(
                    "prepare_notification_email",
                    json!({
                        "p_id": lease["id"],
                        "p_lease_token": lease["lease_token"],
                    }),
                )
                .await?,
            "Recheck current recipient immediately before SMTP",
        )?;
        let mut expected_prepared: Map<String, Value> = lease
            .as_object()
            .cloned()
            .ok_or_else(|| QaError::new("lease must be object"))?;
        expected_prepared.insert("recipient".to_owned(), json!(address));
        expected_prepared.insert("locale".to_owned(), json!("en"));
        expected_prepared.insert("kind".to_owned(), json!("claim_cancelled"));
        expected_prepared.insert(
            "message_id".to_owned(),
            json!(format!("<luminovia-notification.{lease_id}@luminovia.org>")),
        );
        assert_eq!(prepared, Value::Object(expected_prepared));
        let prepared_obj = prepared
            .as_object()
            .ok_or_else(|| QaError::new("prepared must be object"))?;
        assert!(!prepared_obj.contains_key("title"));
        assert!(!prepared_obj.contains_key("body"));

        let finish_payload = json!({
            "p_id": lease["id"],
            "p_lease_token": lease["lease_token"],
            "p_outcome": "accepted",
            "p_error_code": Value::Null,
        });
        // This records a synthetic protocol outcome only. No SMTP worker or real
        // recipient is contacted by the REST acceptance fixture.
        assert_eq!(
            checked(
                fixture
                    .service
                    .rpc("finish_notification_email", finish_payload.clone())
                    .await?,
                "Record synthetic accepted outcome",
            )?,
            json!(true)
        );
        assert_eq!(
            checked(
                fixture
                    .service
                    .rpc("finish_notification_email", finish_payload.clone())
                    .await?,
                "Idempotent synthetic completion",
            )?,
            json!(true)
        );
        let mut retry_payload = finish_payload;
        retry_payload["p_outcome"] = json!("retry");
        assert_eq!(
            checked(
                fixture
                    .service
                    .rpc("finish_notification_email", retry_payload)
                    .await?,
                "Do not reopen accepted deliveries",
            )?,
            json!(false)
        );
        assert_eq!(
            fixture
                .sql(&format!(
                    "select state from private.notification_email_outbox where id={}",
                    q(&outbox_id)
                ))
                .await?,
            "accepted"
        );

        let cancelled = random_uuid();
        checked(
            fixture
                .service
                .from("notifications")
                .insert(json!({
                    "id": cancelled,
                    "user_id": owner.id,
                    "kind": "claim_cancelled",
                    "resource_id": random_uuid(),
                }))
                .execute()
                .await?,
            "Insert second scoped delivery",
        )?;
        let cancelled_outbox_id = fixture
            .sql(&format!(
                "select id
             from private.notification_email_outbox
             where notification_id = {}",
                q(&cancelled)
            ))
            .await?;
        assert!(is_lower_uuid_pattern(&cancelled_outbox_id));
        fixture
            .sql(&format!(
                "update private.notification_email_outbox
             set available_at = '1970-01-01T00:00:00Z'::timestamptz
             where id = {}",
                q(&cancelled_outbox_id)
            ))
            .await?;

        let pending = checked(
            fixture
                .service
                .rpc("lease_notification_emails", json!({ "p_limit": 1 }))
                .await?,
            "Lease second scoped delivery",
        )?;
        let pending_arr = pending
            .as_array()
            .ok_or_else(|| QaError::new("pending lease_notification_emails must return array"))?;
        assert_eq!(pending_arr.len(), 1);
        assert_eq!(pending_arr[0]["id"], cancelled_outbox_id);

        save_prefs(&owner.client, json!({ "email_enabled": false })).await?;
        assert_eq!(
            checked(
                fixture
                    .service
                    .rpc(
                        "prepare_notification_email",
                        json!({
                            "p_id": pending_arr[0]["id"],
                            "p_lease_token": pending_arr[0]["lease_token"],
                        }),
                    )
                    .await?,
                "Recheck opt-out after leasing",
            )?,
            Value::Null
        );
        let pending_id = pending_arr[0]["id"]
            .as_str()
            .ok_or_else(|| QaError::new("pending[0].id must be string"))?;
        assert_eq!(
            fixture
                .sql(&format!(
                    "select state from private.notification_email_outbox where id={}",
                    q(pending_id)
                ))
                .await?,
            "suppressed"
        );

        checked(
            fixture
                .service
                .from("profiles")
                .update(json!({ "active": false }))
                .eq("id", &peer.id)
                .execute()
                .await?,
            "Suspend only owned fictional peer",
        )?;
        assert_eq!(
            peer.client
                .rpc_empty("delivery_preferences")
                .await?
                .error_code(),
            Some("42501")
        );
        assert_eq!(
            peer.client
                .rpc(
                    "save_delivery_preferences",
                    json!({
                        "p_payload": payload,
                        "p_expected_version": 1,
                    }),
                )
                .await?
                .error_code(),
            Some("42501")
        );

        println!(
            "PASS actual Auth/REST independent account delivery switches, email channel defaults/identity, CAS, quiet-hour validation, untrusted-metadata/admin/anonymous worker denial, committed outbox/current-recipient fencing, minimal payload, idempotent synthetic outcome and opt-out/suspension. No SMTP mail sent."
        );
        Ok(())
    })
    .await
    .expect("api_notification_delivery failed");
}
