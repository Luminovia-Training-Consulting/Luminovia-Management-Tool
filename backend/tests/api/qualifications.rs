//! Ported from `scripts/qualifications-api-check.mjs`.
//! Auth/password-only authentication, actual file format validation upload, exact bytes and explicit qualification grants.

use std::sync::Arc;

use reqwest::Method;
use reqwest::header::{CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue, ORIGIN};
use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::api::{SupabaseClient, TestActor, checked, multipart_body, with_api_fixture};
use crate::qa::db::q;
use crate::qa::util::{random_uuid, sha256_hex};

async fn head_exact_count(
    client: &SupabaseClient,
    table: &str,
    select_col: &str,
    eq_col: &str,
    eq_val: &str,
) -> Result<u64, QaError> {
    let qs = form_urlencoded::Serializer::new(String::new())
        .append_pair("select", select_col)
        .append_pair(eq_col, &format!("eq.{eq_val}"))
        .finish();
    let mut headers = HeaderMap::new();
    headers.insert(
        HeaderName::from_static("prefer"),
        HeaderValue::from_static("count=exact"),
    );
    let (status, resp_headers, body) = client
        .request_raw(
            Method::HEAD,
            &format!("/rest/v1/{table}?{qs}"),
            headers,
            None,
        )
        .await?;
    if !(200..300).contains(&status) {
        return Err(QaError::http(
            status,
            None,
            format!("HEAD {table} count failed with HTTP {status}"),
        ));
    }
    assert!(body.is_empty(), "HEAD count request must return empty body");
    let content_range = resp_headers
        .get("content-range")
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| QaError::new("HEAD count response missing Content-Range header"))?;
    let total_str = content_range
        .split('/')
        .nth(1)
        .ok_or_else(|| QaError::new(format!("Unexpected Content-Range: {content_range}")))?;
    total_str
        .parse::<u64>()
        .map_err(|err| QaError::new(format!("Invalid Content-Range total {total_str:?}: {err}")))
}

