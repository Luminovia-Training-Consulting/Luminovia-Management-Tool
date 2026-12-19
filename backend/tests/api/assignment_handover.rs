//! Ported from `scripts/assignment-handover-api-check.mjs`.
//! Real Auth/REST: retired waitlist compatibility and consented full-block substitution.

use std::collections::HashSet;
use std::sync::Arc;

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::api::{checked, with_api_fixture};
use crate::qa::contracts::assert_lms_response;
use crate::qa::db::q;
use crate::qa::util::random_uuid;

fn has_exact_keys(val: &Value, expected: &[&str]) -> bool {
    let Some(obj) = val.as_object() else {
        return false;
    };
    let mut keys: Vec<&str> = obj.keys().map(String::as_str).collect();
    keys.sort_unstable();
    keys == expected
}

#[tokio::test]
async fn api_assignment_handover() {
    if !qa::require_portal_test_mode("api_assignment_handover") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let original = fixture.actor("handover-original", "lecturer").await?;
        let replacement = fixture.actor("handover-replacement", "lecturer").await?;
        let peer = fixture.actor("handover-peer", "lecturer").await?;
        let participant = fixture
            .actor("handover-private-peer", "participant")
            .await?;
        let admin = fixture.actor("handover-admin", "admin").await?;

        fixture.seed_clean_cv(&original.id).await?;
        fixture.seed_clean_cv(&replacement.id).await?;
        fixture.seed_active_contract(&original.id).await?;
        let replacement_contract = fixture.seed_active_contract(&replacement.id).await?;

        let users = vec![
            original.id.clone(),
            replacement.id.clone(),
            peer.id.clone(),
            participant.id.clone(),
            admin.id.clone(),
        ];
        let job = random_uuid();
        let private_job = random_uuid();
        let topic = random_uuid();

        {
            let fixture_cleanup = Arc::clone(&fixture);
            let job = job.clone();
            let private_job = private_job.clone();
            let topic = topic.clone();
            let users = users.clone();
            fixture.defer(async move {
                let users_sql = users.iter().map(|u| q(u)).collect::<Vec<_>>().join(",");
                fixture_cleanup
                    .sql(&format!(
                        "delete
                   from private.job_substitutions
                   where job_id = {job_q};
    delete from private.job_lifecycle_requests where actor_id in({users_sql});
    delete from public.notifications where user_id in({users_sql});
    delete from public.claim_events where claim_id in(select id from public.job_claims where job_id={job_q});
    delete from public.chat_members where room_id in(select id from public.chat_rooms where job_id={job_q});
    delete from public.chat_rooms where job_id={job_q};
    delete from public.assignment_sessions where claim_id in(select id from public.job_claims where job_id={job_q});
    delete from private.claim_revenue_ledger where job_id={job_q};
    delete from public.job_claims where job_id={job_q};
    delete from public.job_requirements where job_id={job_q};
    delete from public.job_sessions where job_id={job_q};
    delete from public.jobs where id in({job_q},{priv_q});
    delete from public.lecturer_topics where topic_id={topic_q};
    delete from public.topics where id={topic_q};",
                        job_q = q(&job),
                        priv_q = q(&private_job),
                        topic_q = q(&topic),
                    ))
                    .await?;
                Ok(())
            });
        }

        // A harmless repeated leave must not become a service-definer job-title or
        // existence oracle. Operational lecturers receive the same minimal receipt
        // for private and unknown IDs; retired participants have no API access.
        checked(
            fixture
                .service
                .from("jobs")
                .insert(json!({
                    "id": private_job,
                    "title": "Fictional confidential draft; never return through waitlist leave",
                    "customer_name": "Fictional private academy",
                    "delivery_type": "online",
                    "status": "draft",
                    "amount": 1,
                    "total_amount": 1,
                    "currency": "EUR",
                    "rate_unit": "fixed_total",
                    "terms": "Fictional private draft agreement",
                    "requires_contract": false,
                }))
                .execute()
                .await?,
            "Insert private draft job",
        )?;

        assert_eq!(
            checked(
                peer.client
                    .from("jobs")
                    .select("id,title")
                    .eq("id", &private_job)
                    .execute()
                    .await?,
                "Peer cannot read draft job",
            )?,
            json!([])
        );

        for id in [private_job.clone(), random_uuid()] {
            assert_eq!(
                checked(
                    peer.client
                        .rpc(
                            "set_job_waitlist",
                            json!({
                                "p_job_id": id,
                                "p_join": false,
                            }),
                        )
                        .await?,
                    "Waitlist leave minimal receipt",
                )?,
                json!({
                    "job_id": id,
                    "title": "",
                    "joined": false,
                    "can_join": false,
                    "available": false,
                })
            );
            assert_eq!(
                participant
                    .client
                    .rpc(
                        "set_job_waitlist",
                        json!({
                            "p_job_id": id,
                            "p_join": false,
                        }),
                    )
                    .await?
                    .error_code(),
                Some("42501")
            );
        }

        assert_eq!(
            participant
                .client
                .from("jobs")
                .select("id,title")
                .eq("id", &private_job)
                .execute()
                .await?
                .error_code(),
            Some("42501")
        );

        checked(
            fixture
                .service
                .from("topics")
                .insert(json!({
                    "id": topic,
                    "kind": "topic",
                    "label_de": "Fiktives API-Vertretungsthema",
                    "label_en": "Fictional API substitution topic",
                }))
                .execute()
                .await?,
            "Insert topic",
        )?;
        let topic_rows: Vec<Value> = [&original.id, &replacement.id, &peer.id]
            .into_iter()
            .map(|user_id| {
                json!({
                    "user_id": user_id,
                    "topic_id": topic,
                    "verified": true,
                })
            })
            .collect();
        checked(
            fixture
                .service
                .from("lecturer_topics")
                .insert(Value::Array(topic_rows))
                .execute()
                .await?,
            "Insert lecturer_topics",
        )?;
        checked(
            fixture
                .service
                .from("jobs")
                .insert(json!({
                    "id": job,
                    "title": "Fictional API whole-block substitution",
                    "customer_name": "Fictional API customer",
                    "delivery_type": "online",
                    "location": "https://example.invalid/course",
                    "status": "published",
                    "amount": 101,
                    "total_amount": 505,
                    "currency": "EUR",
                    "rate_unit": "per_day",
                    "terms": "Immutable fictional API assignment terms",
                    "requires_contract": false,
                }))
                .execute()
                .await?,
            "Insert published job",
        )?;
        let session_rows: Vec<Value> = (0..5)
            .map(|n| {
                let day = n + 1;
                json!({
                    "job_id": job,
                    "starts_at": format!("2048-05-{day:02}T08:00:00Z"),
                    "ends_at": format!("2048-05-{day:02}T14:00:00Z"),
                })
            })
            .collect();
        checked(
            fixture
                .service
                .from("job_sessions")
                .insert(Value::Array(session_rows))
                .execute()
                .await?,
            "Insert job sessions",
        )?;
        checked(
            fixture
                .service
                .from("job_requirements")
                .insert(json!({ "job_id": job, "topic_id": topic }))
                .execute()
                .await?,
            "Insert job requirement",
        )?;

        let source = checked(
            original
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
            "Original claims job",
        )?;
        assert_eq!(source["status"], "confirmed");
        let source_claim_id = source["claim_id"]
            .as_str()
            .ok_or_else(|| QaError::new("source.claim_id must be string"))?
            .to_owned();

        let mut join_handles = Vec::with_capacity(10);
        for _ in 0..10 {
            let client = replacement.client.clone();
            let job_id = job.clone();
            join_handles.push(tokio::spawn(async move {
                client
                    .rpc(
                        "set_job_waitlist",
                        json!({
                            "p_job_id": job_id,
                            "p_join": true,
                        }),
                    )
                    .await
            }));
        }
        let mut joins = Vec::with_capacity(10);
        for handle in join_handles {
            joins.push(
                handle
                    .await
                    .map_err(|e| QaError::new(format!("join task panicked: {e}")))??,
            );
        }
        assert!(
            joins
                .iter()
                .all(|result| result.error_code() == Some("0A000"))
        );

        assert_eq!(
            fixture
                .sql(&format!(
                    "select count(*) from private.job_waitlist where job_id={}",
                    q(&job)
                ))
                .await?,
            "0"
        );

        // Model an entry carried into this release, rather than exercising a
        // disabled enrolment path. Successful substitution used to clean it up.
        fixture
            .sql(&format!(
                "insert into private.job_waitlist(job_id,user_id) values({},{})",
                q(&job),
                q(&replacement.id)
            ))
            .await?;

        let status = checked(
            replacement
                .client
                .rpc("job_waitlist", json!({ "p_job_id": job }))
                .await?,
            "Read job_waitlist status",
        )?;
        assert_lms_response("job_waitlist", &status)?;
        assert_eq!(status["can_join"], false);
        assert_eq!(status["available"], false);

        let interest = checked(
            replacement.client.rpc_empty("my_job_waitlist").await?,
            "Read my_job_waitlist",
        )?;
        assert_lms_response("my_job_waitlist", &interest)?;
        assert!(
            interest
                .as_array()
                .is_some_and(|arr| arr.iter().any(|item| {
                    item["job_id"] == job && item["joined"].as_bool() == Some(true)
                }))
        );

        assert_eq!(
            fixture
                .sql(&format!(
                    "select count(*) from private.job_waitlist where job_id={}",
                    q(&job)
                ))
                .await?,
            "1"
        );
        assert_eq!(
            fixture
                .sql(&format!(
                    "select count(*) from public.assignment_sessions where lecturer_id={}",
                    q(&replacement.id)
                ))
                .await?,
            "0"
        );

        let candidates = checked(
            original
                .client
                .rpc(
                    "substitution_candidates",
                    json!({ "p_claim_id": source_claim_id }),
                )
                .await?,
            "Original reads substitution_candidates",
        )?;
        assert_lms_response("substitution_candidates", &candidates)?;
        let candidates_arr = candidates
            .as_array()
            .ok_or_else(|| QaError::new("substitution_candidates must return array"))?;
        assert!(
            candidates_arr
                .iter()
                .any(|person| person["id"] == replacement.id)
        );
        assert!(
            candidates_arr
                .iter()
                .all(|person| has_exact_keys(person, &["display_name", "id"]))
        );

        assert_eq!(
            peer.client
                .rpc(
                    "substitution_candidates",
                    json!({ "p_claim_id": source_claim_id }),
                )
                .await?
                .error_code(),
            Some("42501")
        );

        let managed_candidates = checked(
            admin
                .client
                .rpc(
                    "substitution_candidates",
                    json!({ "p_claim_id": source_claim_id }),
                )
                .await?,
            "Admin reads substitution_candidates",
        )?;
        let managed_arr = managed_candidates
            .as_array()
            .ok_or_else(|| QaError::new("admin substitution_candidates must return array"))?;
        assert!(
            managed_arr
                .iter()
                .all(|person| has_exact_keys(person, &["display_name", "id"]))
        );

        let args = json!({
            "p_claim_id": source_claim_id,
            "p_target_user_id": replacement.id,
            "p_reason": "Fictional API substitute requested",
            "p_request_id": random_uuid(),
        });
        let offer_id = checked(
            original
                .client
                .rpc("propose_job_substitution", args.clone())
                .await?,
            "Propose job substitution",
        )?;
        assert_lms_response("propose_job_substitution", &offer_id)?;
        assert_eq!(
            checked(
                original
                    .client
                    .rpc("propose_job_substitution", args)
                    .await?,
                "Idempotent propose_job_substitution",
            )?,
            offer_id
        );
        let offer_id_str = offer_id
            .as_str()
            .ok_or_else(|| QaError::new("offer_id must be string"))?
            .to_owned();

        let incoming = checked(
            replacement.client.rpc_empty("job_substitutions").await?,
            "Replacement reads incoming job_substitutions",
        )?;
        assert_lms_response("job_substitutions", &incoming)?;
        let offer = incoming
            .as_array()
            .and_then(|arr| arr.iter().find(|value| value["id"] == offer_id).cloned())
            .ok_or_else(|| QaError::new("Expected incoming substitution offer"))?;
        assert_eq!(
            offer["quote"]["sessions"]
                .as_array()
                .ok_or_else(|| QaError::new("offer.quote.sessions must be array"))?
                .len(),
            5
        );
        crate::qa::util::assert_json_num_eq(
            &offer["quote"]["total_amount"],
            505.0,
            "offer.quote.total_amount",
        );
        assert!(
            !offer["quote"]
                .as_object()
                .ok_or_else(|| QaError::new("offer.quote must be object"))?
                .contains_key("contract_id")
        );

        let history = checked(
            original
                .client
                .rpc("job_substitutions", json!({ "p_job_id": job }))
                .await?,
            "Original reads job_substitutions history",
        )?;
        assert_lms_response("job_substitutions", &history)?;
        let redacted = history
            .as_array()
            .and_then(|arr| arr.iter().find(|value| value["id"] == offer_id).cloned())
            .ok_or_else(|| QaError::new("Expected redacted offer in job_substitutions history"))?;
        assert_eq!(redacted["quote_hash"], Value::Null);
        assert_eq!(redacted["quote"]["total_amount"], Value::Null);
        assert_eq!(redacted["can_accept"], false);

        assert_eq!(
            checked(
                peer.client.rpc_empty("job_substitutions").await?,
                "Peer sees no substitutions",
            )?,
            json!([])
        );

        let response = json!({
            "p_offer_id": offer_id,
            "p_action": "accept",
            "p_quote_hash": offer["quote_hash"],
            "p_request_id": random_uuid(),
            "p_accept_terms": true,
        });
        assert_eq!(
            peer.client
                .rpc("respond_job_substitution", response.clone())
                .await?
                .error_code(),
            Some("42501")
        );
        assert_eq!(
            admin
                .client
                .rpc("respond_job_substitution", response.clone())
                .await?
                .error_code(),
            Some("42501")
        );

        let mut no_terms = response.clone();
        no_terms["p_accept_terms"] = json!(false);
        assert_eq!(
            replacement
                .client
                .rpc("respond_job_substitution", no_terms)
                .await?
                .error_code(),
            Some("22023")
        );

        let mut forged_hash = response.clone();
        forged_hash["p_quote_hash"] = json!("forged");
        assert_eq!(
            replacement
                .client
                .rpc("respond_job_substitution", forged_hash)
                .await?
                .error_code(),
            Some("22023")
        );

        checked(
            fixture
                .service
                .from("lecturer_topics")
                .delete()
                .eq("user_id", &replacement.id)
                .eq("topic_id", &topic)
                .execute()
                .await?,
            "Delete replacement topic qualification",
        )?;
        fixture
            .sql(&format!(
                "update public.contracts set status='expired' where id={}",
                q(&replacement_contract)
            ))
            .await?;

        let ineligible = checked(
            replacement
                .client
                .rpc("respond_job_substitution", response.clone())
                .await?,
            "Substitution blocked by missing prerequisite",
        )?;
        assert_lms_response("respond_job_substitution", &ineligible)?;
        assert_eq!(ineligible, json!({ "status": "prerequisite_missing" }));
        assert_eq!(
            fixture
                .sql(&format!(
                    "select count(*) from public.assignment_sessions where claim_id={} and released_at is null",
                    q(&source_claim_id)
                ))
                .await?,
            "5"
        );

        fixture
            .sql(&format!(
                "update public.contracts set status='active' where id={}",
                q(&replacement_contract)
            ))
            .await?;

        let mut reply_handles = Vec::with_capacity(10);
        for _ in 0..10 {
            let client = replacement.client.clone();
            let args = response.clone();
            reply_handles.push(tokio::spawn(async move {
                checked(
                    client.rpc("respond_job_substitution", args).await?,
                    "Concurrent substitution accept",
                )
            }));
        }
        let mut replies = Vec::with_capacity(10);
        for handle in reply_handles {
            replies.push(
                handle
                    .await
                    .map_err(|e| QaError::new(format!("reply task panicked: {e}")))??,
            );
        }
        assert!(replies.iter().all(|value| value["status"] == "confirmed"));
        for receipt in &replies {
            assert_lms_response("respond_job_substitution", receipt)?;
        }
        let distinct_claims: HashSet<&str> = replies
            .iter()
            .filter_map(|value| value["claim_id"].as_str())
            .collect();
        assert_eq!(distinct_claims.len(), 1);
        let claim = replies[0]["claim_id"]
            .as_str()
            .ok_or_else(|| QaError::new("claim_id must be string"))?
            .to_owned();

        let old = checked(
            original
                .client
                .from("job_claims")
                .select("status,amount,total_amount,terms")
                .eq("id", &source_claim_id)
                .single()
                .execute()
                .await?,
            "Original claim cancelled with preserved terms",
        )?;
        assert_eq!(old["status"], "cancelled");
        assert_eq!(old["terms"], "Immutable fictional API assignment terms");
        crate::qa::util::assert_json_num_eq(&old["amount"], 101.0, "old.amount");
        crate::qa::util::assert_json_num_eq(&old["total_amount"], 505.0, "old.total_amount");

        let replacement_sessions = checked(
            replacement
                .client
                .from("assignment_sessions")
                .select("id")
                .eq("claim_id", &claim)
                .filter_null("released_at")
                .execute()
                .await?,
            "Replacement assignment sessions",
        )?;
        assert_eq!(
            replacement_sessions
                .as_array()
                .ok_or_else(|| QaError::new("assignment_sessions must return array"))?
                .len(),
            5
        );
        assert_eq!(
            fixture
                .sql(&format!(
                    "select count(*) from private.job_waitlist where job_id={} and user_id={}",
                    q(&job),
                    q(&replacement.id)
                ))
                .await?,
            "0"
        );

        let room = fixture
            .sql(&format!(
                "select id from public.chat_rooms where job_id={}",
                q(&job)
            ))
            .await?;
        assert_eq!(
            checked(
                original
                    .client
                    .from("chat_rooms")
                    .select("id")
                    .eq("id", &room)
                    .execute()
                    .await?,
                "Original removed from chat room",
            )?
            .as_array()
            .ok_or_else(|| QaError::new("chat_rooms must return array"))?
            .len(),
            0
        );
        assert_eq!(
            checked(
                replacement
                    .client
                    .from("chat_rooms")
                    .select("id")
                    .eq("id", &room)
                    .execute()
                    .await?,
                "Replacement added to chat room",
            )?
            .as_array()
            .ok_or_else(|| QaError::new("chat_rooms must return array"))?
            .len(),
            1
        );

        let inbox = checked(
            replacement.client.rpc_empty("notification_inbox").await?,
            "Read replacement notification_inbox",
        )?;
        let notice = inbox["items"]
            .as_array()
            .and_then(|arr| {
                arr.iter()
                    .find(|value| value["kind"] == "substitution_closed")
            })
            .ok_or_else(|| QaError::new("Missing substitution_closed notification"))?;
        assert_eq!(notice["href"], format!("/jobs?substitution={offer_id_str}"));

        checked(
            fixture
                .service
                .from("profiles")
                .update(json!({ "active": false }))
                .eq("id", &replacement.id)
                .execute()
                .await?,
            "Deactivate replacement profile",
        )?;
        assert_eq!(
            replacement
                .client
                .rpc_empty("job_substitutions")
                .await?
                .error_code(),
            Some("42501")
        );

        println!(
            "PASS actual Auth/REST waitlist private/unknown minimal receipts, retired joins and retained own entries, current candidate/password-only authentication/privacy scope, immutable concrete proposal, exact recipient consent, agreement revalidation, concurrent whole-block transfer without a matching topic, retained net deal, old chat revocation and inactive-token denial."
        );
        Ok(())
    })
    .await
    .expect("api_assignment_handover failed");
}
