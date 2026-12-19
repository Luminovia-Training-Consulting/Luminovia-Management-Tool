//! Ported from `scripts/support-api-check.mjs`.
//! Verifies Auth/password-only REST/scanner/gateway support journey in canonical QA.

use std::sync::{Arc, Mutex};

use reqwest::Method;
use reqwest::header::{CONTENT_TYPE, HeaderValue};
use serde_json::{Value, json};

use crate::qa;
use crate::qa::api::{
    ApiResponse, TestActor, checked, multipart_body, test_actor_headers, with_api_fixture,
};
use crate::qa::util::{QaError, random_uuid};

fn resolve_support_origin(fallback: &str) -> Result<String, QaError> {
    let raw = std::env::var("PORTAL_APP_ORIGIN")
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| std::env::var("E2E_BASE_URL").ok().filter(|s| !s.is_empty()))
        .unwrap_or_else(|| fallback.to_owned());
    let parsed = url::Url::parse(&raw)
        .map_err(|err| QaError::new(format!("Invalid support origin URL {raw}: {err}")))?;
    Ok(parsed.origin().ascii_serialization())
}

async fn get_ticket(who: &TestActor, ticket_id: &str) -> Result<Value, QaError> {
    checked(
        who.client
            .rpc("support_ticket", json!({ "p_ticket_id": ticket_id }))
            .await?,
        "read support_ticket",
    )
}

async fn update_ticket(
    who: &TestActor,
    ticket_id: &str,
    action: &str,
    payload: Value,
    version: i64,
) -> Result<ApiResponse<Value>, QaError> {
    who.client
        .rpc(
            "update_support_ticket",
            json!({
                "p_ticket_id": ticket_id,
                "p_action": action,
                "p_payload": payload,
                "p_expected_version": version,
                "p_request_id": random_uuid(),
            }),
        )
        .await
}

async fn upload_support_file(
    person: &TestActor,
    name: &str,
    origin: &str,
    documents: &Arc<Mutex<Vec<String>>>,
) -> Result<Value, QaError> {
    let boundary = format!("----qa-support-{}", random_uuid());
    let client_id = random_uuid();
    let body = multipart_body(
        &boundary,
        &[
            ("scope", "personal"),
            ("kind", "material"),
            ("client_id", &client_id),
        ],
        &[(
            "file",
            name,
            "text/plain",
            b"Fictional support log. No real data.",
        )],
    );
    let mut headers = test_actor_headers(person, origin)?;
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_str(&format!("multipart/form-data; boundary={boundary}"))
            .map_err(|err| QaError::new(format!("Invalid multipart content-type: {err}")))?,
    );
    let (status, _resp_headers, resp_bytes) = person
        .client
        .request_raw(Method::POST, "/functions/v1/files", headers, Some(body))
        .await?;
    assert_eq!(
        status, 200,
        "Existing actual scanner accepts dedicated support text upload"
    );
    let result: Value = serde_json::from_slice(&resp_bytes)?;
    let doc = result["document"].clone();
    assert_eq!(doc["status"], json!("clean"));
    let doc_id = doc["id"]
        .as_str()
        .ok_or_else(|| QaError::new("uploaded document missing id"))?
        .to_owned();
    {
        documents.lock().expect("documents mutex").push(doc_id);
    }
    Ok(doc)
}

async fn download_support_file(
    person: &TestActor,
    doc: &Value,
    origin: &str,
) -> Result<(u16, Vec<u8>), QaError> {
    let mut headers = test_actor_headers(person, origin)?;
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    let payload = serde_json::to_vec(&json!({
        "action": "download",
        "id": doc["id"],
        "version_id": doc["current_version_id"],
    }))?;
    let (status, _resp_headers, resp_bytes) = person
        .client
        .request_raw(Method::POST, "/functions/v1/files", headers, Some(payload))
        .await?;
    Ok((status, resp_bytes))
}

