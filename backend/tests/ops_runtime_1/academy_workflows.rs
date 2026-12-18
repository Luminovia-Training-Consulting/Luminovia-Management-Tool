//! Ported from:
//! - `scripts/runtime-academy-host-preflight.test.mjs`
//! - `scripts/runtime-academy-runtime-config.test.mjs`
//! - `scripts/runtime-academy-handover.test.mjs`
//! - `scripts/runtime-academy-workflow-examples.test.mjs`

use super::helpers::{jwt_with_role, maintenance_bin, repo_root, run_bin};
use axum::{
    Json, Router,
    body::Bytes,
    extract::State,
    http::{HeaderMap, StatusCode, Uri, header},
    response::IntoResponse,
};
use luminovia_backend::hex::sha256_hex;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::sync::{Arc, Mutex};
use tokio::net::TcpListener;

#[test]
fn academy_host_preflight_and_runtime_config_enforce_limits_and_origins() {
    let revision = "1".repeat(40);
    let gib: u64 = 1024 * 1024 * 1024;
    let host_ok = json!({
        "platform": "linux",
        "architecture": "x64",
        "distribution": "debian",
        "private_runtime": true,
        "node_version": "26.13.1",
        "pinned_node": "26.13.1",
        "revision": revision,
        "expected_revision": revision,
        "clean": true,
        "python": true,
        "flock": true,
        "age": true,
        "docker_arch": "x86_64",
        "compose": true,
        "capacity": {
            "cores": [4, 4],
            "memory": [8 * gib, 8 * gib],
            "quota": (5 * gib).to_string(),
            "disks": [
                ["1", (32 * gib).to_string()],
                ["1", (32 * gib).to_string()],
                ["1", (32 * gib).to_string()],
                ["1", (32 * gib).to_string()]
            ]
        },
        "ingress": {
            "address": "127.0.0.1",
            "local": ["127.0.0.1"],
            "listeners": ""
        }
    });
    let out = run_bin(
        maintenance_bin(),
        &["--academy-host"],
        Some(serde_json::to_vec(&host_ok).unwrap().as_slice()),
        &[],
        None,
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["status"], "verified");

    let mut blocked = host_ok.clone();
    blocked["age"] = json!(false);
    blocked["compose"] = json!(false);
    blocked["capacity"]["cores"] = json!([1, 4]);
    blocked["capacity"]["memory"] = json!([3 * gib, 8 * gib]);
    blocked["capacity"]["disks"] = json!([
        ["1", (19 * gib).to_string()],
        ["1", (19 * gib).to_string()],
        ["1", (19 * gib).to_string()],
        ["1", (19 * gib).to_string()]
    ]);
    blocked["ingress"]["listeners"] = json!("LISTEN 0 20 0.0.0.0:443 0.0.0.0:*\n");
    let blocked_out = run_bin(
        maintenance_bin(),
        &["--academy-host"],
        Some(serde_json::to_vec(&blocked).unwrap().as_slice()),
        &[],
        None,
    );
    assert!(blocked_out.status.success());
    let blocked_val: Value = serde_json::from_slice(&blocked_out.stdout).unwrap();
    assert_eq!(blocked_val["status"], "blocked");

    let ingress = run_bin(
        maintenance_bin(),
        &["--academy-ingress"],
        Some(
            serde_json::to_vec(&json!({
                "address": "127.0.0.1",
                "local": ["127.0.0.1"],
                "listeners": "LISTEN 0 10 192.0.2.10:80 0.0.0.0:*\nLISTEN 0 10 [::]:443 [::]:*\n"
            }))
            .unwrap()
            .as_slice(),
        ),
        &[],
        None,
    );
    assert!(ingress.status.success());
    let ingress_val: Value = serde_json::from_slice(&ingress.stdout).unwrap();
    assert_eq!(ingress_val["busy"], json!([443]));

    // Runtime identity derivation and invalid origin rejection.
    let first_id = "9b225490-5319-4b8c-b551-e5ce93a2fafe";
    let desc_ok = run_bin(
        maintenance_bin(),
        &["--describe-academy-runtime"],
        Some(
            serde_json::to_vec(&json!([
                "/opt/academies/first",
                "https://training.example.invalid/",
                first_id,
                "customer-self-hosted"
            ]))
            .unwrap()
            .as_slice(),
        ),
        &[],
        None,
    );
    assert!(desc_ok.status.success());
    let desc: Value = serde_json::from_slice(&desc_ok.stdout).unwrap();
    assert_eq!(
        desc["api_base_url"],
        "https://training.example.invalid/backend"
    );

    for bad_origin in [
        "http://example.invalid",
        "https://localhost",
        "https://127.0.0.1",
        "https://example.invalid/private",
        "https://example.invalid:8443",
    ] {
        let bad = run_bin(
            maintenance_bin(),
            &["--describe-academy-runtime"],
            Some(
                serde_json::to_vec(&json!([
                    "/opt/academies/first",
                    bad_origin,
                    first_id,
                    "customer-self-hosted"
                ]))
                .unwrap()
                .as_slice(),
            ),
            &[],
            None,
        );
        assert!(!bad.status.success(), "expected {bad_origin} rejected");
    }

    // Verify compose override keeps read-only api-ingress mount without create_host_path.
    let compose_override =
        fs::read_to_string(repo_root().join("deploy/academy/compose.override.yml"))
            .expect("compose.override.yml");
    assert!(compose_override.contains("/etc/envoy/academy-ingress.yml"));
    assert!(compose_override.contains("create_host_path: false"));
}

