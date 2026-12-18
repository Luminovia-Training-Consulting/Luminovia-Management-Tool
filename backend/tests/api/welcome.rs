//! Ported from `scripts/welcome-api-check.mjs`.
//! Verifies actual Auth/REST welcome progress persistence, peer/admin isolation,
//! optimistic locking, forged argument rejection, and suspended-session denial.

use crate::qa::api::{ApiResponse, TestActor, checked, with_api_fixture};
use crate::qa::require_portal_test_mode;
use serde_json::{Value, json};

#[tokio::test]
async fn api_welcome_progress() {
    if !require_portal_test_mode("api_welcome_progress") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let first = fixture.actor("welcome-first", "lecturer").await?;
        let peer = fixture.actor("welcome-peer", "lecturer").await?;
        let admin = fixture.actor("welcome-admin", "admin").await?;

        let read = |who: &TestActor| {
            let client = who.client.clone();
            async move {
                checked(
                    client.rpc_empty("get_welcome_progress").await?,
                    "read welcome progress",
                )
            }
        };
        let save = |who: &TestActor, step: &str, status: &str, version: i64| {
            let client = who.client.clone();
            let args = json!({
                "p_step": step,
                "p_status": status,
                "p_expected_version": version,
            });
            async move { client.rpc("save_welcome_progress", args).await }
        };

        assert_eq!(
            read(&first).await?,
            json!({ "step": "welcome", "status": "active", "version": 0 })
        );
        assert_eq!(
            checked(
                save(&first, "profile", "active", 0).await?,
                "save welcome profile step"
            )?,
            json!({ "step": "profile", "status": "active", "version": 1 })
        );

        let invalid = save(&first, "security", "paused", 1).await?;
        assert_eq!(invalid.error_code(), Some("22023"));

        assert_eq!(
            read(&first).await?,
            json!({ "step": "profile", "status": "active", "version": 1 })
        );
        assert_eq!(
            read(&peer).await?,
            json!({ "step": "welcome", "status": "active", "version": 0 })
        );
        assert_eq!(
            read(&admin).await?,
            json!({ "step": "welcome", "status": "active", "version": 0 })
        );

        let stale = save(&first, "files", "active", 0).await?;
        assert_eq!(stale.error_code(), Some("PT409"));

        let forged: ApiResponse<Value> = first
            .client
            .rpc(
                "save_welcome_progress",
                json!({
                    "p_step": "files",
                    "p_status": "active",
                    "p_expected_version": 1,
                    "p_user_id": peer.id,
                }),
            )
            .await?;
        assert!(forged.error.is_some());

        for who in [&peer, &admin] {
            let direct = who
                .client
                .from("welcome_progress")
                .select("*")
                .execute()
                .await?;
            assert!(direct.error.is_some());
        }

        checked(
            fixture
                .service
                .from("profiles")
                .update(json!({ "active": false }))
                .eq("id", &first.id)
                .execute()
                .await?,
            "suspend first welcome actor",
        )?;

        assert_eq!(
            first
                .client
                .rpc_empty("get_welcome_progress")
                .await?
                .error_code(),
            Some("42501")
        );
        assert_eq!(
            save(&first, "finish", "completed", 1).await?.error_code(),
            Some("42501")
        );

        println!(
            "PASS Actual Auth/REST welcome progress persists, isolates peers/admin, rejects stale/forged/direct access and blocks suspended sessions."
        );
        Ok(())
    })
    .await
    .expect("api_welcome_progress failed");
}
