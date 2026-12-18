//! Ported from `scripts/admin-audit-api-check.mjs`.
//! Actual native Auth/password-only authentication/REST audit reader; canonical disposable stack only.

use reqwest::Method;
use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::academy::{format_utc_millis, now_ms};
use crate::qa::api::{TestActor, checked, with_api_fixture};
use crate::qa::contracts::rpc_response;
use crate::qa::util::random_uuid;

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
        "Editable metadata fixture",
    )
}

#[tokio::test]
async fn api_admin_audit() {
    if !qa::require_portal_test_mode("api_admin_audit") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let administrator = fixture.actor("audit-admin", "admin").await?;
        let peer_admin = fixture.actor("audit-peer-admin", "admin").await?;
        let manager = fixture.actor("audit-management", "management").await?;
        let teacher = fixture.actor("audit-lecturer", "lecturer").await?;

        fixture.password_only(&administrator.client).await?;
        fixture.password_only(&peer_admin.client).await?;
        fixture.password_only(&manager.client).await?;

        for (who, may_clear) in [(&administrator, true), (&peer_admin, true), (&manager, false)] {
            let result = checked(
                who.client.rpc_empty("admin_audit_events").await?,
                "Password-only activity access",
            )?;
            rpc_response("admin_audit_events", 200, &result)?;
            assert_eq!(result["can_clear"], may_clear);
        }

        assert_eq!(
            teacher
                .client
                .rpc_empty("admin_audit_events")
                .await?
                .error_code(),
            Some("42501")
        );
        for who in [&manager, &teacher] {
            assert_eq!(
                who.client
                    .rpc("clear_administration_activity", json!({ "p_confirm": true }))
                    .await?
                    .error_code(),
                Some("42501")
            );
        }

        update_user_metadata(
            &teacher,
            json!({ "role": "admin", "permissions": ["audit.read"] }),
        )
        .await?;
        assert_eq!(
            teacher
                .client
                .rpc_empty("admin_audit_events")
                .await?
                .error_code(),
            Some("42501")
        );

        // Identical timestamps force the second cursor component; private JSON fields are deliberately populated.
        let label = format!("Fictional audit {}", fixture.suffix);
        let at = format_utc_millis(now_ms() - 3_600_000)?;
        let ids: Vec<String> = (0..45).map(|_| random_uuid()).collect();
        let secret = format!("PRIVATE audit fixture {}", fixture.suffix);

        checked(
            fixture
                .service
                .from("profiles")
                .update(json!({ "display_name": label }))
                .eq("id", &teacher.id)
                .execute()
                .await?,
            "Name scoped audit actor",
        )?;

        let taxonomy_rows: Vec<Value> = ids
            .iter()
            .map(|id| {
                json!({
                    "id": id,
                    "actor_id": teacher.id,
                    "action": "taxonomy.created",
                    "resource_id": random_uuid(),
                    "created_at": at,
                    "details": { "body": secret, "gross_amount": 1000 },
                })
            })
            .collect();
        checked(
            fixture
                .service
                .from("audit_events")
                .insert(Value::Array(taxonomy_rows))
                .execute()
                .await?,
            "Seed same-timestamp actual audit records",
        )?;

        let private_actions = [
            "availability.created",
            "chat.member_added",
            "contract.executed_version_registered",
            "invoice.private_draft_saved",
            "job.lifecycle.unknown",
        ];
        let private_rows: Vec<Value> = private_actions
            .into_iter()
            .map(|action| {
                json!({
                    "actor_id": teacher.id,
                    "action": action,
                    "resource_id": random_uuid(),
                    "details": { "body": secret },
                })
            })
            .collect();
        checked(
            fixture
                .service
                .from("audit_events")
                .insert(Value::Array(private_rows))
                .execute()
                .await?,
            "Seed scoped private/unknown actions",
        )?;

        // The allowed projection must restrict both returned fields and the set of permitted actions.
        let first = checked(
            administrator
                .client
                .rpc(
                    "admin_audit_events",
                    json!({
                        "p_action": "taxonomy.created",
                        "p_search": label,
                        "p_limit": 20,
                    }),
                )
                .await?,
            "Read actual reduced audit page",
        )?;
        let first_items = first["items"]
            .as_array()
            .ok_or_else(|| QaError::new("admin_audit_events items must be array"))?;
        assert_eq!(first_items.len(), 20);
        assert_eq!(first["has_more"], true);
        assert!(
            first_items
                .iter()
                .all(|item| item["action"] == "taxonomy.created")
        );
        let mut first_keys: Vec<&str> = first_items[0]
            .as_object()
            .ok_or_else(|| QaError::new("audit item must be an object"))?
            .keys()
            .map(String::as_str)
            .collect();
        first_keys.sort();
        assert_eq!(
            first_keys,
            vec!["action", "actor_name", "created_at", "id", "resource_id"]
        );
        assert!(!serde_json::to_string(&first)?.contains(&secret));

        let mut all = first_items.clone();
        let mut page = first.clone();
        while page["has_more"].as_bool() == Some(true) {
            page = checked(
                peer_admin
                    .client
                    .rpc(
                        "admin_audit_events",
                        json!({
                            "p_from": first["from"],
                            "p_to": first["to"],
                            "p_action": "taxonomy.created",
                            "p_search": label,
                            "p_limit": 20,
                            "p_before_at": page["next_cursor"]["at"],
                            "p_before_id": page["next_cursor"]["id"],
                        }),
                    )
                    .await?,
                "Read the second administrator’s next cursor",
            )?;
            let page_items = page["items"]
                .as_array()
                .ok_or_else(|| QaError::new("audit page items must be array"))?;
            all.extend(page_items.iter().cloned());
        }

        let mut expected_ids = ids.clone();
        expected_ids.sort();
        expected_ids.reverse();
        let actual_ids: Vec<String> = all
            .iter()
            .map(|item| {
                item["id"]
                    .as_str()
                    .ok_or_else(|| QaError::new("audit item missing id"))
                    .map(str::to_owned)
            })
            .collect::<Result<Vec<_>, _>>()?;
        assert_eq!(actual_ids, expected_ids);

        let from_str = first["from"]
            .as_str()
            .ok_or_else(|| QaError::new("first.from must be string"))?;
        let to_str = first["to"]
            .as_str()
            .ok_or_else(|| QaError::new("first.to must be string"))?;
        let export_args = json!({
            "p_from": from_str,
            "p_to": to_str,
            "p_action": "taxonomy.created",
            "p_search": label,
        });
        for (who, use_get) in [(&administrator, false), (&manager, true)] {
            let resp = if use_get {
                who.client
                    .rpc_get(
                        "export_admin_audit_events",
                        &[
                            ("p_from", from_str),
                            ("p_to", to_str),
                            ("p_action", "taxonomy.created"),
                            ("p_search", &label),
                        ],
                    )
                    .await?
            } else {
                who.client
                    .rpc("export_admin_audit_events", export_args.clone())
                    .await?
            };
            let exported = checked(resp, "Export the complete authorized native audit snapshot")?;
            assert_eq!(
                exported,
                json!({
                    "format": "luminovia.audit.export",
                    "version": 1,
                    "from": from_str,
                    "to": to_str,
                    "items": all,
                })
            );
        }

        assert_eq!(
            teacher
                .client
                .rpc("export_admin_audit_events", export_args.clone())
                .await?
                .error_code(),
            Some("42501")
        );

        let secret_search = checked(
            administrator
                .client
                .rpc("admin_audit_events", json!({ "p_search": secret }))
                .await?,
            "Private JSON never searched",
        )?;
        assert_eq!(
            secret_search["items"]
                .as_array()
                .ok_or_else(|| QaError::new("secret search items must be array"))?
                .len(),
            0
        );

        assert_eq!(
            administrator
                .client
                .rpc(
                    "admin_audit_events",
                    json!({ "p_action": "invoice.private_draft_saved" }),
                )
                .await?
                .error_code(),
            Some("22023")
        );
        assert_eq!(
            administrator
                .client
                .rpc(
                    "admin_audit_events",
                    json!({
                        "p_from": "2000-01-01T00:00:00Z",
                        "p_to": "2020-01-01T00:00:00Z",
                    }),
                )
                .await?
                .error_code(),
            Some("22023")
        );

        // Read access grants no direct write access; later role revocation must take effect with the old token.
        let rewritten = administrator
            .client
            .from("audit_events")
            .update(json!({ "action": "taxonomy.archived" }))
            .eq("id", &ids[0])
            .execute()
            .await?;
        assert!(rewritten.error.is_some());

        assert_eq!(
            administrator
                .client
                .rpc("clear_administration_activity", json!({ "p_confirm": false }))
                .await?
                .error_code(),
            Some("22023")
        );

        let cleared = checked(
            administrator
                .client
                .rpc("clear_administration_activity", json!({ "p_confirm": true }))
                .await?,
            "Confirmed activity clear",
        )?;
        rpc_response("clear_administration_activity", 200, &cleared)?;
        assert!(
            cleared["removed"]
                .as_i64()
                .is_some_and(|n| n >= ids.len() as i64)
        );

        let empty = checked(
            manager.client.rpc_empty("admin_audit_events").await?,
            "Read cleared activity as management",
        )?;
        assert_eq!(empty["items"], json!([]));

        let retained = checked(
            fixture
                .service
                .from("audit_events")
                .select("id")
                .eq("id", &ids[0])
                .execute()
                .await?,
            "Read retained business receipt",
        )?;
        assert_eq!(retained, json!([{ "id": ids[0] }]));

        checked(
            fixture
                .service
                .from("user_roles")
                .delete()
                .eq("user_id", &peer_admin.id)
                .execute()
                .await?,
            "Revoke only scoped administrator role",
        )?;
        assert_eq!(
            peer_admin
                .client
                .rpc_empty("admin_audit_events")
                .await?
                .error_code(),
            Some("42501")
        );
        assert_eq!(
            peer_admin
                .client
                .rpc("clear_administration_activity", json!({ "p_confirm": true }))
                .await?
                .error_code(),
            Some("42501")
        );

        checked(
            fixture
                .service
                .from("profiles")
                .update(json!({ "active": false }))
                .eq("id", &administrator.id)
                .execute()
                .await?,
            "Suspend only scoped admin",
        )?;
        assert_eq!(
            administrator
                .client
                .rpc_empty("admin_audit_events")
                .await?
                .error_code(),
            Some("42501")
        );
        assert_eq!(
            administrator
                .client
                .rpc("clear_administration_activity", json!({ "p_confirm": true }))
                .await?
                .error_code(),
            Some("42501")
        );

        let anonymous = fixture.anon_client()?;
        let denied = anonymous.rpc_empty("admin_audit_events").await?;
        assert!(denied.error.is_some());
        assert!(denied.data.is_none());
        assert!(
            anonymous
                .rpc("export_admin_audit_events", export_args)
                .await?
                .error
                .is_some()
        );
        assert!(
            anonymous
                .rpc("clear_administration_activity", json!({ "p_confirm": true }))
                .await?
                .error
                .is_some()
        );

        println!(
            "PASS: native Auth and REST activity reads, admin-only clearing, preserved business receipts, no private JSON, keyset pagination and old-token revocation."
        );
        Ok(())
    })
    .await
    .expect("api_admin_audit failed");
}