#[tokio::test]
async fn api_support() {
    if !qa::require_portal_test_mode("api_support") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let origin = resolve_support_origin(&fixture.recovery_endpoints.app_origin)?;
        let requester = fixture.actor("support-requester", "lecturer").await?;
        let peer = fixture.actor("support-peer", "lecturer").await?;
        let manager = fixture.actor("support-manager", "management").await?;
        let users = vec![requester.id.clone(), peer.id.clone(), manager.id.clone()];
        let documents: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));

        let cleanup_fixture = Arc::clone(&fixture);
        let cleanup_documents = Arc::clone(&documents);
        let cleanup_users = users.clone();
        fixture.defer(async move {
            let quoted = cleanup_users
                .iter()
                .map(|id| format!("'{id}'"))
                .collect::<Vec<_>>()
                .join(",");
            cleanup_fixture
                .sql(&format!(
                    "delete\n                       from public.notifications\n                       where resource_id in (select id from private.support_tickets where requester_id in ({quoted}));\n      delete from private.support_attachments where ticket_id in(select id from private.support_tickets where requester_id in({quoted}));\n      delete from private.support_requests where actor_id in({quoted}) or ticket_id in(select id from private.support_tickets where requester_id in({quoted}));\n      delete from private.support_events where ticket_id in(select id from private.support_tickets where requester_id in({quoted}));\n      delete from private.support_messages where ticket_id in(select id from private.support_tickets where requester_id in({quoted}));\n      delete from private.support_tickets where requester_id in({quoted});"
                ))
                .await?;
            let doc_ids: Vec<String> = {
                cleanup_documents
                    .lock()
                    .expect("documents mutex")
                    .clone()
            };
            for document in doc_ids {
                let versions = checked(
                    cleanup_fixture
                        .service
                        .from("document_versions")
                        .select("object_path")
                        .eq("document_id", &document)
                        .execute()
                        .await?,
                    "read support document versions for cleanup",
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
                for bucket in ["portal-clean", "portal-quarantine"] {
                    if !path_refs.is_empty() {
                        checked(
                            cleanup_fixture
                                .service
                                .storage_remove(bucket, &path_refs)
                                .await?,
                            "Remove own support test bytes",
                        )?;
                    }
                }
                checked(
                    cleanup_fixture
                        .service
                        .from("documents")
                        .update(json!({ "current_version_id": Value::Null }))
                        .eq("id", &document)
                        .execute()
                        .await?,
                    "clear support document current_version_id",
                )?;
                checked(
                    cleanup_fixture
                        .service
                        .from("document_versions")
                        .delete()
                        .eq("document_id", &document)
                        .execute()
                        .await?,
                    "delete support document versions",
                )?;
                checked(
                    cleanup_fixture
                        .service
                        .from("documents")
                        .delete()
                        .eq("id", &document)
                        .execute()
                        .await?,
                    "delete support document",
                )?;
            }
            Ok(())
        });

        let request = random_uuid();
        let payload = json!({
            "title": format!("Fictional support {}", fixture.suffix),
            "category": "technical",
            "description": "Expected a fictional course page to load.",
        });
        let args = json!({
            "p_payload": payload,
            "p_request_id": request,
        });
        let (create_a, create_b) = tokio::join!(
            requester.client.rpc("create_support_ticket", args.clone()),
            requester.client.rpc("create_support_ticket", args),
        );
        let id_a = checked(create_a?, "create support ticket A")?;
        let id_b = checked(create_b?, "create support ticket B")?;
        assert_eq!(id_a, id_b);
        let id = id_a
            .as_str()
            .ok_or_else(|| QaError::new("create_support_ticket must return UUID string"))?
            .to_owned();

        assert!(
            peer.client
                .rpc("support_ticket", json!({ "p_ticket_id": id }))
                .await?
                .error
                .is_some(),
            "Foreign account denied over actual REST"
        );
        assert_eq!(
            checked(
                peer.client
                    .rpc("support_tickets", json!({ "p_search": fixture.suffix }))
                    .await?,
                "peer support_tickets search",
            )?["items"]
                .as_array()
                .ok_or_else(|| QaError::new("support_tickets items must be array"))?
                .len(),
            0
        );

        fixture.password_only(&manager.client).await?;
        assert_eq!(
            get_ticket(&manager, &id).await?["can_manage"],
            json!(true),
            "Permissioned management works with password-only AAL1 and no enrolled factors"
        );

        checked(
            update_ticket(
                &requester,
                &id,
                "reply",
                json!({ "body": "Fictional reproduction supplied" }),
                1,
            )
            .await?,
            "requester reply",
        )?;
        checked(
            update_ticket(
                &manager,
                &id,
                "internal_note",
                json!({ "body": "RESTRICTED fictional internal analysis" }),
                2,
            )
            .await?,
            "manager internal_note",
        )?;

        let requester_ticket = get_ticket(&requester, &id).await?;
        assert_eq!(
            requester_ticket["messages"]
                .as_array()
                .ok_or_else(|| QaError::new("requester messages must be array"))?
                .len(),
            1
        );
        assert_eq!(
            get_ticket(&manager, &id).await?["messages"]
                .as_array()
                .ok_or_else(|| QaError::new("manager messages must be array"))?
                .len(),
            2
        );
        assert!(!serde_json::to_string(&requester_ticket)?.contains("RESTRICTED"));

        let file =
            upload_support_file(&requester, "fictional-support.txt", &origin, &documents).await?;
        checked(
            update_ticket(
                &requester,
                &id,
                "attach",
                json!({ "document_id": file["id"], "internal": false }),
                3,
            )
            .await?,
            "attach requester file",
        )?;

        let (staff_status, staff_bytes) =
            download_support_file(&manager, &file, &origin).await?;
        assert_eq!(staff_status, 200);
        assert_eq!(
            String::from_utf8(staff_bytes)
                .map_err(|err| QaError::new(format!("Invalid UTF-8 download: {err}")))?,
            "Fictional support log. No real data."
        );
        assert_eq!(
            download_support_file(&peer, &file, &origin).await?.0,
            403,
            "Unrelated user cannot download guessed support evidence"
        );

        let internal =
            upload_support_file(&manager, "fictional-internal.txt", &origin, &documents).await?;
        checked(
            update_ticket(
                &manager,
                &id,
                "attach",
                json!({ "document_id": internal["id"], "internal": true }),
                4,
            )
            .await?,
            "attach internal file",
        )?;
        assert_eq!(
            download_support_file(&requester, &internal, &origin).await?.0,
            403,
            "Requester cannot download internal note attachment"
        );
        assert_eq!(
            get_ticket(&requester, &id).await?["attachments"]
                .as_array()
                .ok_or_else(|| QaError::new("attachments must be array"))?
                .len(),
            1
        );

        let (race_a, race_b) = tokio::join!(
            update_ticket(&manager, &id, "priority", json!({ "priority": "high" }), 5),
            update_ticket(&manager, &id, "assign", json!({ "user_id": manager.id }), 5),
        );
        let race = [race_a?, race_b?];
        assert_eq!(race.iter().filter(|r| r.error.is_none()).count(), 1);
        assert_eq!(
            race.iter()
                .filter(|r| r.status == 409 && r.error_code() == Some("PT409"))
                .count(),
            1
        );

        let mut version = 6_i64;
        for status in ["in_progress", "waiting_for_user", "resolved", "closed"] {
            checked(
                update_ticket(
                    &manager,
                    &id,
                    "status",
                    json!({
                        "status": status,
                        "reason": format!("Fictional {status} reason"),
                    }),
                    version,
                )
                .await?,
                "advance support ticket status",
            )?;
            version += 1;
        }
        assert_eq!(get_ticket(&requester, &id).await?["status"], json!("closed"));

        checked(
            update_ticket(
                &requester,
                &id,
                "reopen",
                json!({ "reason": "Fictional regression remains" }),
                version,
            )
            .await?,
            "reopen support ticket",
        )?;
        let reopened = get_ticket(&requester, &id).await?;
        assert_eq!(reopened["status"], json!("open"));
        assert_eq!(
            reopened["events"]
                .as_array()
                .ok_or_else(|| QaError::new("events must be array"))?
                .iter()
                .filter(|e| e["action"] == json!("status"))
                .count(),
            4
        );

        checked(
            fixture
                .service
                .from("user_roles")
                .delete()
                .eq("user_id", &manager.id)
                .execute()
                .await?,
            "revoke manager role",
        )?;
        assert!(
            manager
                .client
                .rpc("support_ticket", json!({ "p_ticket_id": id }))
                .await?
                .error
                .is_some(),
            "Current role revocation denies existing token"
        );
        let (revoked_status, revoked_bytes) = download_support_file(&manager, &file, &origin).await?;
        assert!(
            matches!(revoked_status, 401 | 403),
            "expected 401 or 403 after role revocation, got {revoked_status}"
        );
        assert!(
            !revoked_bytes
                .windows(b"Fictional support log".len())
                .any(|w| w == b"Fictional support log"),
            "Revoked account must never receive support file bytes"
        );
        let (internal_status, internal_bytes) =
            download_support_file(&manager, &internal, &origin).await?;
        assert!(
            matches!(internal_status, 401 | 403),
            "Former support upload ownership cannot bypass internal ticket access, got {internal_status}"
        );
        assert!(
            !internal_bytes
                .windows(b"Fictional support log".len())
                .any(|w| w == b"Fictional support log"),
            "Former uploader must never receive internal support file bytes"
        );

        println!(
            "PASS actual support Auth/password-only authentication/REST idempotency, immutable replies/lifecycle/reopen, two-change conflict, scanner/gateway attachment privacy and current revocation"
        );
        Ok(())
    })
    .await
    .expect("api_support failed");
}
