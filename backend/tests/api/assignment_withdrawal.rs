//! Ported from `scripts/assignment-withdrawal-api-check.mjs`.
//! Real Auth/password-only authentication/HTTP withdrawal acceptance, restricted to the canonical owned QA stack.

use std::future::Future;
use std::sync::{Arc, Mutex};

use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};

use crate::qa;
use crate::qa::academy::format_utc_millis;
use crate::qa::api::{TestActor, checked, with_api_fixture};
use crate::qa::util::{QaError, random_uuid};

struct AssignedFixture {
    job: String,
    claim: String,
    snapshot: Value,
}

async fn check_group<F, Fut>(name: &str, checks: &mut usize, run: F) -> Result<(), QaError>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<(), QaError>>,
{
    run().await?;
    println!("PASS {name}");
    *checks += 1;
    Ok(())
}

async fn read_state(
    teacher: &TestActor,
    fixture_item: &AssignedFixture,
) -> Result<(Value, Vec<Value>), QaError> {
    let claim = checked(
        teacher
            .client
            .from("job_claims")
            .select("*")
            .eq("id", &fixture_item.claim)
            .single()
            .execute()
            .await?,
        "read job_claims state",
    )?;
    let sessions_val = checked(
        teacher
            .client
            .from("assignment_sessions")
            .select("*")
            .eq("claim_id", &fixture_item.claim)
            .execute()
            .await?,
        "read assignment_sessions state",
    )?;
    let sessions = sessions_val
        .as_array()
        .cloned()
        .ok_or_else(|| QaError::new("assignment_sessions must return array"))?;
    Ok((claim, sessions))
}

fn find_inbox_item<'a>(inbox: &'a Value, kind: &str, href: &str) -> Option<&'a Value> {
    inbox["items"]
        .as_array()?
        .iter()
        .find(|item| item["kind"].as_str() == Some(kind) && item["href"].as_str() == Some(href))
}

fn count_inbox_items(inbox: &Value, kind: &str, href: &str) -> usize {
    inbox["items"].as_array().map_or(0, |arr| {
        arr.iter()
            .filter(|item| {
                item["kind"].as_str() == Some(kind) && item["href"].as_str() == Some(href)
            })
            .count()
    })
}

