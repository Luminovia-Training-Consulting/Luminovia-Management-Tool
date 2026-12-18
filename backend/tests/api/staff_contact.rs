//! Ported from `scripts/staff-contact-api-check.mjs`.
//! Actual Auth/REST opt-in, current stored contacts and role revocation.

use crate::qa::api::{TestActor, checked, with_api_fixture};
use crate::qa::require_portal_test_mode;
use crate::qa::util::QaError;
use serde_json::{Value, json};

async fn read_contact(who: &TestActor, owner_id: &str) -> Result<Value, QaError> {
    checked(
        who.client
            .rpc("person_contact", json!({ "p_user_id": owner_id }))
            .await?,
        "Read person_contact",
    )
}

#[tokio::test]
async fn api_staff_contact() {
    if !require_portal_test_mode("api_staff_contact") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let owner = fixture.actor("staff-contact-owner", "lecturer").await?;
        let peer = fixture
            .actor("staff-contact-peer", "senior_lecturer")
            .await?;
        let admin = fixture.actor("staff-contact-admin", "admin").await?;
        let learner = fixture
            .actor("staff-contact-learner", "participant")
            .await?;
        let client = fixture.actor("staff-contact-client", "client").await?;

        checked(
            fixture
                .service
                .from("profiles")
                .update(json!({ "phone": "+49 40 123456" }))
                .eq("id", &owner.id)
                .execute()
                .await?,
            "Set owner phone",
        )?;

        assert_eq!(
            read_contact(&admin, &owner.id).await?,
            json!({ "email": Value::Null, "phone": Value::Null })
        );

        let initial = checked(
            owner
                .client
                .rpc_empty("contact_visibility_preferences")
                .await?,
            "Read initial contact visibility preferences",
        )?;
        assert_eq!(initial["version"], json!(0));
        assert_eq!(initial["email_address"], json!(owner.email));

        let payload = json!({ "email_visible": true, "phone_visible": true });
        let args = json!({
            "p_payload": payload,
            "p_expected_version": 0,
        });
        let (a1, a2) = tokio::join!(
            owner
                .client
                .rpc("save_contact_visibility_preferences", args.clone()),
            owner.client.rpc("save_contact_visibility_preferences", args),
        );
        let attempts = [a1?, a2?];
        assert_eq!(attempts.iter().filter(|r| r.is_ok()).count(), 1);
        let conflict = attempts
            .iter()
            .find(|r| r.error.is_some())
            .expect("one concurrent CAS attempt must fail");
        assert_eq!(conflict.error_code(), Some("PT409"));

        assert_eq!(
            read_contact(&peer, &owner.id).await?,
            json!({ "email": owner.email, "phone": "+49 40 123456" })
        );

        let learner_denied = learner
            .client
            .rpc("person_contact", json!({ "p_user_id": owner.id }))
            .await?;
        assert_eq!(
            learner_denied.error_code(),
            Some("42501"),
            "Retired participant has no operational contact API access"
        );

        assert_eq!(
            read_contact(&client, &owner.id).await?,
            json!({ "email": Value::Null, "phone": Value::Null })
        );

        let forged = owner
            .client
            .rpc(
                "save_contact_visibility_preferences",
                json!({
                    "p_payload": {
                        "email_visible": true,
                        "phone_visible": true,
                        "user_id": peer.id,
                    },
                    "p_expected_version": 1,
                }),
            )
            .await?;
        assert_eq!(forged.error_code(), Some("22023"));

        let minimal = checked(
            peer.client
                .rpc("person_profile", json!({ "p_user_id": owner.id }))
                .await?,
            "Read minimal person_profile",
        )?;
        let minimal_obj = minimal
            .as_object()
            .expect("person_profile must return a JSON object");
        assert!(!minimal_obj.contains_key("email"));
        assert!(!minimal_obj.contains_key("phone"));

        checked(
            owner
                .client
                .rpc(
                    "save_contact_visibility_preferences",
                    json!({
                        "p_payload": { "email_visible": false, "phone_visible": false },
                        "p_expected_version": 1,
                    }),
                )
                .await?,
            "Hide contact visibility preferences",
        )?;

        assert_eq!(
            read_contact(&admin, &owner.id).await?,
            json!({ "email": Value::Null, "phone": Value::Null })
        );

        checked(
            owner
                .client
                .rpc(
                    "save_contact_visibility_preferences",
                    json!({
                        "p_payload": payload,
                        "p_expected_version": 2,
                    }),
                )
                .await?,
            "Re-enable contact visibility preferences",
        )?;

        checked(
            fixture
                .service
                .from("user_roles")
                .delete()
                .eq("user_id", &peer.id)
                .execute()
                .await?,
            "Revoke peer staff role",
        )?;

        let peer_denied = peer
            .client
            .rpc("person_contact", json!({ "p_user_id": owner.id }))
            .await?;
        assert_eq!(
            peer_denied.error_code(),
            Some("42501"),
            "Revoked staff role loses access through the operational REST boundary"
        );

        checked(
            fixture
                .service
                .from("profiles")
                .update(json!({ "active": false }))
                .eq("id", &owner.id)
                .execute()
                .await?,
            "Suspend owner profile",
        )?;

        assert_eq!(
            read_contact(&admin, &owner.id).await?,
            json!({ "email": Value::Null, "phone": Value::Null })
        );
        assert_eq!(
            owner
                .client
                .rpc_empty("contact_visibility_preferences")
                .await?
                .error_code(),
            Some("42501")
        );

        println!(
            "PASS: actual Auth/REST private-by-default staff contacts, current source opt-in, one concurrent CAS winner, client/learner/admin boundaries, forged actor rejection, retained minimal profile and immediate role/suspension revocation."
        );
        Ok(())
    })
    .await
    .expect("api_staff_contact failed");
}