#[tokio::test]
async fn api_qualifications() {
    if !qa::require_portal_test_mode("api_qualifications") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let manager = fixture.actor("qualification-manager", "management").await?;
        let teacher = fixture.actor("qualification-teacher", "lecturer").await?;
        let peer = fixture.actor("qualification-peer", "lecturer").await?;

        let users = vec![manager.id.clone(), teacher.id.clone(), peer.id.clone()];
        let topic = random_uuid();

        {
            let fixture_cleanup = Arc::clone(&fixture);
            let users_c = users.clone();
            let topic_c = topic.clone();
            fixture.defer(async move {
                let user_refs: Vec<&str> = users_c.iter().map(String::as_str).collect();
                let docs = checked(
                    fixture_cleanup
                        .service
                        .from("documents")
                        .select("id")
                        .in_list("owner_id", &user_refs)
                        .execute()
                        .await?,
                    "Owned certificate fixtures",
                )?;
                let ids: Vec<String> = docs
                    .as_array()
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|d| d.get("id").and_then(Value::as_str).map(str::to_owned))
                            .collect()
                    })
                    .unwrap_or_default();
                if !ids.is_empty() {
                    let id_refs: Vec<&str> = ids.iter().map(String::as_str).collect();
                    let versions = checked(
                        fixture_cleanup
                            .service
                            .from("document_versions")
                            .select("object_path")
                            .in_list("document_id", &id_refs)
                            .execute()
                            .await?,
                        "Owned certificate objects",
                    )?;
                    let paths: Vec<String> = versions
                        .as_array()
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|v| {
                                    v.get("object_path").and_then(Value::as_str).map(str::to_owned)
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    if !paths.is_empty() {
                        let path_refs: Vec<&str> = paths.iter().map(String::as_str).collect();
                        checked(
                            fixture_cleanup
                                .service
                                .storage_remove("portal-clean", &path_refs)
                                .await?,
                            "Clean certificate objects",
                        )?;
                        checked(
                            fixture_cleanup
                                .service
                                .storage_remove("portal-quarantine", &path_refs)
                                .await?,
                            "Quarantine objects",
                        )?;
                    }
                    checked(
                        fixture_cleanup
                            .service
                            .from("documents")
                            .update(json!({ "current_version_id": Value::Null }))
                            .in_list("id", &id_refs)
                            .execute()
                            .await?,
                        "Release owned certificate current_version_id",
                    )?;
                    checked(
                        fixture_cleanup
                            .service
                            .from("document_versions")
                            .delete()
                            .in_list("document_id", &id_refs)
                            .execute()
                            .await?,
                        "Delete owned certificate versions",
                    )?;
                    checked(
                        fixture_cleanup
                            .service
                            .from("documents")
                            .delete()
                            .in_list("id", &id_refs)
                            .execute()
                            .await?,
                        "Delete owned certificate documents",
                    )?;
                }
                let owned = users_c.iter().map(|u| q(u)).collect::<Vec<_>>().join(",");
                fixture_cleanup
                    .sql(&format!(
                        "delete
                 from private.qualification_events
                 where user_id in ({owned});
                delete
                from private.qualification_states
                where user_id in ({owned});
                delete
                from private.qualification_evidence
                where user_id in ({owned});
                delete
                from private.qualification_requests
                where actor_id in ({owned});
                delete
                from public.lecturer_topics
                where user_id in ({owned});
                delete
                from public.topics
                where id = {}",
                        q(&topic_c)
                    ))
                    .await?;
                Ok(())
            });
        }

        checked(
            fixture
                .service
                .from("topics")
                .insert(json!({
                    "id": topic,
                    "label_de": format!("Beleg {}", fixture.suffix),
                    "label_en": format!("Evidence {}", fixture.suffix),
                    "kind": "topic",
                }))
                .execute()
                .await?,
            "Create qualification topic",
        )?;
        checked(
            teacher
                .client
                .from("lecturer_topics")
                .insert(json!({ "user_id": teacher.id, "topic_id": topic }))
                .execute()
                .await?,
            "Link lecturer topic",
        )?;

        let origin = match std::env::var("E2E_BASE_URL").ok().filter(|s| !s.is_empty()) {
            Some(raw) => {
                let parsed = url::Url::parse(&raw)
                    .map_err(|e| QaError::new(format!("Invalid E2E_BASE_URL: {e}")))?;
                parsed.origin().ascii_serialization()
            }
            None => fixture.recovery_endpoints.app_origin.clone(),
        };

        let upload = |who: &TestActor,
                      name: &str,
                      content: &[u8],
                      extra: Vec<(&str, &str)>| {
            let client = who.client.clone();
            let orig = origin.clone();
            let boundary = format!("----luminovia-{}", random_uuid().replace('-', ""));
            let client_id = random_uuid();
            let mut fields: Vec<(&str, &str)> = vec![
                ("scope", "personal"),
                ("kind", "certificate"),
                ("client_id", &client_id),
            ];
            fields.extend(extra);
            let body = multipart_body(&boundary, &fields, &[("file", name, "text/plain", content)]);
            async move {
                let mut headers = HeaderMap::new();
                headers.insert(
                    ORIGIN,
                    HeaderValue::from_str(&orig)
                        .map_err(|e| QaError::new(format!("Invalid Origin: {e}")))?,
                );
                headers.insert(
                    CONTENT_TYPE,
                    HeaderValue::from_str(&format!("multipart/form-data; boundary={boundary}"))
                        .map_err(|e| QaError::new(format!("Invalid Content-Type: {e}")))?,
                );
                let (status, _resp_headers, bytes) = client
                    .request_raw(Method::POST, "/functions/v1/files", headers, Some(body))
                    .await?;
                let json_body: Value = serde_json::from_slice(&bytes)?;
                Ok::<(u16, Value), QaError>((status, json_body))
            }
        };

        let download = |who: &TestActor, body: Value| {
            let client = who.client.clone();
            let orig = origin.clone();
            async move {
                let mut headers = HeaderMap::new();
                headers.insert(
                    ORIGIN,
                    HeaderValue::from_str(&orig)
                        .map_err(|e| QaError::new(format!("Invalid Origin: {e}")))?,
                );
                headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
                let payload = serde_json::to_vec(&body)?;
                client
                    .request_raw(Method::POST, "/functions/v1/files", headers, Some(payload))
                    .await
            }
        };

        let read = || {
            let client = teacher.client.clone();
            let tid = teacher.id.clone();
            let top = topic.clone();
            async move {
                checked(
                    client
                        .rpc(
                            "qualification_review",
                            json!({ "p_user_id": tid, "p_topic_id": top }),
                        )
                        .await?,
                    "read qualification_review",
                )
            }
        };

        let bind = |version: Option<&str>, expected: i64, request: &str| {
            let client = teacher.client.clone();
            let top = topic.clone();
            let ver = version.map(str::to_owned);
            let req_id = request.to_owned();
            async move {
                checked(
                    client
                        .rpc(
                            "save_qualification_evidence",
                            json!({
                                "p_topic_id": top,
                                "p_version_id": ver,
                                "p_expected_version": expected,
                                "p_request_id": req_id,
                            }),
                        )
                        .await?,
                    "save_qualification_evidence",
                )
            }
        };

        let mut checks: usize = 0;
        let mut pass = |name: &str| {
            checks += 1;
            println!("PASS {name}");
        };

        let bytes = "Fictional original certificate API V1.";
        let (orig_status, orig_body) =
            upload(&teacher, "Original.txt", bytes.as_bytes(), vec![]).await?;
        assert_eq!(orig_status, 200, "{orig_body}");
        let doc = orig_body["document"].clone();
        assert_eq!(doc["status"], "clean");
        let doc_id = doc["id"]
            .as_str()
            .ok_or_else(|| QaError::new("upload response missing document.id"))?;
        let orig_version_id = doc["current_version_id"]
            .as_str()
            .ok_or_else(|| QaError::new("upload response missing document.current_version_id"))?;

        let (next_status, next_body) = upload(
            &teacher,
            "Replacement.txt",
            b"Fictional replacement V2.",
            vec![("replace_id", doc_id)],
        )
        .await?;
        assert_eq!(next_status, 200, "{next_body}");

        let versions = checked(
            teacher
                .client
                .rpc(
                    "own_qualification_certificates",
                    json!({ "p_search": "Original", "p_limit": 1 }),
                )
                .await?,
            "own_qualification_certificates",
        )?;
        let ver_items = versions["items"]
            .as_array()
            .ok_or_else(|| QaError::new("own_qualification_certificates items array"))?;
        assert_eq!(ver_items.len(), 1);
        assert_eq!(ver_items[0]["version_id"], orig_version_id);
        assert_eq!(ver_items[0]["sha256"], sha256_hex(bytes.as_bytes()));

        let unlinked_review = checked(
            manager
                .client
                .rpc(
                    "qualification_review",
                    json!({ "p_user_id": teacher.id, "p_topic_id": topic }),
                )
                .await?,
            "unlinked qualification_review",
        )?;
        assert_eq!(unlinked_review["evidence"], Value::Null);
        assert_eq!(unlinked_review["verified"], false);

        fixture.password_only(&manager.client).await?;

        let manager_docs = checked(
            manager
                .client
                .from("documents")
                .select("id")
                .eq("id", doc_id)
                .execute()
                .await?,
            "manager direct documents read",
        )?;
        assert_eq!(
            manager_docs
                .as_array()
                .ok_or_else(|| QaError::new("documents array"))?
                .len(),
            0
        );

        let (dl_status, _, _) = download(
            &manager,
            json!({
                "action": "download",
                "id": doc_id,
                "version_id": orig_version_id,
            }),
        )
        .await?;
        assert_eq!(dl_status, 403);

        pass("Actual Auth/password-only authentication and real clean scanner versions; no blanket certificate document/history access");

        let request = random_uuid();
        let linked = bind(Some(orig_version_id), 0, &request).await?;
        assert_eq!(linked["verified"], false);
        assert_eq!(bind(Some(orig_version_id), 0, &request).await?, linked);

        let evidence_id = linked["evidence"]["id"]
            .as_str()
            .ok_or_else(|| QaError::new("linked evidence id missing"))?;
        let (ev_status, ev_headers, ev_bytes) = download(
            &manager,
            json!({
                "action": "qualification_evidence_download",
                "evidence_id": evidence_id,
            }),
        )
        .await?;
        assert_eq!(ev_status, 200);
        assert_eq!(String::from_utf8_lossy(&ev_bytes), bytes);
        let content_disposition = ev_headers
            .get("content-disposition")
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default();
        assert!(
            content_disposition.contains("Original"),
            "unexpected content-disposition: {content_disposition}"
        );
        let cache_control = ev_headers
            .get("cache-control")
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default();
        assert!(
            cache_control.contains("no-store"),
            "unexpected cache-control: {cache_control}"
        );

        let (peer_dl, _, _) = download(
            &peer,
            json!({
                "action": "qualification_evidence_download",
                "evidence_id": evidence_id,
            }),
        )
        .await?;
        assert_eq!(peer_dl, 403);

        let (guessed_dl, _, _) = download(
            &manager,
            json!({
                "action": "qualification_evidence_download",
                "evidence_id": random_uuid(),
            }),
        )
        .await?;
        assert_eq!(guessed_dl, 403);

        pass("Explicit topic binding returns exact original bytes after replacement; peer and guessed grants denied");

        let attest = json!({
            "p_user_id": teacher.id,
            "p_topic_id": topic,
            "p_verified": true,
            "p_valid_until": "2045-01-01T00:00:00Z",
            "p_evidence_id": evidence_id,
            "p_expected_version": 1,
            "p_request_id": random_uuid(),
        });
        assert_eq!(
            teacher
                .client
                .rpc("attest_qualification", attest.clone())
                .await?
                .error_code(),
            Some("42501")
        );
        let reviewed = checked(
            manager
                .client
                .rpc("attest_qualification", attest.clone())
                .await?,
            "attest_qualification",
        )?;
        assert_eq!(reviewed["verified"], true);
        assert_eq!(
            checked(
                manager
                    .client
                    .rpc("attest_qualification", attest.clone())
                    .await?,
                "idempotent attest_qualification retry",
            )?,
            reviewed
        );

        let mut history = checked(
            manager
                .client
                .rpc(
                    "qualification_history",
                    json!({
                        "p_user_id": teacher.id,
                        "p_topic_id": topic,
                        "p_limit": 1,
                    }),
                )
                .await?,
            "qualification_history page 1",
        )?;
        assert_eq!(history["items"][0]["basis"], "document_evidence");
        assert_eq!(history["has_more"], true);

        let withdrawn = bind(None, 2, &random_uuid()).await?;
        assert_eq!(withdrawn["verified"], true);
        assert_eq!(withdrawn["evidence"], Value::Null);
        let (withdrawn_dl, _, _) = download(
            &manager,
            json!({
                "action": "qualification_evidence_download",
                "evidence_id": evidence_id,
            }),
        )
        .await?;
        assert_eq!(withdrawn_dl, 403);

        let retry = checked(
            manager
                .client
                .rpc("attest_qualification", attest)
                .await?,
            "attest_qualification retry after withdrawal",
        )?;
        assert_eq!(
            retry["evidence"],
            Value::Null,
            "A committed retry must not disclose a withdrawn historic grant"
        );
        assert_eq!(retry["version"], 3);

        checked(
            manager
                .client
                .rpc(
                    "verify_lecturer_topic",
                    json!({
                        "p_user_id": teacher.id,
                        "p_topic_id": topic,
                        "p_verified": false,
                        "p_valid_until": Value::Null,
                    }),
                )
                .await?,
            "verify_lecturer_topic false",
        )?;

        history = checked(
            manager
                .client
                .rpc(
                    "qualification_history",
                    json!({
                        "p_user_id": teacher.id,
                        "p_topic_id": topic,
                    }),
                )
                .await?,
            "qualification_history full",
        )?;
        assert_eq!(history["items"][0]["basis"], "management_attestation");
        assert_eq!(read().await?["verified"], false);

        pass("Versioned evidence/manual decisions share one history; withdrawal and sanitized retry never auto-verify");

        // Count reservations for the actor who actually attempted each upload.
        let version_count = |who: &TestActor| {
            let svc = fixture.service.clone();
            let uid = who.id.clone();
            async move {
                head_exact_count(&svc, "document_versions", "id", "uploaded_by", &uid).await
            }
        };

        let peer_before = version_count(&peer).await?;
        let (foreign_status, _) = upload(
            &peer,
            "Forbidden.txt",
            b"Fictional forbidden upload",
            vec![("owner_id", &teacher.id)],
        )
        .await?;
        assert_eq!(foreign_status, 403);
        assert_eq!(version_count(&peer).await?, peer_before);

        let manager_before = version_count(&manager).await?;
        let (delegated_status, delegated_body) = upload(
            &manager,
            "Delegated.txt",
            b"Fictional authorised delegated certificate",
            vec![("owner_id", &teacher.id)],
        )
        .await?;
        assert_eq!(delegated_status, 200, "{delegated_body}");
        assert_eq!(delegated_body["document"]["status"], "clean");
        let delegated_doc_id = delegated_body["document"]["id"]
            .as_str()
            .ok_or_else(|| QaError::new("delegated upload missing document.id"))?;
        let document = checked(
            fixture
                .service
                .from("documents")
                .select("owner_id,uploaded_by")
                .eq("id", delegated_doc_id)
                .single()
                .execute()
                .await?,
            "read delegated document ownership",
        )?;
        assert_eq!(
            document,
            json!({ "owner_id": teacher.id, "uploaded_by": manager.id })
        );
        assert_eq!(version_count(&manager).await?, manager_before + 1);

        let versions_before_unsupported = version_count(&teacher).await?;
        let (unsupported_status, unsupported_body) = upload(
            &teacher,
            "unsupported.exe",
            b"Fictional unsupported executable.",
            vec![],
        )
        .await?;
        assert_eq!(unsupported_status, 415);
        assert_eq!(unsupported_body["error"], "unsupported_type");
        assert_eq!(version_count(&teacher).await?, versions_before_unsupported);

        pass("Only authorised management can upload delegated certificates; unsupported formats are rejected before reservation");

        let again = bind(Some(orig_version_id), 4, &random_uuid()).await?;
        let again_evidence_id = again["evidence"]["id"]
            .as_str()
            .ok_or_else(|| QaError::new("again evidence id missing"))?;
        fixture
            .sql(&format!(
                "begin;select 1 from public.profiles where id={} for update;delete from public.user_roles where user_id={};insert into public.user_roles values({},'lecturer');commit;",
                q(&manager.id),
                q(&manager.id),
                q(&manager.id),
            ))
            .await?;

        let (revoked_dl, _, _) = download(
            &manager,
            json!({
                "action": "qualification_evidence_download",
                "evidence_id": again_evidence_id,
            }),
        )
        .await?;
        assert_eq!(revoked_dl, 403);
        assert_eq!(
            manager
                .client
                .rpc(
                    "qualification_history",
                    json!({ "p_user_id": teacher.id, "p_topic_id": topic }),
                )
                .await?
                .error_code(),
            Some("42501")
        );
        assert_eq!(
            manager
                .client
                .rpc(
                    "verify_lecturer_topic",
                    json!({
                        "p_user_id": teacher.id,
                        "p_topic_id": topic,
                        "p_verified": true,
                        "p_valid_until": Value::Null,
                    }),
                )
                .await?
                .error_code(),
            Some("42501")
        );

        pass("Retained real Auth token loses review/history/download authority after current-role withdrawal");
        println!("{checks} actual qualification Auth/Storage/scanner API groups passed.");
        Ok(())
    })
    .await
    .expect("api_qualifications failed");
}
