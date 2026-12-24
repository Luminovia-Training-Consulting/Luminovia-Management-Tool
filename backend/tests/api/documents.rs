use std::sync::{Arc, Mutex};

use reqwest::Method;
use reqwest::header::{CONTENT_TYPE, HeaderMap, HeaderValue};
use serde_json::{Value, json};

use crate::qa;
use crate::qa::api::{
    ApiResponse, SupabaseClient, TestActor, checked, multipart_body, test_actor_headers,
};
use crate::qa::contracts::portal_json_response;
use crate::qa::util::{
    QaError, accounting_test_pdf, load_env_file, parse_loopback_url, random_uuid, sha256_hex,
    test_workspace_root,
};

#[derive(Default)]
struct UploadContext<'a> {
    scope: Option<&'a str>,
    kind: Option<&'a str>,
    room_id: Option<&'a str>,
    job_id: Option<&'a str>,
    owner_id: Option<&'a str>,
    replace_id: Option<&'a str>,
    message_only: bool,
}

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

fn assert_problem_body(body: &Value, expected_status: u16, expected_error: &str) {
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
}

async fn upload(
    actor: &TestActor,
    origin: &str,
    bytes: &[u8],
    name: &str,
    context: UploadContext<'_>,
    client_id: &str,
) -> Result<(u16, Value), QaError> {
    let scope = context.scope.unwrap_or("personal");
    let kind = context
        .kind
        .unwrap_or(if scope == "room" { "chat" } else { "material" });
    let content_type = if name.ends_with(".pdf") {
        "application/pdf"
    } else {
        "text/plain"
    };

    let mut fields: Vec<(&str, &str)> =
        vec![("scope", scope), ("kind", kind), ("client_id", client_id)];
    if let Some(room_id) = context.room_id {
        fields.push(("room_id", room_id));
    }
    if let Some(job_id) = context.job_id {
        fields.push(("job_id", job_id));
    }
    if let Some(owner_id) = context.owner_id {
        fields.push(("owner_id", owner_id));
    }
    if let Some(replace_id) = context.replace_id {
        fields.push(("replace_id", replace_id));
    }
    if context.message_only {
        fields.push(("message_only", "true"));
    }

    let boundary = format!("----luminovia-qa-{}", random_uuid());
    let body = multipart_body(&boundary, &fields, &[("file", name, content_type, bytes)]);
    let mut headers = test_actor_headers(actor, origin)?;
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_str(&format!("multipart/form-data; boundary={boundary}"))
            .map_err(|e| QaError::new(format!("Invalid multipart Content-Type: {e}")))?,
    );
    let (status, _, resp_bytes) = actor
        .client
        .request_raw(Method::POST, "/functions/v1/files", headers, Some(body))
        .await?;
    let payload: Value = serde_json::from_slice(&resp_bytes)?;
    Ok((status, payload))
}

async fn download(
    actor: &TestActor,
    origin: &str,
    id: &str,
    version_id: Option<Value>,
) -> Result<(u16, HeaderMap, Vec<u8>), QaError> {
    let mut headers = test_actor_headers(actor, origin)?;
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    let mut payload = json!({ "action": "download", "id": id });
    if let Some(vid) = version_id {
        payload["version_id"] = vid;
    }
    let body = serde_json::to_vec(&payload)?;
    actor
        .client
        .request_raw(Method::POST, "/functions/v1/files", headers, Some(body))
        .await
}

async fn storage_info(
    client: &SupabaseClient,
    bucket: &str,
    object_path: &str,
) -> Result<ApiResponse<Value>, QaError> {
    client
        .request_json(
            Method::GET,
            &format!("/storage/v1/object/info/{bucket}/{object_path}"),
            None,
            None,
            None,
        )
        .await
}

async fn storage_create_signed_url(
    client: &SupabaseClient,
    bucket: &str,
    object_path: &str,
    expires_in: u64,
) -> Result<ApiResponse<Value>, QaError> {
    client
        .request_json(
            Method::POST,
            &format!("/storage/v1/object/sign/{bucket}/{object_path}"),
            None,
            None,
            Some(json!({ "expiresIn": expires_in })),
        )
        .await
}

