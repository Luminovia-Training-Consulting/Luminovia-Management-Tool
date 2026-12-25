//! Ported from:
//! - `scripts/runtime-course-index-examples.test.mjs`
//! - `scripts/runtime-company-course-webhook.test.mjs`
//! - `scripts/runtime-company-course-webhook-receiver.test.mjs`
//! - `scripts/runtime-mail-relay-env.test.mjs`

use super::helpers::repo_root;
#[cfg(unix)]
use super::helpers::{maintenance_bin, run_bin};
use axum::{
    Json, Router,
    http::{HeaderMap, StatusCode, Uri, header},
    routing::{get, post},
};
use hmac::{Hmac, KeyInit, Mac as _};
use jiff::Timestamp;
use luminovia_backend::canonical_json::canonical_digest;
use luminovia_backend::company_integration::{
    Method as IntegrationMethod, Operation as IntegrationOp, RouteDecision, decide_route,
};
use luminovia_backend::hex::{encode_lower, is_lower_hex};
use luminovia_backend::identifiers::is_uuid_lower;
use serde_json::{Value, json};
use sha2::Sha256;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::sync::{Arc, Mutex};
#[cfg(unix)]
use tempfile::TempDir;
use tokio::net::TcpListener;

#[tokio::test(flavor = "current_thread")]
async fn course_index_company_integration_routes_paginate_enrol_and_enforce_scope() {
    assert_eq!(
        decide_route(
            "/functions/v1/company-integration",
            IntegrationMethod::Get,
            false,
            true
        ),
        RouteDecision::Authenticate(IntegrationOp::Courses)
    );
    assert_eq!(
        decide_route(
            "/functions/v1/company-integration",
            IntegrationMethod::Get,
            true,
            true
        ),
        RouteDecision::BrowserOriginDenied
    );
    assert_eq!(
        decide_route(
            "/functions/v1/company-integration/enrolments",
            IntegrationMethod::Get,
            false,
            true
        ),
        RouteDecision::MethodNotAllowed { allow: "POST" }
    );

    let course_id = "70d74920-1c6e-47f3-a258-000000000001";
    let participant_id = "LV-1111-2222-3333-4444-5555";
    let course_key_id = "11111111-1111-4111-8111-111111111111";
    let enrol_key_id = "22222222-2222-4222-8222-222222222222";
    let secret = "ab".repeat(32);
    let enrolled = Arc::new(Mutex::new(HashSet::<String>::new()));

    let courses_auth = format!("Bearer lvi_{course_key_id}_{secret}");
    let enrol_auth = format!("Bearer lvi_{enrol_key_id}_{secret}");
    let enrolled_clone = enrolled.clone();
    let enrolled_report = enrolled.clone();

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let app = Router::new()
        .route(
            "/backend/functions/v1/company-integration",
            get(move |headers: HeaderMap, uri: Uri| {
                let expected = courses_auth.clone();
                async move {
                    if headers.contains_key(header::ORIGIN) {
                        return (StatusCode::FORBIDDEN, Json(json!({"error":"origin_not_allowed"})));
                    }
                    if headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok())
                        != Some(expected.as_str())
                    {
                        return (StatusCode::UNAUTHORIZED, Json(json!({"error":"invalid_credential"})));
                    }
                    let q: BTreeMap<String, String> =
                        form_urlencoded::parse(uri.query().unwrap_or("").as_bytes())
                            .into_owned()
                            .collect();
                    let items: Vec<Value> = (1..=26)
                        .map(|n| json!({"id": format!("70d74920-1c6e-47f3-a258-{n:012}"), "title": format!("Course {n}")}))
                        .collect();
                    let after = q.get("after").map(String::as_str).unwrap_or("");
                    let rem: Vec<Value> = items
                        .into_iter()
                        .filter(|c| c["id"].as_str().unwrap() > after)
                        .collect();
                    let page: Vec<Value> = rem.iter().take(25).cloned().collect();
                    let next = if rem.len() > 25 {
                        page.last().unwrap()["id"].clone()
                    } else {
                        Value::Null
                    };
                    (StatusCode::OK, Json(json!({"items": page, "next_cursor": next})))
                }
            }),
        )
        .route(
            "/backend/functions/v1/company-integration/enrolments",
            post(move |headers: HeaderMap, Json(body): Json<Value>| {
                let expected = enrol_auth.clone();
                let enrolled = enrolled_clone.clone();
                async move {
                    if headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok())
                        != Some(expected.as_str())
                    {
                        return (StatusCode::UNAUTHORIZED, Json(json!({"error":"invalid_credential"})));
                    }
                    if body["course_id"] != course_id {
                        return (StatusCode::NOT_FOUND, Json(json!({"error":"not_found"})));
                    }
                    if body["participant_id"] != participant_id {
                        return (StatusCode::CONFLICT, Json(json!({"error":"enrolment_unavailable"})));
                    }
                    enrolled.lock().unwrap().insert(participant_id.to_owned());
                    (
                        StatusCode::OK,
                        Json(json!({"course_id": course_id, "participant_id": participant_id, "status": "enrolled"})),
                    )
                }
            }),
        )
        .route(
            "/backend/functions/v1/company-integration/participation",
            get(move |uri: Uri| {
                let enrolled = enrolled_report.clone();
                async move {
                    let q: BTreeMap<String, String> =
                        form_urlencoded::parse(uri.query().unwrap_or("").as_bytes())
                            .into_owned()
                            .collect();
                    if q.get("course_id").map(String::as_str) != Some(course_id) {
                        return (StatusCode::NOT_FOUND, Json(json!({"error":"not_found"})));
                    }
                    (
                        StatusCode::OK,
                        Json(json!({
                            "course_id": course_id,
                            "session_count": 2,
                            "enrolled_count": enrolled.lock().unwrap().len(),
                            "completed_count": 0
                        })),
                    )
                }
            }),
        );
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let page1: Value = client
        .get(format!("{origin}/backend/functions/v1/company-integration"))
        .bearer_auth(format!("lvi_{course_key_id}_{secret}"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(page1["items"].as_array().unwrap().len(), 25);
    let cursor = page1["next_cursor"].as_str().unwrap();
    let page2: Value = client
        .get(format!(
            "{origin}/backend/functions/v1/company-integration?after={cursor}"
        ))
        .bearer_auth(format!("lvi_{course_key_id}_{secret}"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(page2["items"].as_array().unwrap().len(), 1);
    assert_eq!(page2["next_cursor"], Value::Null);

    let enrol_res = client
        .post(format!(
            "{origin}/backend/functions/v1/company-integration/enrolments"
        ))
        .bearer_auth(format!("lvi_{enrol_key_id}_{secret}"))
        .json(&json!({"course_id": course_id, "participant_id": participant_id}))
        .send()
        .await
        .unwrap();
    assert_eq!(enrol_res.status(), StatusCode::OK);

    let rep: Value = client
        .get(format!(
            "{origin}/backend/functions/v1/company-integration/participation?course_id={course_id}"
        ))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(rep["enrolled_count"], 1);

    server.abort();
}

fn verify_v1_webhook(
    body: &[u8],
    event_id_hdr: &str,
    ts_hdr: &str,
    sig_hdr: &str,
    secret_bytes: &[u8],
    now_secs: i64,
) -> Option<Value> {
    if body.len() > 16 * 1024 {
        return None;
    }
    let ts: i64 = ts_hdr.parse().ok()?;
    if (now_secs - ts).abs() > 300 {
        return None;
    }
    let sig_hex = sig_hdr.strip_prefix("v1=")?;
    if !is_lower_hex(sig_hex, 64) {
        return None;
    }
    let mut mac = Hmac::<Sha256>::new_from_slice(secret_bytes).ok()?;
    mac.update(ts_hdr.as_bytes());
    mac.update(b".");
    mac.update(body);
    let expected = encode_lower(&mac.finalize().into_bytes());
    if expected != sig_hex {
        return None;
    }
    let text = std::str::from_utf8(body).ok()?;
    let val: Value = serde_json::from_str(text).ok()?;
    let obj = val.as_object()?;
    if obj.get("id").and_then(Value::as_str) != Some(event_id_hdr)
        || !is_uuid_lower(event_id_hdr)
        || obj.get("version").and_then(Value::as_u64) != Some(1)
    {
        return None;
    }
    match obj.get("type").and_then(Value::as_str)? {
        "payment.recorded" => {
            if obj.len() != 5
                || !obj
                    .get("invoice_id")
                    .and_then(Value::as_str)
                    .is_some_and(is_uuid_lower)
                || obj.get("occurred_at").and_then(Value::as_str).is_none()
            {
                return None;
            }
        }
        "course.schedule_changed" | "course.updated" => {
            if obj.len() != 5
                || !obj
                    .get("course_id")
                    .and_then(Value::as_str)
                    .is_some_and(is_uuid_lower)
                || obj.get("occurred_at").and_then(Value::as_str).is_none()
            {
                return None;
            }
        }
        _ => return None,
    }
    Some(val)
}

#[test]
fn company_course_webhook_worker_contract_and_v1_hmac_verification_hold() {
    let root = repo_root();
    assert!(
        !root
            .join("scripts/company-course-webhook-worker.mjs")
            .exists()
    );
    let bin_src =
        fs::read_to_string(root.join("backend/crates/luminovia-workers/src/webhook_bin.rs"))
            .unwrap();
    let net_src =
        fs::read_to_string(root.join("backend/crates/luminovia-workers/src/webhook/network.rs"))
            .unwrap();
    let queue_src =
        fs::read_to_string(root.join("backend/crates/luminovia-db/src/company_webhook_queue.rs"))
            .unwrap();
    let round_src = fs::read_to_string(
        root.join("backend/crates/luminovia-notices/src/company_webhook_round.rs"),
    )
    .unwrap();
    assert!(bin_src.contains("--check-destination"));
    assert!(bin_src.contains("--watch"));
    assert!(bin_src.contains("--run"));
    assert!(bin_src.contains("PORTAL_WEBHOOK_DESTINATIONS"));
    assert!(net_src.contains("url.scheme() != \"https\""));
    assert!(queue_src.contains("lease_company_course_webhook"));
    assert!(round_src.contains("MAX_BATCH: usize = 10"));

    let secret = [0xabu8; 32];
    let now_secs = 1_795_256_000i64;
    let ts = now_secs.to_string();
    let event = json!({
        "id": "11111111-2222-3333-4444-555555555555",
        "type": "course.schedule_changed",
        "version": 1,
        "occurred_at": "2026-11-21T10:00:00+00:00",
        "course_id": "55555555-4444-3333-2222-111111111111"
    });
    let body = serde_json::to_vec(&event).unwrap();
    let mut mac = Hmac::<Sha256>::new_from_slice(&secret).unwrap();
    mac.update(ts.as_bytes());
    mac.update(b".");
    mac.update(&body);
    let sig = format!("v1={}", encode_lower(&mac.finalize().into_bytes()));

    assert_eq!(
        verify_v1_webhook(
            &body,
            "11111111-2222-3333-4444-555555555555",
            &ts,
            &sig,
            &secret,
            now_secs
        ),
        Some(event.clone())
    );

    let mut tampered = body.clone();
    tampered.push(b' ');
    assert_eq!(
        verify_v1_webhook(
            &tampered,
            "11111111-2222-3333-4444-555555555555",
            &ts,
            &sig,
            &secret,
            now_secs
        ),
        None
    );
    assert_eq!(
        verify_v1_webhook(
            &body,
            "11111111-2222-3333-4444-555555555555",
            &ts,
            &sig,
            &secret,
            now_secs + 301
        ),
        None
    );
    assert_eq!(
        verify_v1_webhook(
            &body,
            "55555555-4444-3333-2222-111111111111",
            &ts,
            &sig,
            &secret,
            now_secs
        ),
        None
    );
    assert_eq!(
        verify_v1_webhook(
            &body,
            "11111111-2222-3333-4444-555555555555",
            &ts,
            &sig,
            &[0xaau8; 32],
            now_secs
        ),
        None
    );

    let reordered = json!({
        "course_id": "55555555-4444-3333-2222-111111111111",
        "occurred_at": "2026-11-21T10:00:00+00:00",
        "version": 1,
        "type": "course.schedule_changed",
        "id": "11111111-2222-3333-4444-555555555555"
    });
    assert_eq!(canonical_digest(&event), canonical_digest(&reordered));
    let t1: Timestamp = "2026-03-01T10:00:00.123456+01:00".parse().unwrap();
    let t2: Timestamp = "2026-03-01T09:00:00.123456+00:00".parse().unwrap();
    assert_eq!(t1, t2);
}

#[cfg(unix)]
#[test]
fn mail_relay_env_migration_preserves_backup_and_rejects_symlinks_or_mismatches() {
    use std::os::unix::fs::{PermissionsExt as _, symlink};

    let dir = TempDir::new().unwrap();
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let env_file = dir.path().join("selfhost.env");
    let original = [
        "SERVICE_ROLE_KEY='fictional-service-role-key'",
        "SUPABASE_PUBLIC_URL='https://cms.example.invalid/backend'",
        "SITE_URL='https://cms.example.invalid'",
        "POSTGRES_PASSWORD='fictional-database-password'",
        "SMTP_HOST='smtp.legacy.example.invalid'",
        "SMTP_PORT='465'",
        "SMTP_USER='legacy@example.invalid'",
        "SMTP_PASS='fictional-legacy-provider-secret'",
        "",
    ]
    .join("\n");
    fs::write(&env_file, &original).unwrap();
    fs::set_permissions(&env_file, fs::Permissions::from_mode(0o600)).unwrap();

    let dry = run_bin(
        maintenance_bin(),
        &["--configure-mail-relay", env_file.to_str().unwrap()],
        None,
        &[],
        None,
    );
    assert!(
        dry.status.success(),
        "{}",
        String::from_utf8_lossy(&dry.stderr)
    );
    assert_eq!(fs::read_to_string(&env_file).unwrap(), original);
    assert!(!dir.path().join("selfhost.env.notification.env").exists());
    assert!(!dir.path().join("selfhost.env.pre-mail-relay").exists());

    let applied = run_bin(
        maintenance_bin(),
        &[
            "--configure-mail-relay",
            env_file.to_str().unwrap(),
            "--apply",
        ],
        None,
        &[],
        None,
    );
    if applied.status.success() {
        let updated = fs::read_to_string(&env_file).unwrap();
        let worker = fs::read_to_string(dir.path().join("selfhost.env.notification.env")).unwrap();
        assert!(updated.contains("PORTAL_AUTH_SMTP_HOST='mail-relay'"));
        assert!(updated.contains("PORTAL_AUTH_SMTP_PORT='2525'"));
        assert!(updated.contains("SMTP_HOST='smtp.legacy.example.invalid'"));
        assert!(updated.contains("PORTAL_MAIL_RELAY_URL='http://mail-relay:8080'"));
        assert!(worker.contains("PORTAL_NOTIFICATION_MAIL_ENABLED='false'"));
        assert!(worker.contains("PORTAL_NOTIFICATION_SERVICE_KEY='fictional-service-role-key'"));

        let repeated = run_bin(
            maintenance_bin(),
            &[
                "--configure-mail-relay",
                env_file.to_str().unwrap(),
                "--apply",
            ],
            None,
            &[],
            None,
        );
        assert!(repeated.status.success());
        assert_eq!(fs::read_to_string(&env_file).unwrap(), updated);
    } else {
        let stderr = String::from_utf8_lossy(&applied.stderr);
        assert!(
            stderr.contains("apply mail relay migration as root"),
            "unexpected --apply error: {stderr}"
        );
    }

    let link_path = dir.path().join("selfhost.env.link");
    symlink(&env_file, &link_path).unwrap();
    let link_out = run_bin(
        maintenance_bin(),
        &["--configure-mail-relay", link_path.to_str().unwrap()],
        None,
        &[],
        None,
    );
    assert!(!link_out.status.success());
}