#[tokio::test]
async fn api_assignment_withdrawal() {
    if !qa::require_portal_test_mode("api_assignment_withdrawal") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let teacher = fixture.actor("withdrawal-teacher", "lecturer").await?;
        let peer = fixture.actor("withdrawal-peer", "lecturer").await?;
        let admin = fixture.actor("withdrawal-admin", "admin").await?;
        let manager = fixture.actor("withdrawal-management", "management").await?;
        let other = fixture.actor("withdrawal-without-topic", "lecturer").await?;

        fixture.seed_clean_cv(&teacher.id).await?;
        fixture.seed_active_contract(&teacher.id).await?;

        let users = vec![
            teacher.id.clone(),
            peer.id.clone(),
            admin.id.clone(),
            manager.id.clone(),
            other.id.clone(),
        ];
        let jobs = Arc::new(Mutex::new(Vec::<String>::new()));
        let topic = random_uuid();
        let peer_topic = random_uuid();

        // Delete only the explicit fictional resource IDs created by this fixture.
        // Private request ledgers reference claims/accounts and must be removed first.
        {
            let fixture_ref = Arc::clone(&fixture);
            let users = users.clone();
            let jobs = Arc::clone(&jobs);
            let topic = topic.clone();
            let peer_topic = peer_topic.clone();
            fixture.defer(async move {
                let job_ids = {
                    let guard = jobs.lock().expect("jobs mutex");
                    guard.clone()
                };
                let u = users
                    .iter()
                    .map(|id| format!("'{id}'"))
                    .collect::<Vec<_>>()
                    .join(",");
                fixture_ref
                    .sql(&format!(
                        "delete from public.notifications where resource_id in(select id from private.assignment_withdrawals where lecturer_id in({u}));"
                    ))
                    .await?;
                fixture_ref
                    .sql(&format!(
                        "delete from private.assignment_withdrawal_commands where actor_id in({u});\n      delete from private.assignment_withdrawals where lecturer_id in({u});\n      delete from private.job_lifecycle_requests where actor_id in({u});\n      delete from public.notifications where user_id in({u});"
                    ))
                    .await?;
                if !job_ids.is_empty() {
                    let j = job_ids
                        .iter()
                        .map(|id| format!("'{id}'"))
                        .collect::<Vec<_>>()
                        .join(",");
                    fixture_ref
                        .sql(&format!(
                            "delete from public.notifications where resource_id in({j});\n        delete from public.chat_members where room_id in(select id from public.chat_rooms where job_id in({j}));\n        delete from public.chat_rooms where job_id in({j});\n        delete from public.claim_events where claim_id in(select id from public.job_claims where job_id in({j}));\n        delete from public.assignment_sessions where claim_id in(select id from public.job_claims where job_id in({j}));\n        delete from public.job_claims where job_id in({j});\n        delete from public.job_sessions where job_id in({j});\n        delete from public.jobs where id in({j});"
                        ))
                        .await?;
                }
                fixture_ref
                    .sql(&format!(
                        "delete from public.lecturer_topics where topic_id in ('{topic}','{peer_topic}');\n          delete from public.topics where id in ('{topic}','{peer_topic}');"
                    ))
                    .await?;
                Ok(())
            });
        }

        // Distinct unclassified topics share Other Subjects under the current
        // teaching policy. A peer can match the area without the same topic tag.
        let topic_rows: Vec<Value> = [&topic, &peer_topic]
            .into_iter()
            .map(|id| {
                json!({
                    "id": id,
                    "kind": "topic",
                    "label_de": format!("Fiktives Rücktrittsthema {id}"),
                    "label_en": format!("Fictional withdrawal topic {id}"),
                })
            })
            .collect();
        checked(
            fixture
                .service
                .from("topics")
                .insert(Value::Array(topic_rows))
                .execute()
                .await?,
            "Insert withdrawal topics",
        )?;
        checked(
            fixture
                .service
                .from("lecturer_topics")
                .insert(json!([
                    { "user_id": teacher.id, "topic_id": topic },
                    { "user_id": peer.id, "topic_id": peer_topic },
                ]))
                .execute()
                .await?,
            "Insert lecturer_topics",
        )?;

        let mut checks = 0_usize;

        let assigned = |days: i64| {
            let service = fixture.service.clone();
            let teacher = teacher.clone();
            let jobs = Arc::clone(&jobs);
            let topic = topic.clone();
            async move {
                let job = random_uuid();
                {
                    let mut guard = jobs.lock().expect("jobs mutex");
                    guard.push(job.clone());
                }
                checked(
                    service
                        .from("jobs")
                        .insert(json!({
                            "id": job,
                            "title": "Fictional withdrawal acceptance block",
                            "customer_name": "Fictional test academy",
                            "status": "published",
                            "delivery_type": "online",
                            "time_zone": "Europe/Berlin",
                            "amount": 120,
                            "total_amount": 240,
                            "currency": "EUR",
                            "rate_unit": "per_day",
                            "terms": "Immutable fictional withdrawal terms",
                            "requires_contract": false,
                        }))
                        .execute()
                        .await?,
                    "Create scoped withdrawal offer",
                )?;
                checked(
                    service
                        .from("job_requirements")
                        .insert(json!({ "job_id": job, "topic_id": topic }))
                        .execute()
                        .await?,
                    "Require the fixture's teaching topic",
                )?;
                let start = Timestamp::now()
                    .checked_add(SignedDuration::from_hours(days * 24))
                    .map_err(|e| QaError::new(format!("Timestamp arithmetic failed: {e}")))?;
                let sessions: Vec<Value> = (0..2_i64)
                    .map(|index| {
                        let s = start
                            .checked_add(SignedDuration::from_hours(index * 24))
                            .map_err(|e| QaError::new(format!("Session start failed: {e}")))?;
                        let e = s
                            .checked_add(SignedDuration::from_hours(1))
                            .map_err(|e| QaError::new(format!("Session end failed: {e}")))?;
                        Ok(json!({
                            "job_id": job,
                            "starts_at": format_utc_millis((s.as_nanosecond() / 1_000_000) as i64)?,
                            "ends_at": format_utc_millis((e.as_nanosecond() / 1_000_000) as i64)?,
                        }))
                    })
                    .collect::<Result<_, QaError>>()?;
                checked(
                    service
                        .from("job_sessions")
                        .insert(Value::Array(sessions))
                        .execute()
                        .await?,
                    "Create complete withdrawal sessions",
                )?;
                let claim = checked(
                    teacher
                        .client
                        .rpc(
                            "claim_job",
                            json!({
                                "p_job_id": job,
                                "p_idempotency_key": random_uuid(),
                                "p_terms_version": 1,
                            }),
                        )
                        .await?,
                    "Claim complete fixture block through Auth/HTTP",
                )?;
                assert_eq!(claim["status"], "confirmed");
                let claim_id = claim["claim_id"]
                    .as_str()
                    .ok_or_else(|| QaError::new("claim_job missing claim_id"))?
                    .to_owned();
                let snapshot = checked(
                    teacher
                        .client
                        .from("job_claims")
                        .select("*")
                        .eq("id", &claim_id)
                        .single()
                        .execute()
                        .await?,
                    "Read claimed snapshot",
                )?;
                Ok::<AssignedFixture, QaError>(AssignedFixture {
                    job,
                    claim: claim_id,
                    snapshot,
                })
            }
        };

        let direct = assigned(30).await?;
        let direct_request = json!({
            "p_claim_id": direct.claim,
            "p_reason": "",
            "p_request_id": random_uuid(),
        });
        check_group(
            "HTTP direct withdrawal is immediate, retry-safe and preserves the accepted deal",
            &mut checks,
            || async {
                let receipt = checked(
                    teacher
                        .client
                        .rpc("request_assignment_withdrawal", direct_request.clone())
                        .await?,
                    "direct withdrawal",
                )?;
                assert_eq!(receipt["status"], "withdrawn");
                assert_eq!(
                    checked(
                        teacher
                            .client
                            .rpc("request_assignment_withdrawal", direct_request.clone())
                            .await?,
                        "direct withdrawal retry",
                    )?,
                    receipt
                );
                let (actual_claim, actual_sessions) = read_state(&teacher, &direct).await?;
                let mut expected_claim = direct.snapshot.clone();
                expected_claim["status"] = json!("cancelled");
                assert_eq!(actual_claim, expected_claim);
                assert_eq!(actual_sessions.len(), 2);
                assert!(
                    actual_sessions
                        .iter()
                        .all(|item| !item["released_at"].is_null())
                );
                let inbox = checked(
                    teacher.client.rpc_empty("notification_inbox").await?,
                    "teacher notification_inbox",
                )?;
                let expected_href = format!("/jobs/{}", direct.job);
                let note = find_inbox_item(
                    &inbox,
                    "assignment_withdrawal_withdrawn",
                    &expected_href,
                );
                assert_eq!(
                    note.and_then(|n| n["href"].as_str()),
                    Some(expected_href.as_str())
                );
                assert_eq!(
                    count_inbox_items(&inbox, "assignment_withdrawal_withdrawn", &expected_href),
                    1
                );
                Ok(())
            },
        )
        .await?;

        let late = assigned(3).await?;
        let mut application = Value::Null;
        let request_id = random_uuid();
        let request_reason = "Fictional reason requiring private review";
        let request = json!({
            "p_claim_id": late.claim,
            "p_reason": request_reason,
            "p_request_id": request_id,
        });
        check_group(
            "HTTP short notice requires a reason and cannot use the legacy self-cancellation endpoint",
            &mut checks,
            || async {
                assert_eq!(
                    teacher
                        .client
                        .rpc(
                            "request_assignment_withdrawal",
                            json!({
                                "p_claim_id": late.claim,
                                "p_reason": "",
                                "p_request_id": request_id,
                            }),
                        )
                        .await?
                        .error_code(),
                    Some("22023")
                );
                assert_eq!(
                    teacher
                        .client
                        .rpc(
                            "cancel_job_assignment",
                            json!({
                                "p_claim_id": late.claim,
                                "p_reason": "Attempted legacy bypass",
                                "p_request_id": random_uuid(),
                            }),
                        )
                        .await?
                        .error_code(),
                    Some("22023")
                );
                assert_eq!(
                    peer.client
                        .rpc("request_assignment_withdrawal", request.clone())
                        .await?
                        .error_code(),
                    Some("42501")
                );
                application = checked(
                    teacher
                        .client
                        .rpc("request_assignment_withdrawal", request.clone())
                        .await?,
                    "late withdrawal request",
                )?;
                assert_eq!(application["status"], "pending");
                assert_eq!(
                    checked(
                        teacher
                            .client
                            .rpc("request_assignment_withdrawal", request.clone())
                            .await?,
                        "late withdrawal retry",
                    )?,
                    application
                );
                let (actual_claim, actual_sessions) = read_state(&teacher, &late).await?;
                assert_eq!(actual_claim, late.snapshot);
                assert_eq!(actual_sessions.len(), 2);
                assert!(actual_sessions.iter().all(|item| item["released_at"].is_null()));
                let withdrawals = checked(
                    teacher
                        .client
                        .rpc("assignment_withdrawals", json!({ "p_job_id": late.job }))
                        .await?,
                    "teacher assignment_withdrawals",
                )?;
                assert_eq!(withdrawals["claims"][0]["can_withdraw"], json!(false));
                Ok(())
            },
        )
        .await?;

        check_group(
            "HTTP private reasons stay scoped and current job managers can review without MFA",
            &mut checks,
            || async {
                let peer_view = checked(
                    peer.client
                        .rpc("assignment_withdrawals", json!({ "p_job_id": late.job }))
                        .await?,
                    "peer assignment_withdrawals",
                )?;
                assert_eq!(peer_view["items"], json!([]));
                let decision = json!({
                    "p_withdrawal_id": application["id"],
                    "p_approve": true,
                    "p_reason": "Fictional approved review",
                    "p_request_id": random_uuid(),
                });
                assert_eq!(
                    teacher
                        .client
                        .rpc("review_assignment_withdrawal", decision.clone())
                        .await?
                        .error_code(),
                    Some("42501")
                );
                assert_eq!(
                    admin
                        .client
                        .rpc(
                            "review_assignment_withdrawal",
                            json!({
                                "p_withdrawal_id": application["id"],
                                "p_approve": true,
                                "p_reason": "",
                                "p_request_id": random_uuid(),
                            }),
                        )
                        .await?
                        .error_code(),
                    Some("22023")
                );
                assert_eq!(
                    manager
                        .client
                        .rpc(
                            "review_assignment_withdrawal",
                            json!({
                                "p_withdrawal_id": application["id"],
                                "p_approve": true,
                                "p_reason": "",
                                "p_request_id": random_uuid(),
                            }),
                        )
                        .await?
                        .error_code(),
                    Some("22023")
                );
                let review = checked(
                    manager
                        .client
                        .rpc("assignment_withdrawals", json!({ "p_job_id": late.job }))
                        .await?,
                    "manager assignment_withdrawals",
                )?;
                assert_eq!(review["items"][0]["can_review"], json!(true));
                assert_eq!(review["items"][0]["reason"], json!(request_reason));
                let inbox = checked(
                    manager.client.rpc_empty("notification_inbox").await?,
                    "manager notification_inbox",
                )?;
                let expected_href = format!("/jobs/{}", late.job);
                assert_eq!(
                    find_inbox_item(&inbox, "assignment_withdrawal_requested", &expected_href)
                        .and_then(|n| n["href"].as_str()),
                    Some(expected_href.as_str())
                );
                assert_eq!(read_state(&teacher, &late).await?.0, late.snapshot);
                Ok(())
            },
        )
        .await?;

        check_group(
            "HTTP rejection keeps every reserved session and delivers its own inbox receipt",
            &mut checks,
            || async {
                let rejection_reason = "Fictional coverage unavailable; assignment retained";
                let rejection = json!({
                    "p_withdrawal_id": application["id"],
                    "p_approve": false,
                    "p_reason": rejection_reason,
                    "p_request_id": random_uuid(),
                });
                let receipt = checked(
                    manager
                        .client
                        .rpc("review_assignment_withdrawal", rejection.clone())
                        .await?,
                    "manager reject withdrawal",
                )?;
                assert_eq!(receipt["status"], "rejected");
                assert_eq!(
                    checked(
                        manager
                            .client
                            .rpc("review_assignment_withdrawal", rejection)
                            .await?,
                        "manager reject retry",
                    )?,
                    receipt
                );
                let (actual_claim, actual_sessions) = read_state(&teacher, &late).await?;
                assert_eq!(actual_claim, late.snapshot);
                assert!(actual_sessions.iter().all(|item| item["released_at"].is_null()));
                let own = checked(
                    teacher
                        .client
                        .rpc("assignment_withdrawals", json!({ "p_job_id": late.job }))
                        .await?,
                    "teacher assignment_withdrawals after rejection",
                )?;
                assert_eq!(own["items"][0]["review_reason"], json!(rejection_reason));
                assert_eq!(own["claims"][0]["can_withdraw"], json!(true));
                let inbox = checked(
                    teacher.client.rpc_empty("notification_inbox").await?,
                    "teacher notification_inbox after rejection",
                )?;
                let expected_href = format!("/jobs/{}", late.job);
                assert_eq!(
                    find_inbox_item(&inbox, "assignment_withdrawal_rejected", &expected_href)
                        .and_then(|n| n["href"].as_str()),
                    Some(expected_href.as_str())
                );
                assert_eq!(
                    manager
                        .client
                        .rpc(
                            "review_assignment_withdrawal",
                            json!({
                                "p_withdrawal_id": application["id"],
                                "p_approve": true,
                                "p_reason": rejection_reason,
                                "p_request_id": random_uuid(),
                            }),
                        )
                        .await?
                        .error_code(),
                    Some("40001")
                );
                Ok(())
            },
        )
        .await?;

        check_group(
            "HTTP a new reviewed application can release the entire unchanged deal once",
            &mut checks,
            || async {
                let second = checked(
                    teacher
                        .client
                        .rpc(
                            "request_assignment_withdrawal",
                            json!({
                                "p_claim_id": late.claim,
                                "p_reason": request_reason,
                                "p_request_id": random_uuid(),
                            }),
                        )
                        .await?,
                    "second withdrawal application",
                )?;
                assert_ne!(second["id"], application["id"]);
                let approval = json!({
                    "p_withdrawal_id": second["id"],
                    "p_approve": true,
                    "p_reason": "Fictional replacement coverage confirmed",
                    "p_request_id": random_uuid(),
                });
                let receipt = checked(
                    admin
                        .client
                        .rpc("review_assignment_withdrawal", approval.clone())
                        .await?,
                    "admin approve withdrawal",
                )?;
                assert_eq!(receipt["status"], "approved");
                assert_eq!(
                    checked(
                        admin
                            .client
                            .rpc("review_assignment_withdrawal", approval)
                            .await?,
                        "admin approve retry",
                    )?,
                    receipt
                );
                let (actual_claim, actual_sessions) = read_state(&teacher, &late).await?;
                let mut expected_claim = late.snapshot.clone();
                expected_claim["status"] = json!("cancelled");
                assert_eq!(actual_claim, expected_claim);
                assert!(
                    actual_sessions
                        .iter()
                        .all(|item| !item["released_at"].is_null())
                );
                let inbox = checked(
                    teacher.client.rpc_empty("notification_inbox").await?,
                    "teacher notification_inbox after approval",
                )?;
                let expected_href = format!("/jobs/{}", late.job);
                assert_eq!(
                    find_inbox_item(&inbox, "assignment_withdrawal_approved", &expected_href)
                        .and_then(|n| n["href"].as_str()),
                    Some(expected_href.as_str())
                );
                let receipt_id = receipt["id"]
                    .as_str()
                    .ok_or_else(|| QaError::new("receipt missing id"))?;
                let notices = checked(
                    fixture
                        .service
                        .from("notifications")
                        .select("kind")
                        .eq("user_id", &teacher.id)
                        .eq("resource_id", receipt_id)
                        .execute()
                        .await?,
                    "read teacher approval notifications",
                )?;
                assert_eq!(
                    notices
                        .as_array()
                        .map_or(0, |arr| arr
                            .iter()
                            .filter(|item| item["kind"].as_str() == Some("assignment_withdrawal_approved"))
                            .count()),
                    1
                );
                let job = checked(
                    fixture
                        .service
                        .from("jobs")
                        .select("status")
                        .eq("id", &late.job)
                        .single()
                        .execute()
                        .await?,
                    "read reopened job",
                )?;
                assert_eq!(job["status"], "published");
                let user_refs: Vec<&str> = users.iter().map(String::as_str).collect();
                let reopened = checked(
                    fixture
                        .service
                        .from("notifications")
                        .select("user_id,read_at")
                        .eq("kind", "job_reopened")
                        .eq("resource_id", &late.job)
                        // Other matching lecturers may exist in the retained-data
                        // baseline. Assert the complete set of this fixture's actors.
                        .in_list("user_id", &user_refs)
                        .execute()
                        .await?,
                    "read job_reopened notifications",
                )?;
                let reopened_arr = reopened
                    .as_array()
                    .ok_or_else(|| QaError::new("reopened notifications must be array"))?;
                let mut actual_reopened_users: Vec<String> = reopened_arr
                    .iter()
                    .filter_map(|n| n["user_id"].as_str().map(str::to_owned))
                    .collect();
                actual_reopened_users.sort();
                let mut expected_reopened_users = vec![peer.id.clone(), teacher.id.clone()];
                expected_reopened_users.sort();
                assert_eq!(actual_reopened_users, expected_reopened_users);
                assert!(reopened_arr.iter().all(|notice| notice["read_at"].is_null()));

                let foreign_inbox = checked(
                    other.client.rpc_empty("notification_inbox").await?,
                    "other notification_inbox",
                )?;
                assert!(
                    !foreign_inbox["items"]
                        .as_array()
                        .is_some_and(|arr| arr.iter().any(|item| {
                            item["kind"].as_str() == Some("job_reopened")
                                && item["href"].as_str() == Some(expected_href.as_str())
                        }))
                );
                Ok(())
            },
        )
        .await?;

        println!("{checks} actual Auth/password-only authentication/HTTP withdrawal groups passed.");
        Ok(())
    })
    .await
    .expect("api_assignment_withdrawal failed");
}
