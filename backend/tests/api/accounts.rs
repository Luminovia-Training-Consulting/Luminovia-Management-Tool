use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use reqwest::Method;
use reqwest::header::{CONTENT_TYPE, HeaderMap, HeaderValue, ORIGIN};
use serde_json::{Value, json};
use tokio::time::sleep;

use crate::qa;
use crate::qa::api::{ApiFixture, ApiResponse, SupabaseClient, TestActor, checked};
use crate::qa::contracts::{account_response, ecma_regex_matches, verify_account_http_response};
use crate::qa::util::{QaError, load_env_file, random_uuid, test_workspace_root};

const PUBLIC_ID_PATTERN: &str = r"^LV-[0-9A-F]{4}(?:-[0-9A-F]{4}){4}$";

fn env_or_test_local(key: &str) -> Option<String> {
    if let Ok(val) = std::env::var(key)
        && !val.is_empty()
    {
        return Some(val);
    }
    let env_path = test_workspace_root().join(".env.test.local");
    if env_path.is_file()
        && let Ok(map) = load_env_file(&env_path)
    {
        return map.get(key).filter(|v| !v.is_empty()).cloned();
    }
    None
}

fn extract_created_user_id(data: &Value) -> Option<String> {
    data.get("id")
        .or_else(|| data.get("user").and_then(|u| u.get("id")))
        .and_then(Value::as_str)
        .map(str::to_owned)
}

async fn update_user_password(
    client: &SupabaseClient,
    password: &str,
) -> Result<ApiResponse<Value>, QaError> {
    client
        .request_json(
            Method::PUT,
            "/auth/v1/user",
            None,
            None,
            Some(json!({ "password": password })),
        )
        .await
}

async fn admin_list_users(service: &SupabaseClient) -> Result<Vec<Value>, QaError> {
    let data = checked(
        service
            .request_json(
                Method::GET,
                "/auth/v1/admin/users?page=&per_page=1000",
                None,
                None,
                None,
            )
            .await?,
        "Read scoped invited actor",
    )?;
    let users = data
        .get("users")
        .and_then(Value::as_array)
        .cloned()
        .ok_or_else(|| QaError::new("Admin listUsers missing users array"))?;
    Ok(users)
}

fn url_encode_component(input: &str) -> String {
    form_urlencoded::byte_serialize(input.as_bytes()).collect()
}

fn build_local_http_client() -> Result<reqwest::Client, QaError> {
    let mut builder = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(30));
    if let Some(cert_path) = std::env::var_os("SSL_CERT_FILE").filter(|s| !s.is_empty()) {
        let pem = std::fs::read(std::path::Path::new(&cert_path))?;
        let cert = reqwest::Certificate::from_pem(&pem)?;
        builder = builder.add_root_certificate(cert);
    }
    Ok(builder.build()?)
}

async fn account_request(
    actor: &TestActor,
    path: &str,
    method: Method,
    body: Option<Value>,
    origin_value: Option<&str>,
) -> Result<(u16, HeaderMap, Value), QaError> {
    let mut headers = HeaderMap::new();
    if let Some(orig) = origin_value {
        headers.insert(
            ORIGIN,
            HeaderValue::from_str(orig)
                .map_err(|e| QaError::new(format!("Invalid Origin header: {e}")))?,
        );
    }
    let body_bytes = match body {
        Some(val) => {
            headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
            Some(serde_json::to_vec(&val)?)
        }
        None => None,
    };
    let rel = format!("/functions/v1/accounts/v1/{path}");
    let (status, resp_headers, resp_bytes) = actor
        .client
        .request_raw(method.clone(), &rel, headers, body_bytes)
        .await?;
    let payload: Value = serde_json::from_slice(&resp_bytes)?;
    verify_account_http_response(path, method.as_str(), status, &payload)?;
    Ok((status, resp_headers, payload))
}

async fn make_account_actor(
    fixture: &ApiFixture,
    name: &str,
    role: &str,
    directory_label: &str,
    all_users: &Arc<Mutex<Vec<String>>>,
) -> Result<TestActor, QaError> {
    let actor = fixture.actor(name, role).await?;
    {
        let mut guard = all_users.lock().expect("all_users mutex");
        guard.push(actor.id.clone());
    }
    checked(
        fixture
            .service
            .from("profiles")
            .update(json!({ "display_name": format!("{directory_label} {name}") }))
            .eq("id", &actor.id)
            .execute()
            .await?,
        "Name fixture",
    )?;
    Ok(actor)
}

