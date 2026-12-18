//! Ported from `scripts/calendar-import-api-check.mjs`.
//! Native authenticated import remains an atomic, idempotent owner-only operation.

use crate::qa::api::{checked, with_api_fixture};
use crate::qa::require_portal_test_mode;
use crate::qa::util::random_uuid;
use serde_json::json;
use std::sync::Arc;

#[tokio::test]
async fn api_calendar_import() {
    if !require_portal_test_mode("api_calendar_import") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let owner = fixture.actor("calendar-import-owner", "lecturer").await?;
        let peer = fixture.actor("calendar-import-peer", "lecturer").await?;

        {
            let cleanup_fixture = Arc::clone(&fixture);
            let owner_id = owner.id.clone();
            let peer_id = peer.id.clone();
            fixture.defer(async move {
                cleanup_fixture
                    .sql(&format!(
                        "delete from public.personal_events where user_id in('{owner_id}','{peer_id}')"
                    ))
                    .await?;
                Ok(())
            });
        }

        let event = json!({
            "uid": random_uuid(),
            "title": "Fictional native ICS appointment",
            "description": "Private import",
            "starts_at": "2042-08-01T09:00:00Z",
            "ends_at": "2042-08-01T10:00:00Z",
            "time_zone": "Europe/Berlin",
        });

        let result = checked(
            owner
                .client
                .rpc("import_my_calendar", json!({ "p_events": [event.clone()] }))
                .await?,
            "Import reviewed calendar batch",
        )?;
        assert_eq!(result, json!({ "created": 1, "skipped": 0 }));

        let repeat = checked(
            owner
                .client
                .rpc("import_my_calendar", json!({ "p_events": [event] }))
                .await?,
            "Repeat import without duplicates",
        )?;
        assert_eq!(repeat, json!({ "created": 0, "skipped": 1 }));

        let foreign = checked(
            peer.client
                .from("personal_events")
                .select("id")
                .eq("user_id", &owner.id)
                .execute()
                .await?,
            "Foreign import privacy",
        )?;
        assert_eq!(foreign, json!([]));

        let denied = owner
            .client
            .rpc(
                "import_my_calendar",
                json!({
                    "p_events": [
                        {
                            "uid": random_uuid(),
                            "title": "Fictional native ICS appointment",
                            "description": "Private import",
                            "starts_at": "2042-08-01T09:00:00Z",
                            "ends_at": "2042-08-01T10:00:00Z",
                            "time_zone": "Europe/Berlin",
                        },
                        {
                            "uid": random_uuid(),
                            "title": "Fictional native ICS appointment",
                            "description": "Private import",
                            "starts_at": "2042-08-01T09:00:00Z",
                            "ends_at": "2041-01-01T00:00:00Z",
                            "time_zone": "Europe/Berlin",
                        },
                    ]
                }),
            )
            .await?;
        assert_eq!(denied.error_code(), Some("22023"));

        let remaining = checked(
            owner
                .client
                .from("personal_events")
                .select("id")
                .execute()
                .await?,
            "Failed import atomicity",
        )?;
        assert_eq!(remaining.as_array().map(Vec::len), Some(1));

        println!("PASS native ICS batch import, duplicate skip, peer privacy and full rollback");
        Ok(())
    })
    .await
    .expect("api_calendar_import failed");
}
