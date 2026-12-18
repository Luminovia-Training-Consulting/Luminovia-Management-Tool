//! Ported from `scripts/managed-profile-db-tests.mjs`.
//! Actual scoped profile-edit RPC checks: hierarchy, privacy, concurrency and validation.

use serde_json::{Value, json};

use crate::qa::QaError;
use crate::qa::contracts::ContractValidator;
use crate::qa::db::{q, with_default_test_database};
use crate::qa::util::random_uuid;

#[tokio::test]
async fn db_managed_profile() {
    if !crate::qa::require_portal_test_mode("db_managed_profile") {
        return;
    }

    with_default_test_database("managed_profile", |db| async move {
        let portal = ContractValidator::portal();
        let admin = random_uuid();
        let manager = random_uuid();
        let lecturer = random_uuid();
        let peer_admin = random_uuid();

        let users_values = [&admin, &manager, &lecturer, &peer_admin]
            .iter()
            .map(|id| format!("('{id}','{id}@example.invalid')"))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "insert into auth.users(id,email) values{users_values};insert into public.user_roles(user_id,role) values('{admin}','admin'),('{manager}','management'),('{lecturer}','lecturer'),('{peer_admin}','admin');update public.profiles set display_name='Fictional person',phone='private'"
        ))
        .await?;

        let read = |who: &str, id: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let stmt = format!("select public.managed_profile('{id}')");
            async move {
                let body = db.actor_json(&who, &stmt).await?;
                portal.validate_rpc_response("managed_profile", 200, &body)?;
                Ok::<Value, QaError>(body)
            }
        };

        let save = |who: &str, id: &str, payload: &Value, expected: &Value| {
            let db = db.clone();
            let who = who.to_owned();
            let stmt = format!(
                "select public.save_managed_profile('{id}',{}::jsonb,{}::jsonb)",
                q(&payload.to_string()),
                q(&expected.to_string())
            );
            async move { db.actor(&who, &stmt).await }
        };

        let old = read(&manager, &lecturer).await?;
        let mut keys: Vec<&str> = old
            .as_object()
            .ok_or_else(|| QaError::new("expected managed_profile object"))?
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(keys, vec!["display_name", "locale", "time_zone"]);

        let values = json!({
            "display_name": "Updated teacher",
            "locale": "en",
            "time_zone": "Australia/Brisbane",
        });
        portal.validate_rpc_request(
            "save_managed_profile",
            &json!({
                "p_user_id": lecturer,
                "p_payload": values,
                "p_expected": old,
            }),
        )?;

        let saved_raw = save(&manager, &lecturer, &values, &old).await?;
        let saved: Value = serde_json::from_str(&saved_raw)?;
        portal.validate_rpc_response("save_managed_profile", 200, &saved)?;
        assert_eq!(saved, values);
        assert_eq!(read(&admin, &lecturer).await?, values);

        let mut stale_values = values.clone();
        stale_values["display_name"] = json!("Stale");
        let err = save(&manager, &lecturer, &stale_values, &old)
            .await
            .expect_err("expected 40001|Profile changed");
        assert!(
            err.matches("40001") || err.matches("Profile changed"),
            "{err}"
        );

        for (who, id) in [
            (&lecturer, &manager),
            (&manager, &admin),
            (&admin, &admin),
            (&manager, &manager),
        ] {
            let err = read(who, id)
                .await
                .expect_err("expected 42501|subordinate");
            assert!(err.matches("42501") || err.matches("subordinate"), "{err}");
        }

        let peer = read(&admin, &peer_admin).await?;
        let mut updated_peer = peer.clone();
        updated_peer["display_name"] = json!("Updated peer administrator");
        let err = save(&manager, &peer_admin, &updated_peer, &peer)
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        save(&admin, &peer_admin, &updated_peer, &peer).await?;
        assert_eq!(read(&admin, &peer_admin).await?, updated_peer);

        for payload in [
            json!({
                "display_name": "Updated teacher",
                "locale": "en",
                "time_zone": "Australia/Brisbane",
                "active": false,
            }),
            json!({
                "display_name": "Updated teacher",
                "locale": "fr",
                "time_zone": "Australia/Brisbane",
            }),
            json!({
                "display_name": "Updated teacher",
                "locale": "en",
                "time_zone": "unknown",
            }),
            json!({
                "display_name": "",
                "locale": "en",
                "time_zone": "Australia/Brisbane",
            }),
        ] {
            let err = save(&admin, &lecturer, &payload, &values)
                .await
                .expect_err("expected 22023|Invalid");
            assert!(err.matches("22023") || err.matches("Invalid"), "{err}");
        }

        assert_eq!(
            db.sql(&format!(
                "select phone from public.profiles where id='{lecturer}'"
            ))
            .await?,
            "private"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.audit_events where action='account.profile_updated' and resource_id='{lecturer}'"
            ))
            .await?,
            "1"
        );
        db.sql(&format!(
            "delete from public.user_roles where user_id='{manager}' and role='management'"
        ))
        .await?;
        let err = save(&manager, &lecturer, &values, &values)
            .await
            .expect_err("expected 42501|subordinate");
        assert!(err.matches("42501") || err.matches("subordinate"), "{err}");
        assert_eq!(
            db.sql("select has_function_privilege('anon','public.save_managed_profile(uuid,jsonb,jsonb)','execute')")
                .await?,
            "f"
        );

        println!(
            "PASS managed profile hierarchy, fields/privacy, stale writes, invalid inputs, audit and revoked authority"
        );
        Ok(())
    })
    .await
    .expect("db_managed_profile failed");
}
