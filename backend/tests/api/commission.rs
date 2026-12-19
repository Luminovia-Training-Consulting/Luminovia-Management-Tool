//! Ported from `scripts/commission-api-check.mjs`.
//! Real Auth/HTTP checks for tenant permissions and separate gross, platform, and net shares.

use reqwest::Method;
use reqwest::header::{CONTENT_TYPE, HeaderMap, HeaderValue};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use tokio::task::JoinSet;

use crate::qa;
use crate::qa::academy::{format_utc_millis, now_ms};
use crate::qa::api::{
    ApiFixture, ApiResponse, TestActor, checked, multipart_body, test_actor_headers,
    with_api_fixture,
};
use crate::qa::db::q;
use crate::qa::util::{accounting_test_pdf, load_env_file, random_uuid, test_workspace_root};

fn resolve_origin(fixture: &ApiFixture) -> String {
    let from_env = std::env::var("PORTAL_APP_ORIGIN")
        .ok()
        .or_else(|| std::env::var("E2E_BASE_URL").ok())
        .filter(|s| !s.trim().is_empty());
    let raw = from_env.or_else(|| {
        let env_path = test_workspace_root().join(".env.test.local");
        load_env_file(&env_path).ok().and_then(|map| {
            map.get("PORTAL_APP_ORIGIN")
                .or_else(|| map.get("E2E_BASE_URL"))
                .cloned()
                .filter(|s| !s.trim().is_empty())
        })
    });
    if let Some(candidate) = raw
        && let Ok(parsed) = reqwest::Url::parse(&candidate)
    {
        return parsed.origin().ascii_serialization();
    }
    fixture.recovery_endpoints.app_origin.clone()
}

fn json_f64(val: &Value, label: &str) -> f64 {
    match val {
        Value::Number(n) => n
            .as_f64()
            .unwrap_or_else(|| panic!("{label}: non-finite number {val}")),
        Value::String(s) => s
            .parse::<f64>()
            .unwrap_or_else(|err| panic!("{label}: invalid numeric string {s:?}: {err}")),
        other => panic!("{label}: expected numeric value, got {other}"),
    }
}

fn assert_approx_eq(actual: f64, expected: f64, label: &str) {
    assert!(
        (actual - expected).abs() < 1e-9,
        "{label}: expected {expected}, got {actual}"
    );
}

fn has_restricted_finance_keys(value: &Value) -> bool {
    value.as_object().is_some_and(|obj| {
        obj.keys()
            .any(|k| k.contains("gross") || k.contains("platform") || k.contains("commission"))
    })
}

async fn seed_takeover_prerequisites(
    fixture: &ApiFixture,
    actor: &TestActor,
) -> Result<(), qa::QaError> {
    fixture.seed_clean_cv(&actor.id).await?;
    fixture.seed_active_contract(&actor.id).await?;
    Ok(())
}

fn commission_payload(
    suffix: &str,
    day: i64,
    gross: f64,
    currency: &str,
    base_ms: i64,
) -> Result<Value, qa::QaError> {
    let start_ms = base_ms + (95 + day) * 86_400_000;
    let end_ms = start_ms + 3_600_000;
    Ok(json!({
        "title": format!("Fictional commissioned course {suffix} {day}"),
        "description": "Auth API test",
        "delivery_type": "online",
        "location": "",
        "time_zone": "Europe/Berlin",
        "gross_amount": gross,
        "gross_total_amount": gross,
        "currency": currency,
        "rate_unit": "fixed_total",
        "sessions": [
            {
                "starts_at": format_utc_millis(start_ms)?,
                "ends_at": format_utc_millis(end_ms)?,
            }
        ],
        "topic_ids": [],
    }))
}

/// Sends real fixture bytes through the authenticated `/functions/v1/files` endpoint.
#[allow(clippy::too_many_arguments)]
async fn upload(
    actor: &TestActor,
    origin: &str,
    bytes: &[u8],
    kind: &str,
    owner: Option<&str>,
    replace: Option<&str>,
    expected_status: u16,
) -> Result<Option<Value>, qa::QaError> {
    let boundary = format!("----qa-commission-{}", random_uuid());
    let client_id = random_uuid();
    let filename = format!("{kind}.pdf");
    let mut fields = vec![
        ("scope", "personal"),
        ("kind", kind),
        ("client_id", client_id.as_str()),
    ];
    if let Some(o) = owner {
        fields.push(("owner_id", o));
    }
    if let Some(r) = replace {
        fields.push(("replace_id", r));
    }
    let body_bytes = multipart_body(
        &boundary,
        &fields,
        &[("file", &filename, "application/pdf", bytes)],
    );
    let mut headers: HeaderMap = test_actor_headers(actor, origin)?;
    let ct = format!("multipart/form-data; boundary={boundary}");
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_str(&ct).map_err(|e| qa::QaError::new(format!("Invalid header: {e}")))?,
    );
    let (status, _resp_headers, resp_bytes) = actor
        .client
        .request_raw(
            Method::POST,
            "/functions/v1/files",
            headers,
            Some(body_bytes),
        )
        .await?;
    let body: Value = serde_json::from_slice(&resp_bytes)?;
    assert_eq!(
        status,
        expected_status,
        "Actual format-validated {kind} upload: {}",
        body.get("error")
            .and_then(Value::as_str)
            .unwrap_or("unexpected response")
    );
    if expected_status != 200 {
        return Ok(None);
    }
    assert_eq!(body["document"]["status"], "clean");
    Ok(Some(body["document"].clone()))
}

/// Private helper mirroring `client.auth.updateUser({ data })` via `PUT /auth/v1/user`.
async fn update_user_metadata(actor: &TestActor, data: Value) -> Result<Value, qa::QaError> {
    checked(
        actor
            .client
            .request_json(
                Method::PUT,
                "/auth/v1/user",
                None,
                None,
                Some(json!({ "data": data })),
            )
            .await?,
        "Forge editable metadata",
    )
}

async fn claim_offer(
    actor: &TestActor,
    job_id: &str,
    terms_version: i64,
) -> Result<ApiResponse<Value>, qa::QaError> {
    actor
        .client
        .rpc(
            "claim_job",
            json!({
                "p_job_id": job_id,
                "p_idempotency_key": random_uuid(),
                "p_terms_version": terms_version,
            }),
        )
        .await
}

