//! Ported from `scripts/commercial-api-check.mjs`.
//! Real Auth/HTTP checks for executed contract PDFs, earnings, invoices, and payments.
//! Separate fictional identities verify actual API results and denied access.

use crate::qa::academy::{format_utc_millis, now_ms};
use crate::qa::api::{TestActor, checked, multipart_body, test_actor_headers, with_api_fixture};
use crate::qa::contracts::assert_lms_response;
use crate::qa::require_portal_test_mode;
use crate::qa::util::{QaError, accounting_test_pdf, random_uuid, sha256_hex};
use reqwest::Method;
use reqwest::header::{CONTENT_TYPE, HeaderValue};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

fn json_f64(value: &Value) -> f64 {
    value
        .as_f64()
        .or_else(|| value.as_str().and_then(|s| s.parse::<f64>().ok()))
        .unwrap_or_else(|| panic!("expected numeric JSON value, got {value}"))
}

fn parse_rfc3339_ms(raw: &str) -> Result<i64, QaError> {
    let dt = OffsetDateTime::parse(raw, &Rfc3339)
        .map_err(|err| QaError::new(format!("Invalid RFC3339 timestamp {raw:?}: {err}")))?;
    Ok((dt.unix_timestamp_nanos() / 1_000_000) as i64)
}

fn set_utc_hour_8(epoch_ms: i64) -> Result<i64, QaError> {
    let ts = jiff::Timestamp::from_millisecond(epoch_ms)
        .map_err(|err| QaError::new(format!("Invalid timestamp ms: {err}")))?;
    let dt = jiff::tz::TimeZone::UTC
        .to_datetime(ts)
        .date()
        .at(8, 0, 0, 0);
    let aligned = jiff::tz::TimeZone::UTC
        .to_timestamp(dt)
        .map_err(|err| QaError::new(format!("Failed to align UTC timestamp: {err}")))?;
    Ok(aligned.as_millisecond())
}

async fn checked_rpc(
    actor: &TestActor,
    name: &str,
    label: &str,
    args: Value,
) -> Result<Value, QaError> {
    let response = actor.client.rpc(name, args).await?;
    let status = response.status;
    let data = checked(response, label)?;
    assert_eq!(status, 200, "{label}");
    assert_lms_response(name, &data)?;
    Ok(data)
}

async fn upload_pdf(
    actor: &TestActor,
    origin: &str,
    bytes: &[u8],
    kind: &str,
    owner: Option<&str>,
    replace: Option<&str>,
) -> Result<Value, QaError> {
    let boundary = format!("----luminovia-commercial-{}", random_uuid());
    let client_id = random_uuid();
    let mut fields = vec![
        ("scope", "personal"),
        ("kind", kind),
        ("client_id", client_id.as_str()),
    ];
    if let Some(owner_id) = owner {
        fields.push(("owner_id", owner_id));
    }
    if let Some(replace_id) = replace {
        fields.push(("replace_id", replace_id));
    }
    let filename = format!("{kind}.pdf");
    let body = multipart_body(
        &boundary,
        &fields,
        &[("file", &filename, "application/pdf", bytes)],
    );
    let mut headers = test_actor_headers(actor, origin)?;
    let content_type = HeaderValue::from_str(&format!("multipart/form-data; boundary={boundary}"))
        .map_err(|err| QaError::new(format!("Invalid multipart Content-Type header: {err}")))?;
    headers.insert(CONTENT_TYPE, content_type);

    let (status, _resp_headers, resp_bytes) = actor
        .client
        .request_raw(Method::POST, "/functions/v1/files", headers, Some(body))
        .await?;
    let parsed: Value = serde_json::from_slice(&resp_bytes)?;
    assert_eq!(
        status,
        200,
        "Actual format-validated {kind} upload: {}",
        parsed["error"].as_str().unwrap_or("unexpected response")
    );
    assert_eq!(parsed["document"]["status"], "clean");
    Ok(parsed["document"].clone())
}

async fn download_pdf(
    actor: &TestActor,
    origin: &str,
    id: &str,
    version_id: &str,
) -> Result<(u16, Vec<u8>), QaError> {
    let mut headers = test_actor_headers(actor, origin)?;
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    let body = serde_json::to_vec(&json!({
        "action": "download",
        "id": id,
        "version_id": version_id,
    }))?;
    let (status, _resp_headers, bytes) = actor
        .client
        .request_raw(Method::POST, "/functions/v1/files", headers, Some(body))
        .await?;
    Ok((status, bytes))
}