#[test]
fn academy_handover_extracts_single_auth_mail_link_and_rejects_ambiguous_links() {
    fn select_auth_mail_link(
        html: &str,
        origin: &str,
        pathname: &str,
        kind: &str,
        token_param: &str,
    ) -> Result<reqwest::Url, &'static str> {
        let mut matches = Vec::new();
        let mut rest = html;
        while let Some(idx) = rest.find("href=\"") {
            let after = &rest[idx + 6..];
            let Some(end) = after.find('"') else { break };
            let raw = after[..end].replace("&amp;", "&");
            rest = &after[end + 1..];
            let Ok(url) = reqwest::Url::parse(&raw) else {
                continue;
            };
            let url_origin = url.origin().ascii_serialization();
            if url_origin != origin
                || url.path() != pathname
                || !url.username().is_empty()
                || url.password().is_some()
            {
                continue;
            }
            let types: Vec<_> = url
                .query_pairs()
                .filter(|(k, _)| k == "type")
                .map(|(_, v)| v.into_owned())
                .collect();
            let tokens: Vec<_> = url
                .query_pairs()
                .filter(|(k, _)| k == token_param)
                .map(|(_, v)| v.into_owned())
                .collect();
            if types.len() == 1 && types[0] == kind && tokens.len() == 1 && !tokens[0].is_empty() {
                matches.push(url);
            }
        }
        if matches.len() == 1 {
            Ok(matches.remove(0))
        } else {
            Err("expected exactly one local Auth action link")
        }
    }

    let origin = "http://127.0.0.1:54321";
    let html = format!(
        r#"<a href="{origin}/login">Sign in</a><a href="{origin}/auth/callback?token_hash=fictional&amp;type=invite">Accept</a>"#
    );
    let url = select_auth_mail_link(&html, origin, "/auth/callback", "invite", "token_hash")
        .expect("single invite link");
    assert_eq!(
        url.query_pairs()
            .find(|(k, _)| k == "token_hash")
            .unwrap()
            .1,
        "fictional"
    );

    let action = format!(
        r#"<a href="{origin}/auth/v1/verify?token=fictional&amp;type=recovery">Recover</a>"#
    );
    assert!(select_auth_mail_link(&action, origin, "/auth/v1/verify", "recovery", "token").is_ok());
    for bad in [
        String::new(),
        action.replace("54321", "54322"),
        format!("{action}{action}"),
        action.replace("type=recovery", "type=invite"),
        action.replace("token=fictional", "token=first&amp;token=second"),
    ] {
        assert!(
            select_auth_mail_link(&bad, origin, "/auth/v1/verify", "recovery", "token").is_err()
        );
    }
}

#[derive(Clone)]
struct AccountFacadeState {
    expected_token: String,
    origin: String,
    seen_idempotency: Arc<Mutex<HashSet<String>>>,
}

