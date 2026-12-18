//! Ported from `scripts/calendar-subscriptions-api-check.mjs`.
//! Verifies actual owner capabilities through Auth/REST and both Edge routing layers.

use std::sync::Arc;
use std::time::Duration;

use luminovia_backend::hex::random_hex;
use reqwest::Client;
use reqwest::header::{AUTHORIZATION, HeaderMap, HeaderName, HeaderValue};
use serde_json::json;

use crate::qa;
use crate::qa::academy::{format_utc_millis, now_ms};
use crate::qa::api::{checked, with_api_fixture};
use crate::qa::db::q;
use crate::qa::util::{QaError, random_uuid};

/// Builds an unauthenticated, redirect-refusing HTTP client for capability feed requests,
/// matching `fetch(target, { redirect: "error", signal: AbortSignal.timeout(15000) })`.
fn build_feed_http_client() -> Result<Client, QaError> {
    let mut builder = Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            attempt.error("Redirects are forbidden on calendar feed requests")
        }))
        .timeout(Duration::from_secs(15));
    if let Some(cert_path) = std::env::var_os("SSL_CERT_FILE").filter(|s| !s.is_empty()) {
        let pem = std::fs::read(std::path::Path::new(&cert_path))?;
        let cert = reqwest::Certificate::from_pem(&pem)?;
        builder = builder.add_root_certificate(cert);
    }
    Ok(builder.build()?)
}

async fn fetch_feed(
    http: &Client,
    base_url: &str,
    secret: &str,
) -> Result<reqwest::Response, QaError> {
    let mut endpoint = url::Url::parse(&format!(
        "{}/functions/v1/calendar-feed",
        base_url.trim_end_matches('/')
    ))
    .map_err(|err| QaError::new(format!("Invalid calendar feed URL: {err}")))?;
    endpoint.query_pairs_mut().append_pair("token", secret);
    Ok(http.get(endpoint).send().await?)
}

fn header_str<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|v| v.to_str().ok())
}

