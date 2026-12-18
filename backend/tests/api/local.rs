//! Ported from `scripts/local-api-check.mjs`.
//! Checks local Auth/RPC/REST boundaries with separate, actually signed-in accounts.
//! Loopback and configuration checks restrict the target to the local test environment.

use std::collections::BTreeMap;

use reqwest::Method;
use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::api::{ApiResponse, SupabaseClient, checked};
use crate::qa::util::{load_env_file, parse_loopback_url, random_uuid, test_workspace_root};

struct SignedInActor {
    client: SupabaseClient,
    user_id: String,
}

struct TakeoverDocFixture {
    document_id: String,
    version_id: String,
    client_id: String,
    owner_id: String,
}

fn json_number_as_f64(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str().and_then(|s| s.parse::<f64>().ok()))
}

#[tokio::test]
async fn api_local() {
    if !qa::require_portal_test_mode("api_local") {
        return;
    }

    run_api_local().await.expect("api_local failed");
}

async fn run_api_local() -> Result<(), QaError> {
    let root = test_workspace_root();
    let env_path = root.join(".env.test.local");
    let file_env = if env_path.is_file() {
        load_env_file(&env_path)?
    } else {
        BTreeMap::new()
    };
    let get_env = |key: &str| -> Option<String> {
        file_env
            .get(key)
            .cloned()
            .or_else(|| std::env::var(key).ok())
            .filter(|v| !v.is_empty())
    };

    let url = get_env("SUPABASE_URL").ok_or_else(|| {
        QaError::new("Only loopback test projects are permitted (missing SUPABASE_URL)")
    })?;
    let parsed = parse_loopback_url(&url, "SUPABASE_URL", true)?;
    assert!(
        matches!(parsed.host.as_str(), "127.0.0.1" | "localhost" | "[::1]"),
        "Only loopback test projects are permitted"
    );

    let service_role_key = get_env("SUPABASE_SERVICE_ROLE_KEY")
        .ok_or_else(|| QaError::new("Missing SUPABASE_SERVICE_ROLE_KEY"))?;
    let anon_key =
        get_env("SUPABASE_ANON_KEY").ok_or_else(|| QaError::new("Missing SUPABASE_ANON_KEY"))?;
    let e2e_password =
        get_env("E2E_PASSWORD").ok_or_else(|| QaError::new("Missing E2E_PASSWORD"))?;

    let service = SupabaseClient::new(&url, &service_role_key)?;
    let anonymous = SupabaseClient::new(&url, &anon_key)?;

    let sign_in = |email: String| {
        let url_c = url.clone();
        let anon_c = anon_key.clone();
        let pw = e2e_password.clone();
        async move {
            let client = SupabaseClient::new(&url_c, &anon_c)?;
            let session = checked(
                client.sign_in_with_password(&email, &pw).await?,
                "Real Auth sign-in",
            )?;
            Ok::<SignedInActor, QaError>(SignedInActor {
                client,
                user_id: session.user_id,
            })
        }
    };

    let mut users = Vec::with_capacity(11);
    for index in 1..=11 {
        users.push(sign_in(format!("lecturer{index:02}@example.invalid")).await?);
    }
    let admin = sign_in("admin@example.invalid".to_owned()).await?;
    let participant = sign_in("participant@example.invalid".to_owned()).await?;

    let mut takeover_contracts = Vec::with_capacity(users.len());
    let takeover_documents: Vec<TakeoverDocFixture> = users
        .iter()
        .map(|actor| TakeoverDocFixture {
            document_id: random_uuid(),
            version_id: random_uuid(),
            client_id: random_uuid(),
            owner_id: actor.user_id.clone(),
        })
        .collect();

    checked(
        service
            .from("documents")
            .insert(Value::Array(
                takeover_documents
                    .iter()
                    .map(|fixture| {
                        json!({
                            "id": fixture.document_id,
                            "owner_id": fixture.owner_id,
                            "uploaded_by": fixture.owner_id,
                            "scope": "personal",
                            "kind": "cv",
                            "original_name": "Fictional local lecturer CV.pdf",
                            "mime_type": "application/pdf",
                            "size_bytes": 1,
                            "status": "clean",
                            "client_id": fixture.client_id,
                        })
                    })
                    .collect(),
            ))
            .execute()
            .await?,
        "Create clean CV fixtures for local claim race",
    )?;

    checked(
        service
            .from("document_versions")
            .insert(Value::Array(
                takeover_documents
                    .iter()
                    .map(|fixture| {
                        json!({
                            "id": fixture.version_id,
                            "document_id": fixture.document_id,
                            "uploaded_by": fixture.owner_id,
                            "client_id": fixture.client_id,
                            "version": 1,
                            "object_path": format!("local-fixtures/cv/{}.pdf", fixture.version_id),
                            "original_name": "Fictional local lecturer CV.pdf",
                            "mime_type": "application/pdf",
                            "size_bytes": 1,
                            "sha256": "c".repeat(64),
                            "scanner_version": "isolated-api-fixture",
                            "status": "clean",
                        })
                    })
                    .collect(),
            ))
            .execute()
            .await?,
        "Create scanned CV versions for local claim race",
    )?;

    for fixture in &takeover_documents {
        checked(
            service
                .from("documents")
                .update(json!({ "current_version_id": fixture.version_id }))
                .eq("id", &fixture.document_id)
                .execute()
                .await?,
            "Select current local lecturer CV",
        )?;
    }

    let user_id_refs: Vec<&str> = users.iter().map(|u| u.user_id.as_str()).collect();
    let existing_contracts = checked(
        service
            .from("contracts")
            .select("user_id,version")
            .in_list("user_id", &user_id_refs)
            .execute()
            .await?,
        "Read versions for local claim race agreements",
    )?;
    let existing_arr = existing_contracts
        .as_array()
        .ok_or_else(|| QaError::new("existing contracts array"))?;

    for actor in &users {
        let max_ver = existing_arr
            .iter()
            .filter(|c| c.get("user_id").and_then(Value::as_str) == Some(&actor.user_id))
            .filter_map(|c| c.get("version").and_then(Value::as_i64))
            .max()
            .unwrap_or(0);
        let version = max_ver + 1;
        let id = random_uuid();
        checked(
            service
                .from("contracts")
                .insert(json!({
                    "id": id,
                    "user_id": actor.user_id,
                    "status": "active",
                    "effective_from": "2000-01-01T00:00:00Z",
                    "expires_at": "2100-01-01T00:00:00Z",
                    "version": version,
                    "title": "Fictional local API test agreement",
                }))
                .execute()
                .await?,
            "Create active contract for local claim race",
        )?;
        takeover_contracts.push(id);
    }

    let job_id = random_uuid();
    let mut rand_bytes = [0_u8; 4];
    getrandom::fill(&mut rand_bytes).map_err(|e| QaError::new(format!("CSPRNG error: {e}")))?;
    let day_offset = i64::from(u32::from_le_bytes(rand_bytes) % 365);
    let base_2040: jiff::Timestamp = "2040-01-01T00:00:00Z"
        .parse()
        .map_err(|e| QaError::new(format!("parse 2040 timestamp: {e}")))?;
    let starts_ms = base_2040.as_millisecond() + day_offset * 86_400_000;

    checked(
        service
            .from("jobs")
            .insert(json!({
                "id": job_id,
                "title": "QA REST concurrency – fictional local fixture",
                "description": "50 simultaneous claim attempts",
                "customer_name": "Fictional QA customer",
                "delivery_type": "online",
                "time_zone": "Europe/Berlin",
                "status": "published",
                "amount": 375,
                "currency": "EUR",
                "rate_unit": "per_day",
                "total_amount": 1875,
                "terms": "Immutable fictional QA terms.",
                "terms_version": 1,
                "requires_contract": false,
            }))
            .execute()
            .await?,
        "Insert API race fixture",
    )?;

    let sessions_payload: Vec<Value> = (0..5_i64)
        .map(|index| {
            let start_ms = starts_ms + index * 86_400_000;
            let end_ms = start_ms + 6 * 3_600_000;
            let start_ts = jiff::Timestamp::from_millisecond(start_ms)
                .map_err(|e| QaError::new(format!("start ts: {e}")))?;
            let end_ts = jiff::Timestamp::from_millisecond(end_ms)
                .map_err(|e| QaError::new(format!("end ts: {e}")))?;
            Ok(json!({
                "job_id": job_id,
                "starts_at": start_ts.to_string(),
                "ends_at": end_ts.to_string(),
            }))
        })
        .collect::<Result<Vec<_>, QaError>>()?;

    checked(
        service
            .from("job_sessions")
            .insert(Value::Array(sessions_payload))
            .execute()
            .await?,
        "Insert five API race sessions",
    )?;

    let attempts: Vec<(usize, String)> = (0..50_usize)
        .map(|index| (index % users.len(), random_uuid()))
        .collect();

    let mut set = tokio::task::JoinSet::new();
    for (idx, (user_idx, key)) in attempts.iter().enumerate() {
        let client = users[*user_idx].client.clone();
        let jid = job_id.clone();
        let ikey = key.clone();
        set.spawn(async move {
            let resp = client
                .rpc(
                    "claim_job",
                    json!({
                        "p_job_id": jid,
                        "p_idempotency_key": ikey,
                        "p_terms_version": 1,
                    }),
                )
                .await?;
            let val = checked(resp, "Concurrent claim RPC")?;
            Ok::<(usize, Value), QaError>((idx, val))
        });
    }

    let mut outcomes = vec![Value::Null; attempts.len()];
    while let Some(res) = set.join_next().await {
        let (idx, val) =
            res.map_err(|e| QaError::new(format!("claim_job task panicked: {e}")))??;
        outcomes[idx] = val;
    }

    assert_eq!(
        outcomes
            .iter()
            .filter(|result| result.get("status").and_then(Value::as_str) == Some("confirmed"))
            .count(),
        1,
        "Exactly one of 50 real HTTP claim requests wins"
    );
    assert_eq!(
        outcomes
            .iter()
            .filter(|result| result.get("status").and_then(Value::as_str) == Some("filled"))
            .count(),
        49,
        "Every losing HTTP request reports filled"
    );

    let winner_index = outcomes
        .iter()
        .position(|result| result.get("status").and_then(Value::as_str) == Some("confirmed"))
        .ok_or_else(|| QaError::new("missing confirmed winner"))?;
    let (winner_user_idx, winner_key) = &attempts[winner_index];
    let winner = &users[*winner_user_idx];

    let retry = checked(
        winner
            .client
            .rpc(
                "claim_job",
                json!({
                    "p_job_id": job_id,
                    "p_idempotency_key": winner_key,
                    "p_terms_version": 1,
                }),
            )
            .await?,
        "Idempotent winner retry",
    )?;
    assert_eq!(
        retry, outcomes[winner_index],
        "Same key returns the exact committed result"
    );

    let claims = checked(
        service
            .from("job_claims")
            .select("*")
            .eq("job_id", &job_id)
            .execute()
            .await?,
        "Read claim assertions",
    )?;
    let claims_arr = claims
        .as_array()
        .ok_or_else(|| QaError::new("claims array"))?;
    assert_eq!(claims_arr.len(), 1);
    let claim_id = claims_arr[0]["id"]
        .as_str()
        .ok_or_else(|| QaError::new("claim id missing"))?
        .to_owned();

    let allocations = checked(
        service
            .from("assignment_sessions")
            .select("*")
            .eq("claim_id", &claim_id)
            .execute()
            .await?,
        "Read calendar allocations",
    )?;
    assert_eq!(
        allocations
            .as_array()
            .ok_or_else(|| QaError::new("allocations array"))?
            .len(),
        5
    );

    let notifications = checked(
        service
            .from("notifications")
            .select("*")
            .eq("resource_id", &claim_id)
            .execute()
            .await?,
        "Read committed notifications",
    )?;
    assert_eq!(
        notifications
            .as_array()
            .ok_or_else(|| QaError::new("notifications array"))?
            .len(),
        1
    );

    checked(
        service
            .from("jobs")
            .update(json!({
                "amount": 999,
                "total_amount": 4995,
                "terms": "Edited future offer terms",
            }))
            .eq("id", &job_id)
            .execute()
            .await?,
        "Edit source offer",
    )?;

    let snapshot = checked(
        winner
            .client
            .from("job_claims")
            .select("*")
            .eq("id", &claim_id)
            .single()
            .execute()
            .await?,
        "Read immutable terms",
    )?;
    assert_eq!(json_number_as_f64(&snapshot["amount"]), Some(375.0));
    assert_eq!(json_number_as_f64(&snapshot["total_amount"]), Some(1875.0));
    assert_eq!(snapshot["terms"], "Immutable fictional QA terms.");

    assert!(
        users[0]
            .client
            .from("user_roles")
            .insert(json!({ "user_id": users[0].user_id, "role": "admin" }))
            .execute()
            .await?
            .error
            .is_some(),
        "Role self-escalation is rejected"
    );

    let forged = checked(
        users[0]
            .client
            .request_json(
                Method::PUT,
                "/auth/v1/user",
                None,
                None,
                Some(json!({ "data": { "role": "admin", "roles": ["admin"] } })),
            )
            .await?,
        "Update untrusted user metadata",
    )?;
    assert!(forged.get("id").is_some() || forged.get("user").is_some());

    let permissions = checked(
        users[0].client.rpc_empty("get_my_permissions").await?,
        "Permissions ignore forged user metadata",
    )?;
    assert_eq!(permissions, json!([]));

    assert_eq!(
        participant
            .client
            .from("jobs")
            .select("id")
            .execute()
            .await?
            .error_code(),
        Some("42501"),
        "Retired participant has no job or operational portal access"
    );

    let anon: ApiResponse<Value> = anonymous.from("jobs").select("id").execute().await?;
    assert!(
        anon.error.is_some()
            || anon
                .data
                .as_ref()
                .and_then(Value::as_array)
                .is_some_and(Vec::is_empty),
        "Anonymous actor cannot read private jobs"
    );

    let own_event = checked(
        users[0]
            .client
            .from("personal_events")
            .insert(json!({
                "title": "Private QA appointment",
                "user_id": users[0].user_id,
                "starts_at": "2030-01-01T08:00:00Z",
                "ends_at": "2030-01-01T09:00:00Z",
                "time_zone": "Europe/Berlin",
            }))
            .select("*")
            .single()
            .execute()
            .await?,
        "Create private calendar event",
    )?;
    let own_event_id = own_event["id"]
        .as_str()
        .ok_or_else(|| QaError::new("own_event id missing"))?
        .to_owned();

    // The race winner is intentionally random. Probe beyond this actor's latest
    // assignment so the finite-time CHECK, rather than the earlier conflict trigger,
    // is what rejects Infinity in both the winner and loser cases.
    let last_assignment = checked(
        service
            .from("assignment_sessions")
            .select("ends_at")
            .eq("lecturer_id", &users[0].user_id)
            .order("ends_at", false)
            .limit(1)
            .execute()
            .await?,
        "Find an uncontested finite-time probe",
    )?;
    let own_ends_ts: jiff::Timestamp = own_event["ends_at"]
        .as_str()
        .ok_or_else(|| QaError::new("own_event ends_at missing"))?
        .parse()
        .map_err(|e| QaError::new(format!("parse own_event ends_at: {e}")))?;
    let last_ends_ms = last_assignment
        .as_array()
        .and_then(|arr| arr.first())
        .and_then(|row| row.get("ends_at"))
        .and_then(Value::as_str)
        .map(|s| {
            s.parse::<jiff::Timestamp>()
                .map(|t| t.as_millisecond())
                .map_err(|e| QaError::new(format!("parse last_assignment ends_at: {e}")))
        })
        .transpose()?
        .unwrap_or(0);
    let probe_start = jiff::Timestamp::from_millisecond(
        own_ends_ts.as_millisecond().max(last_ends_ms) + 86_400_000,
    )
    .map_err(|e| QaError::new(format!("probe_start ts: {e}")))?
    .to_string();

    let nonfinite_insert = users[0]
        .client
        .from("personal_events")
        .insert(json!({
            "title": "Fictional infinite blocker rejected by the API",
            "user_id": users[0].user_id,
            "starts_at": probe_start,
            "ends_at": "infinity",
            "time_zone": "Europe/Berlin",
        }))
        .execute()
        .await?;
    assert_eq!(
        nonfinite_insert.error_code(),
        Some("23514"),
        "Real HTTP rejects an infinite private interval"
    );

    let nonfinite_update = users[0]
        .client
        .from("personal_events")
        .update(json!({
            "starts_at": probe_start,
            "ends_at": "infinity",
        }))
        .eq("id", &own_event_id)
        .execute()
        .await?;
    assert_eq!(
        nonfinite_update.error_code(),
        Some("23514"),
        "Real HTTP rejects an infinite interval update"
    );

    let preserved_event = checked(
        users[0]
            .client
            .from("personal_events")
            .select("starts_at,ends_at")
            .eq("id", &own_event_id)
            .single()
            .execute()
            .await?,
        "Finite event remains unchanged",
    )?;
    let parse_ms = |val: &Value| -> Result<i64, QaError> {
        let s = val
            .as_str()
            .ok_or_else(|| QaError::new("expected timestamp string"))?;
        let ts: jiff::Timestamp = s
            .parse()
            .map_err(|e| QaError::new(format!("invalid timestamp {s:?}: {e}")))?;
        Ok(ts.as_millisecond())
    };
    assert_eq!(
        parse_ms(&preserved_event["starts_at"])?,
        parse_ms(&own_event["starts_at"])?
    );
    assert_eq!(
        parse_ms(&preserved_event["ends_at"])?,
        parse_ms(&own_event["ends_at"])?
    );

    for actor in [&users[1], &admin] {
        let other_events = checked(
            actor
                .client
                .from("personal_events")
                .select("id")
                .eq("id", &own_event_id)
                .execute()
                .await?,
            "Private calendar RLS",
        )?;
        assert_eq!(
            other_events,
            json!([]),
            "Neither another lecturer nor admin can read private appointments"
        );
    }

    assert!(
        users[0]
            .client
            .from("personal_events")
            .insert(json!({
                "user_id": users[1].user_id,
                "title": "Forged owner",
                "starts_at": "2030-01-01T10:00:00Z",
                "ends_at": "2030-01-01T11:00:00Z",
            }))
            .execute()
            .await?
            .error
            .is_some(),
        "Forged event ownership rejected"
    );

    let admin_create = admin
        .client
        .rpc("create_job", json!({ "p_payload": {} }))
        .await?;
    assert!(
        admin_create.error.is_some(),
        "Admin mutation with password-only password-only AAL1 session is rejected"
    );

    let all_roles = checked(
        users[0]
            .client
            .from("user_roles")
            .select("*")
            .execute()
            .await?,
        "Read own roles",
    )?;
    assert!(
        all_roles
            .as_array()
            .ok_or_else(|| QaError::new("user_roles array"))?
            .iter()
            .all(|role| role.get("user_id").and_then(Value::as_str) == Some(&users[0].user_id)),
        "Other actors roles remain private"
    );

    // Remove only this script's UUID-scoped local fixtures after assertions, keeping the
    // development dashboard free of race-test offers and distant calendar allocations.
    let rooms = checked(
        service
            .from("chat_rooms")
            .select("id")
            .eq("job_id", &job_id)
            .execute()
            .await?,
        "Read local test room",
    )?;
    if let Some(rooms_arr) = rooms.as_array() {
        for room in rooms_arr {
            if let Some(room_id) = room.get("id").and_then(Value::as_str) {
                checked(
                    service
                        .from("chat_members")
                        .delete()
                        .eq("room_id", room_id)
                        .execute()
                        .await?,
                    "Remove own test membership",
                )?;
            }
        }
    }
    checked(
        service
            .from("chat_rooms")
            .delete()
            .eq("job_id", &job_id)
            .execute()
            .await?,
        "Remove own test room",
    )?;
    checked(
        service
            .from("notifications")
            .delete()
            .eq("resource_id", &claim_id)
            .execute()
            .await?,
        "Remove own test notification",
    )?;
    checked(
        service
            .from("claim_events")
            .delete()
            .eq("claim_id", &claim_id)
            .execute()
            .await?,
        "Remove own test claim event",
    )?;
    checked(
        service
            .from("assignment_sessions")
            .delete()
            .eq("claim_id", &claim_id)
            .execute()
            .await?,
        "Remove own test allocations",
    )?;
    checked(
        service
            .from("job_claims")
            .delete()
            .eq("id", &claim_id)
            .execute()
            .await?,
        "Remove own test claim",
    )?;
    checked(
        service
            .from("job_sessions")
            .delete()
            .eq("job_id", &job_id)
            .execute()
            .await?,
        "Remove own test sessions",
    )?;
    checked(
        service
            .from("jobs")
            .delete()
            .eq("id", &job_id)
            .execute()
            .await?,
        "Remove own test job",
    )?;

    let contract_refs: Vec<&str> = takeover_contracts.iter().map(String::as_str).collect();
    checked(
        service
            .from("contracts")
            .delete()
            .in_list("id", &contract_refs)
            .execute()
            .await?,
        "Remove own test lecturer agreements",
    )?;
    let doc_refs: Vec<&str> = takeover_documents
        .iter()
        .map(|f| f.document_id.as_str())
        .collect();
    let ver_refs: Vec<&str> = takeover_documents
        .iter()
        .map(|f| f.version_id.as_str())
        .collect();
    checked(
        service
            .from("documents")
            .update(json!({ "current_version_id": Value::Null }))
            .in_list("id", &doc_refs)
            .execute()
            .await?,
        "Release own local CV pointers",
    )?;
    checked(
        service
            .from("document_versions")
            .delete()
            .in_list("id", &ver_refs)
            .execute()
            .await?,
        "Remove own local CV versions",
    )?;
    checked(
        service
            .from("documents")
            .delete()
            .in_list("id", &doc_refs)
            .execute()
            .await?,
        "Remove own local CV documents",
    )?;
    checked(
        users[0]
            .client
            .from("personal_events")
            .delete()
            .eq("id", &own_event_id)
            .execute()
            .await?,
        "Remove own test appointment",
    )?;
    checked(
        users[0]
            .client
            .request_json(
                Method::PUT,
                "/auth/v1/user",
                None,
                None,
                Some(json!({ "data": { "role": Value::Null, "roles": Value::Null } })),
            )
            .await?,
        "Clear own forged test metadata",
    )?;

    println!(
        "PASS: real Supabase Auth/REST, 50 parallel claims/one winner, 5 atomic allocations, one notification, idempotent retry, immutable fees/terms, private calendar incl admin, anonymous/participant boundaries, forged-owner/user-metadata/role escalation, admin password-only authentication gate."
    );
    Ok(())
}