/// Ported from `scripts/documents-api-check.mjs`.
/// Verifies private document versions, scanning/format validation, idempotency,
/// direct storage/signed-URL denial, room attachments, and archival revocation.
#[tokio::test]
async fn api_documents() {
    if !qa::require_portal_test_mode("api_documents") {
        return;
    }

    qa::api::with_api_fixture(|fixture| async move {
        let malware_scan_required =
            env_or_test_local("PORTAL_FILE_MALWARE_SCAN").as_deref() == Some("required");
        let origin = resolve_origin(&fixture.recovery_endpoints.app_origin);

        let users: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let rooms: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let material_job: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        let material_claim: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));

        let cleanup_service = fixture.service.clone();
        let cleanup_users = Arc::clone(&users);
        let cleanup_rooms = Arc::clone(&rooms);
        let cleanup_job = Arc::clone(&material_job);
        let cleanup_claim = Arc::clone(&material_claim);
        fixture.defer(async move {
            let users_snapshot = { cleanup_users.lock().expect("users mutex").clone() };
            let rooms_snapshot = { cleanup_rooms.lock().expect("rooms mutex").clone() };
            let job_snapshot = { cleanup_job.lock().expect("job mutex").clone() };
            let claim_snapshot = { cleanup_claim.lock().expect("claim mutex").clone() };

            if !users_snapshot.is_empty() {
                let user_refs: Vec<&str> = users_snapshot.iter().map(String::as_str).collect();
                let docs = checked(
                    cleanup_service
                        .from("documents")
                        .select("id")
                        .in_list("owner_id", &user_refs)
                        .execute()
                        .await?,
                    "Select scoped test documents",
                )?;
                let ids: Vec<String> = docs
                    .as_array()
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|d| d["id"].as_str().map(str::to_owned))
                            .collect()
                    })
                    .unwrap_or_default();

                let message_ids: Vec<String> = if !rooms_snapshot.is_empty() {
                    let room_refs: Vec<&str> = rooms_snapshot.iter().map(String::as_str).collect();
                    let msgs = checked(
                        cleanup_service
                            .from("messages")
                            .select("id")
                            .in_list("room_id", &room_refs)
                            .execute()
                            .await?,
                        "Select scoped attachment messages",
                    )?;
                    msgs.as_array()
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|m| m["id"].as_str().map(str::to_owned))
                                .collect()
                        })
                        .unwrap_or_default()
                } else {
                    Vec::new()
                };

                if !message_ids.is_empty() {
                    let msg_refs: Vec<&str> = message_ids.iter().map(String::as_str).collect();
                    checked(
                        cleanup_service
                            .from("notifications")
                            .delete()
                            .in_list("resource_id", &msg_refs)
                            .execute()
                            .await?,
                        "Clean scoped notifications",
                    )?;
                    checked(
                        cleanup_service
                            .from("chat_message_revisions")
                            .delete()
                            .in_list("message_id", &msg_refs)
                            .execute()
                            .await?,
                        "Clean scoped message revisions",
                    )?;
                    checked(
                        cleanup_service
                            .from("messages")
                            .delete()
                            .in_list("id", &msg_refs)
                            .execute()
                            .await?,
                        "Clean scoped messages",
                    )?;
                }

                if !ids.is_empty() {
                    let id_refs: Vec<&str> = ids.iter().map(String::as_str).collect();
                    let versions = checked(
                        cleanup_service
                            .from("document_versions")
                            .select("object_path")
                            .in_list("document_id", &id_refs)
                            .execute()
                            .await?,
                        "Scoped object paths",
                    )?;
                    let paths: Vec<String> = versions
                        .as_array()
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|v| v["object_path"].as_str().map(str::to_owned))
                                .collect()
                        })
                        .unwrap_or_default();
                    if !paths.is_empty() {
                        let path_refs: Vec<&str> = paths.iter().map(String::as_str).collect();
                        let _ = cleanup_service
                            .storage_remove("portal-clean", &path_refs)
                            .await;
                        let _ = cleanup_service
                            .storage_remove("portal-quarantine", &path_refs)
                            .await;
                    }
                    checked(
                        cleanup_service
                            .from("documents")
                            .update(json!({ "current_version_id": Value::Null }))
                            .in_list("id", &id_refs)
                            .execute()
                            .await?,
                        "Release scoped version pointers",
                    )?;
                    checked(
                        cleanup_service
                            .from("document_versions")
                            .delete()
                            .in_list("document_id", &id_refs)
                            .execute()
                            .await?,
                        "Clean scoped versions",
                    )?;
                    checked(
                        cleanup_service
                            .from("documents")
                            .delete()
                            .in_list("id", &id_refs)
                            .execute()
                            .await?,
                        "Clean scoped documents",
                    )?;
                }

                if !rooms_snapshot.is_empty() {
                    let room_refs: Vec<&str> = rooms_snapshot.iter().map(String::as_str).collect();
                    checked(
                        cleanup_service
                            .from("chat_members")
                            .delete()
                            .in_list("room_id", &room_refs)
                            .execute()
                            .await?,
                        "Clean scoped memberships",
                    )?;
                    checked(
                        cleanup_service
                            .from("chat_rooms")
                            .delete()
                            .in_list("id", &room_refs)
                            .execute()
                            .await?,
                        "Clean scoped rooms",
                    )?;
                }

                if let Some(claim_id) = claim_snapshot {
                    checked(
                        cleanup_service
                            .from("job_claims")
                            .delete()
                            .eq("id", &claim_id)
                            .execute()
                            .await?,
                        "Clean scoped claim",
                    )?;
                }
                if let Some(job_id) = job_snapshot {
                    checked(
                        cleanup_service
                            .from("jobs")
                            .delete()
                            .eq("id", &job_id)
                            .execute()
                            .await?,
                        "Clean scoped job",
                    )?;
                }
            }
            Ok(())
        });

        let a = fixture.actor("files-a", "lecturer").await?;
        let b = fixture.actor("files-b", "lecturer").await?;
        let admin = fixture.actor("files-admin", "admin").await?;
        {
            let mut guard = users.lock().expect("users mutex");
            guard.push(a.id.clone());
            guard.push(b.id.clone());
            guard.push(admin.id.clone());
        }

        fixture.password_only(&admin.client).await?;

        let bytes = b"Fictional secure lesson material.";
        let key = random_uuid();
        let stored = upload(
            &a,
            &origin,
            bytes,
            "lesson.txt",
            UploadContext::default(),
            &key,
        )
        .await?;
        assert_eq!(stored.0, 200, "{}", stored.1);
        portal_json_response("/functions/v1/files", stored.0, &stored.1)?;
        let doc = stored.1["document"].clone();
        let doc_id = doc["id"]
            .as_str()
            .ok_or_else(|| QaError::new("Missing document.id"))?
            .to_owned();
        assert_eq!(doc["status"], "clean");
        assert_eq!(doc["owner_id"], a.id);

        let retry = upload(
            &a,
            &origin,
            bytes,
            "lesson.txt",
            UploadContext::default(),
            &key,
        )
        .await?;
        assert_eq!(retry.0, 200);
        assert_eq!(retry.1["document"]["id"], doc_id);

        let promotion_action = if malware_scan_required {
            "document.scan_clean"
        } else {
            "document.format_validated"
        };
        let promotions = checked(
            fixture
                .service
                .from("audit_events")
                .select("actor_id")
                .eq("action", promotion_action)
                .eq("resource_id", &doc_id)
                .execute()
                .await?,
            "Read the audit entry for the actual verified document",
        )?;
        assert_eq!(
            promotions,
            json!([{ "actor_id": a.id }]),
            "The successful upload and its retry record one promotion"
        );

        let mut changed_bytes = bytes.to_vec();
        changed_bytes[0] = if changed_bytes[0] == 65 { 66 } else { 65 };
        let changed_retry = upload(
            &a,
            &origin,
            &changed_bytes,
            "lesson.txt",
            UploadContext::default(),
            &key,
        )
        .await?;
        assert_eq!(
            changed_retry.0, 409,
            "Same-length different bytes must not silently confirm the old upload"
        );
        assert_eq!(changed_retry.1["error"], "idempotency_conflict");

        let versions_val = checked(
            a.client
                .from("document_versions")
                .select("*")
                .eq("document_id", &doc_id)
                .execute()
                .await?,
            "Read actual version",
        )?;
        let versions = versions_val
            .as_array()
            .ok_or_else(|| QaError::new("Expected versions array"))?;
        assert_eq!(versions.len(), 1);
        let v0_id = versions[0]["id"]
            .as_str()
            .ok_or_else(|| QaError::new("Missing version id"))?
            .to_owned();
        let v0_object_path = versions[0]["object_path"]
            .as_str()
            .ok_or_else(|| QaError::new("Missing version object_path"))?
            .to_owned();
        assert_eq!(versions[0]["sha256"], sha256_hex(bytes));
        if malware_scan_required {
            assert!(
                versions[0]["scanner_version"]
                    .as_str()
                    .is_some_and(|s| s.starts_with("ClamAV ")),
                "Expected ClamAV scanner_version, got {}",
                versions[0]["scanner_version"]
            );
        } else {
            assert_eq!(
                versions[0]["scanner_version"],
                "Luminovia file format validation v1"
            );
        }

        let (own_status, own_headers, own_bytes) = download(&a, &origin, &doc_id, None).await?;
        assert_eq!(own_status, 200);
        assert_eq!(own_bytes.as_slice(), bytes);
        assert_eq!(
            own_headers.get("cache-control").and_then(|v| v.to_str().ok()),
            Some("no-store, private")
        );
        assert_eq!(
            own_headers
                .get("x-content-type-options")
                .and_then(|v| v.to_str().ok()),
            Some("nosniff")
        );
        assert!(
            own_headers
                .get("content-disposition")
                .and_then(|v| v.to_str().ok())
                .is_some_and(|v| v.starts_with("attachment")),
            "Expected attachment Content-Disposition"
        );

        if malware_scan_required {
            // EICAR is a harmless industry-standard detector fixture. Its bytes
            // enter only the loopback-checked, disposable upload and scanner stack.
            let eicar = concat!(
                "X5O!P%@AP[4\\PZX54(P^)7CC)7}$",
                "EICAR-STANDARD-ANTIVIRUS-TEST-FILE!$H+H*"
            )
            .as_bytes();
            let rejected_client_id = random_uuid();
            let rejected = upload(
                &a,
                &origin,
                eicar,
                "scanner-test.txt",
                UploadContext::default(),
                &rejected_client_id,
            )
            .await?;
            assert_eq!(rejected.0, 422);
            assert_eq!(rejected.1["error"], "scan_rejected");
            let denied = rejected.1["document_id"]
                .as_str()
                .ok_or_else(|| QaError::new("Missing rejected document_id"))?
                .to_owned();
            let rejected_version = checked(
                fixture
                    .service
                    .from("document_versions")
                    .select("id,object_path,status,sha256,scanner_version")
                    .eq("document_id", &denied)
                    .single()
                    .execute()
                    .await?,
                "Read the exact isolated rejected version",
            )?;
            assert_eq!(rejected_version["status"], "rejected");
            assert_eq!(rejected_version["sha256"], sha256_hex(eicar));
            assert!(
                rejected_version["scanner_version"]
                    .as_str()
                    .is_some_and(|s| s.starts_with("ClamAV "))
            );
            let rej_path = rejected_version["object_path"]
                .as_str()
                .ok_or_else(|| QaError::new("Missing rejected object_path"))?;
            let (q_status, q_bytes) = fixture
                .service
                .storage_download("portal-quarantine", rej_path)
                .await?;
            assert!((200..300).contains(&q_status), "Quarantine download failed: {q_status}");
            assert_eq!(q_bytes.as_slice(), eicar);

            let clean_info = storage_info(&fixture.service, "portal-clean", rej_path).await?;
            assert_eq!(
                clean_info.error_code(),
                Some("NoSuchKey"),
                "Rejected uploads do not enter clean storage"
            );
            assert_ne!(
                download(&a, &origin, &denied, Some(rejected_version["id"].clone()))
                    .await?
                    .0,
                200
            );
            let rejected_retry = upload(
                &a,
                &origin,
                eicar,
                "scanner-test.txt",
                UploadContext::default(),
                &rejected_client_id,
            )
            .await?;
            assert_eq!(rejected_retry, rejected);
            let findings = checked(
                fixture
                    .service
                    .from("audit_events")
                    .select("actor_id")
                    .eq("action", "document.scan_rejected")
                    .eq("resource_id", &denied)
                    .execute()
                    .await?,
                "Read the isolated rejection audit",
            )?;
            assert_eq!(findings, json!([{ "actor_id": a.id }]));
            println!("PASS: required ClamAV rejected the exact EICAR fixture and kept it private.");
        }

        let cv_bytes = accounting_test_pdf(Some("Fictional lecturer CV"));
        let cv_upload = upload(
            &a,
            &origin,
            &cv_bytes,
            "Fictional CV.pdf",
            UploadContext {
                kind: Some("cv"),
                ..UploadContext::default()
            },
            &random_uuid(),
        )
        .await?;
        assert_eq!(cv_upload.0, 200, "{}", cv_upload.1);
        let cv_id = cv_upload.1["document"]["id"]
            .as_str()
            .ok_or_else(|| QaError::new("Missing cv id"))?
            .to_owned();
        let cv_ver = cv_upload.1["document"]["current_version_id"].clone();
        let (own_cv_status, _, own_cv_bytes) =
            download(&a, &origin, &cv_id, Some(cv_ver.clone())).await?;
        assert_eq!(own_cv_status, 200);
        assert_eq!(own_cv_bytes, cv_bytes);
        assert_eq!(download(&b, &origin, &cv_id, Some(cv_ver)).await?.0, 403);

        let job_id = random_uuid();
        checked(
            fixture
                .service
                .from("jobs")
                .insert(json!({
                    "id": job_id,
                    "title": "Fictional material download",
                    "customer_name": "Fictional company",
                    "delivery_type": "online",
                    "status": "published",
                    "created_by": admin.id,
                    "amount": 100,
                    "total_amount": 100,
                    "currency": "EUR",
                    "rate_unit": "fixed_total",
                    "terms": "Fictional test terms",
                }))
                .execute()
                .await?,
            "Create scoped teaching offer",
        )?;
        {
            *material_job.lock().expect("job mutex") = Some(job_id.clone());
        }

        let handout = upload(
            &admin,
            &origin,
            bytes,
            "handout.txt",
            UploadContext {
                scope: Some("job_after"),
                job_id: Some(&job_id),
                ..UploadContext::default()
            },
            &random_uuid(),
        )
        .await?;
        assert_eq!(handout.0, 200, "{}", handout.1);
        let material_id = handout.1["document"]["id"]
            .as_str()
            .ok_or_else(|| QaError::new("Missing material id"))?
            .to_owned();
        let material_ver = handout.1["document"]["current_version_id"].clone();
        let material_ver_id = material_ver
            .as_str()
            .ok_or_else(|| QaError::new("Missing material current_version_id"))?
            .to_owned();

        assert_eq!(
            download(&a, &origin, &material_id, Some(material_ver.clone()))
                .await?
                .0,
            403,
            "No download before acceptance"
        );

        let claim_id = random_uuid();
        checked(
            fixture
                .service
                .from("job_claims")
                .insert(json!({
                    "id": claim_id,
                    "job_id": job_id,
                    "lecturer_id": a.id,
                    "status": "confirmed",
                    "idempotency_key": random_uuid(),
                    "amount": 100,
                    "total_amount": 100,
                    "currency": "EUR",
                    "rate_unit": "fixed_total",
                    "terms": "Fictional test terms",
                    "terms_version": 1,
                }))
                .execute()
                .await?,
            "Record confirmed assignment fixture",
        )?;
        {
            *material_claim.lock().expect("claim mutex") = Some(claim_id.clone());
        }

        let (assigned_status, _, assigned_bytes) =
            download(&a, &origin, &material_id, Some(material_ver.clone())).await?;
        assert_eq!(
            assigned_status,
            200,
            "{}",
            String::from_utf8_lossy(&assigned_bytes)
        );
        assert_eq!(assigned_bytes.as_slice(), bytes);
        assert_eq!(
            download(&b, &origin, &material_id, Some(material_ver.clone()))
                .await?
                .0,
            403,
            "Peer cannot download assigned material"
        );

        let stored_version = checked(
            fixture
                .service
                .from("document_versions")
                .select("object_path")
                .eq("id", &material_ver_id)
                .single()
                .execute()
                .await?,
            "Locate the fixture's clean object",
        )?;
        let stored_path = stored_version["object_path"]
            .as_str()
            .ok_or_else(|| QaError::new("Missing stored object_path"))?;
        checked(
            fixture
                .service
                .storage_remove("portal-clean", &[stored_path])
                .await?,
            "Remove the isolated clean object while retaining its metadata",
        )?;

        let (missing_status, missing_headers, missing_bytes) =
            download(&a, &origin, &material_id, Some(material_ver.clone())).await?;
        assert_eq!(missing_status, 404);
        assert_eq!(
            missing_headers
                .get(CONTENT_TYPE)
                .and_then(|v| v.to_str().ok()),
            Some("application/problem+json")
        );
        let missing_json: Value = serde_json::from_slice(&missing_bytes)?;
        assert_problem_body(&missing_json, 404, "file_not_found");
        assert_eq!(
            download(&b, &origin, &material_id, Some(material_ver.clone()))
                .await?
                .0,
            403,
            "Object absence is private"
        );

        checked(
            admin
                .client
                .rpc(
                    "rename_document",
                    json!({ "p_id": material_id, "p_name": "handout.txt", "p_delete": true }),
                )
                .await?,
            "Archive the scoped handout",
        )?;
        assert_eq!(
            download(&a, &origin, &material_id, Some(material_ver))
                .await?
                .0,
            403,
            "Archiving revokes download immediately"
        );

        for actor in [&b, &admin] {
            assert_eq!(
                checked(
                    actor
                        .client
                        .from("documents")
                        .select("id")
                        .eq("id", &doc_id)
                        .execute()
                        .await?,
                    "Forged private metadata read",
                )?,
                json!([])
            );
            assert_eq!(download(actor, &origin, &doc_id, None).await?.0, 403);
        }

        let (owner_direct_status, _) = a
            .client
            .storage_download("portal-clean", &v0_object_path)
            .await?;
        assert!(
            !(200..300).contains(&owner_direct_status),
            "Even an owner cannot bypass the fresh authorization gateway"
        );
        assert!(
            storage_create_signed_url(&a.client, "portal-clean", &v0_object_path, 60)
                .await?
                .error
                .is_some(),
            "No signed-URL revocation bypass"
        );
        let anon = fixture.anon_client()?;
        let (anon_direct_status, _) = anon
            .storage_download("portal-clean", &v0_object_path)
            .await?;
        assert!(!(200..300).contains(&anon_direct_status));

        assert_eq!(
            upload(
                &a,
                &origin,
                bytes,
                "forged.pdf",
                UploadContext::default(),
                &random_uuid(),
            )
            .await?
            .0,
            415
        );

        let empty = upload(
            &a,
            &origin,
            b"",
            "lesson.txt",
            UploadContext::default(),
            &random_uuid(),
        )
        .await?;
        assert_eq!(empty.0, 413);
        assert_problem_body(&empty.1, 413, "file_size");

        let mut oversized_headers = test_actor_headers(&a, &origin)?;
        oversized_headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        let oversized_body = serde_json::to_vec(&json!({
            "action": "download",
            "id": doc_id,
            "padding": " ".repeat(4096),
        }))?;
        let (oversized_status, oversized_resp_headers, oversized_bytes) = a
            .client
            .request_raw(
                Method::POST,
                "/functions/v1/files",
                oversized_headers,
                Some(oversized_body),
            )
            .await?;
        assert_eq!(oversized_status, 413);
        assert_eq!(
            oversized_resp_headers
                .get(CONTENT_TYPE)
                .and_then(|v| v.to_str().ok()),
            Some("application/problem+json")
        );
        let oversized_json: Value = serde_json::from_slice(&oversized_bytes)?;
        portal_json_response("/functions/v1/files", oversized_status, &oversized_json)?;
        assert_problem_body(&oversized_json, 413, "file_size");

        // A supplied version must be a UUID. Only an omitted version selects the current file.
        for version_id in [Value::Null, json!(""), json!(false)] {
            let (inv_status, inv_headers, inv_bytes) =
                download(&a, &origin, &doc_id, Some(version_id)).await?;
            assert_eq!(inv_status, 400);
            assert_eq!(
                inv_headers.get(CONTENT_TYPE).and_then(|v| v.to_str().ok()),
                Some("application/problem+json")
            );
            let inv_json: Value = serde_json::from_slice(&inv_bytes)?;
            assert_problem_body(&inv_json, 400, "invalid_request");
        }

        let replaced_bytes = b"New fictional immutable version.";
        let replace_key = random_uuid();
        let replaced = upload(
            &a,
            &origin,
            replaced_bytes,
            "lesson-v2.txt",
            UploadContext {
                replace_id: Some(&doc_id),
                ..UploadContext::default()
            },
            &replace_key,
        )
        .await?;
        assert_eq!(replaced.0, 200, "{}", replaced.1);
        assert_eq!(replaced.1["document"]["id"], doc_id);

        assert_eq!(
            download(&a, &origin, &doc_id, Some(json!(v0_id))).await?.2.as_slice(),
            bytes,
            "Old version remains unchanged"
        );
        assert_eq!(
            download(&a, &origin, &doc_id, None).await?.2.as_slice(),
            replaced_bytes
        );

        assert_eq!(
            upload(
                &a,
                &origin,
                replaced_bytes,
                "lesson-v2.txt",
                UploadContext::default(),
                &replace_key,
            )
            .await?
            .0,
            403,
            "A replacement retry cannot become a new-file request"
        );
        assert_eq!(
            upload(
                &a,
                &origin,
                bytes,
                "lesson.txt",
                UploadContext {
                    replace_id: Some(&doc_id),
                    ..UploadContext::default()
                },
                &key,
            )
            .await?
            .0,
            403,
            "A create retry cannot become a replacement request"
        );

        let room_val = checked(
            a.client
                .rpc(
                    "create_chat_group",
                    json!({ "p_title": "Fictional file QA", "p_member_ids": [b.id] }),
                )
                .await?,
            "Create real file room",
        )?;
        let room = room_val
            .as_str()
            .ok_or_else(|| QaError::new("create_chat_group must return room id"))?
            .to_owned();
        {
            rooms.lock().expect("rooms mutex").push(room.clone());
        }

        let private_attachment = upload(
            &a,
            &origin,
            bytes,
            "message-only.txt",
            UploadContext {
                scope: Some("room"),
                room_id: Some(&room),
                message_only: true,
                ..UploadContext::default()
            },
            &random_uuid(),
        )
        .await?;
        assert_eq!(private_attachment.0, 200);
        let private_id = private_attachment.1["document"]["id"]
            .as_str()
            .ok_or_else(|| QaError::new("Missing private attachment id"))?
            .to_owned();
        assert_eq!(
            download(&b, &origin, &private_id, None).await?.0,
            403,
            "unposted attachment is private"
        );

        let private_message = checked(
            a.client
                .rpc(
                    "send_message",
                    json!({
                        "p_room_id": room,
                        "p_body": "Private attachment",
                        "p_client_id": random_uuid(),
                        "p_document_id": private_id,
                    }),
                )
                .await?,
            "Send message-only attachment",
        )?;
        assert_eq!(
            download(&b, &origin, &private_id, None).await?.0,
            200,
            "live message grants download"
        );

        checked(
            a.client
                .rpc("delete_message", json!({ "p_message_id": private_message }))
                .await?,
            "Delete attachment message",
        )?;
        assert_eq!(
            download(&b, &origin, &private_id, None).await?.0,
            403,
            "deleting last message revokes the old URL"
        );
        assert_eq!(
            download(&a, &origin, &private_id, None).await?.0,
            200,
            "owner retains own attachment"
        );

        let attachment = upload(
            &a,
            &origin,
            bytes,
            "chat.txt",
            UploadContext {
                scope: Some("room"),
                room_id: Some(&room),
                ..UploadContext::default()
            },
            &random_uuid(),
        )
        .await?;
        assert_eq!(attachment.0, 200, "{}", attachment.1);
        let attachment_id = attachment.1["document"]["id"]
            .as_str()
            .ok_or_else(|| QaError::new("Missing attachment id"))?
            .to_owned();

        checked(
            a.client
                .rpc(
                    "send_message",
                    json!({
                        "p_room_id": room,
                        "p_body": "Shared file",
                        "p_client_id": random_uuid(),
                        "p_document_id": attachment_id,
                    }),
                )
                .await?,
            "Send clean room attachment",
        )?;
        assert_eq!(download(&b, &origin, &attachment_id, None).await?.0, 200);
        assert_eq!(
            download(&admin, &origin, &attachment_id, None).await?.0,
            403,
            "Admin is not a room member"
        );

        checked(
            a.client
                .rpc(
                    "manage_chat_member",
                    json!({ "p_room_id": room, "p_user_id": b.id, "p_remove": true }),
                )
                .await?,
            "Revoke room membership",
        )?;
        assert_eq!(
            download(&b, &origin, &attachment_id, None).await?.0,
            403,
            "Removed member cannot use a previous document ID"
        );

        let forged_reserve = b
            .client
            .rpc(
                "reserve_document",
                json!({
                    "p_name": "forged.txt",
                    "p_mime": "text/plain",
                    "p_size": 20,
                    "p_scope": "room",
                    "p_kind": "chat",
                    "p_room_id": room,
                    "p_job_id": null,
                    "p_client_id": random_uuid(),
                }),
            )
            .await?;
        assert!(
            forged_reserve.error.is_some(),
            "Removed member cannot reserve a new upload"
        );

        let invalid_pdf = b"Not a PDF document.";
        let rejected_pdf = upload(
            &a,
            &origin,
            invalid_pdf,
            "invalid.pdf",
            UploadContext::default(),
            &random_uuid(),
        )
        .await?;
        assert_eq!(rejected_pdf.0, 415, "{}", rejected_pdf.1);
        assert_problem_body(&rejected_pdf.1, 415, "unsupported_type");

        checked(
            a.client
                .rpc(
                    "rename_document",
                    json!({ "p_id": doc_id, "p_name": "archived.txt", "p_delete": true }),
                )
                .await?,
            "Archive permitted owned document",
        )?;
        assert_eq!(
            download(&a, &origin, &doc_id, None).await?.0,
            403,
            "Archived documents cannot be downloaded"
        );

        println!(
            "PASS: actual Auth/Edge/Storage file validation, private staging/publication buckets, format rejection, immutable version hashes, idempotency, admin/peer/anonymous IDOR denial, no direct storage/signed-URL bypass, clean chat attachments and immediate membership revocation."
        );
        Ok(())
    })
    .await
    .expect("api_documents failed");
}