#[tokio::test]
async fn api_calendar_subscriptions() {
    if !qa::require_portal_test_mode("api_calendar_subscriptions") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let owner = fixture.actor("calendar-feed-owner", "lecturer").await?;
        let peer = fixture.actor("calendar-feed-peer", "lecturer").await?;
        let own_event = random_uuid();
        let foreign_event = random_uuid();
        let job = random_uuid();
        let claim = random_uuid();
        let assignment = random_uuid();

        let cleanup_fixture = Arc::clone(&fixture);
        let cleanup_claim = claim.clone();
        let cleanup_assignment = assignment.clone();
        let cleanup_job = job.clone();
        let cleanup_own_event = own_event.clone();
        let cleanup_foreign_event = foreign_event.clone();
        fixture.defer(async move {
            cleanup_fixture
                .sql(&format!(
                    "delete from public.claim_events where claim_id={claim_q};\n            delete from public.assignment_sessions where id={assignment_q};\n            delete from private.claim_revenue_ledger where claim_id={claim_q};\n            delete from public.job_claims where id={claim_q};\n            delete from public.jobs where id={job_q};",
                    claim_q = q(&cleanup_claim),
                    assignment_q = q(&cleanup_assignment),
                    job_q = q(&cleanup_job),
                ))
                .await?;
            checked(
                cleanup_fixture
                    .service
                    .from("personal_events")
                    .delete()
                    .in_list("id", &[&cleanup_own_event, &cleanup_foreign_event])
                    .execute()
                    .await?,
                "Delete exact private calendar fixtures before account cleanup",
            )?;
            Ok(())
        });

        let now = now_ms();
        let begins = format_utc_millis(now + 3 * 86_400_000)?;
        let ends = format_utc_millis(now + 3 * 86_400_000 + 3_600_000)?;

        checked(
            fixture
                .service
                .from("personal_events")
                .insert(json!([
                    {
                        "id": own_event,
                        "user_id": owner.id,
                        "title": "Fictional private calendar appointment",
                        "starts_at": begins,
                        "ends_at": ends,
                        "time_zone": "Europe/Berlin",
                    },
                    {
                        "id": foreign_event,
                        "user_id": peer.id,
                        "title": "FOREIGN SECRET APPOINTMENT",
                        "starts_at": begins,
                        "ends_at": ends,
                        "time_zone": "Europe/Berlin",
                    },
                ]))
                .execute()
                .await?,
            "Create owned feed fixtures",
        )?;

        checked(
            fixture
                .service
                .from("jobs")
                .insert(json!({
                    "id": job,
                    "title": "Fictional subscription assignment",
                    "customer_name": "Fictional calendar customer",
                    "delivery_type": "online",
                    "time_zone": "Europe/Berlin",
                    "status": "filled",
                    "amount": 100,
                    "currency": "EUR",
                    "rate_unit": "fixed_total",
                    "total_amount": 100,
                    "terms": "Fictional accepted calendar terms",
                }))
                .execute()
                .await?,
            "Create fictional teaching job",
        )?;

        checked(
            fixture
                .service
                .from("job_claims")
                .insert(json!({
                    "id": claim,
                    "job_id": job,
                    "lecturer_id": owner.id,
                    "idempotency_key": random_uuid(),
                    "status": "confirmed",
                    "amount": 100,
                    "currency": "EUR",
                    "rate_unit": "fixed_total",
                    "total_amount": 100,
                    "terms": "Fictional accepted calendar terms",
                    "terms_version": 1,
                }))
                .execute()
                .await?,
            "Create confirmed fictional teaching claim",
        )?;

        checked(
            fixture
                .service
                .from("assignment_sessions")
                .insert(json!({
                    "id": assignment,
                    "claim_id": claim,
                    "lecturer_id": owner.id,
                    "starts_at": begins,
                    "ends_at": ends,
                }))
                .execute()
                .await?,
            "Create fictional confirmed assignment session",
        )?;

        let token =
            random_hex(32).map_err(|err| QaError::new(format!("random_hex failed: {err}")))?;
        let request = random_uuid();
        let payload = json!({
            "p_id": null,
            "p_label": "Fictional subscription",
            "p_include_private": false,
            "p_token": token,
            "p_expected_version": 0,
            "p_client_id": request,
        });
        let created = checked(
            owner
                .client
                .rpc("save_calendar_subscription", payload)
                .await?,
            "Create actual capability subscription",
        )?;
        assert_eq!(created["include_private"], json!(false));
        assert_eq!(
            checked(
                peer.client.rpc_empty("my_calendar_subscriptions").await?,
                "read peer calendar subscriptions",
            )?,
            json!([])
        );
        let owner_subs = checked(
            owner.client.rpc_empty("my_calendar_subscriptions").await?,
            "read owner calendar subscriptions",
        )?;
        assert!(!serde_json::to_string(&owner_subs)?.contains(&token));

        let created_id = created["id"]
            .as_str()
            .ok_or_else(|| QaError::new("created subscription missing id"))?
            .to_owned();
        assert_eq!(
            peer.client
                .rpc(
                    "revoke_calendar_subscription",
                    json!({
                        "p_id": created_id,
                        "p_expected_version": 1,
                    }),
                )
                .await?
                .error_code(),
            Some("42501")
        );

        let http = build_feed_http_client()?;
        let endpoint = format!(
            "{}/functions/v1/calendar-feed",
            fixture.url.trim_end_matches('/')
        );

        let initial = fetch_feed(&http, &fixture.url, &token).await?;
        assert_eq!(
            initial.status().as_u16(),
            200,
            "Feed works without a bearer token or API key"
        );
        let initial_headers = initial.headers().clone();
        assert!(
            header_str(&initial_headers, "content-type")
                .is_some_and(|ct| ct.starts_with("text/calendar")),
            "expected text/calendar content-type, got {:?}",
            header_str(&initial_headers, "content-type")
        );
        assert!(
            header_str(&initial_headers, "cache-control")
                .is_some_and(|cc| cc.contains("no-store")),
            "expected no-store cache-control"
        );
        assert_eq!(
            header_str(&initial_headers, "referrer-policy"),
            Some("no-referrer")
        );
        assert!(initial_headers.get("set-cookie").is_none());
        assert!(initial_headers.get("location").is_none());
        let teaching_only = initial.text().await?;
        assert!(!teaching_only.contains("Fictional private calendar appointment"));
        assert!(teaching_only.contains("Fictional subscription assignment"));
        assert!(!teaching_only.contains(&token));

        let changed_token =
            random_hex(32).map_err(|err| QaError::new(format!("random_hex failed: {err}")))?;
        let rotation = json!({
            "p_id": created_id,
            "p_label": "Fictional explicit private feed",
            "p_include_private": true,
            "p_token": changed_token,
            "p_expected_version": created["version"],
            "p_client_id": random_uuid(),
        });
        let rotated = checked(
            owner
                .client
                .rpc("save_calendar_subscription", rotation.clone())
                .await?,
            "Rotate with private opt-in",
        )?;
        assert_eq!(
            checked(
                owner
                    .client
                    .rpc("save_calendar_subscription", rotation)
                    .await?,
                "Idempotent rotation retry",
            )?,
            rotated
        );
        assert_eq!(
            fetch_feed(&http, &fixture.url, &token)
                .await?
                .status()
                .as_u16(),
            404
        );
        let private_response = fetch_feed(&http, &fixture.url, &changed_token).await?;
        assert_eq!(private_response.status().as_u16(), 200);
        let calendar = private_response.text().await?;
        assert!(calendar.contains("Fictional private calendar appointment"));
        assert!(calendar.contains("Fictional subscription assignment"));
        assert!(!calendar.contains("FOREIGN SECRET APPOINTMENT"));
        assert!(!calendar.contains(&changed_token));
        assert!(!calendar.contains(&owner.id));
        assert!(!calendar.contains("AUTHORIZATION"));

        for bad_suffix in [
            String::new(),
            "?token=invalid".to_owned(),
            format!("?token={}", "f".repeat(64)),
            format!("?token={changed_token}&extra=1"),
        ] {
            let invalid = http.get(format!("{endpoint}{bad_suffix}")).send().await?;
            assert_eq!(invalid.status().as_u16(), 404);
            let inv_headers = invalid.headers().clone();
            assert!(
                header_str(&inv_headers, "cache-control")
                    .is_some_and(|cc| cc.contains("no-store"))
            );
            assert_eq!(invalid.text().await?, "calendar_unavailable");
        }

        let wrong_method = http.post(&endpoint).send().await?;
        // The owned native fixture validates its exact candidate identity before
        // reaching this test. Its router exempts only GET from JWT verification.
        // CLI verify_jwt=false reaches the capability handler for every method;
        // that handler refuses POST before any token lookup. Assert each precise
        // runtime contract instead of accepting an arbitrary denial status.
        let native_router = std::env::var_os("PORTAL_CANDIDATE_OWNER").is_some();
        assert_eq!(
            wrong_method.status().as_u16(),
            if native_router { 401 } else { 405 }
        );
        if !native_router {
            let wm_headers = wrong_method.headers().clone();
            assert_eq!(header_str(&wm_headers, "allow"), Some("GET"));
            assert!(
                header_str(&wm_headers, "cache-control")
                    .is_some_and(|cc| cc.contains("no-store"))
            );
            assert_eq!(wrong_method.text().await?, "method_not_allowed");
        }

        let session = owner
            .client
            .session()
            .ok_or_else(|| QaError::new("owner missing active session"))?;
        let mut auth_headers = HeaderMap::new();
        auth_headers.insert(
            HeaderName::from_static("apikey"),
            HeaderValue::from_str(&fixture.anon_key)
                .map_err(|err| QaError::new(format!("Invalid apikey header: {err}")))?,
        );
        auth_headers.insert(
            AUTHORIZATION,
            HeaderValue::from_str(&format!("Bearer {}", session.access_token))
                .map_err(|err| QaError::new(format!("Invalid Authorization header: {err}")))?,
        );
        let authenticated_wrong_method = http.post(&endpoint).headers(auth_headers).send().await?;
        assert_eq!(authenticated_wrong_method.status().as_u16(), 405);
        let awm_headers = authenticated_wrong_method.headers().clone();
        assert_eq!(header_str(&awm_headers, "allow"), Some("GET"));
        assert!(
            header_str(&awm_headers, "cache-control")
                .is_some_and(|cc| cc.contains("no-store"))
        );
        assert_eq!(
            authenticated_wrong_method.text().await?,
            "method_not_allowed"
        );

        checked(
            owner
                .client
                .rpc(
                    "revoke_calendar_subscription",
                    json!({
                        "p_id": created_id,
                        "p_expected_version": rotated["version"],
                    }),
                )
                .await?,
            "Revoke live capability",
        )?;
        let revoked = fetch_feed(&http, &fixture.url, &changed_token).await?;
        assert_eq!(revoked.status().as_u16(), 404);
        assert_eq!(revoked.text().await?, "calendar_unavailable");

        let role_token =
            random_hex(32).map_err(|err| QaError::new(format!("random_hex failed: {err}")))?;
        checked(
            owner
                .client
                .rpc(
                    "save_calendar_subscription",
                    json!({
                        "p_id": null,
                        "p_label": "Fictional role-revocation feed",
                        "p_include_private": true,
                        "p_token": role_token,
                        "p_expected_version": 0,
                        "p_client_id": random_uuid(),
                    }),
                )
                .await?,
            "Create active opt-in feed before revoking lecturer role",
        )?;
        let before_role_revocation = fetch_feed(&http, &fixture.url, &role_token).await?;
        assert_eq!(before_role_revocation.status().as_u16(), 200);
        let original_calendar = before_role_revocation.text().await?;
        assert!(original_calendar.contains("Fictional private calendar appointment"));
        assert!(original_calendar.contains("Fictional subscription assignment"));

        checked(
            fixture
                .service
                .from("user_roles")
                .delete()
                .eq("user_id", &owner.id)
                .eq("role", "lecturer")
                .execute()
                .await?,
            "Revoke only the feed owner's teaching role",
        )?;
        let after_role_revocation = fetch_feed(&http, &fixture.url, &role_token).await?;
        assert_eq!(
            after_role_revocation.status().as_u16(),
            200,
            "An active account's valid private subscription survives lecturer-role revocation"
        );
        let role_revoked_calendar = after_role_revocation.text().await?;
        assert!(role_revoked_calendar.contains("Fictional private calendar appointment"));
        assert!(!role_revoked_calendar.contains("Fictional subscription assignment"));

        println!(
            "PASS actual Auth/REST calendar owner/hash-only API, native unauthenticated Edge GET, no-store/no-referrer/no-cookie headers, explicit private opt-in/foreign isolation, stable rotation, old-token refusal, invalid/method refusal and live lecturer-role revocation"
        );
        Ok(())
    })
    .await
    .expect("api_calendar_subscriptions failed");
}