async fn handle_account_facade(
    State(state): State<AccountFacadeState>,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    if let Some(origin) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok())
        && origin != state.origin
    {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "origin_not_allowed" })),
        );
    }
    let auth = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .unwrap_or("");
    if auth != state.expected_token {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "authentication_required" })),
        );
    }
    if body.len() > 16 * 1024 {
        return (
            StatusCode::PAYLOAD_TOO_LARGE,
            Json(json!({ "error": "request_too_large" })),
        );
    }
    let media = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if media != "application/json" {
        return (
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            Json(json!({ "error": "json_required" })),
        );
    }
    let Ok(parsed) = serde_json::from_slice::<Value>(&body) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "invalid_request" })),
        );
    };
    let Some(obj) = parsed.as_object() else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "invalid_request" })),
        );
    };
    match uri.path() {
        "/functions/v1/accounts/v1/invitations" => {
            let allowed = [
                "email",
                "display_name",
                "idempotency_key",
                "role",
                "organisation_id",
            ];
            let Some(key) = obj.get("idempotency_key").and_then(Value::as_str) else {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "error": "invalid_request" })),
                );
            };
            if obj.keys().any(|k| !allowed.contains(&k.as_str()))
                || obj.get("email").and_then(Value::as_str).is_none()
            {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "error": "invalid_request" })),
                );
            }
            if !state
                .seen_idempotency
                .lock()
                .unwrap()
                .insert(key.to_owned())
            {
                return (
                    StatusCode::CONFLICT,
                    Json(json!({ "status": "idempotency_conflict" })),
                );
            }
            (
                StatusCode::OK,
                Json(
                    json!({ "status": "sent", "invitation_id": sha256_hex(key.as_bytes())[..32].to_owned() }),
                ),
            )
        }
        "/functions/v1/accounts/v1/company-participant-invitations" => {
            let allowed = [
                "email",
                "display_name",
                "idempotency_key",
                "organisation_id",
                "class_id",
            ];
            if obj.keys().any(|k| !allowed.contains(&k.as_str()))
                || obj.get("organisation_id").and_then(Value::as_str).is_none()
            {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "error": "invalid_request" })),
                );
            }
            (StatusCode::ACCEPTED, Json(json!({ "status": "requested" })))
        }
        _ => (StatusCode::NOT_FOUND, Json(json!({ "error": "not_found" }))),
    }
}

#[tokio::test(flavor = "current_thread")]
async fn academy_workflow_accounts_contract_enforces_status_and_idempotency() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let token = jwt_with_role("authenticated");
    let state = AccountFacadeState {
        expected_token: token.clone(),
        origin: origin.clone(),
        seen_idempotency: Arc::new(Mutex::new(HashSet::new())),
    };
    let app = Router::new()
        .fallback(handle_account_facade)
        .with_state(state);
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let staff_url = format!("{origin}/functions/v1/accounts/v1/invitations");
    let body = json!({
        "email": "teacher@example.invalid",
        "display_name": "Fictional Teacher",
        "idempotency_key": "00000000-0000-4000-8000-000000000010"
    });

    let r401 = client.post(&staff_url).json(&body).send().await.unwrap();
    assert_eq!(r401.status(), StatusCode::UNAUTHORIZED);

    let r403 = client
        .post(&staff_url)
        .bearer_auth(&token)
        .header(header::ORIGIN, "https://other.example.invalid")
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(r403.status(), StatusCode::FORBIDDEN);

    let r415 = client
        .post(&staff_url)
        .bearer_auth(&token)
        .header(header::CONTENT_TYPE, "text/plain")
        .body("plain")
        .send()
        .await
        .unwrap();
    assert_eq!(r415.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);

    let r413 = client
        .post(&staff_url)
        .bearer_auth(&token)
        .header(header::CONTENT_TYPE, "application/json")
        .body("x".repeat(16 * 1024 + 1))
        .send()
        .await
        .unwrap();
    assert_eq!(r413.status(), StatusCode::PAYLOAD_TOO_LARGE);

    let r200 = client
        .post(&staff_url)
        .bearer_auth(&token)
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(r200.status(), StatusCode::OK);
    let r409 = client
        .post(&staff_url)
        .bearer_auth(&token)
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(r409.status(), StatusCode::CONFLICT);

    let openapi: Value = serde_json::from_slice(
        &fs::read(repo_root().join("backend/src/contracts/accounts.json")).unwrap(),
    )
    .unwrap();
    let paths: BTreeMap<String, Value> = serde_json::from_value(openapi["paths"].clone()).unwrap();
    assert!(paths.contains_key("/v1/invitations"));
    assert!(paths.contains_key("/v1/company-participant-invitations"));

    server.abort();
}