async fn password_floor(
    fixture: &ApiFixture,
    suffix: &str,
    extra_users: &Arc<Mutex<Vec<String>>>,
    all_users: &Arc<Mutex<Vec<String>>>,
) -> Result<(), QaError> {
    let record_extra = |uid: String| {
        {
            let mut g = extra_users.lock().expect("extra_users mutex");
            g.push(uid.clone());
        }
        {
            let mut g = all_users.lock().expect("all_users mutex");
            g.push(uid);
        }
    };

    let short_email = format!("password-short-{suffix}@example.invalid");
    let short_creation = fixture
        .service
        .admin_create_user(&short_email, "Aa1!aaa", true)
        .await?;
    if let Some(uid) = short_creation
        .data
        .as_ref()
        .and_then(extract_created_user_id)
    {
        record_extra(uid);
    }
    assert!(
        short_creation.error.is_some(),
        "Auth must reject a seven-character password"
    );

    let email = format!("password-floor-{suffix}@example.invalid");
    let created = checked(
        fixture
            .service
            .admin_create_user(&email, "Aa1!aaaa", true)
            .await?,
        "Auth accepts the eight-character creation boundary",
    )?;
    let created_id = extract_created_user_id(&created)
        .ok_or_else(|| QaError::new("Created password-floor user missing id"))?;
    record_extra(created_id);

    let client = fixture.anon_client()?;
    checked(
        client.sign_in_with_password(&email, "Aa1!aaaa").await?,
        "Sign in with an eight-character password",
    )?;
    let short_reset = update_user_password(&client, "Aa1!aaa").await?;
    assert!(
        short_reset.error.is_some(),
        "Auth must reject a seven-character password reset"
    );
    checked(
        update_user_password(&client, "Bb2!bbbb").await?,
        "Auth accepts the eight-character password reset boundary",
    )?;

    let e0 = format!("parallel-id-0-{suffix}@example.invalid");
    let e1 = format!("parallel-id-1-{suffix}@example.invalid");
    let e2 = format!("parallel-id-2-{suffix}@example.invalid");
    let (r0, r1, r2) = tokio::join!(
        fixture.service.admin_create_user(&e0, "Aa1!aaaa", true),
        fixture.service.admin_create_user(&e1, "Aa1!aaaa", true),
        fixture.service.admin_create_user(&e2, "Aa1!aaaa", true),
    );
    let mut concurrent_ids = Vec::with_capacity(3);
    for res in [r0, r1, r2] {
        let data = checked(res?, "Concurrent Auth profile creation")?;
        let uid = extract_created_user_id(&data)
            .ok_or_else(|| QaError::new("Concurrent user missing id"))?;
        record_extra(uid.clone());
        concurrent_ids.push(uid);
    }

    let id_refs: Vec<&str> = concurrent_ids.iter().map(String::as_str).collect();
    let profiles = checked(
        fixture
            .service
            .from("profiles")
            .select("id,luminovia_user_id")
            .in_list("id", &id_refs)
            .execute()
            .await?,
        "Read IDs assigned during concurrent profile creation",
    )?;
    let profile_rows = profiles
        .as_array()
        .ok_or_else(|| QaError::new("Expected profiles array"))?;
    assert_eq!(profile_rows.len(), concurrent_ids.len());
    let mut public_ids = HashSet::new();
    for row in profile_rows {
        let public_id = row
            .get("luminovia_user_id")
            .and_then(Value::as_str)
            .ok_or_else(|| QaError::new("Missing luminovia_user_id"))?;
        assert!(
            ecma_regex_matches(PUBLIC_ID_PATTERN, public_id)?,
            "Unexpected public ID format: {public_id}"
        );
        public_ids.insert(public_id.to_owned());
    }
    assert_eq!(public_ids.len(), concurrent_ids.len());
    Ok(())
}

