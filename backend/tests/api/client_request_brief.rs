use std::sync::{Arc, Mutex};

use reqwest::Method;
use reqwest::header::{CONTENT_TYPE, HeaderMap, HeaderValue};
use serde_json::{Value, json};

use crate::qa;
use crate::qa::academy::{format_utc_millis, now_ms};
use crate::qa::api::{TestActor, checked, multipart_body, test_actor_headers};
use crate::qa::db::q;
use crate::qa::util::{
    QaError, load_env_file, parse_loopback_url, random_uuid, test_workspace_root,
};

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

fn resolve_origin(fallback: &str) -> String {
    if let Some(raw) = env_or_test_local("E2E_BASE_URL")
        && let Ok(parsed) = parse_loopback_url(&raw, "E2E_BASE_URL", true)
    {
        return parsed.origin;
    }
    fallback.to_owned()
}

async fn upload_brief_doc(
    customer: &TestActor,
    origin: &str,
    bytes: &[u8],
    replace_doc_id: Option<&str>,
) -> Result<Value, QaError> {
    let replace = replace_doc_id.is_some();
    let file_bytes = if replace {
        b"New private replacement, not shared".as_slice()
    } else {
        bytes
    };
    let filename = if replace {
        "Private-replacement.txt"
    } else {
        "Request-material.txt"
    };
    let client_id = random_uuid();
    let mut fields = vec![
        ("scope", "personal"),
        ("kind", "material"),
        ("client_id", client_id.as_str()),
    ];
    if let Some(doc_id) = replace_doc_id {
        fields.push(("replace_id", doc_id));
    }
    let boundary = format!("----luminovia-brief-{}", random_uuid());
    let body = multipart_body(
        &boundary,
        &fields,
        &[("file", filename, "text/plain", file_bytes)],
    );
    let mut headers = test_actor_headers(customer, origin)?;
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_str(&format!("multipart/form-data; boundary={boundary}"))
            .map_err(|e| QaError::new(format!("Invalid multipart Content-Type: {e}")))?,
    );
    let (status, _, resp_bytes) = customer
        .client
        .request_raw(Method::POST, "/functions/v1/files", headers, Some(body))
        .await?;
    assert_eq!(status, 200, "{}", String::from_utf8_lossy(&resp_bytes));
    let payload: Value = serde_json::from_slice(&resp_bytes)?;
    Ok(payload["document"].clone())
}

async fn download_request_resource(
    who: &TestActor,
    origin: &str,
    request_id: &str,
    version_id: &str,
) -> Result<(u16, HeaderMap, Vec<u8>), QaError> {
    let mut headers = test_actor_headers(who, origin)?;
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    let body = serde_json::to_vec(&json!({
        "kind": "request_resource",
        "request_id": request_id,
        "id": version_id,
    }))?;
    who.client
        .request_raw(
            Method::POST,
            "/functions/v1/course-documents",
            headers,
            Some(body),
        )
        .await
}

