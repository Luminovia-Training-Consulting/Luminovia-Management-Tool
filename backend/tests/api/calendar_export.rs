//! Ported from `scripts/calendar-export-api-check.mjs`.
//! Verifies actual Auth/REST calendar snapshot isolation, explicit private
//! opt-in, timestamp bounds, unknown argument rejection, and immediate suspension.

use crate::qa::api::{checked, with_api_fixture};
use crate::qa::require_portal_test_mode;
use crate::qa::util::random_uuid;
use serde_json::json;

#[tokio::test]
async fn api_calendar_export() {
    if !require_portal_test_mode("api_calendar_export") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let owner = fixture.actor("calendar-export-owner", "lecturer").await?;
        let peer = fixture.actor("calendar-export-peer", "lecturer").await?;
        let admin = fixture.actor("calendar-export-admin", "admin").await?;
        let own = random_uuid();
        let foreign = random_uuid();

        {
            let service = fixture.service.clone();
            let own_id = own.clone();
            let foreign_id = foreign.clone();
            fixture.defer(async move {
                checked(
                    service
                        .from("personal_events")
                        .delete()
                        .in_list("id", &[own_id.as_str(), foreign_id.as_str()])
                        .execute()
                        .await?,
                    "Remove only the two owned calendar fixtures before account cleanup",
                )?;
                Ok(())
            });
        }

        checked(
            fixture
                .service
                .from("personal_events")
                .insert(json!([
                    {
                        "id": own,
                        "user_id": owner.id,
                        "title": "Own fictional appointment",
                        "starts_at": "2026-10-25T00:30:00Z",
                        "ends_at": "2026-10-25T01:30:00Z",
                        "time_zone": "Europe/Berlin",
                    },
                    {
                        "id": foreign,
                        "user_id": peer.id,
                        "title": "Foreign fictional appointment",
                        "starts_at": "2026-10-25T00:30:00Z",
                        "ends_at": "2026-10-25T01:30:00Z",
                        "time_zone": "Europe/Berlin",
                    },
                ]))
                .execute()
                .await?,
            "Create own private export fixtures",
        )?;

        let args = json!({
            "p_from": "2026-10-01T00:00:00Z",
            "p_until": "2026-11-01T00:00:00Z",
            "p_include_private": true,
        });

        let exported = checked(
            owner
                .client
                .rpc("export_my_calendar", args.clone())
                .await?,
            "Export own calendar with private events",
        )?;
        let exported_ids: Vec<&str> = exported
            .as_array()
            .expect("export_my_calendar must return a JSON array")
            .iter()
            .map(|e| e["id"].as_str().expect("exported event id"))
            .collect();
        assert_eq!(exported_ids, vec![own.as_str()]);

        let public_only = checked(
            owner
                .client
                .rpc(
                    "export_my_calendar",
                    json!({
                        "p_from": "2026-10-01T00:00:00Z",
                        "p_until": "2026-11-01T00:00:00Z",
                        "p_include_private": false,
                    }),
                )
                .await?,
            "Export own calendar without private events",
        )?;
        assert_eq!(public_only, json!([]));

        let admin_export = checked(
            admin
                .client
                .rpc("export_my_calendar", args.clone())
                .await?,
            "Admin sees no private events",
        )?;
        assert_eq!(admin_export, json!([]));

        let invalid_until = owner
            .client
            .rpc(
                "export_my_calendar",
                json!({
                    "p_from": "2026-10-01T00:00:00Z",
                    "p_until": "infinity",
                    "p_include_private": true,
                }),
            )
            .await?;
        assert_eq!(invalid_until.error_code(), Some("22023"));

        let forged_user = owner
            .client
            .rpc(
                "export_my_calendar",
                json!({
                    "p_from": "2026-10-01T00:00:00Z",
                    "p_until": "2026-11-01T00:00:00Z",
                    "p_include_private": true,
                    "p_user_id": peer.id,
                }),
            )
            .await?;
        assert_eq!(forged_user.error_code(), Some("PGRST202"));

        checked(
            fixture
                .service
                .from("profiles")
                .update(json!({ "active": false }))
                .eq("id", &owner.id)
                .execute()
                .await?,
            "Suspend calendar export owner",
        )?;

        let suspended = owner.client.rpc("export_my_calendar", args).await?;
        assert_eq!(suspended.error_code(), Some("42501"));

        println!(
            "Actual Auth/REST calendar snapshot isolation, explicit private opt-in, bounds and immediate suspension passed."
        );
        Ok(())
    })
    .await
    .expect("api_calendar_export failed");
}