async fn create_commercial_job(
    admin: &TestActor,
    suffix: &str,
    jobs: &Arc<Mutex<Vec<String>>>,
    day: i64,
    fee: f64,
    topics: &[&str],
) -> Result<String, QaError> {
    let start_ms = set_utc_hour_8(now_ms() + (90 + day) * 86_400_000)?;
    let starts_at = format_utc_millis(start_ms)?;
    let ends_at = format_utc_millis(start_ms + 3_600_000)?;
    let data = checked(
        admin
            .client
            .rpc(
                "create_job",
                json!({
                    "p_payload": {
                        "title": format!("Fictional tracked assignment {suffix} {day}"),
                        "customer_name": "Fictional billing customer",
                        "description": "Local QA only",
                        "delivery_type": "online",
                        "location": "Online",
                        "time_zone": "Europe/Berlin",
                        "status": "published",
                        "amount": fee,
                        "total_amount": fee,
                        "currency": "EUR",
                        "rate_unit": "fixed_total",
                        "terms": "Immutable accepted fee",
                        "requires_contract": true,
                        "sessions": [
                            {
                                "starts_at": starts_at,
                                "ends_at": ends_at,
                            }
                        ],
                        "topic_ids": topics,
                    }
                }),
            )
            .await?,
        "Create actual commercial job",
    )?;
    let job_id = data
        .as_str()
        .ok_or_else(|| QaError::new("create_job must return job UUID string"))?
        .to_owned();
    jobs.lock().expect("jobs mutex").push(job_id.clone());
    Ok(job_id)
}