/// Ported from `scripts/client-request-brief-api-check.mjs`.
/// Verifies Auth/REST scanned customer request brief, history, CAS, exact bytes,
/// and membership/cancellation revocation.
#[tokio::test]
async fn api_client_request_brief() {
    if !qa::require_portal_test_mode("api_client_request_brief") {
        return;
    }

    qa::api::with_api_fixture(|fixture| async move {
        let customer = fixture.actor("request-brief-client", "client").await?;
        let peer = fixture.actor("request-brief-peer", "client").await?;
        let foreign = fixture.actor("request-brief-foreign", "client").await?;

        let org = random_uuid();
        let other = random_uuid();
        let users = vec![customer.id.clone(), peer.id.clone(), foreign.id.clone()];
        let requests: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let document_id: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));

        let cleanup_fixture = Arc::clone(&fixture);
        let cleanup_requests = Arc::clone(&requests);
        let cleanup_doc_id = Arc::clone(&document_id);
        let cleanup_users = users.clone();
        let cleanup_org = org.clone();
        let cleanup_other = other.clone();
        fixture.defer(async move {
            let req_snapshot = { cleanup_requests.lock().expect("requests mutex").clone() };
            let doc_snapshot = { cleanup_doc_id.lock().expect("doc_id mutex").clone() };

            if !req_snapshot.is_empty() {
                let in_list = req_snapshot
                    .iter()
                    .map(|id| q(id))
                    .collect::<Vec<_>>()
                    .join(",");
                cleanup_fixture
                    .sql(&format!(
                        "delete from private.client_course_requests where id in({in_list})"
                    ))
                    .await?;
            }
            if let Some(doc_id) = doc_snapshot {
                let versions = checked(
                    cleanup_fixture
                        .service
                        .from("document_versions")
                        .select("object_path")
                        .eq("document_id", &doc_id)
                        .execute()
                        .await?,
                    "Select request brief document versions",
                )?;
                let paths: Vec<String> = versions
                    .as_array()
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|v| v["object_path"].as_str().map(str::to_owned))
                            .collect()
                    })
                    .unwrap_or_default();
                let path_refs: Vec<&str> = paths.iter().map(String::as_str).collect();
                checked(
                    cleanup_fixture
                        .service
                        .storage_remove("portal-clean", &path_refs)
                        .await?,
                    "Remove portal-clean request brief objects",
                )?;
                checked(
                    cleanup_fixture
                        .service
                        .storage_remove("portal-quarantine", &path_refs)
                        .await?,
                    "Remove portal-quarantine request brief objects",
                )?;
                checked(
                    cleanup_fixture
                        .service
                        .from("documents")
                        .update(json!({ "current_version_id": Value::Null }))
                        .eq("id", &doc_id)
                        .execute()
                        .await?,
                    "Detach request brief document current_version_id",
                )?;
                checked(
                    cleanup_fixture
                        .service
                        .from("document_versions")
                        .delete()
                        .eq("document_id", &doc_id)
                        .execute()
                        .await?,
                    "Delete request brief document_versions",
                )?;
                checked(
                    cleanup_fixture
                        .service
                        .from("documents")
                        .delete()
                        .eq("id", &doc_id)
                        .execute()
                        .await?,
                    "Delete request brief document",
                )?;
            }
            let user_in = cleanup_users
                .iter()
                .map(|id| q(id))
                .collect::<Vec<_>>()
                .join(",");
            cleanup_fixture
                .sql(&format!(
                    "delete from public.notifications where user_id in({user_in});\
                     delete from public.client_organisation_memberships where organisation_id in({},{});\
                     delete from public.organisations where id in({},{});",
                    q(&cleanup_org),
                    q(&cleanup_other),
                    q(&cleanup_org),
                    q(&cleanup_other),
                ))
                .await?;
            Ok(())
        });

        fixture
            .sql(&format!(
                "insert into public.organisations(id,name)values({},'Fictional request brief academy'),({},'Other fictional request academy');\
                 insert into public.client_organisation_memberships(user_id,organisation_id)values({},{}),({},{}),({},{});",
                q(&org),
                q(&other),
                q(&customer.id),
                q(&org),
                q(&peer.id),
                q(&org),
                q(&foreign.id),
                q(&other),
            ))
            .await?;

        let now = now_ms();
        let starts_at = format_utc_millis(now + 10 * 86_400_000)?;
        let ends_at = format_utc_millis(now + 10 * 86_400_000 + 3_600_000)?;
        let payload = json!({
            "title": "Fictional API teaching brief",
            "description": "Auth API course request",
            "delivery_type": "online",
            "location": "https://example.invalid/course",
            "time_zone": "Europe/Berlin",
            "sessions": [
                {
                    "starts_at": starts_at,
                    "ends_at": ends_at,
                }
            ],
            "topic_ids": [],
            "gross_amount": 800,
            "gross_total_amount": 800,
            "currency": "EUR",
            "rate_unit": "fixed_total",
        });
        let mut brief = json!({
            "teaching_units": 1,
            "unit_minutes": 45,
            "required_documents": ["Accessible handout"],
            "instructions": "Fictional lab access required",
            "documents": [],
        });
        let key = random_uuid();
        let args = json!({
            "p_organisation_id": org,
            "p_payload": payload,
            "p_client_id": key,
            "p_brief": brief,
        });

        let mut bad_brief = brief.clone();
        bad_brief["teaching_units"] = json!(2);
        let mut bad_args = args.clone();
        bad_args["p_brief"] = bad_brief;
        assert!(
            customer
                .client
                .rpc("create_client_request_with_brief", bad_args)
                .await?
                .error
                .is_some()
        );

        let request_val = checked(
            customer
                .client
                .rpc("create_client_request_with_brief", args.clone())
                .await?,
            "Create client request with brief",
        )?;
        let request = request_val
            .as_str()
            .ok_or_else(|| QaError::new("create_client_request_with_brief must return uuid"))?
            .to_owned();
        {
            requests.lock().expect("requests mutex").push(request.clone());
        }

        assert_eq!(
            checked(
                customer
                    .client
                    .rpc("create_client_request_with_brief", args.clone())
                    .await?,
                "Idempotent create_client_request_with_brief retry",
            )?,
            request
        );

        let mut changed_brief = brief.clone();
        changed_brief["instructions"] = json!("Changed retry");
        let mut changed_args = args.clone();
        changed_args["p_brief"] = changed_brief;
        assert!(
            customer
                .client
                .rpc("create_client_request_with_brief", changed_args)
                .await?
                .error
                .is_some()
        );

        let read_brief = |who: &TestActor| {
            let client = who.client.clone();
            let req_id = request.clone();
            async move {
                client
                    .rpc("client_request_brief", json!({ "p_request_id": req_id }))
                    .await
            }
        };

        assert_eq!(
            checked(read_brief(&peer).await?, "Read request brief as peer")?["version"],
            1
        );
        for name in ["client_request_brief", "client_request_history"] {
            assert!(
                foreign
                    .client
                    .rpc(name, json!({ "p_request_id": request }))
                    .await?
                    .error
                    .is_some()
            );
        }

        brief["instructions"] = json!("Revised preparation instructions");
        checked(
            customer
                .client
                .rpc(
                    "save_client_request_brief",
                    json!({
                        "p_request_id": request,
                        "p_brief": brief,
                        "p_expected_version": 1,
                    }),
                )
                .await?,
            "Save revised brief",
        )?;

        let stale = peer
            .client
            .rpc(
                "save_client_request_brief",
                json!({
                    "p_request_id": request,
                    "p_brief": brief,
                    "p_expected_version": 1,
                }),
            )
            .await?;
        assert_eq!(stale.error_code(), Some("40001"));

        let history = checked(
            peer.client
                .rpc("client_request_history", json!({ "p_request_id": request }))
                .await?,
            "Read client request history",
        )?;
        assert_eq!(
            history[0]["snapshot"]["brief"]["instructions"],
            brief["instructions"]
        );
        assert_eq!(
            history[1]["snapshot"]["brief"]["instructions"],
            "Fictional lab access required"
        );

        let origin = resolve_origin(&fixture.recovery_endpoints.app_origin);
        let bytes = b"Fictional clean request materials, exact agreed first version.";

        let doc = upload_brief_doc(&customer, &origin, bytes, None).await?;
        let doc_id = doc["id"]
            .as_str()
            .ok_or_else(|| QaError::new("Missing brief document id"))?
            .to_owned();
        {
            *document_id.lock().expect("doc_id mutex") = Some(doc_id.clone());
        }
        assert_eq!(doc["status"], "clean");
        let original = doc["current_version_id"]
            .as_str()
            .ok_or_else(|| QaError::new("Missing brief current_version_id"))?
            .to_owned();

        brief["documents"] = json!([{ "version_id": original, "category": "material" }]);
        checked(
            customer
                .client
                .rpc(
                    "save_client_request_brief",
                    json!({
                        "p_request_id": request,
                        "p_brief": brief,
                        "p_expected_version": 2,
                    }),
                )
                .await?,
            "Attach document to brief",
        )?;

        let (dl_status, dl_headers, dl_bytes) =
            download_request_resource(&peer, &origin, &request, &original).await?;
        assert_eq!(dl_status, 200);
        assert_eq!(dl_bytes.as_slice(), bytes);
        assert_eq!(
            dl_headers.get("cache-control").and_then(|v| v.to_str().ok()),
            Some("no-store, private")
        );
        assert_eq!(
            download_request_resource(&foreign, &origin, &request, &original)
                .await?
                .0,
            403
        );

        let mut normal_headers = test_actor_headers(&peer, &origin)?;
        normal_headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        let normal_body = serde_json::to_vec(&json!({
            "action": "download",
            "id": doc_id,
            "version_id": original,
        }))?;
        let (normal_status, _, _) = peer
            .client
            .request_raw(
                Method::POST,
                "/functions/v1/files",
                normal_headers,
                Some(normal_body),
            )
            .await?;
        assert_eq!(normal_status, 403);

        upload_brief_doc(&customer, &origin, bytes, Some(&doc_id)).await?;
        let (still_status, _, still_bytes) =
            download_request_resource(&peer, &origin, &request, &original).await?;
        assert_eq!(still_status, 200);
        assert_eq!(still_bytes.as_slice(), bytes);

        brief["documents"] = json!([]);
        checked(
            customer
                .client
                .rpc(
                    "save_client_request_brief",
                    json!({
                        "p_request_id": request,
                        "p_brief": brief,
                        "p_expected_version": 3,
                    }),
                )
                .await?,
            "Detach document from brief",
        )?;
        assert_eq!(
            download_request_resource(&peer, &origin, &request, &original)
                .await?
                .0,
            403
        );

        fixture
            .sql(&format!(
                "update public.client_organisation_memberships set removed_at=now() where user_id={} and organisation_id={}",
                q(&peer.id),
                q(&org),
            ))
            .await?;
        assert!(read_brief(&peer).await?.error.is_some());

        checked(
            customer
                .client
                .rpc("cancel_client_request", json!({ "p_request_id": request }))
                .await?,
            "Cancel client request",
        )?;
        assert_eq!(
            checked(read_brief(&customer).await?, "Read cancelled brief")?["editable"],
            false
        );
        assert!(
            customer
                .client
                .rpc(
                    "save_client_request_brief",
                    json!({
                        "p_request_id": request,
                        "p_brief": brief,
                        "p_expected_version": 4,
                    }),
                )
                .await?
                .error
                .is_some()
        );
        assert_eq!(
            checked(
                customer
                    .client
                    .rpc("client_request_history", json!({ "p_request_id": request }))
                    .await?,
                "Read cancelled history",
            )?[0]["event"],
            "cancelled"
        );

        println!(
            "Actual Auth/REST scanned customer request brief, history, CAS, exact bytes and revocation passed."
        );
        Ok(())
    })
    .await
    .expect("api_client_request_brief failed");
}
