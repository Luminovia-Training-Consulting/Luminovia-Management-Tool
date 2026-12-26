//! Ported from `scripts/portal-http-api-check.mjs`.
//! Verifies published HTTP aliases using actual Auth, Edge, and PostgREST on the disposable stack.

use crate::qa::api::{checked, test_actor_headers, with_api_fixture};
use crate::qa::require_portal_test_mode;
use crate::qa::util::{QaError, random_uuid};
use reqwest::Method;
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, HeaderMap, HeaderValue, ORIGIN};
use serde_json::{Value, json};
use std::time::Duration;

struct RawHttpResponse {
    status: u16,
    headers: HeaderMap,
    body: Vec<u8>,
}

impl RawHttpResponse {
    fn json(self, expected_status: u16) -> Result<Value, QaError> {
        let body_text = String::from_utf8_lossy(&self.body);
        assert_eq!(
            self.status, expected_status,
            "expected status {expected_status}, got {} ({body_text})",
            self.status
        );
        Ok(serde_json::from_slice(&self.body)?)
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

fn assert_problem(
    resp: RawHttpResponse,
    expected_status: u16,
    expected_error: &str,
) -> Result<(), QaError> {
    let content_type = resp
        .headers
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let body = resp.json(expected_status)?;
    assert_eq!(content_type.as_deref(), Some("application/problem+json"));
    assert_eq!(body["error"], expected_error);
    assert_eq!(body["status"], expected_status);
    assert!(
        body["detail"].as_str().is_some_and(|d| !d.is_empty()),
        "expected non-empty RFC 9457 detail in {body}"
    );
    assert!(
        body["type"]
            .as_str()
            .is_some_and(|t| t.starts_with("urn:luminovia:problem:")),
        "expected RFC 9457 problem type in {body}"
    );
    Ok(())
}

fn build_http_client() -> Result<reqwest::Client, QaError> {
    let mut builder = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(15));
    if let Some(cert_path) = std::env::var_os("SSL_CERT_FILE").filter(|s| !s.is_empty()) {
        let pem = std::fs::read(std::path::Path::new(&cert_path))?;
        let cert = reqwest::Certificate::from_pem(&pem)?;
        builder = builder.add_root_certificate(cert);
    }
    Ok(builder.build()?)
}

async fn http_request(
    client: &reqwest::Client,
    base_url: &str,
    method: Method,
    path: &str,
    headers: &HeaderMap,
    args: Option<Value>,
) -> Result<RawHttpResponse, QaError> {
    let base = base_url.trim_end_matches('/');
    let rel = if path.starts_with('/') {
        path.to_owned()
    } else {
        format!("/{path}")
    };
    let mut endpoint = format!("{base}{rel}");
    let mut req_headers = headers.clone();
    let mut body_bytes: Option<Vec<u8>> = None;

    if let Some(val) = args {
        if method == Method::GET {
            let encoded = serde_json::to_string(&val)?;
            let qs = form_urlencoded::Serializer::new(String::new())
                .append_pair("input", &encoded)
                .finish();
            endpoint.push('?');
            endpoint.push_str(&qs);
        } else {
            req_headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
            body_bytes = Some(serde_json::to_vec(&val)?);
        }
    }

    let mut req = client.request(method, endpoint).headers(req_headers);
    if let Some(bytes) = body_bytes {
        req = req.body(bytes);
    }
    let resp = req.send().await?;
    let status = resp.status().as_u16();
    let resp_headers = resp.headers().clone();
    let body = resp.bytes().await?.to_vec();
    Ok(RawHttpResponse {
        status,
        headers: resp_headers,
        body,
    })
}

fn is_valid_lvp_credential(cred: &str) -> bool {
    let Some(rest) = cred.strip_prefix("lvp_") else {
        return false;
    };
    let Some((uuid_part, hex_part)) = rest.split_once('_') else {
        return false;
    };
    uuid_part.len() == 36
        && uuid_part
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f' | b'-'))
        && hex_part.len() == 64
        && hex_part
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

#[tokio::test]
async fn api_portal_http() {
    if !require_portal_test_mode("api_portal_http") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let http = build_http_client()?;
        let owner = fixture.actor("http-view-owner", "lecturer").await?;
        let peer = fixture.actor("http-view-peer", "lecturer").await?;
        let owner_headers = test_actor_headers(&owner, &fixture.recovery_endpoints.app_origin)?;
        let peer_headers = test_actor_headers(&peer, &fixture.recovery_endpoints.app_origin)?;

        let bootstrap = http_request(
            &http,
            &fixture.url,
            Method::POST,
            "/rest/v1/rpc/portal_bootstrap",
            &owner_headers,
            Some(json!({})),
        )
        .await?
        .json(200)?;
        assert_eq!(bootstrap["access"], true);
        assert_eq!(bootstrap["capabilities"]["edition"], "internal");
        assert_eq!(
            bootstrap["permissions"],
            json!([]),
            "expected empty staff permissions for lecturer in {bootstrap}"
        );
        assert!(
            bootstrap["directory"]
                .as_array()
                .is_some_and(|r| r.iter().any(|v| v == "lecturer")),
            "expected lecturer role in bootstrap directory {bootstrap}"
        );

        let prefix = "/functions/v1/portal-api/v1/";
        let list = format!("{prefix}saved_job_views");
        let update = format!("{prefix}save_job_view");
        let remove = format!("{prefix}remove_job_view");

        assert_eq!(
            http_request(
                &http,
                &fixture.url,
                Method::GET,
                &list,
                &owner_headers,
                Some(json!({}))
            )
            .await?
            .json(200)?,
            json!([])
        );

        let view_id = random_uuid();
        let args = json!({
            "p_id": view_id,
            "p_name": "Fictional scoped HTTP view",
            "p_filters": { "q": "Überblick + owner" },
            "p_expected_version": 0,
        });
        let created = http_request(
            &http,
            &fixture.url,
            Method::POST,
            "/rest/v1/rpc/save_job_view",
            &owner_headers,
            Some(args.clone()),
        )
        .await?
        .json(200)?;
        assert_eq!(created["id"], args["p_id"]);
        assert_eq!(created["version"], 1);

        let mut missing_id = args.clone();
        missing_id["p_id"] = Value::Null;
        assert_problem(
            http_request(
                &http,
                &fixture.url,
                Method::PUT,
                &update,
                &owner_headers,
                Some(missing_id),
            )
            .await?,
            400,
            "existing_record_id_required",
        )?;

        let mut unknown_id = args.clone();
        unknown_id["p_id"] = json!(random_uuid());
        assert_problem(
            http_request(
                &http,
                &fixture.url,
                Method::PUT,
                &update,
                &owner_headers,
                Some(unknown_id),
            )
            .await?,
            400,
            "existing_record_version_required",
        )?;

        let mut revise_args = args;
        revise_args["p_name"] = json!("Fictional saved HTTP view revised");
        revise_args["p_expected_version"] = created["version"].clone();
        let put = http_request(
            &http,
            &fixture.url,
            Method::PUT,
            &update,
            &owner_headers,
            Some(revise_args),
        )
        .await?
        .json(200)?;
        assert_eq!(put["id"], created["id"]);
        assert_eq!(put["version"], 2);
        assert_eq!(put["name"], "Fictional saved HTTP view revised");
        assert_eq!(put["filters"], created["filters"]);

        let owner_list = http_request(
            &http,
            &fixture.url,
            Method::GET,
            &list,
            &owner_headers,
            None,
        )
        .await?;
        let cache_control = owner_list
            .headers
            .get("cache-control")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        assert!(
            cache_control.contains("no-store"),
            "expected no-store in cache-control, got {cache_control:?}"
        );
        let acao = owner_list
            .headers
            .get("access-control-allow-origin")
            .and_then(|v| v.to_str().ok());
        assert!(
            acao == Some(fixture.recovery_endpoints.app_origin.as_str()) || acao == Some("*"),
            "The worker or local gateway permits the approved Origin, got {acao:?}"
        );

        let mut bad_origin_headers = owner_headers.clone();
        bad_origin_headers.insert(
            ORIGIN,
            HeaderValue::from_static("https://unapproved.example.invalid"),
        );
        let foreign_origin = http_request(
            &http,
            &fixture.url,
            Method::GET,
            &list,
            &bad_origin_headers,
            None,
        )
        .await?;
        assert_problem(foreign_origin, 403, "origin_not_allowed")?;

        assert_eq!(owner_list.json(200)?, json!([put]));
        assert_eq!(
            http_request(&http, &fixture.url, Method::GET, &list, &peer_headers, None)
                .await?
                .json(200)?,
            json!([])
        );

        let delete_args = json!({
            "p_id": put["id"],
            "p_expected_version": put["version"],
        });
        let denied = http_request(
            &http,
            &fixture.url,
            Method::DELETE,
            &remove,
            &peer_headers,
            Some(delete_args.clone()),
        )
        .await?
        .json(403)?;
        assert_eq!(denied["code"], "42501");

        let stale = http_request(
            &http,
            &fixture.url,
            Method::DELETE,
            &remove,
            &owner_headers,
            Some(json!({
                "p_id": put["id"],
                "p_expected_version": created["version"],
            })),
        )
        .await?
        .json(409)?;
        assert_eq!(stale["code"], "40001");
        assert_eq!(
            http_request(
                &http,
                &fixture.url,
                Method::GET,
                &list,
                &owner_headers,
                None
            )
            .await?
            .json(200)?,
            json!([put])
        );

        let deleted = http_request(
            &http,
            &fixture.url,
            Method::DELETE,
            &remove,
            &owner_headers,
            Some(delete_args),
        )
        .await?;
        assert_eq!(deleted.status, 204);
        assert_eq!(deleted.text(), "");
        assert_eq!(
            http_request(
                &http,
                &fixture.url,
                Method::GET,
                &list,
                &owner_headers,
                None
            )
            .await?
            .json(200)?,
            json!([])
        );

        let profile = format!("{prefix}own_profile_details");
        let native_profile = http_request(
            &http,
            &fixture.url,
            Method::POST,
            "/rest/v1/rpc/own_profile_details",
            &owner_headers,
            Some(json!({})),
        )
        .await?
        .json(200)?;
        assert_eq!(
            http_request(
                &http,
                &fixture.url,
                Method::GET,
                &profile,
                &owner_headers,
                None
            )
            .await?
            .json(200)?,
            native_profile
        );

        let notice = random_uuid();
        checked(
            fixture
                .service
                .from("notifications")
                .insert(json!({
                    "id": notice,
                    "user_id": owner.id,
                    "kind": "activity",
                    "resource_id": random_uuid(),
                }))
                .execute()
                .await?,
            "Create a fictional HTTP notice",
        )?;
        {
            let service = fixture.service.clone();
            let notice_cleanup = notice.clone();
            fixture.defer(async move {
                checked(
                    service
                        .from("notifications")
                        .delete()
                        .eq("id", &notice_cleanup)
                        .execute()
                        .await?,
                    "Remove the test notice",
                )?;
                Ok(())
            });
        }

        let state = format!("{prefix}mark_notifications");
        let body = json!({ "p_ids": [notice], "p_read": true });
        assert_eq!(
            http_request(
                &http,
                &fixture.url,
                Method::PATCH,
                &state,
                &peer_headers,
                Some(body.clone()),
            )
            .await?
            .json(403)?["code"],
            "42501"
        );
        assert_eq!(
            http_request(
                &http,
                &fixture.url,
                Method::PATCH,
                &state,
                &owner_headers,
                Some(body.clone()),
            )
            .await?
            .json(200)?,
            1
        );

        let inbox = http_request(
            &http,
            &fixture.url,
            Method::GET,
            &format!("{prefix}notification_inbox"),
            &owner_headers,
            None,
        )
        .await?
        .json(200)?;
        let item = inbox["items"]
            .as_array()
            .expect("inbox items must be an array")
            .iter()
            .find(|row| row["id"].as_str() == Some(notice.as_str()))
            .expect("notice must appear in inbox");
        assert!(
            item["read_at"].as_str().is_some_and(|s| !s.is_empty()),
            "PATCH persists the owner's read state"
        );

        assert_eq!(
            http_request(
                &http,
                &fixture.url,
                Method::PATCH,
                &state,
                &owner_headers,
                Some(json!({ "p_ids": [notice], "p_read": false })),
            )
            .await?
            .json(200)?,
            1
        );

        let put_state = http_request(
            &http,
            &fixture.url,
            Method::PUT,
            &state,
            &owner_headers,
            Some(body),
        )
        .await?;
        assert_eq!(put_state.status, 405);
        assert_eq!(
            put_state.headers.get("allow").and_then(|v| v.to_str().ok()),
            Some("PATCH, OPTIONS")
        );
        println!(
            "Verified live scoped GET, POST, PUT, PATCH and DELETE through ordinary local Auth."
        );

        // Machine credentials stay on the scoped worker route from real Auth
        // management through PostgREST, without printing the issued secret.
        let administrator = fixture.actor("http-token-admin", "admin").await?;
        let planner = fixture.actor("http-token-planner", "management").await?;
        let admin_headers =
            test_actor_headers(&administrator, &fixture.recovery_endpoints.app_origin)?;
        let planner_headers = test_actor_headers(&planner, &fixture.recovery_endpoints.app_origin)?;

        let admin_bootstrap = http_request(
            &http,
            &fixture.url,
            Method::POST,
            "/rest/v1/rpc/portal_bootstrap",
            &admin_headers,
            Some(json!({})),
        )
        .await?
        .json(200)?;
        assert_eq!(admin_bootstrap["access"], true);
        assert_eq!(admin_bootstrap["capabilities"]["edition"], "internal");
        assert!(
            admin_bootstrap["permissions"]
                .as_array()
                .is_some_and(|p| !p.is_empty()),
            "expected non-empty permissions for admin in {admin_bootstrap}"
        );
        assert!(
            admin_bootstrap["directory"]
                .as_array()
                .is_some_and(|r| r.iter().any(|v| v == "admin")),
            "expected admin role in bootstrap directory {admin_bootstrap}"
        );

        let rpc = |name: &str, headers: &HeaderMap, args: Value| {
            let http = &http;
            let base = fixture.url.as_str();
            let path = format!("/rest/v1/rpc/{name}");
            let h = headers.clone();
            async move { http_request(http, base, Method::POST, &path, &h, Some(args)).await }
        };

        let target = json!({ "p_user_id": planner.id });
        let overview = rpc("account_api_access", &admin_headers, target.clone())
            .await?
            .json(200)?;
        assert_eq!(
            overview,
            json!({ "eligible": true, "scopes": [], "tokens": [] })
        );
        assert_eq!(
            rpc("account_api_access", &planner_headers, target.clone())
                .await?
                .status,
            403
        );
        rpc(
            "set_account_api_access",
            &admin_headers,
            json!({
                "p_user_id": planner.id,
                "p_scopes": ["planning.read"],
                "p_expected_scopes": [],
            }),
        )
        .await?
        .json(200)?;

        let issued = rpc(
            "issue_account_api_token",
            &admin_headers,
            json!({
                "p_user_id": planner.id,
                "p_label": "Fictional planning read",
                "p_scopes": ["planning.read"],
                "p_days": 1,
            }),
        )
        .await?
        .json(200)?;
        let credential = issued["credential"]
            .as_str()
            .expect("issued credential must be a string");
        assert!(
            is_valid_lvp_credential(credential),
            "A one-time token was issued"
        );

        let mut machine = HeaderMap::new();
        machine.insert(
            AUTHORIZATION,
            HeaderValue::from_str(&format!("Bearer {credential}"))
                .map_err(|e| QaError::new(format!("Invalid bearer token: {e}")))?,
        );
        let targets = format!("{prefix}token_planning_targets");
        let options = json!({ "p_kind": "course_run", "p_limit": 2 });
        let page = http_request(
            &http,
            &fixture.url,
            Method::GET,
            &targets,
            &machine,
            Some(options.clone()),
        )
        .await?
        .json(200)?;
        let page_items = page["items"].as_array().expect("page.items must be array");
        assert!(page_items.len() <= 2);

        assert_eq!(
            http_request(&http, &fixture.url, Method::GET, &profile, &machine, None)
                .await?
                .status,
            401
        );

        let mut machine_with_origin = machine.clone();
        machine_with_origin.insert(
            ORIGIN,
            HeaderValue::from_str(&fixture.recovery_endpoints.app_origin)
                .map_err(|e| QaError::new(format!("Invalid origin: {e}")))?,
        );
        assert_eq!(
            http_request(
                &http,
                &fixture.url,
                Method::GET,
                &targets,
                &machine_with_origin,
                Some(options.clone()),
            )
            .await?
            .status,
            403
        );

        let native_probe = rpc(
            "use_account_api_token",
            &planner_headers,
            json!({
                "p_id": issued["token"]["id"],
                "p_secret_hash": "0".repeat(64),
                "p_operation": "token_planning_targets",
                "p_input": options,
            }),
        )
        .await?;
        assert_eq!(native_probe.status, 403);

        let updates = json!({
            "p_document": {
                "format": "luminovia.platform.plan",
                "version": 1,
                "operations": [{
                    "key": "job",
                    "kind": "job",
                    "action": "update",
                    "id": random_uuid(),
                    "revision": "unused",
                    "values": {},
                }],
            },
            "p_request_id": random_uuid(),
            "p_apply": false,
        });
        assert_eq!(
            http_request(
                &http,
                &fixture.url,
                Method::PATCH,
                &format!("{prefix}token_planning_plan"),
                &machine,
                Some(updates),
            )
            .await?
            .status,
            403
        );

        rpc(
            "revoke_account_api_token",
            &admin_headers,
            json!({
                "p_user_id": planner.id,
                "p_token_id": issued["token"]["id"],
            }),
        )
        .await?
        .json(200)?;

        assert_eq!(
            http_request(
                &http,
                &fixture.url,
                Method::GET,
                &targets,
                &machine,
                Some(options),
            )
            .await?
            .status,
            401
        );
        println!(
            "Verified native account token issuance, scoped HTTP reads, denial and revocation."
        );
        Ok(())
    })
    .await
    .expect("api_portal_http failed");
}