fn find_by<'a>(rows: &'a Value, key: &str, expected: &str, label: &str) -> &'a Value {
    rows.as_array()
        .unwrap_or_else(|| panic!("{label}: expected array, got {rows}"))
        .iter()
        .find(|row| row.get(key).and_then(Value::as_str) == Some(expected))
        .unwrap_or_else(|| panic!("{label}: missing entry with {key}={expected} in {rows}"))
}

#[tokio::test]
async fn api_commission() {
    if !qa::require_portal_test_mode("api_commission") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let origin = resolve_origin(&fixture);
        let admin = fixture.actor("admin", "admin").await?;
        let peer_admin = fixture.actor("peer-admin", "admin").await?;
        let management = fixture.actor("management", "management").await?;
        let client = fixture.actor("clientA", "client").await?;
        let other = fixture.actor("clientB", "client").await?;
        let participant = fixture.actor("participant", "participant").await?;
        let lecturer = fixture.actor("lecturer", "lecturer").await?;
        let senior = fixture.actor("senior", "senior_lecturer").await?;

        let users: Vec<String> = vec![
            admin.id.clone(),
            peer_admin.id.clone(),
            management.id.clone(),
            client.id.clone(),
            other.id.clone(),
            participant.id.clone(),
            lecturer.id.clone(),
            senior.id.clone(),
        ];
        let jobs_log: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let orgs_log: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));

        // Seed contract/CV fixtures before registering the claims cleanup so LIFO
        // teardown deletes referencing job_claims before contracts.
        tokio::try_join!(
            seed_takeover_prerequisites(&fixture, &lecturer),
            seed_takeover_prerequisites(&fixture, &senior),
            seed_takeover_prerequisites(&fixture, &peer_admin),
        )?;

        {
            let cleanup_fixture = Arc::clone(&fixture);
            let cleanup_users = users.clone();
            let cleanup_jobs = Arc::clone(&jobs_log);
            let cleanup_orgs = Arc::clone(&orgs_log);
            fixture.defer(async move {
                let jobs = { cleanup_jobs.lock().expect("jobs mutex").clone() };
                let orgs = { cleanup_orgs.lock().expect("orgs mutex").clone() };
                let ids_sql = cleanup_users
                    .iter()
                    .map(|id| {
                        assert!(
                            luminovia_backend::identifiers::is_uuid_lower(id),
                            "expected lowercase UUID, got {id}"
                        );
                        q(id)
                    })
                    .collect::<Vec<_>>()
                    .join(",");
                cleanup_fixture
                    .sql(&format!(
                        "begin;\
                         delete from private.claim_revenue_ledger where lecturer_id in ({ids_sql});\
                         delete from private.job_commission_offers where job_id in(select job_id from private.client_course_requests where requested_by in ({ids_sql}));\
                         delete from private.client_course_requests where requested_by in ({ids_sql});\
                         commit;"
                    ))
                    .await?;

                let user_refs: Vec<&str> = cleanup_users.iter().map(String::as_str).collect();
                let service = &cleanup_fixture.service;

                let invoices = checked(
                    service
                        .from("invoices")
                        .select("id")
                        .in_list("user_id", &user_refs)
                        .execute()
                        .await?,
                    "Select scoped net invoices",
                )?;
                let invoice_ids: Vec<String> = invoices
                    .as_array()
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|v| v.get("id").and_then(Value::as_str).map(str::to_owned))
                            .collect()
                    })
                    .unwrap_or_default();
                if !invoice_ids.is_empty() {
                    let refs: Vec<&str> = invoice_ids.iter().map(String::as_str).collect();
                    checked(
                        service
                            .from("payment_records")
                            .delete()
                            .in_list("invoice_id", &refs)
                            .execute()
                            .await?,
                        "Clean scoped payments",
                    )?;
                    checked(
                        service
                            .from("invoice_items")
                            .delete()
                            .in_list("invoice_id", &refs)
                            .execute()
                            .await?,
                        "Clean scoped invoice items",
                    )?;
                    checked(
                        service
                            .from("invoices")
                            .delete()
                            .in_list("id", &refs)
                            .execute()
                            .await?,
                        "Clean scoped invoices",
                    )?;
                }

                if !jobs.is_empty() {
                    let job_refs: Vec<&str> = jobs.iter().map(String::as_str).collect();
                    let rooms = checked(
                        service
                            .from("chat_rooms")
                            .select("id")
                            .in_list("job_id", &job_refs)
                            .execute()
                            .await?,
                        "Select scoped course rooms",
                    )?;
                    let room_ids: Vec<String> = rooms
                        .as_array()
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|v| {
                                    v.get("id").and_then(Value::as_str).map(str::to_owned)
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    if !room_ids.is_empty() {
                        let refs: Vec<&str> = room_ids.iter().map(String::as_str).collect();
                        checked(
                            service
                                .from("chat_members")
                                .delete()
                                .in_list("room_id", &refs)
                                .execute()
                                .await?,
                            "Clean scoped members",
                        )?;
                        checked(
                            service
                                .from("chat_rooms")
                                .delete()
                                .in_list("id", &refs)
                                .execute()
                                .await?,
                            "Clean scoped rooms",
                        )?;
                    }

                    let claims = checked(
                        service
                            .from("job_claims")
                            .select("id")
                            .in_list("job_id", &job_refs)
                            .execute()
                            .await?,
                        "Select scoped claims",
                    )?;
                    let claim_ids: Vec<String> = claims
                        .as_array()
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|v| {
                                    v.get("id").and_then(Value::as_str).map(str::to_owned)
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    if !claim_ids.is_empty() {
                        let refs: Vec<&str> = claim_ids.iter().map(String::as_str).collect();
                        checked(
                            service
                                .from("claim_events")
                                .delete()
                                .in_list("claim_id", &refs)
                                .execute()
                                .await?,
                            "Clean scoped claim events",
                        )?;
                        checked(
                            service
                                .from("assignment_sessions")
                                .delete()
                                .in_list("claim_id", &refs)
                                .execute()
                                .await?,
                            "Clean scoped allocation",
                        )?;
                        checked(
                            service
                                .from("notifications")
                                .delete()
                                .in_list("resource_id", &refs)
                                .execute()
                                .await?,
                            "Clean scoped notifications",
                        )?;
                        checked(
                            service
                                .from("job_claims")
                                .delete()
                                .in_list("id", &refs)
                                .execute()
                                .await?,
                            "Clean scoped claims",
                        )?;
                    }

                    let job_rows = checked(
                        service
                            .from("jobs")
                            .select("course_run_id")
                            .in_list("id", &job_refs)
                            .execute()
                            .await?,
                        "Select scoped runs",
                    )?;
                    checked(
                        service
                            .from("jobs")
                            .delete()
                            .in_list("id", &job_refs)
                            .execute()
                            .await?,
                        "Clean scoped offers",
                    )?;

                    let run_ids: Vec<String> = job_rows
                        .as_array()
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|v| {
                                    v.get("course_run_id")
                                        .and_then(Value::as_str)
                                        .map(str::to_owned)
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    if !run_ids.is_empty() {
                        let run_refs: Vec<&str> = run_ids.iter().map(String::as_str).collect();
                        let runs = checked(
                            service
                                .from("course_runs")
                                .select("id,template_id")
                                .in_list("id", &run_refs)
                                .execute()
                                .await?,
                            "Read scoped templates",
                        )?;
                        checked(
                            service
                                .from("course_sessions")
                                .delete()
                                .in_list("course_run_id", &run_refs)
                                .execute()
                                .await?,
                            "Clean scoped sessions",
                        )?;
                        checked(
                            service
                                .from("course_runs")
                                .delete()
                                .in_list("id", &run_refs)
                                .execute()
                                .await?,
                            "Clean scoped runs",
                        )?;
                        let template_ids: Vec<String> = runs
                            .as_array()
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|v| {
                                        v.get("template_id")
                                            .and_then(Value::as_str)
                                            .map(str::to_owned)
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        if !template_ids.is_empty() {
                            let tmpl_refs: Vec<&str> =
                                template_ids.iter().map(String::as_str).collect();
                            checked(
                                service
                                    .from("course_template_topics")
                                    .delete()
                                    .in_list("template_id", &tmpl_refs)
                                    .execute()
                                    .await?,
                                "Clean scoped template topics",
                            )?;
                            checked(
                                service
                                    .from("course_templates")
                                    .delete()
                                    .in_list("id", &tmpl_refs)
                                    .execute()
                                    .await?,
                                "Clean scoped templates",
                            )?;
                        }
                    }
                }

                checked(
                    service
                        .from("contracts")
                        .delete()
                        .in_list("user_id", &user_refs)
                        .execute()
                        .await?,
                    "Clean scoped lecturer agreements",
                )?;

                let docs = checked(
                    service
                        .from("documents")
                        .select("id")
                        .in_list("owner_id", &user_refs)
                        .execute()
                        .await?,
                    "Read scoped PDFs",
                )?;
                let doc_ids: Vec<String> = docs
                    .as_array()
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|v| v.get("id").and_then(Value::as_str).map(str::to_owned))
                            .collect()
                    })
                    .unwrap_or_default();
                if !doc_ids.is_empty() {
                    let doc_refs: Vec<&str> = doc_ids.iter().map(String::as_str).collect();
                    let versions = checked(
                        service
                            .from("document_versions")
                            .select("object_path")
                            .in_list("document_id", &doc_refs)
                            .execute()
                            .await?,
                        "Read scoped objects",
                    )?;
                    let paths: Vec<String> = versions
                        .as_array()
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|v| {
                                    v.get("object_path")
                                        .and_then(Value::as_str)
                                        .map(str::to_owned)
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    if !paths.is_empty() {
                        let path_refs: Vec<&str> = paths.iter().map(String::as_str).collect();
                        checked(
                            service.storage_remove("portal-clean", &path_refs).await?,
                            "Clean scoped binary files",
                        )?;
                        checked(
                            service
                                .storage_remove("portal-quarantine", &path_refs)
                                .await?,
                            "Clean scoped quarantine",
                        )?;
                    }
                    checked(
                        service
                            .from("documents")
                            .update(json!({ "current_version_id": Value::Null }))
                            .in_list("id", &doc_refs)
                            .execute()
                            .await?,
                        "Release scoped pointers",
                    )?;
                    checked(
                        service
                            .from("document_versions")
                            .delete()
                            .in_list("document_id", &doc_refs)
                            .execute()
                            .await?,
                        "Clean scoped versions",
                    )?;
                    checked(
                        service
                            .from("documents")
                            .delete()
                            .in_list("id", &doc_refs)
                            .execute()
                            .await?,
                        "Clean scoped metadata",
                    )?;
                }

                checked(
                    service
                        .from("personal_events")
                        .delete()
                        .in_list("user_id", &user_refs)
                        .execute()
                        .await?,
                    "Clean scoped private event",
                )?;
                checked(
                    service
                        .from("client_organisation_memberships")
                        .delete()
                        .in_list("user_id", &user_refs)
                        .execute()
                        .await?,
                    "Clean scoped client memberships",
                )?;
                if !orgs.is_empty() {
                    let org_refs: Vec<&str> = orgs.iter().map(String::as_str).collect();
                    checked(
                        service
                            .from("organisations")
                            .delete()
                            .in_list("id", &org_refs)
                            .execute()
                            .await?,
                        "Clean scoped customers",
                    )?;
                }
                Ok(())
            });
        }

        let admin_commission_report = checked(
            admin.client.rpc_empty("commission_report").await?,
            "Finance-permission administrator reads gross with current password-only policy",
        )?;
        assert!(admin_commission_report.is_array());
        fixture.password_only(&admin.client).await?;
        fixture.password_only(&peer_admin.client).await?;
        fixture.password_only(&management.client).await?;

        checked(
            admin
                .client
                .rpc(
                    "save_lecturer_compensation",
                    json!({
                        "p_user_id": lecturer.id,
                        "p_mode": "percent",
                        "p_percent": 31,
                        "p_daily_rate": 200,
                        "p_currency": "EUR",
                        "p_expected_version": 1,
                    }),
                )
                .await?,
            "Set fictional regular lecturer quote",
        )?;
        checked(
            admin
                .client
                .rpc(
                    "save_lecturer_compensation",
                    json!({
                        "p_user_id": senior.id,
                        "p_mode": "percent",
                        "p_percent": 73,
                        "p_daily_rate": 200,
                        "p_currency": "EUR",
                        "p_expected_version": 1,
                    }),
                )
                .await?,
            "Set fictional senior lecturer quote",
        )?;

        let lecturer_override = checked(
            admin
                .client
                .rpc("lecturer_compensation", json!({ "p_user_id": lecturer.id }))
                .await?,
            "Read current fictional lecturer override",
        )?;
        let senior_override = checked(
            admin
                .client
                .rpc("lecturer_compensation", json!({ "p_user_id": senior.id }))
                .await?,
            "Read current fictional senior lecturer override",
        )?;
        crate::qa::util::assert_json_num_eq(
            &lecturer_override["percent"],
            31.0,
            "lecturer_override.percent",
        );
        assert_eq!(lecturer_override["is_customized"], true);
        crate::qa::util::assert_json_num_eq(
            &senior_override["percent"],
            73.0,
            "senior_override.percent",
        );
        assert_eq!(senior_override["is_customized"], true);

        for who in [&management, &lecturer, &senior] {
            assert!(
                who.client.rpc_empty("commission_report").await?.error.is_some(),
                "Management/lecturer cannot read gross even with password-only authentication"
            );
        }

        let org_val = checked(
            admin
                .client
                .rpc(
                    "save_organisation",
                    json!({
                        "p_id": Value::Null,
                        "p_payload": {
                            "name": format!("Fictional commission customer A {}", fixture.suffix),
                            "country": "DE",
                            "time_zone": "Europe/Berlin",
                        },
                    }),
                )
                .await?,
            "Create real customer A",
        )?;
        let org = org_val
            .as_str()
            .ok_or_else(|| qa::QaError::new("save_organisation must return org UUID"))?
            .to_owned();
        orgs_log.lock().expect("orgs mutex").push(org.clone());

        let other_org_val = checked(
            peer_admin
                .client
                .rpc(
                    "save_organisation",
                    json!({
                        "p_id": Value::Null,
                        "p_payload": {
                            "name": format!("Fictional commission customer B {}", fixture.suffix),
                            "country": "AU",
                            "time_zone": "Australia/Brisbane",
                        },
                    }),
                )
                .await?,
            "Create real customer B",
        )?;
        let other_org = other_org_val
            .as_str()
            .ok_or_else(|| qa::QaError::new("save_organisation must return org UUID"))?
            .to_owned();
        orgs_log.lock().expect("orgs mutex").push(other_org.clone());

        checked(
            admin
                .client
                .rpc(
                    "manage_client_organisation",
                    json!({
                        "p_user_id": client.id,
                        "p_organisation_id": org,
                    }),
                )
                .await?,
            "Link actual client A",
        )?;
        checked(
            peer_admin
                .client
                .rpc(
                    "manage_client_organisation",
                    json!({
                        "p_user_id": other.id,
                        "p_organisation_id": other_org,
                    }),
                )
                .await?,
            "Link actual client B",
        )?;

        let own_orgs = checked(
            client.client.rpc_empty("client_organisations").await?,
            "Own client organisations",
        )?;
        let own_org_ids: Vec<&str> = own_orgs
            .as_array()
            .expect("client_organisations array")
            .iter()
            .filter_map(|o| o.get("id").and_then(Value::as_str))
            .collect();
        assert_eq!(own_org_ids, vec![org.as_str()]);

        assert!(
            client
                .client
                .rpc(
                    "manage_client_organisation",
                    json!({
                        "p_user_id": client.id,
                        "p_organisation_id": other_org,
                    }),
                )
                .await?
                .error
                .is_some()
        );
        let base_ms = now_ms();
        assert!(
            client
                .client
                .rpc(
                    "create_client_request",
                    json!({
                        "p_organisation_id": other_org,
                        "p_payload": commission_payload(&fixture.suffix, 0, 100.01, "EUR", base_ms)?,
                        "p_client_id": random_uuid(),
                    }),
                )
                .await?
                .error
                .is_some(),
            "Cross-org request denied"
        );

        let cancellation_val = checked(
            client
                .client
                .rpc(
                    "create_client_request",
                    json!({
                        "p_organisation_id": org,
                        "p_payload": commission_payload(&fixture.suffix, 7, 100.01, "EUR", base_ms)?,
                        "p_client_id": random_uuid(),
                    }),
                )
                .await?,
            "Create request for real cancellation workflow",
        )?;
        let cancellation = cancellation_val
            .as_str()
            .ok_or_else(|| qa::QaError::new("create_client_request must return UUID"))?
            .to_owned();

        assert_eq!(
            other
                .client
                .rpc(
                    "cancel_client_request",
                    json!({ "p_request_id": cancellation })
                )
                .await?
                .error_code(),
            Some("42501"),
            "Other client cannot cancel cross-organisation request"
        );
        assert_eq!(
            lecturer
                .client
                .rpc(
                    "cancel_client_request",
                    json!({ "p_request_id": cancellation })
                )
                .await?
                .error_code(),
            Some("42501"),
            "Lecturer cannot cancel a client request"
        );
        let reqs_after_denied = checked(
            client.client.rpc_empty("client_requests").await?,
            "Rejected cancellation preserves submitted request",
        )?;
        assert_eq!(
            find_by(&reqs_after_denied, "id", &cancellation, "submitted")["status"],
            "submitted"
        );

        checked(
            client
                .client
                .rpc(
                    "cancel_client_request",
                    json!({ "p_request_id": cancellation }),
                )
                .await?,
            "Client cancels own unsubmitted-to-market request",
        )?;
        checked(
            client
                .client
                .rpc(
                    "cancel_client_request",
                    json!({ "p_request_id": cancellation }),
                )
                .await?,
            "Cancelled request retry is idempotent",
        )?;
        let reqs_after_cancel = checked(
            client.client.rpc_empty("client_requests").await?,
            "Read cancelled request",
        )?;
        let cancelled = find_by(&reqs_after_cancel, "id", &cancellation, "cancelled");
        assert_eq!(cancelled["status"], "cancelled");
        assert!(cancelled["job_id"].is_null());

        assert_eq!(
            admin
                .client
                .rpc(
                    "publish_client_request",
                    json!({
                        "p_request_id": cancellation,
                        "p_requires_contract": false,
                    }),
                )
                .await?
                .error_code(),
            Some("22023"),
            "Cancelled request cannot be published"
        );
        let cancel_audit = checked(
            fixture
                .service
                .from("audit_events")
                .select("id")
                .eq("action", "client.request_cancelled")
                .eq("resource_id", &cancellation)
                .execute()
                .await?,
            "Read actual cancellation audit",
        )?;
        assert_eq!(
            cancel_audit.as_array().expect("audit array").len(),
            1,
            "Retry preserves a single cancellation audit"
        );

        let request_key = random_uuid();
        let request_args = json!({
            "p_organisation_id": org,
            "p_payload": commission_payload(&fixture.suffix, 0, 100.01, "EUR", base_ms)?,
            "p_client_id": request_key,
        });
        let request_val = checked(
            client
                .client
                .rpc("create_client_request", request_args.clone())
                .await?,
            "Create real scoped gross request",
        )?;
        let request = request_val
            .as_str()
            .ok_or_else(|| qa::QaError::new("create_client_request must return UUID"))?
            .to_owned();
        assert_eq!(
            checked(
                client
                    .client
                    .rpc("create_client_request", request_args)
                    .await?,
                "Retry scoped request",
            )?,
            request_val
        );
        assert_eq!(
            checked(
                other
                    .client
                    .rpc("client_requests", json!({ "p_organisation_id": org }))
                    .await?,
                "Other client request isolation",
            )?,
            json!([])
        );
        assert!(
            client
                .client
                .rpc(
                    "publish_client_request",
                    json!({
                        "p_request_id": request,
                        "p_requires_contract": false,
                    }),
                )
                .await?
                .error
                .is_some(),
            "Client cannot set lecturer offer/commission"
        );

        let default_policy = checked(
            admin.client.rpc_empty("commission_access").await?,
            "Read the configured default offer policy before publication",
        )?;
        let job_val = checked(
            admin
                .client
                .rpc(
                    "publish_client_request",
                    json!({
                        "p_request_id": request,
                        "p_requires_contract": false,
                        "p_terms": "Immutable actual API net fee",
                    }),
                )
                .await?,
            "Publish request with private fictional test policy",
        )?;
        let job = job_val
            .as_str()
            .ok_or_else(|| qa::QaError::new("publish_client_request must return job UUID"))?
            .to_owned();
        jobs_log.lock().expect("jobs mutex").push(job.clone());

        assert_eq!(
            client
                .client
                .rpc("cancel_client_request", json!({ "p_request_id": request }))
                .await?
                .error_code(),
            Some("22023"),
            "A published request must use audited job cancellation, not erase the published offer"
        );
        let reqs_after_pub = checked(
            client.client.rpc_empty("client_requests").await?,
            "Rejected cancellation preserves published request",
        )?;
        assert_eq!(
            find_by(&reqs_after_pub, "id", &request, "published request")["job_id"],
            job_val
        );

        let lecturer_offers = checked(
            lecturer.client.rpc_empty("job_offers").await?,
            "Read sanitized lecturer offers",
        )?;
        let offer = find_by(&lecturer_offers, "id", &job, "published offer");
        assert_eq!(
            offer["customer_name"], "",
            "Customer identity stays hidden before its reveal window"
        );
        assert!(
            !offer
                .as_object()
                .expect("offer object")
                .contains_key("course_run_id"),
            "Hidden customer linkage is omitted from the REST projection"
        );
        let regular_pct = default_policy
            .get("regular_lecturer_percent")
            .and_then(Value::as_f64)
            .unwrap_or(50.0);
        let senior_pct = default_policy
            .get("senior_lecturer_percent")
            .and_then(Value::as_f64)
            .unwrap_or(50.0);
        let policy_version = default_policy
            .get("policy_version")
            .and_then(Value::as_i64)
            .filter(|&v| v != 0)
            .unwrap_or(1);
        let expected_commission_net = (100.01_f64 * regular_pct).round() / 100.0;
        assert_approx_eq(
            json_f64(&offer["amount"], "offer.amount"),
            expected_commission_net,
            "offer.amount",
        );
        assert_approx_eq(
            json_f64(&offer["total_amount"], "offer.total_amount"),
            expected_commission_net,
            "offer.total_amount",
        );
        assert!(!has_restricted_finance_keys(offer));

        let admin_policy = checked(
            admin
                .client
                .rpc("commission_offer_policy", json!({ "p_job_id": job }))
                .await?,
            "Captured administrative offer policy",
        )?;
        assert_approx_eq(
            json_f64(&admin_policy["regular_lecturer_percent"], "regular"),
            regular_pct,
            "admin_policy.regular_lecturer_percent",
        );
        assert_approx_eq(
            json_f64(&admin_policy["senior_lecturer_percent"], "senior"),
            senior_pct,
            "admin_policy.senior_lecturer_percent",
        );
        assert_eq!(admin_policy["policy_version"], policy_version);

        for who in [&management, &lecturer, &senior, &client, &other] {
            let private_access = checked(
                who.client.rpc_empty("commission_access").await?,
                "Bounded policy access",
            )?;
            let obj = private_access
                .as_object()
                .expect("commission_access object");
            assert!(!obj.contains_key("regular_lecturer_percent"));
            assert!(!obj.contains_key("senior_lecturer_percent"));
            assert_eq!(
                who.client
                    .rpc("commission_offer_policy", json!({ "p_job_id": job }))
                    .await?
                    .error_code(),
                Some("42501")
            );
            assert_eq!(
                who.client
                    .rpc(
                        "configure_compensation_policy",
                        json!({
                            "p_regular_percent": 32,
                            "p_senior_percent": 74,
                            "p_expected_version": admin_policy["policy_version"],
                        }),
                    )
                    .await?
                    .error_code(),
                Some("42501")
            );
        }

        assert!(
            lecturer
                .client
                .schema("private")
                .from("job_commission_offers")
                .select("*")
                .execute()
                .await?
                .error
                .is_some(),
            "Private schema cannot be queried through REST"
        );
        assert!(
            lecturer
                .client
                .from("job_commission_offers")
                .select("*")
                .execute()
                .await?
                .error
                .is_some(),
            "No public gross mirror"
        );

        update_user_metadata(&lecturer, json!({ "roles": ["owner"], "role": "owner" })).await?;
        assert_eq!(
            checked(
                lecturer.client.rpc_empty("commission_access").await?,
                "Metadata ignored",
            )?["can_manage_gross"],
            false
        );

        let teacher_offers = checked(
            lecturer.client.rpc_empty("job_offers").await?,
            "Own teacher quote",
        )?;
        let teacher_quote = find_by(&teacher_offers, "id", &job, "teacher quote");
        let senior_offers = checked(
            senior.client.rpc_empty("job_offers").await?,
            "Own senior quote",
        )?;
        let senior_quote = find_by(&senior_offers, "id", &job, "senior quote");
        assert_approx_eq(
            json_f64(&teacher_quote["total_amount"], "teacher_quote"),
            31.0,
            "teacher_quote.total_amount",
        );
        assert_approx_eq(
            json_f64(&senior_quote["total_amount"], "senior_quote"),
            73.01,
            "senior_quote.total_amount",
        );

        let teacher_terms_ver = teacher_quote["terms_version"]
            .as_i64()
            .expect("teacher terms_version");
        let senior_terms_ver = senior_quote["terms_version"]
            .as_i64()
            .expect("senior terms_version");

        let mut claim_set = JoinSet::new();
        for index in 0..10_usize {
            let actor = if index % 2 == 1 {
                lecturer.clone()
            } else {
                senior.clone()
            };
            let terms_ver = if index % 2 == 1 {
                teacher_terms_ver
            } else {
                senior_terms_ver
            };
            let job_id = job.clone();
            claim_set.spawn(async move {
                let res = checked(
                    claim_offer(&actor, &job_id, terms_ver).await?,
                    "Actual concurrent commissioned claim",
                )?;
                Ok::<(usize, Value), qa::QaError>((index, res))
            });
        }
        let mut results: Vec<Option<Value>> = vec![None; 10];
        while let Some(joined) = claim_set.join_next().await {
            let (idx, val) = joined.map_err(|e| qa::QaError::new(format!("Join error: {e}")))??;
            results[idx] = Some(val);
        }
        let results: Vec<Value> = results.into_iter().map(Option::unwrap).collect();
        assert_eq!(
            results
                .iter()
                .filter(|r| r.get("status").and_then(Value::as_str) == Some("confirmed"))
                .count(),
            1
        );
        assert_eq!(
            results
                .iter()
                .filter(|r| r.get("status").and_then(Value::as_str) == Some("filled"))
                .count(),
            9
        );
        let winning_index = results
            .iter()
            .position(|r| r.get("status").and_then(Value::as_str) == Some("confirmed"))
            .expect("winning claim index");
        let winner = if winning_index % 2 == 1 {
            &lecturer
        } else {
            &senior
        };
        let claim = results[winning_index]["claim_id"]
            .as_str()
            .expect("claim_id")
            .to_owned();
        let expected_net = if winning_index % 2 == 0 { 73.01 } else { 31.0 };

        let accepted = checked(
            winner
                .client
                .from("job_claims")
                .select("*")
                .eq("id", &claim)
                .single()
                .execute()
                .await?,
            "Own accepted net snapshot",
        )?;
        assert_approx_eq(
            json_f64(&accepted["total_amount"], "accepted.total_amount"),
            expected_net,
            "accepted.total_amount",
        );
        assert!(!has_restricted_finance_keys(&accepted));

        let peer_reports = checked(
            peer_admin.client.rpc_empty("commission_report").await?,
            "Actual private administrative revenue",
        )?;
        let report = find_by(&peer_reports, "job_id", &job, "commission report").clone();
        assert_eq!(report["pricing_model"], "commission");
        assert_approx_eq(
            json_f64(&report["gross_total_amount"], "report.gross"),
            100.01,
            "report.gross_total_amount",
        );
        let expected_platform = ((100.01_f64 - expected_net) * 100.0).round() / 100.0;
        assert_approx_eq(
            json_f64(&report["platform_total_amount"], "report.platform"),
            expected_platform,
            "report.platform_total_amount",
        );
        assert_approx_eq(
            json_f64(&report["lecturer_net_total_amount"], "report.net"),
            expected_net,
            "report.lecturer_net_total_amount",
        );
        assert_eq!(report["claim_id"], claim);

        let refused_reprice = admin
            .client
            .rpc(
                "set_job_commission",
                json!({
                    "p_job_id": job,
                    "p_gross_amount": 200,
                    "p_gross_total_amount": 200,
                }),
            )
            .await?;
        assert_eq!(refused_reprice.error_code(), Some("22023"));
        assert_eq!(
            refused_reprice
                .error
                .as_ref()
                .map(|e| e.message.as_str()),
            Some("Only unaccepted offers can change commission"),
            "Accepted history itself must prevent repricing"
        );
        assert!(refused_reprice.data.is_none());
        assert_eq!(
            checked(
                winner
                    .client
                    .from("job_claims")
                    .select("*")
                    .eq("id", &claim)
                    .single()
                    .execute()
                    .await?,
                "Re-read exact accepted deal after rejected repricing",
            )?,
            accepted,
            "Rejected repricing preserves every accepted snapshot field"
        );
        let re_read_reports = checked(
            peer_admin.client.rpc_empty("commission_report").await?,
            "Re-read private revenue after rejected repricing",
        )?;
        assert_eq!(
            find_by(&re_read_reports, "job_id", &job, "re-read report"),
            &report,
            "Rejected repricing preserves the exact private revenue projection"
        );

        let statement = checked(
            client.client.rpc_empty("client_spend_summary").await?,
            "Actual client spend",
        )?;
        let statement_arr = statement.as_array().expect("statement array");
        assert!(
            statement_arr
                .iter()
                .all(|row| row.get("organisation_id").and_then(Value::as_str) == Some(org.as_str()))
        );
        let eur_row = find_by(&statement, "currency", "EUR", "EUR spend row");
        assert_approx_eq(
            json_f64(&eur_row["gross_assigned_amount"], "gross_assigned_amount"),
            100.01,
            "gross_assigned_amount",
        );
        assert!(
            statement_arr[0]["teachers"]
                .as_array()
                .expect("teachers array")
                .iter()
                .any(|p| p.get("id").and_then(Value::as_str) == Some(winner.id.as_str()))
        );
        assert_eq!(
            checked(
                other.client.rpc_empty("client_spend_summary").await?,
                "Other client has no spending",
            )?,
            json!([])
        );

        let invoice_doc = upload(
            winner,
            &origin,
            &accounting_test_pdf(Some("Fictional net-fee invoice - QA only.")),
            "invoice",
            None,
            None,
            200,
        )
        .await?
        .expect("invoice upload returns document");
        let inv_now = now_ms();
        let issued = format_utc_millis(inv_now)?[..10].to_owned();
        let due = format_utc_millis(inv_now + 86_400_000)?[..10].to_owned();
        let invoice_args = json!({
            "p_number": format!("NET-{}", fixture.suffix),
            "p_claim_ids": [claim],
            "p_document_version_id": invoice_doc["current_version_id"],
            "p_issued_on": issued,
            "p_due_on": due,
            "p_client_id": random_uuid(),
        });
        let early_invoice = winner
            .client
            .rpc("submit_invoice", invoice_args.clone())
            .await?;
        assert_eq!(early_invoice.error_code(), Some("22023"));
        assert!(
            early_invoice
                .error
                .as_ref()
                .is_some_and(|e| e.message.contains("invoice_not_ready"))
        );

        let elapsed = json!({
            "starts_at": format_utc_millis(inv_now - 12 * 3_600_000)?,
            "ends_at": format_utc_millis(inv_now - 11 * 3_600_000)?,
        });
        checked(
            fixture
                .service
                .from("job_sessions")
                .update(elapsed.clone())
                .eq("job_id", &job)
                .select("id")
                .single()
                .execute()
                .await?,
            "Move the exact fictional commissioned session into the past",
        )?;
        checked(
            fixture
                .service
                .from("assignment_sessions")
                .update(elapsed)
                .eq("claim_id", &claim)
                .eq("lecturer_id", &winner.id)
                .select("id")
                .single()
                .execute()
                .await?,
            "Move the exact winning allocation into the past",
        )?;
        assert_eq!(
            checked(
                winner
                    .client
                    .from("job_claims")
                    .select("*")
                    .eq("id", &claim)
                    .single()
                    .execute()
                    .await?,
                "Verify session completion preserves the exact accepted deal",
            )?,
            accepted
        );

        let invoice_val = checked(
            winner.client.rpc("submit_invoice", invoice_args).await?,
            "Invoice uses net compensation",
        )?;
        let invoice = invoice_val
            .as_str()
            .ok_or_else(|| qa::QaError::new("submit_invoice must return UUID"))?
            .to_owned();
        let records = checked(
            winner.client.rpc_empty("invoice_records").await?,
            "Own net invoice",
        )?;
        let record = find_by(&records, "id", &invoice, "own net invoice");
        assert_approx_eq(
            json_f64(&record["total_amount"], "record.total_amount"),
            expected_net,
            "record.total_amount",
        );

        checked(
            winner
                .client
                .rpc(
                    "set_invoice_labels",
                    json!({
                        "p_invoice_id": invoice,
                        "p_labels": [" Teaching ", "Teaching", "Reviewed"],
                    }),
                )
                .await?,
            "Owner invoice labels",
        )?;
        let records_after_labels = checked(
            winner.client.rpc_empty("invoice_records").await?,
            "Read invoice labels",
        )?;
        let record_labeled = find_by(&records_after_labels, "id", &invoice, "labeled invoice");
        assert_eq!(record_labeled["labels"], json!(["Reviewed", "Teaching"]));
        assert_approx_eq(
            json_f64(&record_labeled["total_amount"], "record_labeled.total_amount"),
            expected_net,
            "record_labeled.total_amount",
        );
        assert!(
            client
                .client
                .rpc(
                    "set_invoice_labels",
                    json!({
                        "p_invoice_id": invoice,
                        "p_labels": ["Forged"],
                    }),
                )
                .await?
                .error
                .is_some()
        );
        checked(
            management
                .client
                .rpc(
                    "set_invoice_labels",
                    json!({
                        "p_invoice_id": invoice,
                        "p_labels": ["Finance QA"],
                    }),
                )
                .await?,
            "password-only authentication finance operations can organize net invoice",
        )?;
        assert!(
            management
                .client
                .rpc_empty("commission_report")
                .await?
                .error
                .is_some(),
            "Invoice operations do not grant gross"
        );

        let mut peer_admin_body = commission_payload(&fixture.suffix, 2, 200.0, "AUD", base_ms)?;
        peer_admin_body["terms"] = json!("Second administrator’s accepted net");
        peer_admin_body["requires_contract"] = json!(false);
        let own_job_val = checked(
            peer_admin
                .client
                .rpc(
                    "create_commission_job",
                    json!({
                        "p_organisation_id": org,
                        "p_payload": peer_admin_body,
                        "p_client_id": random_uuid(),
                    }),
                )
                .await?,
            "Create a second administrator’s AUD commissioned offer",
        )?;
        let own_job = own_job_val
            .as_str()
            .ok_or_else(|| qa::QaError::new("create_commission_job must return UUID"))?
            .to_owned();
        jobs_log.lock().expect("jobs mutex").push(own_job.clone());

        let role_boundary_pdf = accounting_test_pdf(Some("Fictional role boundary invoice"));
        for (role, actor) in [("management", &management), ("client", &client)] {
            let access = checked(
                actor.client.rpc_empty("commercial_access").await?,
                &format!("{role}-only invoice permission"),
            )?;
            assert_eq!(access["can_submit_invoice"], false, "{role}");
            let claim_res = checked(
                claim_offer(actor, &own_job, 1).await?,
                &format!("{role}-only claim eligibility"),
            )?;
            assert_eq!(claim_res["status"], "not_eligible", "{role}");
            upload(actor, &origin, &role_boundary_pdf, "invoice", None, None, 403).await?;
        }

        assert_eq!(
            claim_offer(&participant, &own_job, 1).await?.error_code(),
            Some("42501")
        );
        upload(
            &participant,
            &origin,
            &role_boundary_pdf,
            "invoice",
            None,
            None,
            403,
        )
        .await?;

        let mut admin_job_body = commission_payload(&fixture.suffix, 3, 200.0, "EUR", base_ms)?;
        admin_job_body["terms"] = json!("Administrator own accepted net");
        admin_job_body["requires_contract"] = json!(false);
        let admin_job_val = checked(
            admin
                .client
                .rpc(
                    "create_commission_job",
                    json!({
                        "p_organisation_id": org,
                        "p_payload": admin_job_body,
                        "p_client_id": random_uuid(),
                    }),
                )
                .await?,
            "Create a separate commissioned offer for administrator self-claim",
        )?;
        let admin_job = admin_job_val
            .as_str()
            .ok_or_else(|| qa::QaError::new("create_commission_job must return UUID"))?
            .to_owned();
        jobs_log.lock().expect("jobs mutex").push(admin_job.clone());

        let admin_offers = checked(
            admin.client.rpc_empty("job_offers").await?,
            "Administrator marketplace quote",
        )?;
        let admin_offer = find_by(&admin_offers, "id", &admin_job, "admin offer");
        let admin_terms_ver = admin_offer["terms_version"]
            .as_i64()
            .expect("admin_offer terms_version");
        assert_eq!(
            checked(
                claim_offer(&admin, &admin_job, admin_terms_ver + 1).await?,
                "Administrator still needs consent to the current offer terms",
            )?["status"],
            "terms_changed"
        );
        let admin_claim = checked(
            claim_offer(&admin, &admin_job, admin_terms_ver).await?,
            "Administrator can accept the exact current offer",
        )?;
        assert_eq!(admin_claim["status"], "confirmed");
        assert!(
            admin_claim["claim_id"]
                .as_str()
                .is_some_and(|s| !s.is_empty())
        );
        assert_eq!(
            checked(
                admin.client.rpc_empty("commercial_access").await?,
                "Administrator's confirmed assignment invoice permission",
            )?["can_submit_invoice"],
            false
        );
        upload(&admin, &origin, &role_boundary_pdf, "invoice", None, None, 403).await?;

        checked(
            fixture
                .service
                .from("user_roles")
                .insert(json!({ "user_id": peer_admin.id, "role": "lecturer" }))
                .execute()
                .await?,
            "Grant the second administrator an explicit lecturer role",
        )?;
        let own_offers = checked(
            peer_admin.client.rpc_empty("job_offers").await?,
            "Own functional lecturer quote",
        )?;
        let own_offer = find_by(&own_offers, "id", &own_job, "peer_admin own offer");
        let own_terms_ver = own_offer["terms_version"]
            .as_i64()
            .expect("own_offer terms_version");
        assert_eq!(
            checked(
                claim_offer(&peer_admin, &own_job, own_terms_ver).await?,
                "Administrator with a lecturer role claims their own offer",
            )?["status"],
            "confirmed"
        );
        assert_eq!(
            checked(
                peer_admin.client.rpc_empty("commercial_access").await?,
                "Own invoice capability",
            )?["can_submit_invoice"],
            true
        );
        upload(
            &peer_admin,
            &origin,
            &role_boundary_pdf,
            "invoice",
            None,
            None,
            200,
        )
        .await?;

        checked(
            fixture
                .service
                .from("user_roles")
                .delete()
                .eq("user_id", &peer_admin.id)
                .eq("role", "lecturer")
                .execute()
                .await?,
            "Revoke the active lecturer role from the second administrator",
        )?;
        upload(
            &peer_admin,
            &origin,
            &role_boundary_pdf,
            "invoice",
            None,
            None,
            403,
        )
        .await?;

        let currencies = checked(
            client.client.rpc_empty("client_spend_summary").await?,
            "Separate original-currency spend",
        )?;
        let currency_set: BTreeSet<&str> = currencies
            .as_array()
            .expect("currencies array")
            .iter()
            .filter_map(|r| r.get("currency").and_then(Value::as_str))
            .collect();
        assert_eq!(currency_set, BTreeSet::from(["EUR", "AUD"]));

        checked(
            admin
                .client
                .rpc(
                    "manage_client_organisation",
                    json!({
                        "p_user_id": client.id,
                        "p_organisation_id": org,
                        "p_remove": true,
                    }),
                )
                .await?,
            "Revoke current membership",
        )?;
        assert_eq!(
            checked(
                client.client.rpc_empty("client_requests").await?,
                "Old token loses client requests",
            )?,
            json!([])
        );
        assert_eq!(
            checked(
                client.client.rpc_empty("client_spend_summary").await?,
                "Old token loses spend",
            )?,
            json!([])
        );

        let own_event = checked(
            lecturer
                .client
                .from("personal_events")
                .insert(json!({
                    "user_id": lecturer.id,
                    "title": "Private commission test",
                    "starts_at": "2045-01-01T08:00:00Z",
                    "ends_at": "2045-01-01T09:00:00Z",
                }))
                .select("id")
                .single()
                .execute()
                .await?,
            "Create actual private event",
        )?;
        let own_event_id = own_event["id"].as_str().expect("own_event id");
        assert_eq!(
            checked(
                peer_admin
                    .client
                    .from("personal_events")
                    .select("id")
                    .eq("id", own_event_id)
                    .execute()
                    .await?,
                "Administrator access preserves private calendars",
            )?,
            json!([])
        );

        println!(
            "PASS: actual Auth/password-only authentication/REST/file format validation commission: client request cancellation/idempotent audit and published-offer safeguards, cross-org isolation and revocation, private fictional role-policy rounding, hidden gross, atomic claims/revenue, exact accepted-history repricing refusal with unchanged deal/revenue, immutable net invoice+labels, separate EUR/AUD, exact administrator self-claim with lecturer-only invoice uploads, immediate role revocation and private-calendar boundary."
        );
        Ok(())
    })
    .await
    .expect("api_commission failed");
}
