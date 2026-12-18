//! Ported from `scripts/jobs-lifecycle-api-check.mjs`.
//! Real Auth/password-only authentication/REST lifecycle proof; scoped to the canonical disposable stack.

use crate::qa::api::{checked, with_api_fixture};
use crate::qa::db::q;
use crate::qa::require_portal_test_mode;
use crate::qa::util::{QaError, random_uuid};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

fn quoted_csv<'a>(ids: impl IntoIterator<Item = &'a str>) -> String {
    ids.into_iter().map(q).collect::<Vec<_>>().join(",")
}

fn required_str<'a>(val: &'a Value, label: &str) -> Result<&'a str, QaError> {
    val.as_str()
        .ok_or_else(|| QaError::new(format!("{label}: expected string, got {val}")))
}

fn req_payload(job: &str, action: &str, version: i64, payload: Value, key: &str) -> Value {
    json!({
        "p_job_id": job,
        "p_action": action,
        "p_expected_version": version,
        "p_request_id": key,
        "p_payload": payload,
    })
}

fn push_unique(list: &Arc<Mutex<Vec<String>>>, id: String) {
    let mut guard = list.lock().expect("id list mutex");
    if !guard.contains(&id) {
        guard.push(id);
    }
}

#[tokio::test]
async fn api_jobs_lifecycle() {
    if !require_portal_test_mode("api_jobs_lifecycle") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let manager = fixture.actor("lifecycle-manager", "admin").await?;
        let teacher = fixture.actor("lifecycle-teacher", "lecturer").await?;
        let peer = fixture.actor("lifecycle-peer", "lecturer").await?;
        let learner = fixture.actor("lifecycle-learner", "participant").await?;

        let (cv1, cv2, c1, c2) = tokio::join!(
            fixture.seed_clean_cv(&teacher.id),
            fixture.seed_clean_cv(&peer.id),
            fixture.seed_active_contract(&teacher.id),
            fixture.seed_active_contract(&peer.id),
        );
        cv1?;
        cv2?;
        c1?;
        c2?;

        let users = vec![
            manager.id.clone(),
            teacher.id.clone(),
            peer.id.clone(),
            learner.id.clone(),
        ];
        let jobs: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let runs: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let templates: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let organisations: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let topic = random_uuid();

        {
            let cleanup_fixture = Arc::clone(&fixture);
            let cleanup_users = users.clone();
            let jobs_ref = Arc::clone(&jobs);
            let runs_ref = Arc::clone(&runs);
            let templates_ref = Arc::clone(&templates);
            let orgs_ref = Arc::clone(&organisations);
            let topic_id = topic.clone();

            fixture.defer(async move {
                let local_jobs = { jobs_ref.lock().expect("jobs mutex").clone() };
                let local_runs = { runs_ref.lock().expect("runs mutex").clone() };
                let local_templates = { templates_ref.lock().expect("templates mutex").clone() };
                let local_orgs = { orgs_ref.lock().expect("organisations mutex").clone() };

                let ids = quoted_csv(cleanup_users.iter().map(String::as_str));
                cleanup_fixture
                    .sql(&format!(
                        "delete from private.job_lifecycle_requests where actor_id in({ids});delete from public.notifications where user_id in({ids});"
                    ))
                    .await?;

                if !local_jobs.is_empty() {
                    let j = quoted_csv(local_jobs.iter().map(String::as_str));
                    cleanup_fixture
                        .sql(&format!(
                            "delete from public.chat_members where room_id in(select id from public.chat_rooms where job_id in({j}));delete from public.chat_rooms where job_id in({j});delete from public.claim_events where claim_id in(select id from public.job_claims where job_id in({j}));delete from public.assignment_sessions where claim_id in(select id from public.job_claims where job_id in({j}));delete from public.job_claims where job_id in({j});delete from public.job_sessions where job_id in({j});delete from public.job_requirements where job_id in({j});delete from public.jobs where id in({j});"
                        ))
                        .await?;
                }
                if !local_runs.is_empty() {
                    let run_refs: Vec<&str> = local_runs.iter().map(String::as_str).collect();
                    checked(
                        cleanup_fixture
                            .service
                            .from("course_sessions")
                            .delete()
                            .in_list("course_run_id", &run_refs)
                            .execute()
                            .await?,
                        "Clean own lifecycle sessions",
                    )?;
                    checked(
                        cleanup_fixture
                            .service
                            .from("course_runs")
                            .delete()
                            .in_list("id", &run_refs)
                            .execute()
                            .await?,
                        "Clean own lifecycle runs",
                    )?;
                }
                if !local_templates.is_empty() {
                    let tpl_refs: Vec<&str> =
                        local_templates.iter().map(String::as_str).collect();
                    checked(
                        cleanup_fixture
                            .service
                            .from("course_templates")
                            .delete()
                            .in_list("id", &tpl_refs)
                            .execute()
                            .await?,
                        "Clean own lifecycle templates",
                    )?;
                }
                if !local_orgs.is_empty() {
                    let org_refs: Vec<&str> = local_orgs.iter().map(String::as_str).collect();
                    checked(
                        cleanup_fixture
                            .service
                            .from("organisations")
                            .delete()
                            .in_list("id", &org_refs)
                            .execute()
                            .await?,
                        "Clean own lifecycle organisations",
                    )?;
                }
                cleanup_fixture
                    .sql(&format!(
                        "delete from public.lecturer_topics where topic_id={t};\n          delete from public.topics where id={t};",
                        t = q(&topic_id)
                    ))
                    .await?;
                Ok(())
            });
        }

        // Both fixture lecturers satisfy the reopened job's topic requirement.
        checked(
            fixture
                .service
                .from("topics")
                .insert(json!({
                    "id": topic,
                    "kind": "topic",
                    "label_de": format!("Fiktives Auftragsthema {topic}"),
                    "label_en": format!("Fictional lifecycle topic {topic}"),
                }))
                .execute()
                .await?,
            "Insert lifecycle topic",
        )?;
        checked(
            fixture
                .service
                .from("lecturer_topics")
                .insert(json!([
                    { "user_id": teacher.id, "topic_id": topic },
                    { "user_id": peer.id, "topic_id": topic },
                ]))
                .execute()
                .await?,
            "Insert lecturer_topics",
        )?;

        fixture.password_only(&manager.client).await?;

        let payload = json!({
            "title": "Fictional actual lifecycle API",
            "customer_name": "Fictional lifecycle API customer",
            "delivery_type": "online",
            "time_zone": "Europe/Berlin",
            "status": "published",
            "amount": 100,
            "total_amount": 200,
            "currency": "EUR",
            "rate_unit": "per_day",
            "terms": "Actual accepted fictional terms",
            "topic_ids": [topic],
            "sessions": [
                { "starts_at": "2048-01-10T08:00:00Z", "ends_at": "2048-01-10T09:00:00Z" },
                { "starts_at": "2048-01-11T08:00:00Z", "ends_at": "2048-01-11T09:00:00Z" },
            ],
        });
        let job_val = checked(
            manager
                .client
                .rpc("create_job", json!({ "p_payload": payload }))
                .await?,
            "Create real lifecycle offer",
        )?;
        let job = required_str(&job_val, "create_job")?.to_owned();
        jobs.lock().expect("jobs mutex").push(job.clone());

        let track = |id: &str| {
            let service = fixture.service.clone();
            let runs = Arc::clone(&runs);
            let templates = Arc::clone(&templates);
            let organisations = Arc::clone(&organisations);
            let job_id = id.to_owned();
            async move {
                let j = checked(
                    service
                        .from("jobs")
                        .select("course_run_id")
                        .eq("id", &job_id)
                        .single()
                        .execute()
                        .await?,
                    "Read own fixture run",
                )?;
                let run_id = required_str(&j["course_run_id"], "course_run_id")?.to_owned();
                push_unique(&runs, run_id.clone());
                let r = checked(
                    service
                        .from("course_runs")
                        .select("template_id,organisation_id")
                        .eq("id", &run_id)
                        .single()
                        .execute()
                        .await?,
                    "Read own fixture source",
                )?;
                let template_id = required_str(&r["template_id"], "template_id")?.to_owned();
                push_unique(&templates, template_id);
                if let Some(org_id) = r["organisation_id"].as_str()
                    && !org_id.is_empty()
                {
                    push_unique(&organisations, org_id.to_owned());
                }
                Ok::<(), QaError>(())
            }
        };

        track(&job).await?;

        let offers = checked(
            teacher.client.rpc_empty("job_offers").await?,
            "Read scoped lecturer offers",
        )?;
        let original = offers
            .as_array()
            .and_then(|arr| arr.iter().find(|offer| offer["id"].as_str() == Some(&job)))
            .cloned()
            .ok_or_else(|| {
                QaError::new("Published offer is available through the scoped lecturer API")
            })?;
        assert_eq!(
            original["customer_name"], "",
            "Customer identity stays hidden before its reveal window"
        );
        assert!(
            !original
                .as_object()
                .is_some_and(|m| m.contains_key("course_run_id")),
            "Hidden customer linkage is omitted"
        );

        let claim = checked(
            teacher
                .client
                .rpc(
                    "claim_job",
                    json!({
                        "p_job_id": job,
                        "p_idempotency_key": random_uuid(),
                        "p_terms_version": original["terms_version"],
                    }),
                )
                .await?,
            "Claim entire block",
        )?;
        assert_eq!(claim["status"], "confirmed");
        let claim_id = required_str(&claim["claim_id"], "claim_id")?.to_owned();

        let snapshot = checked(
            teacher
                .client
                .from("job_claims")
                .select("*")
                .eq("id", &claim_id)
                .single()
                .execute()
                .await?,
            "Read own accepted snapshot",
        )?;

        assert_eq!(
            peer.client
                .rpc(
                    "cancel_job_assignment",
                    json!({
                        "p_claim_id": claim_id,
                        "p_reason": "Forbidden foreign cancellation",
                        "p_request_id": random_uuid(),
                    }),
                )
                .await?
                .error_code(),
            Some("42501")
        );
        assert_eq!(
            learner
                .client
                .rpc("job_lifecycle", json!({ "p_job_id": job }))
                .await?
                .error_code(),
            Some("42501")
        );

        let room = checked(
            fixture
                .service
                .from("chat_rooms")
                .select("id")
                .eq("job_id", &job)
                .single()
                .execute()
                .await?,
            "Read own room fixture",
        )?;
        let room_id = required_str(&room["id"], "room.id")?.to_owned();
        let before_rooms = checked(
            teacher.client.rpc_empty("chat_rooms_list").await?,
            "Before cancellation course membership",
        )?;
        assert!(
            before_rooms
                .as_array()
                .is_some_and(|arr| arr.iter().any(|r| r["id"].as_str() == Some(&room_id)))
        );

        let cancellation = json!({
            "p_claim_id": claim_id,
            "p_reason": "Fictional lecturer availability changed",
            "p_request_id": random_uuid(),
        });
        assert_eq!(
            checked(
                teacher
                    .client
                    .rpc("cancel_job_assignment", cancellation.clone())
                    .await?,
                "Actually cancel future block",
            )?,
            claim["claim_id"]
        );
        assert_eq!(
            checked(
                teacher
                    .client
                    .rpc("cancel_job_assignment", cancellation.clone())
                    .await?,
                "Retry exact cancellation",
            )?,
            claim["claim_id"]
        );

        let mut expected_cancelled = snapshot.clone();
        if let Some(obj) = expected_cancelled.as_object_mut() {
            obj.insert("status".to_owned(), json!("cancelled"));
        }
        assert_eq!(
            checked(
                teacher
                    .client
                    .from("job_claims")
                    .select("*")
                    .eq("id", &claim_id)
                    .single()
                    .execute()
                    .await?,
                "Retained accepted snapshot",
            )?,
            expected_cancelled
        );

        let after_rooms = checked(
            teacher.client.rpc_empty("chat_rooms_list").await?,
            "Removed course room",
        )?;
        assert!(
            !after_rooms
                .as_array()
                .is_some_and(|arr| arr.iter().any(|r| r["id"].as_str() == Some(&room_id)))
        );
        assert_eq!(
            teacher
                .client
                .rpc("chat_messages", json!({ "p_room_id": room_id }))
                .await?
                .error_code(),
            Some("42501"),
            "Old valid token loses course messages"
        );

        let old_allocations = checked(
            teacher
                .client
                .from("assignment_sessions")
                .select("*")
                .eq("claim_id", &claim_id)
                .execute()
                .await?,
            "Exact released allocation bytes",
        )?;
        let old_alloc_arr = old_allocations
            .as_array()
            .ok_or_else(|| QaError::new("oldAllocations should be an array"))?;
        assert_eq!(old_alloc_arr.len(), 2);
        assert!(
            old_alloc_arr
                .iter()
                .all(|s| !s["released_at"].is_null())
        );

        let meta = checked(
            manager
                .client
                .rpc("job_lifecycle", json!({ "p_job_id": job }))
                .await?,
            "Manager sees audited cancellation",
        )?;
        let cancelled_event = meta["claims"][0]["events"]
            .as_array()
            .and_then(|arr| arr.iter().find(|e| e["type"].as_str() == Some("cancelled")))
            .ok_or_else(|| QaError::new("Missing cancelled event in job_lifecycle"))?;
        assert_eq!(cancelled_event["reason"], cancellation["p_reason"]);

        assert!(
            manager
                .client
                .rpc(
                    "set_job_status",
                    json!({
                        "p_job_id": job,
                        "p_status": "published",
                    }),
                )
                .await?
                .error
                .is_some(),
            "Legacy API cannot silently reopen accepted history"
        );

        let released_job = checked(
            fixture
                .service
                .from("jobs")
                .select("status")
                .eq("id", &job)
                .single()
                .execute()
                .await?,
            "Eligible released offer returns to the marketplace",
        )?;
        assert_eq!(released_job["status"], "published");

        let user_refs: Vec<&str> = users.iter().map(String::as_str).collect();
        let reopened_notices = checked(
            fixture
                .service
                .from("notifications")
                .select("user_id")
                .eq("kind", "job_reopened")
                .eq("resource_id", &job)
                // Retained accounts may also qualify through the same subject area.
                .in_list("user_id", &user_refs)
                .execute()
                .await?,
            "Only eligible fixture actors receive the release notice",
        )?;
        let mut actual_notice_users: Vec<String> = reopened_notices
            .as_array()
            .ok_or_else(|| QaError::new("reopenedNotices should be an array"))?
            .iter()
            .filter_map(|n| n["user_id"].as_str().map(str::to_owned))
            .collect();
        actual_notice_users.sort();
        let mut expected_notice_users = vec![peer.id.clone(), teacher.id.clone()];
        expected_notice_users.sort();
        assert_eq!(actual_notice_users, expected_notice_users);

        assert_eq!(
            checked(
                peer.client
                    .rpc("job_lifecycle", json!({ "p_job_id": job }))
                    .await?,
                "Published job does not leak peer history",
            )?["claims"],
            json!([])
        );

        let replacement = checked(
            peer.client
                .rpc(
                    "claim_job",
                    json!({
                        "p_job_id": job,
                        "p_idempotency_key": random_uuid(),
                        "p_terms_version": original["terms_version"],
                    }),
                )
                .await?,
            "Replace with real second lecturer",
        )?;
        assert_eq!(replacement["status"], "confirmed");
        let replacement_claim_id =
            required_str(&replacement["claim_id"], "replacement.claim_id")?;
        let replacement_sessions = checked(
            peer.client
                .from("assignment_sessions")
                .select("id")
                .eq("claim_id", replacement_claim_id)
                .execute()
                .await?,
            "Entire replacement block",
        )?;
        assert_eq!(
            replacement_sessions
                .as_array()
                .map_or(0, Vec::len),
            2
        );

        let current = checked(
            manager
                .client
                .rpc("job_lifecycle", json!({ "p_job_id": job }))
                .await?,
            "Refresh current lifecycle revision",
        )?;
        let current_version = current["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("current.version must be integer"))?;
        let copy_args = req_payload(
            &job,
            "duplicate",
            current_version,
            json!({ "title": "Fictional actual copied lifecycle offer" }),
            &random_uuid(),
        );
        let copy_val = checked(
            manager
                .client
                .rpc("manage_job_offer", copy_args.clone())
                .await?,
            "Duplicate to safe new draft",
        )?;
        let copy = required_str(&copy_val, "duplicate job id")?.to_owned();
        jobs.lock().expect("jobs mutex").push(copy.clone());
        track(&copy).await?;

        assert_eq!(
            checked(
                manager
                    .client
                    .rpc("manage_job_offer", copy_args)
                    .await?,
                "Retry same copy",
            )?,
            copy_val
        );

        let copied = checked(
            fixture
                .service
                .from("jobs")
                .select("status")
                .eq("id", &copy)
                .single()
                .execute()
                .await?,
            "Copied publication boundary",
        )?;
        assert_eq!(copied["status"], "draft");

        let copied_claims = checked(
            fixture
                .service
                .from("job_claims")
                .select("id")
                .eq("job_id", &copy)
                .execute()
                .await?,
            "No copied assignment",
        )?;
        assert_eq!(copied_claims.as_array().map_or(0, Vec::len), 0);

        let copy_state = checked(
            manager
                .client
                .rpc("job_lifecycle", json!({ "p_job_id": copy }))
                .await?,
            "Copied revision",
        )?;
        let copy_version = copy_state["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("copyState.version must be integer"))?;
        checked(
            manager
                .client
                .rpc(
                    "manage_job_offer",
                    req_payload(
                        &copy,
                        "edit",
                        copy_version,
                        json!({
                            "title": "Edited actual draft",
                            "claim_deadline": "2047-12-01T12:00:00Z",
                        }),
                        &random_uuid(),
                    ),
                )
                .await?,
            "Edit deadline and title",
        )?;

        assert_eq!(
            manager
                .client
                .rpc(
                    "manage_job_offer",
                    req_payload(
                        &copy,
                        "edit",
                        copy_version,
                        json!({ "title": "Stale overwrite" }),
                        &random_uuid(),
                    ),
                )
                .await?
                .error_code(),
            Some("40001")
        );

        checked(
            fixture
                .service
                .from("profiles")
                .update(json!({ "active": false }))
                .eq("id", &teacher.id)
                .execute()
                .await?,
            "Suspend actual existing actor",
        )?;
        assert_eq!(
            teacher
                .client
                .rpc("job_lifecycle", json!({ "p_job_id": job }))
                .await?
                .error_code(),
            Some("42501")
        );

        println!(
            "PASS: actual Auth/password-only authentication/REST job lifecycle: complete-block cancellation/reopen/reclaim, exact immutable snapshots/released intervals, foreign/learner/stale/suspended denial, old-token chat revocation, reasoned history and safe idempotent draft copy."
        );
        Ok(())
    })
    .await
    .expect("api_jobs_lifecycle failed");
}