/// Ported from `scripts/accounts-api-check.mjs`.
/// Verifies Auth/HTTP accounts, roles, self-protection, scoped client links,
/// reserved invitations, origin checks, and old-token suspension/reactivation.
#[tokio::test]
async fn api_accounts() {
    if !qa::require_portal_test_mode("api_accounts") {
        return;
    }

    qa::api::with_api_fixture(|fixture| async move {
        let origin = env_or_test_local("PORTAL_APP_ORIGIN")
            .unwrap_or_else(|| fixture.recovery_endpoints.app_origin.clone());
        let mailpit_url = env_or_test_local("E2E_MAILPIT_URL")
            .unwrap_or_else(|| fixture.recovery_endpoints.mailpit_origin.clone());

        let suffix = &fixture.suffix[..8];
        let directory_label = format!("API account {suffix}");
        let all_users: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let extra_users: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let organisations: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));

        let cleanup_service = fixture.service.clone();
        let cleanup_all_users = Arc::clone(&all_users);
        let cleanup_extra_users = Arc::clone(&extra_users);
        let cleanup_orgs = Arc::clone(&organisations);
        fixture.defer(async move {
            let users_snapshot = { cleanup_all_users.lock().expect("all_users mutex").clone() };
            let extra_snapshot = {
                cleanup_extra_users
                    .lock()
                    .expect("extra_users mutex")
                    .clone()
            };
            let orgs_snapshot = { cleanup_orgs.lock().expect("orgs mutex").clone() };

            if !users_snapshot.is_empty() {
                let user_refs: Vec<&str> = users_snapshot.iter().map(String::as_str).collect();
                checked(
                    cleanup_service
                        .from("invitation_requests")
                        .delete()
                        .in_list("actor_id", &user_refs)
                        .execute()
                        .await?,
                    "Remove scoped invitation ledger",
                )?;
                checked(
                    cleanup_service
                        .from("client_organisation_memberships")
                        .delete()
                        .in_list("user_id", &user_refs)
                        .execute()
                        .await?,
                    "Remove scoped memberships",
                )?;
                checked(
                    cleanup_service
                        .from("audit_events")
                        .delete()
                        .in_list("actor_id", &user_refs)
                        .execute()
                        .await?,
                    "Remove scoped audit",
                )?;
                for id in extra_snapshot {
                    checked(
                        cleanup_service.admin_delete_user(&id).await?,
                        "Remove own account fixture",
                    )?;
                }
            }
            if !orgs_snapshot.is_empty() {
                let org_refs: Vec<&str> = orgs_snapshot.iter().map(String::as_str).collect();
                checked(
                    cleanup_service
                        .from("organisations")
                        .delete()
                        .in_list("id", &org_refs)
                        .execute()
                        .await?,
                    "Remove own empty organisations",
                )?;
            }
            Ok(())
        });

        password_floor(&fixture, suffix, &extra_users, &all_users).await?;

        let admin =
            make_account_actor(&fixture, "admin", "admin", &directory_label, &all_users).await?;
        let peer_admin = make_account_actor(
            &fixture,
            "peer-admin",
            "admin",
            &directory_label,
            &all_users,
        )
        .await?;
        let teacher = make_account_actor(
            &fixture,
            "teacher",
            "lecturer",
            &directory_label,
            &all_users,
        )
        .await?;
        let peer =
            make_account_actor(&fixture, "peer", "lecturer", &directory_label, &all_users).await?;
        let manager = make_account_actor(
            &fixture,
            "manager",
            "management",
            &directory_label,
            &all_users,
        )
        .await?;

        let (own_status, own_headers, own_body) =
            account_request(&teacher, "me", Method::GET, None, None).await?;
        assert_eq!(own_status, 200);
        assert_eq!(own_body["profile"]["id"], teacher.id);
        let teacher_public_id = own_body["profile"]["luminovia_user_id"]
            .as_str()
            .ok_or_else(|| QaError::new("Missing teacher luminovia_user_id"))?
            .to_owned();
        assert!(ecma_regex_matches(PUBLIC_ID_PATTERN, &teacher_public_id)?);
        assert_eq!(own_body["roles"], json!(["lecturer"]));
        let cache_control = own_headers
            .get("cache-control")
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default();
        assert!(
            cache_control.contains("no-store"),
            "Expected no-store in Cache-Control, got {cache_control:?}"
        );

        assert_eq!(
            account_request(&teacher, "users", Method::GET, None, None)
                .await?
                .0,
            403
        );

        let admin_directory = account_request(
            &admin,
            &format!("users?q={}", url_encode_component(&teacher.email)),
            Method::GET,
            None,
            None,
        )
        .await?;
        assert_eq!(admin_directory.0, 200);
        let dir_row = admin_directory.2["items"]
            .as_array()
            .and_then(|items| items.iter().find(|row| row["id"] == teacher.id))
            .ok_or_else(|| QaError::new("Teacher missing from admin directory"))?;
        assert_eq!(dir_row["luminovia_user_id"], teacher_public_id);

        let password_only_accounts =
            account_request(&admin, "users", Method::GET, None, None).await?;
        assert_eq!(password_only_accounts.0, 200);
        assert!(password_only_accounts.2["items"].is_array());
        fixture.password_only(&admin.client).await?;

        let accounts = account_request(
            &admin,
            &format!(
                "users?q={}&limit=100&offset=0",
                url_encode_component(&directory_label)
            ),
            Method::GET,
            None,
            None,
        )
        .await?;
        assert_eq!(accounts.0, 200);
        assert_eq!(accounts.2["total"], 5);
        let items = accounts.2["items"]
            .as_array()
            .ok_or_else(|| QaError::new("Expected items array"))?;
        assert_eq!(items.len(), 5);

        let mut actual_ids: Vec<String> = items
            .iter()
            .filter_map(|item| item["id"].as_str().map(str::to_owned))
            .collect();
        actual_ids.sort();
        let mut expected_ids = vec![
            admin.id.clone(),
            peer_admin.id.clone(),
            teacher.id.clone(),
            peer.id.clone(),
            manager.id.clone(),
        ];
        expected_ids.sort();
        assert_eq!(actual_ids, expected_ids);

        let peer_authority = items
            .iter()
            .find(|item| item["id"] == peer_admin.id)
            .ok_or_else(|| QaError::new("peerAdmin missing from directory"))?;
        assert_eq!(peer_authority["can_assign_roles"], true);
        assert_eq!(peer_authority["can_change_active"], true);

        let mut listed_ids = HashSet::new();
        for item in items {
            let obj = item
                .as_object()
                .ok_or_else(|| QaError::new("Expected item object"))?;
            let public_id = obj
                .get("luminovia_user_id")
                .and_then(Value::as_str)
                .ok_or_else(|| QaError::new("Item missing luminovia_user_id"))?;
            assert!(ecma_regex_matches(PUBLIC_ID_PATTERN, public_id)?);
            assert!(!obj.contains_key("encrypted_password"));
            listed_ids.insert(public_id.to_owned());
        }
        assert_eq!(listed_ids.len(), items.len());

        let null_limit = admin
            .client
            .rpc("account_users", json!({ "p_limit": null }))
            .await?;
        assert_eq!(
            null_limit.error_code(),
            Some("22023"),
            "Native RPC cannot bypass pagination cap with explicit NULL"
        );

        assert_eq!(
            account_request(
                &teacher,
                "me",
                Method::PATCH,
                Some(json!({
                    "display_name": format!("API teacher edited {suffix}"),
                    "bio_de": "Echte API-Daten",
                    "time_zone": "Australia/Brisbane",
                })),
                Some(&origin),
            )
            .await?
            .0,
            200
        );
        let own_after = account_request(&teacher, "me", Method::GET, None, None).await?;
        assert_eq!(own_after.2["profile"]["time_zone"], "Australia/Brisbane");

        for payload in [
            json!({ "id": peer.id }),
            json!({ "roles": ["owner"] }),
            json!({ "active": false }),
            json!({ "time_zone": "Invalid/Zone" }),
        ] {
            assert_eq!(
                account_request(&teacher, "me", Method::PATCH, Some(payload), None)
                    .await?
                    .0,
                400
            );
        }

        let invalid_tz = teacher
            .client
            .from("profiles")
            .update(json!({ "time_zone": "Invalid/Zone" }))
            .eq("id", &teacher.id)
            .execute()
            .await?;
        assert!(
            invalid_tz.error.is_some(),
            "Native REST repeats timezone integrity"
        );

        for actor in [&teacher, &admin] {
            assert_eq!(
                account_request(
                    actor,
                    &format!("users/{}/roles", teacher.id),
                    Method::PUT,
                    Some(json!({ "roles": ["owner"] })),
                    None,
                )
                .await?
                .0,
                400
            );
        }

        let peer_status = format!("users/{}/status", peer_admin.id);
        assert_eq!(
            account_request(
                &manager,
                &peer_status,
                Method::PATCH,
                Some(json!({ "active": false })),
                None,
            )
            .await?
            .0,
            403
        );
        assert_eq!(
            account_request(
                &admin,
                &peer_status,
                Method::PATCH,
                Some(json!({ "active": false })),
                None,
            )
            .await?
            .0,
            200
        );
        assert_eq!(
            account_request(&peer_admin, "me", Method::GET, None, None)
                .await?
                .0,
            401
        );
        assert_eq!(
            account_request(
                &admin,
                &peer_status,
                Method::PATCH,
                Some(json!({ "active": true })),
                None,
            )
            .await?
            .0,
            200
        );
        assert_eq!(
            account_request(&peer_admin, "me", Method::GET, None, None)
                .await?
                .0,
            200
        );

        assert_eq!(
            account_request(
                &admin,
                &format!("users/{}/roles", teacher.id),
                Method::PUT,
                Some(json!({ "roles": ["lecturer", "senior_lecturer"] })),
                None,
            )
            .await?
            .0,
            200
        );
        assert_eq!(
            account_request(&teacher, "me", Method::GET, None, None)
                .await?
                .2["roles"],
            json!(["lecturer", "senior_lecturer"])
        );
        assert_eq!(
            account_request(
                &manager,
                &format!("users/{}/roles", peer.id),
                Method::PUT,
                Some(json!({ "roles": ["admin"] })),
                None,
            )
            .await?
            .0,
            403
        );
        assert_eq!(
            account_request(
                &manager,
                &format!("users/{}/roles", manager.id),
                Method::PUT,
                Some(json!({ "roles": ["admin"] })),
                None,
            )
            .await?
            .0,
            403
        );
        assert_eq!(
            account_request(
                &manager,
                &format!("users/{}/roles", peer.id),
                Method::PUT,
                Some(json!({ "roles": ["lecturer", "senior_lecturer"] })),
                None,
            )
            .await?
            .0,
            200
        );
        assert_eq!(
            account_request(&peer, "me", Method::GET, None, None)
                .await?
                .2["roles"],
            json!(["lecturer", "senior_lecturer"])
        );
        assert_eq!(
            account_request(
                &admin,
                &format!("users/{}/roles", peer.id),
                Method::PUT,
                Some(json!({ "roles": ["management"] })),
                None,
            )
            .await?
            .0,
            200
        );
        assert_eq!(
            account_request(&peer, "me", Method::GET, None, None)
                .await?
                .2["roles"],
            json!(["management"])
        );
        assert_eq!(
            account_request(
                &admin,
                &format!("users/{}/roles", peer.id),
                Method::PUT,
                Some(json!({ "roles": ["admin"] })),
                None,
            )
            .await?
            .0,
            200
        );
        assert_eq!(
            account_request(&peer, "me", Method::GET, None, None)
                .await?
                .2["roles"],
            json!(["admin"])
        );
        assert_eq!(
            account_request(
                &peer_admin,
                &format!("users/{}/roles", peer.id),
                Method::PUT,
                Some(json!({ "roles": ["lecturer"] })),
                None,
            )
            .await?
            .0,
            200
        );
        assert_eq!(
            account_request(&peer, "me", Method::GET, None, None)
                .await?
                .2["roles"],
            json!(["lecturer"])
        );

        let own_recheck = account_request(&teacher, "me", Method::GET, None, None).await?;
        assert_eq!(own_recheck.2["profile"]["luminovia_user_id"], teacher_public_id);

        assert_eq!(
            account_request(
                &admin,
                &format!("users/{}/roles", peer.id),
                Method::PUT,
                Some(json!({ "roles": ["lecturer", "participant"] })),
                None,
            )
            .await?
            .0,
            200
        );
        assert_eq!(
            account_request(&peer, "me", Method::GET, None, None)
                .await?
                .2["roles"],
            json!(["lecturer", "participant"])
        );

        let invalid_role = account_request(
            &admin,
            &format!("users/{}/roles", peer.id),
            Method::PUT,
            Some(json!({ "roles": ["unknown"] })),
            None,
        )
        .await?;
        assert_eq!(invalid_role.0, 400);
        assert_eq!(
            account_request(&peer, "me", Method::GET, None, None)
                .await?
                .2["roles"],
            json!(["lecturer", "participant"])
        );

        assert_eq!(
            account_request(
                &admin,
                &format!("users/{}/roles", admin.id),
                Method::PUT,
                Some(json!({ "roles": ["admin", "management", "lecturer", "participant"] })),
                None,
            )
            .await?
            .0,
            200
        );
        assert_eq!(
            account_request(&admin, "me", Method::GET, None, None)
                .await?
                .2["roles"],
            json!(["admin", "lecturer", "management", "participant"])
        );
        assert_eq!(
            account_request(
                &admin,
                &format!("users/{}/roles", admin.id),
                Method::PUT,
                Some(json!({ "roles": ["admin"] })),
                None,
            )
            .await?
            .0,
            200
        );
        assert_eq!(
            account_request(
                &admin,
                &format!("users/{}/status", admin.id),
                Method::PATCH,
                Some(json!({ "active": false })),
                None,
            )
            .await?
            .0,
            403
        );

        let org_val = checked(
            admin
                .client
                .rpc(
                    "save_organisation",
                    json!({
                        "p_id": null,
                        "p_payload": {
                            "name": format!("API organisation {suffix}"),
                            "time_zone": "Europe/Berlin",
                        },
                    }),
                )
                .await?,
            "Create scoped org",
        )?;
        let org = org_val
            .as_str()
            .ok_or_else(|| QaError::new("save_organisation must return uuid string"))?
            .to_owned();
        {
            organisations
                .lock()
                .expect("organisations mutex")
                .push(org.clone());
        }

        assert_eq!(
            account_request(
                &manager,
                &format!("users/{}/roles", peer.id),
                Method::PUT,
                Some(json!({ "roles": ["client"], "organisation_id": org })),
                None,
            )
            .await?
            .0,
            200
        );
        assert_eq!(
            checked(
                peer.client.rpc_empty("client_organisations").await?,
                "Scoped linked client",
            )?[0]["id"],
            org
        );
        assert_eq!(
            account_request(
                &manager,
                &format!("users/{}/organisations/{org}", peer.id),
                Method::DELETE,
                None,
                None,
            )
            .await?
            .0,
            200
        );
        assert_eq!(
            checked(peer.client.rpc_empty("client_organisations").await?, "Revoked link")?,
            json!([])
        );

        let email = format!("account-invited-{suffix}@example.invalid");
        let display_name = format!("Invited client {suffix}");
        let body = json!({
            "email": email,
            "display_name": display_name,
            "role": "client",
            "organisation_id": org,
            "idempotency_key": random_uuid(),
        });
        let sent = account_request(
            &admin,
            "invitations",
            Method::POST,
            Some(body.clone()),
            Some(&origin),
        )
        .await?;
        assert_eq!(sent.0, 200, "{}", sent.2);
        assert_eq!(sent.2["status"], "sent");

        let retry =
            account_request(&admin, "invitations", Method::POST, Some(body.clone()), None).await?;
        assert_eq!(retry.0, 200);
        assert_eq!(retry.2["status"], "already_sent");
        assert_eq!(retry.2["invitation_id"], sent.2["invitation_id"]);

        let mut conflict_body = body.clone();
        conflict_body["role"] = json!("lecturer");
        conflict_body["organisation_id"] = Value::Null;
        let conflicting_invite =
            account_request(&admin, "invitations", Method::POST, Some(conflict_body), None).await?;
        assert_eq!(conflicting_invite.0, 409);
        account_response("/v1/invitations", "post", 409, &conflicting_invite.2)?;

        let denied_invite = account_request(
            &teacher,
            "invitations",
            Method::POST,
            Some(body.clone()),
            None,
        )
        .await?;
        assert_eq!(denied_invite.0, 403);
        account_response("/v1/invitations", "post", 403, &denied_invite.2)?;

        let denied_company_invite = account_request(
            &teacher,
            "company-participant-invitations",
            Method::POST,
            Some(json!({
                "email": email,
                "display_name": display_name,
                "organisation_id": org,
                "idempotency_key": random_uuid(),
            })),
            None,
        )
        .await?;
        assert_eq!(denied_company_invite.0, 403);
        account_response(
            "/v1/company-participant-invitations",
            "post",
            403,
            &denied_company_invite.2,
        )?;

        let listed_users = admin_list_users(&fixture.service).await?;
        let invited = listed_users
            .iter()
            .find(|u| u.get("email").and_then(Value::as_str) == Some(email.as_str()))
            .ok_or_else(|| QaError::new("Invited user missing from listUsers"))?;
        let invited_id = invited
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| QaError::new("Invited user missing id"))?
            .to_owned();
        {
            extra_users
                .lock()
                .expect("extra_users mutex")
                .push(invited_id.clone());
            all_users
                .lock()
                .expect("all_users mutex")
                .push(invited_id.clone());
        }

        let invited_roles = checked(
            fixture
                .service
                .from("user_roles")
                .select("role")
                .eq("user_id", &invited_id)
                .execute()
                .await?,
            "Invited role",
        )?;
        let invited_role_names: Vec<&str> = invited_roles
            .as_array()
            .ok_or_else(|| QaError::new("Expected user_roles array"))?
            .iter()
            .filter_map(|row| row["role"].as_str())
            .collect();
        assert_eq!(invited_role_names, vec!["client"]);

        let invited_scope = checked(
            fixture
                .service
                .from("client_organisation_memberships")
                .select("organisation_id")
                .eq("user_id", &invited_id)
                .execute()
                .await?,
            "Invited client scope",
        )?;
        assert_eq!(invited_scope[0]["organisation_id"], org);

        let mail_http = build_local_http_client()?;
        let mut messages = Vec::new();
        for _ in 0..20 {
            let inbox: Value = mail_http
                .get(format!("{mailpit_url}/api/v1/messages"))
                .send()
                .await?
                .json()
                .await?;
            let matched: Vec<Value> = inbox["messages"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter(|msg| {
                            msg["To"].as_array().is_some_and(|tos| {
                                tos.iter()
                                    .any(|r| r["Address"].as_str() == Some(email.as_str()))
                            })
                        })
                        .cloned()
                        .collect()
                })
                .unwrap_or_default();
            if !matched.is_empty() {
                messages = matched;
                break;
            }
            sleep(Duration::from_millis(250)).await;
        }
        assert_eq!(
            messages.len(),
            1,
            "Exactly one actual captured account invitation after retry"
        );

        assert_eq!(
            account_request(
                &admin,
                "users",
                Method::GET,
                None,
                Some("https://foreign.invalid"),
            )
            .await?
            .0,
            403
        );
        assert_eq!(
            account_request(
                &admin,
                &format!("users/{}/status", teacher.id),
                Method::PATCH,
                Some(json!({ "active": false })),
                None,
            )
            .await?
            .0,
            200
        );
        assert_eq!(
            account_request(&teacher, "me", Method::GET, None, None)
                .await?
                .0,
            401
        );
        assert_eq!(
            account_request(
                &admin,
                &format!("users/{}/status", teacher.id),
                Method::PATCH,
                Some(json!({ "active": true })),
                None,
            )
            .await?
            .0,
            200
        );
        assert_eq!(
            account_request(&teacher, "me", Method::GET, None, None)
                .await?
                .0,
            200
        );

        fixture.password_only(&manager.client).await?;
        let manager_catalog = account_request(&manager, "roles", Method::GET, None, None).await?;
        assert_eq!(manager_catalog.0, 200);
        let manager_roles = manager_catalog.2
            .as_array()
            .ok_or_else(|| QaError::new("Expected roles array"))?;
        assert!(
            manager_roles
                .iter()
                .any(|row| row["role"] == "guest" && row["assignable"] == true)
        );
        assert!(
            manager_roles
                .iter()
                .filter(|row| matches!(row["role"].as_str(), Some("admin" | "management")))
                .all(|row| row["assignable"] == false)
        );

        assert_eq!(
            account_request(
                &manager,
                &format!("users/{}/roles", teacher.id),
                Method::PUT,
                Some(json!({ "roles": ["senior_lecturer"] })),
                None,
            )
            .await?
            .0,
            200
        );
        assert_eq!(
            account_request(&teacher, "me", Method::GET, None, None)
                .await?
                .2["roles"],
            json!(["senior_lecturer"])
        );

        for target in [&admin, &manager] {
            assert_eq!(
                account_request(
                    &manager,
                    &format!("users/{}/roles", target.id),
                    Method::PUT,
                    Some(json!({ "roles": ["guest"] })),
                    None,
                )
                .await?
                .0,
                403
            );
        }
        assert_eq!(
            account_request(
                &manager,
                &format!("users/{}/roles", teacher.id),
                Method::PUT,
                Some(json!({ "roles": ["admin"] })),
                None,
            )
            .await?
            .0,
            403
        );
        assert_eq!(
            account_request(
                &manager,
                &format!("users/{}/roles", teacher.id),
                Method::PUT,
                Some(json!({ "roles": ["guest"] })),
                None,
            )
            .await?
            .0,
            200
        );

        let guest_me = account_request(&teacher, "me", Method::GET, None, None).await?;
        assert_eq!(guest_me.0, 200);
        assert_eq!(guest_me.2["roles"], json!(["guest"]));
        assert_eq!(guest_me.2["permissions"], json!([]));
        assert_eq!(
            account_request(&teacher, "users", Method::GET, None, None)
                .await?
                .0,
            403
        );

        assert_eq!(
            account_request(
                &manager,
                &format!("users/{}/roles", teacher.id),
                Method::PUT,
                Some(json!({ "roles": ["lecturer"] })),
                None,
            )
            .await?
            .0,
            200
        );
        assert_eq!(
            account_request(&teacher, "me", Method::GET, None, None)
                .await?
                .2["roles"],
            json!(["lecturer"])
        );

        let missing_company = account_request(
            &manager,
            &format!("users/{}/roles", teacher.id),
            Method::PUT,
            Some(json!({ "roles": ["client", "lecturer"] })),
            None,
        )
        .await?;
        assert_eq!(missing_company.0, 400);
        assert_eq!(
            account_request(&teacher, "me", Method::GET, None, None)
                .await?
                .2["roles"],
            json!(["lecturer"])
        );

        let combined = account_request(
            &manager,
            &format!("users/{}/roles", teacher.id),
            Method::PUT,
            Some(json!({ "roles": ["client", "lecturer"], "organisation_id": org })),
            None,
        )
        .await?;
        assert_eq!(combined.0, 200);
        assert_eq!(
            account_request(&teacher, "me", Method::GET, None, None)
                .await?
                .2["roles"],
            json!(["client", "lecturer"])
        );
        assert_eq!(
            checked(
                teacher.client.rpc_empty("client_organisations").await?,
                "Managed company membership",
            )?[0]["id"],
            org
        );

        let teaching_only = account_request(
            &manager,
            &format!("users/{}/roles", teacher.id),
            Method::PUT,
            Some(json!({ "roles": ["lecturer"] })),
            None,
        )
        .await?;
        assert_eq!(teaching_only.0, 200);
        assert_eq!(
            account_request(&teacher, "me", Method::GET, None, None)
                .await?
                .2["roles"],
            json!(["lecturer"])
        );

        assert_eq!(
            account_request(
                &manager,
                &format!("users/{}/status", admin.id),
                Method::PATCH,
                Some(json!({ "active": false })),
                None,
            )
            .await?
            .0,
            403
        );

        let private_policy = checked(
            manager.client.rpc_empty("commission_access").await?,
            "Manager private policy projection",
        )?;
        let policy_obj = private_policy
            .as_object()
            .ok_or_else(|| QaError::new("Expected commission_access object"))?;
        assert!(!policy_obj.contains_key("regular_lecturer_percent"));
        assert!(!policy_obj.contains_key("senior_lecturer_percent"));

        let catalog = account_request(&admin, "roles", Method::GET, None, None).await?;
        assert_eq!(catalog.0, 200);
        let catalog_rows = catalog.2
            .as_array()
            .ok_or_else(|| QaError::new("Expected catalog array"))?;
        assert!(!catalog_rows.iter().any(|row| row["role"] == "owner"));
        assert!(
            catalog_rows
                .iter()
                .any(|row| row["role"] == "participant" && row["assignable"] == true)
        );
        assert!(
            catalog_rows
                .iter()
                .any(|row| row["role"] == "admin" && row["assignable"] == true)
        );
        assert!(catalog_rows.iter().any(|row| row["role"] == "client"));

        let (spec_status, _, spec_bytes) = admin
            .client
            .request_raw(
                Method::GET,
                "/functions/v1/accounts/openapi.json",
                HeaderMap::new(),
                None,
            )
            .await?;
        assert_eq!(spec_status, 200);
        let spec_json: Value = serde_json::from_slice(&spec_bytes)?;
        assert_eq!(spec_json["openapi"], "3.1.0");

        println!(
            "PASS: actual password-only Auth Account HTTP API, own profile, strict identity/roles/timezones, bounded directory, self protection, role assignment, scoped client links/revocation, durable one-email invitation, origin check and old-token suspension/reactivation."
        );
        Ok(())
    })
    .await
    .expect("api_accounts failed");
}