#[tokio::test]
async fn api_commercial() {
    if !require_portal_test_mode("api_commercial") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let a = fixture.actor("lecturer", "lecturer").await?;
        let b = fixture.actor("other", "senior_lecturer").await?;
        let admin = fixture.actor("manager", "admin").await?;

        let jobs: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let cleanup_service = fixture.service.clone();
        let cleanup_users = [a.id.clone(), b.id.clone(), admin.id.clone()];
        let cleanup_jobs = Arc::clone(&jobs);

        fixture.defer(async move {
            let user_refs: Vec<&str> = cleanup_users.iter().map(String::as_str).collect();
            let job_list = {
                cleanup_jobs.lock().expect("jobs mutex").clone()
            };
            let job_refs: Vec<&str> = job_list.iter().map(String::as_str).collect();

            let invoices = checked(
                cleanup_service
                    .from("invoices")
                    .select("id")
                    .in_list("user_id", &user_refs)
                    .execute()
                    .await?,
                "Select only temporary invoices",
            )?;
            let invoice_ids: Vec<String> = invoices
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(|row| row["id"].as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            if !invoice_ids.is_empty() {
                let invoice_refs: Vec<&str> = invoice_ids.iter().map(String::as_str).collect();
                checked(
                    cleanup_service
                        .from("payment_records")
                        .delete()
                        .in_list("invoice_id", &invoice_refs)
                        .execute()
                        .await?,
                    "Clean temporary tracking payments",
                )?;
                checked(
                    cleanup_service
                        .from("invoice_items")
                        .delete()
                        .in_list("invoice_id", &invoice_refs)
                        .execute()
                        .await?,
                    "Clean temporary invoice items",
                )?;
                checked(
                    cleanup_service
                        .from("invoices")
                        .delete()
                        .in_list("id", &invoice_refs)
                        .execute()
                        .await?,
                    "Clean temporary invoices",
                )?;
            }

            let rooms = if !job_refs.is_empty() {
                checked(
                    cleanup_service
                        .from("chat_rooms")
                        .select("id")
                        .in_list("job_id", &job_refs)
                        .execute()
                        .await?,
                    "Select temporary course rooms",
                )?
                .as_array()
                .cloned()
                .unwrap_or_default()
            } else {
                Vec::new()
            };
            let room_ids: Vec<String> = rooms
                .iter()
                .filter_map(|r| r["id"].as_str().map(str::to_owned))
                .collect();
            for room_id in &room_ids {
                checked(
                    cleanup_service
                        .from("chat_members")
                        .delete()
                        .eq("room_id", room_id)
                        .execute()
                        .await?,
                    "Clean temporary course membership",
                )?;
            }
            if !room_ids.is_empty() {
                let room_refs: Vec<&str> = room_ids.iter().map(String::as_str).collect();
                checked(
                    cleanup_service
                        .from("chat_rooms")
                        .delete()
                        .in_list("id", &room_refs)
                        .execute()
                        .await?,
                    "Clean temporary course rooms",
                )?;
            }

            checked(
                cleanup_service
                    .from("notifications")
                    .delete()
                    .in_list("user_id", &user_refs)
                    .execute()
                    .await?,
                "Clean temporary notifications",
            )?;

            let claims = if !job_refs.is_empty() {
                checked(
                    cleanup_service
                        .from("job_claims")
                        .select("id")
                        .in_list("job_id", &job_refs)
                        .execute()
                        .await?,
                    "Select temporary accepted claims",
                )?
                .as_array()
                .cloned()
                .unwrap_or_default()
            } else {
                Vec::new()
            };
            let claim_ids: Vec<String> = claims
                .iter()
                .filter_map(|c| c["id"].as_str().map(str::to_owned))
                .collect();
            if !claim_ids.is_empty() {
                let claim_refs: Vec<&str> = claim_ids.iter().map(String::as_str).collect();
                checked(
                    cleanup_service
                        .from("claim_events")
                        .delete()
                        .in_list("claim_id", &claim_refs)
                        .execute()
                        .await?,
                    "Clean temporary claim events",
                )?;
                checked(
                    cleanup_service
                        .from("assignment_sessions")
                        .delete()
                        .in_list("claim_id", &claim_refs)
                        .execute()
                        .await?,
                    "Clean temporary calendar allocations",
                )?;
                checked(
                    cleanup_service
                        .from("job_claims")
                        .delete()
                        .in_list("id", &claim_refs)
                        .execute()
                        .await?,
                    "Clean temporary claims",
                )?;
            }

            let job_rows = if !job_refs.is_empty() {
                checked(
                    cleanup_service
                        .from("jobs")
                        .select("course_run_id")
                        .in_list("id", &job_refs)
                        .execute()
                        .await?,
                    "Select temporary course links",
                )?
                .as_array()
                .cloned()
                .unwrap_or_default()
            } else {
                Vec::new()
            };
            if !job_refs.is_empty() {
                checked(
                    cleanup_service
                        .from("jobs")
                        .delete()
                        .in_list("id", &job_refs)
                        .execute()
                        .await?,
                    "Clean temporary job offers",
                )?;
            }

            let run_ids: Vec<String> = job_rows
                .iter()
                .filter_map(|j| j["course_run_id"].as_str().map(str::to_owned))
                .collect();
            if !run_ids.is_empty() {
                let run_refs: Vec<&str> = run_ids.iter().map(String::as_str).collect();
                let runs = checked(
                    cleanup_service
                        .from("course_runs")
                        .select("id,template_id,organisation_id")
                        .in_list("id", &run_refs)
                        .execute()
                        .await?,
                    "Select temporary course records",
                )?;
                let run_arr = runs.as_array().cloned().unwrap_or_default();
                let template_ids: Vec<String> = run_arr
                    .iter()
                    .filter_map(|r| r["template_id"].as_str().map(str::to_owned))
                    .collect();
                let org_ids: Vec<String> = run_arr
                    .iter()
                    .filter_map(|r| r["organisation_id"].as_str().map(str::to_owned))
                    .collect();
                checked(
                    cleanup_service
                        .from("course_sessions")
                        .delete()
                        .in_list("course_run_id", &run_refs)
                        .execute()
                        .await?,
                    "Clean temporary course sessions",
                )?;
                checked(
                    cleanup_service
                        .from("course_runs")
                        .delete()
                        .in_list("id", &run_refs)
                        .execute()
                        .await?,
                    "Clean temporary runs",
                )?;
                if !template_ids.is_empty() {
                    let tpl_refs: Vec<&str> = template_ids.iter().map(String::as_str).collect();
                    checked(
                        cleanup_service
                            .from("course_templates")
                            .delete()
                            .in_list("id", &tpl_refs)
                            .execute()
                            .await?,
                        "Clean temporary templates",
                    )?;
                }
                if !org_ids.is_empty() {
                    let org_refs: Vec<&str> = org_ids.iter().map(String::as_str).collect();
                    checked(
                        cleanup_service
                            .from("organisations")
                            .delete()
                            .in_list("id", &org_refs)
                            .execute()
                            .await?,
                        "Clean temporary organisations",
                    )?;
                }
            }

            checked(
                cleanup_service
                    .from("contract_acceptances")
                    .delete()
                    .in_list("user_id", &user_refs)
                    .execute()
                    .await?,
                "Clean temporary receipt acknowledgements",
            )?;
            checked(
                cleanup_service
                    .from("contracts")
                    .delete()
                    .in_list("user_id", &user_refs)
                    .execute()
                    .await?,
                "Clean temporary executed metadata",
            )?;

            let docs = checked(
                cleanup_service
                    .from("documents")
                    .select("id")
                    .in_list("owner_id", &user_refs)
                    .execute()
                    .await?,
                "Select temporary private PDFs",
            )?;
            let doc_ids: Vec<String> = docs
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(|d| d["id"].as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            if !doc_ids.is_empty() {
                let doc_refs: Vec<&str> = doc_ids.iter().map(String::as_str).collect();
                let versions = checked(
                    cleanup_service
                        .from("document_versions")
                        .select("object_path")
                        .in_list("document_id", &doc_refs)
                        .execute()
                        .await?,
                    "Select temporary storage paths",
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
                if !path_refs.is_empty() {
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
                        .in_list("id", &doc_refs)
                        .execute()
                        .await?,
                    "Release temporary version pointers",
                )?;
                checked(
                    cleanup_service
                        .from("document_versions")
                        .delete()
                        .in_list("document_id", &doc_refs)
                        .execute()
                        .await?,
                    "Clean temporary file versions",
                )?;
                checked(
                    cleanup_service
                        .from("documents")
                        .delete()
                        .in_list("id", &doc_refs)
                        .execute()
                        .await?,
                    "Clean temporary file metadata",
                )?;
            }

            checked(
                cleanup_service
                    .from("audit_events")
                    .delete()
                    .in_list("actor_id", &user_refs)
                    .execute()
                    .await?,
                "Clean temporary audited actions",
            )?;
            Ok(())
        });

        let origin = fixture.recovery_endpoints.app_origin.clone();
        fixture.password_only(&admin.client).await?;
        checked_rpc(
            &admin,
            "contract_records",
            "Administrator reads contract records with current contracts.read permission",
            json!({ "p_all": true }),
        )
        .await?;

        // Lecturers see themselves; management can use the bounded names-only picker with password-only Auth.
        for who in [&a, &b] {
            let own_people = checked(
                who.client.rpc_empty("commercial_people").await?,
                "Password-only actor receives only own commercial person",
            )?;
            let ids: Vec<&str> = own_people
                .as_array()
                .expect("commercial_people array")
                .iter()
                .map(|person| person["id"].as_str().expect("person id"))
                .collect();
            assert_eq!(ids, vec![who.id.as_str()]);
        }
        let admin_people = checked(
            admin.client.rpc_empty("commercial_people").await?,
            "Password-only admin reads commercial_people",
        )?;
        assert!(
            admin_people
                .as_array()
                .expect("commercial_people array")
                .iter()
                .any(|person| person["id"].as_str() == Some(a.id.as_str())),
            "Password-only admin can use the bounded names-only picker"
        );

        // Use a canonical active taxonomy entry, then select expertise through the lecturer's actual REST grant.
        let topics = checked(
            a.client
                .from("topics")
                .select("id")
                .filter_null("archived_at")
                .limit(1)
                .execute()
                .await?,
            "Select actual active qualification topic",
        )?;
        let topic = topics[0]["id"]
            .as_str()
            .expect("active topic id")
            .to_owned();
        checked(
            a.client
                .from("lecturer_topics")
                .insert(json!({ "user_id": a.id, "topic_id": topic }))
                .execute()
                .await?,
            "Lecturer selects own unverified expertise",
        )?;
        let valid_until_1y = format_utc_millis(now_ms() + 365 * 86_400_000)?;
        let verification = json!({
            "p_user_id": a.id,
            "p_topic_id": topic,
            "p_verified": true,
            "p_valid_until": valid_until_1y,
        });
        assert_eq!(
            b.client
                .rpc("verify_lecturer_topic", verification.clone())
                .await?
                .error_code(),
            Some("42501"),
            "Senior lecturer cannot attest another lecturer"
        );

        let people = checked(
            admin.client.rpc_empty("commercial_people").await?,
            "Actual password-only authentication commercial actor directory",
        )?;
        let people_arr = people.as_array().expect("people array");
        assert!(
            [&a.id, &b.id, &admin.id]
                .iter()
                .all(|id| people_arr.iter().any(|person| person["id"].as_str() == Some(id.as_str())))
        );
        assert!(
            people_arr.iter().all(|person| {
                person
                    .as_object()
                    .expect("person object")
                    .keys()
                    .all(|key| matches!(key.as_str(), "id" | "display_name"))
            }),
            "Commercial picker reveals names and IDs only"
        );

        upload_pdf(
            &a,
            &origin,
            &accounting_test_pdf(Some("Fictional lecturer CV for profile evidence - QA only.")),
            "cv",
            Some(&a.id),
            None,
        )
        .await?;
        let original =
            accounting_test_pdf(Some("Fictional externally executed contract - QA only."));
        let contract_doc =
            upload_pdf(&a, &origin, &original, "contract", Some(&a.id), None).await?;
        let contract_doc_id = contract_doc["id"].as_str().expect("contract doc id");
        let contract_ver_id = contract_doc["current_version_id"]
            .as_str()
            .expect("contract version id");

        assert_eq!(
            download_pdf(&admin, &origin, contract_doc_id, contract_ver_id)
                .await?
                .0,
            403,
            "password-only authentication manager cannot download another lecturer's contract"
        );
        let (owner_status, owner_bytes) =
            download_pdf(&a, &origin, contract_doc_id, contract_ver_id).await?;
        assert_eq!(owner_status, 200);
        assert_eq!(owner_bytes, original);

        let candidates = checked(
            admin
                .client
                .rpc("contract_registration_candidates", json!({ "p_user_id": a.id }))
                .await?,
            "Read bounded contract candidates",
        )?;
        let candidates_arr = candidates.as_array().expect("candidates array");
        assert!(
            candidates_arr
                .iter()
                .any(|candidate| candidate["version_id"].as_str() == Some(contract_ver_id))
        );
        assert!(candidates_arr.iter().all(|candidate| {
            let mut keys: Vec<&str> = candidate
                .as_object()
                .expect("candidate object")
                .keys()
                .map(String::as_str)
                .collect();
            keys.sort();
            keys == ["file_name", "version_id"]
        }));

        let version = checked(
            a.client
                .from("document_versions")
                .select("*")
                .eq("id", contract_ver_id)
                .single()
                .execute()
                .await?,
            "Read format-validated contract version",
        )?;
        assert_eq!(
            version["scanner_version"],
            "Luminovia file format validation v1"
        );
        assert_eq!(version["sha256"], sha256_hex(&original));

        let effective = format_utc_millis(now_ms() - 86_400_000)?;
        let expires = format_utc_millis(now_ms() + 365 * 86_400_000)?;
        let contract_key = random_uuid();
        let args = json!({
            "p_user_id": a.id,
            "p_title": "Executed fictional master",
            "p_document_version_id": version["id"],
            "p_effective_from": effective,
            "p_expires_at": expires,
            "p_kind": "master",
            "p_parent_id": Value::Null,
            "p_client_id": contract_key,
        });
        let contract = checked(
            admin
                .client
                .rpc("register_executed_contract", args.clone())
                .await?,
            "Register actual uploaded executed agreement",
        )?;
        assert_eq!(
            checked(
                admin.client.rpc("register_executed_contract", args).await?,
                "Retry actual agreement registration"
            )?,
            contract
        );

        let receipt_key = random_uuid();
        let receipt = checked(
            a.client
                .rpc(
                    "acknowledge_contract",
                    json!({
                        "p_contract_id": contract,
                        "p_sha256": version["sha256"],
                        "p_client_id": receipt_key,
                    }),
                )
                .await?,
            "Receipt acknowledgement only",
        )?;
        assert_eq!(
            checked(
                a.client
                    .rpc(
                        "acknowledge_contract",
                        json!({
                            "p_contract_id": contract,
                            "p_sha256": version["sha256"],
                            "p_client_id": receipt_key,
                        }),
                    )
                    .await?,
                "Receipt retry"
            )?,
            receipt
        );
        assert!(
            b.client
                .rpc(
                    "acknowledge_contract",
                    json!({
                        "p_contract_id": contract,
                        "p_sha256": version["sha256"],
                        "p_client_id": random_uuid(),
                    }),
                )
                .await?
                .error
                .is_some()
        );
        assert_eq!(
            checked_rpc(&b, "contract_records", "Other senior personal contracts", json!({}))
                .await?,
            json!([])
        );
        assert_eq!(
            download_pdf(
                &b,
                &origin,
                contract_doc_id,
                version["id"].as_str().expect("version id")
            )
            .await?
            .0,
            403
        );

        // Contract expiry prevents new claims, and topic declarations and attestations remain advisory.
        // Accepted history retains its exact contract and fee after the agreement expires.
        let mut claims: Vec<String> = Vec::new();
        for (day, fee) in [(1_i64, 100.0_f64), (2_i64, 200.0_f64)] {
            let job_id =
                create_commercial_job(&admin, &fixture.suffix, &jobs, day, fee, &[&topic]).await?;
            let attempt = || {
                let client = a.client.clone();
                let job_id = job_id.clone();
                async move {
                    client
                        .rpc(
                            "claim_job",
                            json!({
                                "p_job_id": job_id,
                                "p_idempotency_key": random_uuid(),
                                "p_terms_version": 1,
                            }),
                        )
                        .await
                }
            };
            if day == 1 {
                let mut expiring = verification.clone();
                expiring["p_valid_until"] =
                    json!(format_utc_millis(now_ms() + 30 * 86_400_000)?);
                checked(
                    admin
                        .client
                        .rpc("verify_lecturer_topic", expiring)
                        .await?,
                    "Attest qualification that expires before assignment",
                )?;
                // The attestation's expiry is recorded but does not remove the lecturer's declared expertise.
            }
            checked(
                admin
                    .client
                    .rpc("verify_lecturer_topic", verification.clone())
                    .await?,
                "Attest qualification with actual current password-only authentication",
            )?;
            let own_expertise = checked(
                a.client
                    .from("lecturer_topics")
                    .select("verified,valid_until")
                    .eq("user_id", &a.id)
                    .eq("topic_id", &topic)
                    .single()
                    .execute()
                    .await?,
                "Read durable verified expertise",
            )?;
            assert_eq!(own_expertise["verified"], true);
            assert_eq!(
                parse_rfc3339_ms(
                    own_expertise["valid_until"]
                        .as_str()
                        .expect("own valid_until")
                )?,
                parse_rfc3339_ms(
                    verification["p_valid_until"]
                        .as_str()
                        .expect("expected valid_until")
                )?
            );

            if day == 2 {
                assert_eq!(
                    a.client
                        .rpc(
                            "set_contract_status",
                            json!({
                                "p_contract_id": contract,
                                "p_status": "active",
                            }),
                        )
                        .await?
                        .error_code(),
                    Some("42501"),
                    "Contract owner cannot override management status"
                );
                checked(
                    admin
                        .client
                        .rpc(
                            "set_contract_status",
                            json!({
                                "p_contract_id": contract,
                                "p_status": "expired",
                            }),
                        )
                        .await?,
                    "password-only authentication manager expires actual executed contract",
                )?;
                assert_eq!(
                    checked(
                        attempt().await?,
                        "New claims fail after current contract is expired",
                    )?["status"],
                    "prerequisite_missing"
                );
                let previous = checked(
                    a.client
                        .from("job_claims")
                        .select("contract_id,total_amount")
                        .eq("id", &claims[0])
                        .single()
                        .execute()
                        .await?,
                    "Prior accepted agreement remains linked after contract expiry",
                )?;
                assert_eq!(previous["contract_id"], contract);
                assert_eq!(json_f64(&previous["total_amount"]), 100.0);
                checked(
                    admin
                        .client
                        .rpc(
                            "set_contract_status",
                            json!({
                                "p_contract_id": contract,
                                "p_status": "active",
                            }),
                        )
                        .await?,
                    "password-only authentication manager reactivates still-date-valid executed agreement",
                )?;
                checked(
                    a.client
                        .from("lecturer_topics")
                        .delete()
                        .eq("user_id", &a.id)
                        .eq("topic_id", &topic)
                        .execute()
                        .await?,
                    "Remove declared expertise before claiming with the covering contract",
                )?;
            }

            let result = checked(
                attempt().await?,
                "Confirm claim with the current covering contract",
            )?;
            assert_eq!(result["status"], "confirmed");
            claims.push(
                result["claim_id"]
                    .as_str()
                    .expect("claim_id string")
                    .to_owned(),
            );

            if day == 1 {
                let mut revoke = verification.clone();
                revoke["p_verified"] = json!(false);
                checked(
                    admin.client.rpc("verify_lecturer_topic", revoke).await?,
                    "Manager clears optional attestation without removing declared expertise",
                )?;
                let revoked = checked(
                    a.client
                        .from("lecturer_topics")
                        .select("verified,valid_until")
                        .eq("user_id", &a.id)
                        .eq("topic_id", &topic)
                        .single()
                        .execute()
                        .await?,
                    "Read durable qualification revocation",
                )?;
                assert_eq!(revoked["verified"], false);
                assert_eq!(revoked["valid_until"], Value::Null);
            }
        }

        // Use an independent accepted block with one elapsed session and one
        // upcoming final session, without changing the claims exercised above.
        let completed_job = random_uuid();
        let completed_claim = random_uuid();
        let final_session = random_uuid();
        let final_allocation = random_uuid();
        let base_now = now_ms();
        let completed_start = format_utc_millis(base_now - 2 * 86_400_000)?;
        let completed_end = format_utc_millis(base_now - 86_400_000)?;
        let final_start = format_utc_millis(base_now + 86_400_000)?;
        let final_end = format_utc_millis(base_now + 25 * 3_600_000)?;

        checked(
            fixture
                .service
                .from("jobs")
                .insert(json!({
                    "id": completed_job,
                    "title": format!("Fictional completed invoice block {}", fixture.suffix),
                    "customer_name": "Fictional billing customer",
                    "delivery_type": "online",
                    "status": "filled",
                    "amount": 300,
                    "total_amount": 300,
                    "currency": "EUR",
                    "rate_unit": "fixed_total",
                    "terms": "Immutable completed invoice fixture terms",
                    "created_by": admin.id,
                }))
                .execute()
                .await?,
            "Seed a fictional completed invoice job",
        )?;
        jobs.lock().expect("jobs mutex").push(completed_job.clone());
        checked(
            fixture
                .service
                .from("job_sessions")
                .insert(json!([
                    {
                        "id": random_uuid(),
                        "job_id": completed_job,
                        "starts_at": completed_start,
                        "ends_at": completed_end,
                    },
                    {
                        "id": final_session,
                        "job_id": completed_job,
                        "starts_at": final_start,
                        "ends_at": final_end,
                    }
                ]))
                .execute()
                .await?,
            "Seed its elapsed and future scheduled sessions",
        )?;
        checked(
            fixture
                .service
                .from("job_claims")
                .insert(json!({
                    "id": completed_claim,
                    "job_id": completed_job,
                    "lecturer_id": a.id,
                    "idempotency_key": random_uuid(),
                    "status": "confirmed",
                    "amount": 300,
                    "currency": "EUR",
                    "rate_unit": "fixed_total",
                    "total_amount": 300,
                    "terms": "Immutable completed invoice fixture terms",
                    "terms_version": 1,
                }))
                .execute()
                .await?,
            "Seed the matching accepted claim snapshot",
        )?;
        checked(
            fixture
                .service
                .from("assignment_sessions")
                .insert(json!([
                    {
                        "id": random_uuid(),
                        "claim_id": completed_claim,
                        "lecturer_id": a.id,
                        "starts_at": completed_start,
                        "ends_at": completed_end,
                    },
                    {
                        "id": final_allocation,
                        "claim_id": completed_claim,
                        "lecturer_id": a.id,
                        "starts_at": final_start,
                        "ends_at": final_end,
                    }
                ]))
                .execute()
                .await?,
            "Seed both exact assigned sessions",
        )?;

        let invoice_bytes =
            accounting_test_pdf(Some("Fictional compensation statement - no tax calculation."));
        let invoice_doc = upload_pdf(&a, &origin, &invoice_bytes, "invoice", None, None).await?;
        let invoice_doc_id = invoice_doc["id"].as_str().expect("invoice doc id");
        let invoice_version = invoice_doc["current_version_id"]
            .as_str()
            .expect("invoice version id");
        let issue_time = now_ms();
        let issued = format_utc_millis(issue_time)?[..10].to_owned();
        let due = format_utc_millis(issue_time + 30 * 86_400_000)?[..10].to_owned();
        let invoice_key = random_uuid();
        let invoice_args = json!({
            "p_number": format!("QA-{}", fixture.suffix),
            "p_claim_ids": [completed_claim],
            "p_document_version_id": invoice_version,
            "p_issued_on": issued,
            "p_due_on": Value::Null,
            "p_client_id": invoice_key,
        });

        let mut early_args = invoice_args.clone();
        early_args["p_number"] = json!(format!("QA-EARLY-{}", fixture.suffix));
        early_args["p_claim_ids"] = json!(claims);
        early_args["p_client_id"] = json!(random_uuid());
        let before_final_session = a.client.rpc("submit_invoice", early_args).await?;
        assert_eq!(before_final_session.status, 400);
        assert_eq!(before_final_session.error_code(), Some("22023"));
        assert!(
            before_final_session
                .error
                .as_ref()
                .is_some_and(|e| e.message.contains("invoice_not_ready"))
        );

        let before_accepted_block_ends =
            a.client.rpc("submit_invoice", invoice_args.clone()).await?;
        assert_eq!(before_accepted_block_ends.status, 400);
        assert_eq!(before_accepted_block_ends.error_code(), Some("22023"));
        assert!(
            before_accepted_block_ends
                .error
                .as_ref()
                .is_some_and(|e| e.message.contains("invoice_not_ready"))
        );

        // Move only the final fixture session to a distinct elapsed interval.
        let elapsed_now = now_ms();
        let completed_final_session = json!({
            "starts_at": format_utc_millis(elapsed_now - 12 * 3_600_000)?,
            "ends_at": format_utc_millis(elapsed_now - 11 * 3_600_000)?,
        });
        checked(
            fixture
                .service
                .from("job_sessions")
                .update(completed_final_session.clone())
                .eq("id", &final_session)
                .execute()
                .await?,
            "Move only the exact fictional final scheduled session into the past",
        )?;
        checked(
            fixture
                .service
                .from("assignment_sessions")
                .update(completed_final_session)
                .eq("id", &final_allocation)
                .execute()
                .await?,
            "Move only the matching immutable fixture allocation into the past",
        )?;

        let submission = a.client.rpc("submit_invoice", invoice_args.clone()).await?;
        assert_eq!(submission.status, 200);
        assert!(submission.error.is_none());
        let invoice = submission.data.expect("submit_invoice data");
        assert_lms_response("submit_invoice", &invoice)?;

        let mut retry_args = invoice_args.clone();
        retry_args["p_due_on"] = json!(due);
        assert_eq!(
            checked(
                a.client.rpc("submit_invoice", retry_args).await?,
                "Retry invoice submission"
            )?,
            invoice
        );

        let mut dup_args = invoice_args;
        dup_args["p_client_id"] = json!(random_uuid());
        let duplicate = a.client.rpc("submit_invoice", dup_args).await?;
        assert_eq!(duplicate.status, 409);
        assert_eq!(duplicate.error_code(), Some("23505"));

        let mut record = checked_rpc(&a, "invoice_records", "Read own invoice", json!({}))
            .await?[0]
            .clone();
        assert_eq!(json_f64(&record["total_amount"]), 300.0);
        assert_eq!(record["currency"], "EUR");
        assert_eq!(record["due_on"], due);
        assert_eq!(
            checked_rpc(
                &b,
                "invoice_records",
                "Other senior private invoices",
                json!({})
            )
            .await?,
            json!([])
        );
        assert!(
            b.client
                .rpc("finance_earnings", json!({ "p_all": true }))
                .await?
                .error
                .is_some()
        );
        assert_eq!(
            download_pdf(&b, &origin, invoice_doc_id, invoice_version)
                .await?
                .0,
            403
        );

        checked(
            admin
                .client
                .rpc(
                    "review_invoice",
                    json!({
                        "p_invoice_id": invoice,
                        "p_status": "approved",
                        "p_note": "Fictional local QA review",
                    }),
                )
                .await?,
            "Approve with real password-only authentication",
        )?;

        let paid_at = format_utc_millis(now_ms() - 1000)?;
        let payment_key = random_uuid();
        let payment_args = json!({
            "p_invoice_id": invoice,
            "p_amount": 100,
            "p_paid_at": paid_at,
            "p_reference": "Fictional payment tracking reference",
            "p_client_id": payment_key,
        });
        let first_payment = checked_rpc(
            &admin,
            "record_invoice_payment",
            "Record partial tracking payment",
            payment_args.clone(),
        )
        .await?;
        assert_eq!(
            checked_rpc(
                &admin,
                "record_invoice_payment",
                "Retry tracking payment",
                payment_args.clone(),
            )
            .await?,
            first_payment
        );

        let mut overpaid_args = payment_args.clone();
        overpaid_args["p_amount"] = json!(201);
        overpaid_args["p_client_id"] = json!(random_uuid());
        let overpaid = admin
            .client
            .rpc("record_invoice_payment", overpaid_args)
            .await?;
        assert_eq!(overpaid.status, 400);
        assert_eq!(overpaid.error_code(), Some("22023"));

        let mut final_payment_args = payment_args;
        final_payment_args["p_amount"] = json!(200);
        final_payment_args["p_client_id"] = json!(random_uuid());
        checked_rpc(
            &admin,
            "record_invoice_payment",
            "Record final tracking payment",
            final_payment_args,
        )
        .await?;

        record = checked_rpc(&a, "invoice_records", "Read paid invoice", json!({}))
            .await?[0]
            .clone();
        assert_eq!(record["status"], "paid");
        assert_eq!(json_f64(&record["paid_amount"]), 300.0);

        let statement = checked(
            a.client.rpc_empty("finance_earnings").await?,
            "Own statement stages after a session-complete invoice",
        )?;
        let statement_arr = statement.as_array().expect("finance_earnings array");
        let completed_row = statement_arr
            .iter()
            .find(|row| row["claim_id"].as_str() == Some(completed_claim.as_str()))
            .expect("completed claim row in finance_earnings");
        assert_eq!(completed_row["stage"], "paid");
        assert!(
            statement_arr
                .iter()
                .filter(|row| {
                    row["claim_id"]
                        .as_str()
                        .is_some_and(|cid| claims.iter().any(|c| c == cid))
                })
                .all(|row| row["stage"] == "expected")
        );

        let correction = admin
            .client
            .rpc(
                "void_invoice_payment",
                json!({
                    "p_payment_id": first_payment,
                    "p_reason": "Corrected fictional tracking entry",
                }),
            )
            .await?;
        assert_eq!(correction.status, 204);
        assert!(correction.error.is_none());
        assert_eq!(correction.data, Some(Value::Null));

        record = checked_rpc(&a, "invoice_records", "Read corrected invoice", json!({}))
            .await?[0]
            .clone();
        assert_eq!(record["status"], "approved");
        assert_eq!(json_f64(&record["paid_amount"]), 200.0);

        let payments = checked_rpc(
            &a,
            "invoice_payments",
            "Audited payment history",
            json!({ "p_invoice_id": invoice }),
        )
        .await?;
        assert_eq!(
            payments
                .as_array()
                .expect("invoice_payments array")
                .iter()
                .filter(|p| !p["voided_at"].is_null())
                .count(),
            1
        );

        let private_payments = b
            .client
            .rpc("invoice_payments", json!({ "p_invoice_id": invoice }))
            .await?;
        assert_eq!(private_payments.status, 403);
        assert_eq!(private_payments.error_code(), Some("42501"));

        let replacement = accounting_test_pdf(Some(
            "Future replacement must not modify accepted contract evidence.",
        ));
        upload_pdf(
            &a,
            &origin,
            &replacement,
            "contract",
            Some(&a.id),
            Some(contract_doc_id),
        )
        .await?;
        let (old_status, old_bytes) =
            download_pdf(&a, &origin, contract_doc_id, version["id"].as_str().expect("vid"))
                .await?;
        assert_eq!(old_status, 200);
        assert_eq!(old_bytes, original);
        assert_eq!(
            checked_rpc(
                &a,
                "contract_records",
                "Exact original contract version",
                json!({})
            )
            .await?[0]["document_version_id"],
            version["id"]
        );
        assert!(
            a.client
                .rpc(
                    "rename_document",
                    json!({
                        "p_id": contract_doc_id,
                        "p_name": "Hide contract.pdf",
                        "p_delete": true,
                    }),
                )
                .await?
                .error
                .is_some(),
            "Linked executed evidence cannot be hidden by ordinary file deletion"
        );

        println!(
            "PASS: actual Auth, real password-only authentication, Storage/file format-validated PDF versions: externally executed contract registration, exact-hash receipt-not-signature, names-only commercial directory/password-only authentication isolation, optional qualification provenance, covering-agreement claims with advisory profile evidence, original-fee invoice derivation/idempotency/privacy, password-only authentication partial/full payment+audited correction and immutable old-version download after replacement."
        );
        Ok(())
    })
    .await
    .expect("api_commercial failed");
}
