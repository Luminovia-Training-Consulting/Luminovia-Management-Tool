//! Ported from `scripts/role-aware-handover-api-check.mjs`.
//! Actual Auth/REST recipient compensation, immutable receipts, and stale consent.
//! Runs only through the canonical disposable API harness. It never reads a
//! private operational policy or changes the test stack's captured policy.

use std::collections::{BTreeMap, HashSet};
use std::sync::{Arc, Mutex};

use jiff::{Span, civil::date};
use serde_json::{Value, json};

use crate::qa;
use crate::qa::api::{TestActor, checked, with_api_fixture};
use crate::qa::contracts::ecma_regex_matches;
use crate::qa::db::q;
use crate::qa::util::{QaError, random_uuid};

struct HandoverFixture<'a> {
    job: String,
    source: &'a TestActor,
    target: &'a TestActor,
    target_quote: Value,
    claim: String,
    ledger: String,
}

fn json_as_f64(val: &Value) -> Result<f64, QaError> {
    if let Some(n) = val.as_f64() {
        return Ok(n);
    }
    if let Some(s) = val.as_str() {
        return s
            .parse::<f64>()
            .map_err(|e| QaError::new(format!("Invalid numeric string '{s}': {e}")));
    }
    Err(QaError::new(format!(
        "Expected numeric JSON value, got {val}"
    )))
}

fn cents(val: &Value) -> Result<i64, QaError> {
    Ok((json_as_f64(val)? * 100.0).round() as i64)
}

fn session_iso(day_offset: i64, hour: i8) -> Result<String, QaError> {
    let base = date(2048, 6, 1)
        .checked_add(Span::new().days(day_offset - 1))
        .map_err(|e| QaError::new(format!("Date arithmetic failed: {e}")))?;
    Ok(format!(
        "{:04}-{:02}-{:02}T{:02}:00:00.000Z",
        base.year(),
        base.month(),
        base.day(),
        hour
    ))
}

async fn own_quote(who: &TestActor, job: &str) -> Result<Value, QaError> {
    let offers = checked(who.client.rpc_empty("job_offers").await?, "job_offers")?;
    offers
        .as_array()
        .and_then(|arr| {
            arr.iter()
                .find(|row| row["id"].as_str() == Some(job))
                .cloned()
        })
        .ok_or_else(|| QaError::new(format!("Missing job_offers row for job {job}")))
}

async fn accept_offer(who: &TestActor, offer: &Value, request: &str) -> Result<Value, QaError> {
    checked(
        who.client
            .rpc(
                "respond_job_substitution",
                json!({
                    "p_offer_id": offer["id"],
                    "p_action": "accept",
                    "p_quote_hash": offer["quote_hash"],
                    "p_request_id": request,
                    "p_accept_terms": true,
                }),
            )
            .await?,
        "respond_job_substitution accept",
    )
}

async fn propose_offer(handover: &HandoverFixture<'_>) -> Result<Value, QaError> {
    let id = checked(
        handover
            .source
            .client
            .rpc(
                "propose_job_substitution",
                json!({
                    "p_claim_id": handover.claim,
                    "p_target_user_id": handover.target.id,
                    "p_reason": "Fictional API replacement request",
                    "p_request_id": random_uuid(),
                }),
            )
            .await?,
        "propose_job_substitution",
    )?;
    let list = checked(
        handover
            .target
            .client
            .rpc_empty("job_substitutions")
            .await?,
        "job_substitutions",
    )?;
    list.as_array()
        .and_then(|arr| arr.iter().find(|row| row["id"] == id).cloned())
        .ok_or_else(|| QaError::new(format!("Missing proposed substitution {id}")))
}

async fn verify_receipt(
    fixture: &crate::qa::api::ApiFixture,
    handover: &HandoverFixture<'_>,
    offer: &Value,
    receipt: &Value,
    confirmed_costs: &mut BTreeMap<String, i64>,
) -> Result<(), QaError> {
    assert_eq!(receipt["status"], "confirmed");
    let receipt_claim_id = receipt["claim_id"]
        .as_str()
        .ok_or_else(|| QaError::new("receipt missing claim_id"))?
        .to_owned();
    let actual = checked(
        handover
            .target
            .client
            .from("job_claims")
            .select("amount,total_amount,currency")
            .eq("id", &receipt_claim_id)
            .single()
            .execute()
            .await?,
        "read target job_claims",
    )?;
    assert_eq!(
        json_as_f64(&actual["total_amount"])?,
        json_as_f64(&offer["quote"]["total_amount"])?
    );
    assert_eq!(
        json_as_f64(&actual["amount"])?,
        json_as_f64(&offer["quote"]["amount"])?
    );
    assert_eq!(
        fixture
            .sql(&format!(
                "select row_to_json(l)from private.claim_revenue_ledger l where claim_id={}",
                q(&handover.claim)
            ))
            .await?,
        handover.ledger
    );
    let expected_net = json_as_f64(&offer["quote"]["total_amount"])?;
    assert_eq!(
        fixture
            .sql(&format!(
                "select gross_total_amount=platform_total_amount+lecturer_net_total_amount and lecturer_net_total_amount={expected_net} from private.claim_revenue_ledger where claim_id={}",
                q(&receipt_claim_id)
            ))
            .await?,
        "t"
    );
    let sessions = checked(
        handover
            .target
            .client
            .from("assignment_sessions")
            .select("id")
            .eq("claim_id", &receipt_claim_id)
            .filter_null("released_at")
            .execute()
            .await?,
        "read unreleased assignment_sessions",
    )?;
    assert_eq!(sessions.as_array().map_or(0, Vec::len), 3);
    assert_eq!(
        checked(
            handover
                .source
                .client
                .from("job_claims")
                .select("id")
                .eq("id", &receipt_claim_id)
                .execute()
                .await?,
            "source cannot read replacement claim",
        )?,
        json!([])
    );
    confirmed_costs.remove(&handover.claim);
    confirmed_costs.insert(receipt_claim_id, cents(&offer["quote"]["total_amount"])?);
    Ok(())
}

#[tokio::test]
async fn api_role_aware_handover() {
    if !qa::require_portal_test_mode("api_role_aware_handover") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let admin = fixture.actor("recipient-admin", "admin").await?;
        let regular = fixture.actor("recipient-regular", "lecturer").await?;
        let senior = fixture.actor("recipient-senior", "senior_lecturer").await?;
        let candidate = fixture.actor("recipient-candidate", "lecturer").await?;

        tokio::try_join!(
            fixture.seed_clean_cv(&regular.id),
            fixture.seed_clean_cv(&senior.id),
            fixture.seed_clean_cv(&candidate.id),
        )?;
        tokio::try_join!(
            fixture.seed_active_contract(&regular.id),
            fixture.seed_active_contract(&senior.id),
            fixture.seed_active_contract(&candidate.id),
        )?;

        let users = vec![
            admin.id.clone(),
            regular.id.clone(),
            senior.id.clone(),
            candidate.id.clone(),
        ];
        let org = random_uuid();
        let jobs_cleanup = Arc::new(Mutex::new(Vec::<String>::new()));
        let mut jobs = Vec::<String>::new();
        let mut role_priced_jobs = HashSet::<String>::new();
        let mut confirmed_costs = BTreeMap::<String, i64>::new();

        {
            let service = fixture.service.clone();
            let fixture_ref = Arc::clone(&fixture);
            let jobs_cleanup = Arc::clone(&jobs_cleanup);
            let users = users.clone();
            let admin_id = admin.id.clone();
            let org = org.clone();
            fixture.defer(async move {
                let job_ids = {
                    let guard = jobs_cleanup.lock().expect("jobs_cleanup mutex");
                    guard.clone()
                };
                if !job_ids.is_empty() {
                    let selected = job_ids.iter().map(|id| q(id)).collect::<Vec<_>>().join(",");
                    let user_list = users.iter().map(|id| q(id)).collect::<Vec<_>>().join(",");
                    fixture_ref
                        .sql(&format!(
                            "begin;\
create temporary table recipient_qa_runs as select r.id,r.template_id,r.organisation_id from public.course_runs r join public.jobs j on j.course_run_id=r.id where j.id in({selected});\
delete from private.job_substitutions where job_id in({selected});\
delete from private.job_lifecycle_requests where actor_id in({user_list});\
delete from private.claim_revenue_ledger where job_id in({selected});\
delete from private.job_commission_offers where job_id in({selected});\
delete from private.client_course_requests where requested_by={admin_q};\
delete from public.notifications where user_id in({user_list});\
delete from public.claim_events where claim_id in(select id from public.job_claims where job_id in({selected}));\
delete from public.chat_members where room_id in(select id from public.chat_rooms where job_id in({selected}));\
delete from public.chat_rooms where job_id in({selected});\
delete from public.assignment_sessions where claim_id in(select id from public.job_claims where job_id in({selected}));\
delete from public.job_claims where job_id in({selected});\
delete from public.job_requirements where job_id in({selected});\
delete from public.job_sessions where job_id in({selected});\
delete from public.jobs where id in({selected});\
delete from public.course_sessions where course_run_id in(select id from recipient_qa_runs);\
delete from public.course_runs where id in(select id from recipient_qa_runs);\
delete from public.course_template_topics where template_id in(select template_id from recipient_qa_runs);\
delete from public.course_templates where id in(select template_id from recipient_qa_runs);\
delete from public.organisations where id in(select organisation_id from recipient_qa_runs) and id<>{org_q};\
commit;",
                            admin_q = q(&admin_id),
                            org_q = q(&org),
                        ))
                        .await?;
                }
                checked(
                    service
                        .from("organisations")
                        .delete()
                        .eq("id", &org)
                        .execute()
                        .await?,
                    "Clean recipient QA organisation",
                )?;
                Ok(())
            });
        }

        fixture.password_only(&admin.client).await?;
        assert_eq!(
            checked(
                admin.client.rpc_empty("commission_access").await?,
                "commission_access",
            )?["policy_configured"],
            json!(true),
            "Canonical test seed must configure its fictional policy"
        );
        checked(
            fixture
                .service
                .from("organisations")
                .insert(json!({ "id": org, "name": "Fictional recipient HTTP academy" }))
                .execute()
                .await?,
            "Insert recipient QA organisation",
        )?;

        let mut sequence: i64 = 0;
        let mut publish = |known_net: bool| {
            sequence += 1;
            let day = sequence * 5;
            let admin = admin.clone();
            let org = org.clone();
            let jobs_cleanup = Arc::clone(&jobs_cleanup);
            async move {
                let sessions: Vec<Value> = (0..3_i64)
                    .map(|n| {
                        Ok(json!({
                            "starts_at": session_iso(day + n, 8)?,
                            "ends_at": session_iso(day + n, 9)?,
                        }))
                    })
                    .collect::<Result<_, QaError>>()?;

                let payload = if known_net {
                    json!({
                        "title": "Fictional HTTP personal replacement",
                        "delivery_type": "online",
                        "time_zone": "UTC",
                        "customer_name": "Fictional known-net HTTP academy",
                        "status": "published",
                        "amount": 123.45,
                        "total_amount": 123.45,
                        "currency": "AUD",
                        "rate_unit": "fixed_total",
                        "sessions": sessions,
                        "topic_ids": [],
                        "terms": "Fictional exact personal replacement terms",
                        "requires_contract": false,
                    })
                } else {
                    json!({
                        "title": "Fictional HTTP personal replacement",
                        "delivery_type": "online",
                        "time_zone": "UTC",
                        "gross_amount": 777.77,
                        "gross_total_amount": 777.77,
                        "currency": "EUR",
                        "rate_unit": "fixed_total",
                        "sessions": sessions,
                        "topic_ids": [],
                        "terms": "Fictional exact personal replacement terms",
                        "requires_contract": false,
                    })
                };

                let job_val = checked(
                    admin
                        .client
                        .rpc(
                            "create_capacity_job",
                            json!({
                                "p_payload": payload,
                                "p_capacity": 1,
                                "p_request_id": random_uuid(),
                                "p_organisation_id": if known_net { Value::Null } else { json!(org) },
                                "p_platform_percent": Value::Null,
                            }),
                        )
                        .await?,
                    "create_capacity_job",
                )?;
                let job = job_val
                    .as_str()
                    .ok_or_else(|| QaError::new("create_capacity_job must return job UUID"))?
                    .to_owned();
                {
                    let mut guard = jobs_cleanup.lock().expect("jobs_cleanup mutex");
                    guard.push(job.clone());
                }
                Ok::<String, QaError>(job)
            }
        };

        macro_rules! make_handover {
            ($source:expr, $target:expr) => {{
                let job = publish(false).await?;
                jobs.push(job.clone());
                role_priced_jobs.insert(job.clone());
                let (quote, target_quote) =
                    tokio::try_join!(own_quote($source, &job), own_quote($target, &job))?;
                let receipt = checked(
                    $source
                        .client
                        .rpc(
                            "claim_job",
                            json!({
                                "p_job_id": job,
                                "p_idempotency_key": random_uuid(),
                                "p_terms_version": quote["terms_version"],
                            }),
                        )
                        .await?,
                    "claim_job",
                )?;
                assert_eq!(receipt["status"], "confirmed");
                let claim_id = receipt["claim_id"]
                    .as_str()
                    .ok_or_else(|| QaError::new("claim_job missing claim_id"))?
                    .to_owned();
                confirmed_costs.insert(claim_id.clone(), cents(&quote["total_amount"])?);
                let ledger = fixture
                    .sql(&format!(
                        "select row_to_json(l)from private.claim_revenue_ledger l where claim_id={}",
                        q(&claim_id)
                    ))
                    .await?;
                HandoverFixture {
                    job,
                    source: $source,
                    target: $target,
                    target_quote,
                    claim: claim_id,
                    ledger,
                }
            }};
        }

        for (source, target) in [(&regular, &senior), (&senior, &regular)] {
            let handover = make_handover!(source, target);
            let offer = propose_offer(&handover).await?;
            assert_eq!(
                offer["quote"]["total_amount"],
                handover.target_quote["total_amount"]
            );
            let offer_json = serde_json::to_string(&offer)?;
            assert!(
                !ecma_regex_matches(
                    r#""(?:gross\w*|\w*percent\w*|pricing_context|policy_version)"\s*:"#,
                    &offer_json,
                )?,
                "offer must not leak gross/percent/pricing_context/policy_version: {offer_json}"
            );
            let source_subs = checked(
                source
                    .client
                    .rpc("job_substitutions", json!({ "p_job_id": handover.job }))
                    .await?,
                "source job_substitutions",
            )?;
            let source_view = source_subs
                .as_array()
                .and_then(|arr| arr.iter().find(|row| row["id"] == offer["id"]).cloned())
                .ok_or_else(|| QaError::new("source_view missing offer"))?;
            assert_eq!(source_view["quote_hash"], Value::Null);
            assert_eq!(source_view["quote"]["total_amount"], Value::Null);
            assert_eq!(source_view["quote"]["terms"], Value::Null);

            let request = random_uuid();
            let receipt = accept_offer(target, &offer, &request).await?;
            verify_receipt(&fixture, &handover, &offer, &receipt, &mut confirmed_costs).await?;
            let receipt_claim_id = receipt["claim_id"]
                .as_str()
                .ok_or_else(|| QaError::new("receipt missing claim_id"))?
                .to_owned();
            let offer_id = offer["id"]
                .as_str()
                .ok_or_else(|| QaError::new("offer missing id"))?
                .to_owned();

            if source.id == regular.id {
                checked(
                    target
                        .client
                        .rpc(
                            "cancel_job_assignment",
                            json!({
                                "p_claim_id": receipt_claim_id,
                                "p_reason": "Fictional later cancellation before retry",
                                "p_request_id": random_uuid(),
                            }),
                        )
                        .await?,
                    "cancel_job_assignment",
                )?;
                confirmed_costs.remove(&receipt_claim_id);
                let scope = [
                    q(&handover.claim),
                    q(&receipt_claim_id),
                    q(&handover.job),
                    q(&offer_id),
                ]
                .join(",");
                let snapshot_sql = format!(
                    "select jsonb_build_object('claims',(select jsonb_agg(to_jsonb(c)order by c.id)from public.job_claims c where job_id={}),'sessions',(select jsonb_agg(to_jsonb(s)order by s.id)from public.assignment_sessions s join public.job_claims c on c.id=s.claim_id where c.job_id={}),'notices',(select jsonb_agg(to_jsonb(n)order by n.id)from public.notifications n where resource_id in({scope})),'events',(select jsonb_agg(to_jsonb(e)order by e.id)from public.claim_events e where e.claim_id in({},{})))",
                    q(&handover.job),
                    q(&handover.job),
                    q(&handover.claim),
                    q(&receipt_claim_id),
                );
                let cancelled = fixture.sql(&snapshot_sql).await?;
                assert_eq!(
                    accept_offer(target, &offer, &request).await?,
                    json!({
                        "status": "cancelled",
                        "claim_id": receipt_claim_id,
                    })
                );
                assert_eq!(fixture.sql(&snapshot_sql).await?, cancelled);
                let remaining_sessions = checked(
                    target
                        .client
                        .from("assignment_sessions")
                        .select("id")
                        .eq("claim_id", &receipt_claim_id)
                        .filter_null("released_at")
                        .execute()
                        .await?,
                    "read assignment_sessions after cancel",
                )?;
                assert_eq!(remaining_sessions.as_array().map_or(0, Vec::len), 0);
            }

            if source.id == senior.id {
                let scope = [
                    q(&handover.claim),
                    q(&receipt_claim_id),
                    q(&handover.job),
                    q(&offer_id),
                ]
                .join(",");
                let snapshot_sql = format!(
                    "select jsonb_build_object('claims',(select jsonb_agg(to_jsonb(c)order by c.id)from public.job_claims c where job_id={}),'sessions',(select jsonb_agg(to_jsonb(s)order by s.id)from public.assignment_sessions s join public.job_claims c on c.id=s.claim_id where c.job_id={}),'notices',(select jsonb_agg(to_jsonb(n)order by n.id)from public.notifications n where resource_id in({scope})))",
                    q(&handover.job),
                    q(&handover.job),
                );
                let before = fixture.sql(&snapshot_sql).await?;
                // The same genuinely issued Auth token must obey current DB roles and
                // activation, even when it already obtained a successful receipt.
                let role_state = fixture
                    .sql(&format!(
                        "select jsonb_build_object('manager_authority',private.account_authority({}),'target_authority',private.account_authority({}),'target_roles',(select jsonb_agg(role order by role)from public.user_roles where user_id={}),'target_active',(select active from public.profiles where id={}))",
                        q(&admin.id),
                        q(&target.id),
                        q(&target.id),
                        q(&target.id),
                    ))
                    .await?;
                checked(
                    admin
                        .client
                        .rpc(
                            "set_account_roles",
                            json!({
                                "p_user_id": target.id,
                                "p_roles": ["guest"],
                            }),
                        )
                        .await?,
                    &format!("Demote replacement recipient; role state: {role_state}"),
                )?;
                let demoted_resp = target
                    .client
                    .rpc(
                        "respond_job_substitution",
                        json!({
                            "p_offer_id": offer["id"],
                            "p_action": "accept",
                            "p_quote_hash": offer["quote_hash"],
                            "p_request_id": request,
                            "p_accept_terms": true,
                        }),
                    )
                    .await?;
                assert_eq!(demoted_resp.error_code(), Some("42501"));
                assert_eq!(fixture.sql(&snapshot_sql).await?, before);

                checked(
                    admin
                        .client
                        .rpc(
                            "set_account_roles",
                            json!({
                                "p_user_id": target.id,
                                "p_roles": ["lecturer"],
                            }),
                        )
                        .await?,
                    "restore target lecturer role",
                )?;
                checked(
                    admin
                        .client
                        .rpc(
                            "set_user_active",
                            json!({
                                "p_user_id": target.id,
                                "p_active": false,
                            }),
                        )
                        .await?,
                    "deactivate target",
                )?;
                let inactive = target
                    .client
                    .rpc(
                        "respond_job_substitution",
                        json!({
                            "p_offer_id": offer["id"],
                            "p_action": "accept",
                            "p_quote_hash": offer["quote_hash"],
                            "p_request_id": request,
                            "p_accept_terms": true,
                        }),
                    )
                    .await?;
                assert_eq!(inactive.error_code(), Some("42501"));
                assert_eq!(fixture.sql(&snapshot_sql).await?, before);
                checked(
                    admin
                        .client
                        .rpc(
                            "set_user_active",
                            json!({
                                "p_user_id": target.id,
                                "p_active": true,
                            }),
                        )
                        .await?,
                    "reactivate target",
                )?;
            }
        }

        let stale = make_handover!(&regular, &candidate);
        let old_offer = propose_offer(&stale).await?;
        checked(
            admin
                .client
                .rpc(
                    "set_account_roles",
                    json!({
                        "p_user_id": candidate.id,
                        "p_roles": ["senior_lecturer"],
                    }),
                )
                .await?,
            "promote candidate",
        )?;
        assert_eq!(
            accept_offer(&candidate, &old_offer, &random_uuid()).await?["status"],
            "terms_changed"
        );
        assert_eq!(
            fixture
                .sql(&format!(
                    "select status from public.job_claims where id={}",
                    q(&stale.claim)
                ))
                .await?,
            "confirmed"
        );
        checked(
            regular
                .client
                .rpc(
                    "respond_job_substitution",
                    json!({
                        "p_offer_id": old_offer["id"],
                        "p_action": "withdraw",
                        "p_quote_hash": Value::Null,
                        "p_request_id": random_uuid(),
                        "p_accept_terms": false,
                    }),
                )
                .await?,
            "withdraw stale substitution",
        )?;
        let refreshed = propose_offer(&stale).await?;
        assert_ne!(refreshed["quote_hash"], old_offer["quote_hash"]);
        let refreshed_receipt = accept_offer(&candidate, &refreshed, &random_uuid()).await?;
        verify_receipt(&fixture, &stale, &refreshed, &refreshed_receipt, &mut confirmed_costs)
            .await?;

        checked(
            admin
                .client
                .rpc(
                    "set_account_roles",
                    json!({
                        "p_user_id": candidate.id,
                        "p_roles": ["lecturer"],
                    }),
                )
                .await?,
            "reset candidate role to lecturer",
        )?;
        let race = make_handover!(&regular, &candidate);
        let raced_offer = propose_offer(&race).await?;
        let race_req = random_uuid();
        let (receipt_res, role_res) = tokio::join!(
            accept_offer(&candidate, &raced_offer, &race_req),
            async {
                checked(
                    admin
                        .client
                        .rpc(
                            "set_account_roles",
                            json!({
                                "p_user_id": candidate.id,
                                "p_roles": ["senior_lecturer"],
                            }),
                        )
                        .await?,
                    "concurrently promote candidate",
                )
            }
        );
        let receipt = receipt_res?;
        role_res?;
        let race_status = receipt["status"]
            .as_str()
            .ok_or_else(|| QaError::new("race receipt missing status"))?;
        assert!(
            matches!(race_status, "confirmed" | "terms_changed"),
            "unexpected race status: {race_status}"
        );
        if race_status == "confirmed" {
            verify_receipt(&fixture, &race, &raced_offer, &receipt, &mut confirmed_costs).await?;
        } else {
            assert_eq!(
                fixture
                    .sql(&format!(
                        "select status\n                 from public.job_claims\n                 where id = {}",
                        q(&race.claim)
                    ))
                    .await?,
                "confirmed"
            );
        }

        // Include genuine unclaimed inventory. EUR has captured role-split gross
        // but no determined future lecturer net; AUD is an independently known net
        // offer. Distinct currencies keep the two forecast cases independently testable.
        let open_role = publish(false).await?;
        jobs.push(open_role.clone());
        role_priced_jobs.insert(open_role.clone());
        let open_known = publish(true).await?;
        jobs.push(open_known.clone());

        let job_refs: Vec<&str> = jobs.iter().map(String::as_str).collect();
        let published_jobs = checked(
            fixture
                .service
                .from("jobs")
                .select("id,status,capacity")
                .in_list("id", &job_refs)
                .execute()
                .await?,
            "read published_jobs",
        )?;
        let active_claims = checked(
            fixture
                .service
                .from("job_claims")
                .select("id,job_id,total_amount")
                .in_list("job_id", &job_refs)
                .eq("status", "confirmed")
                .execute()
                .await?,
            "read active_claims",
        )?;
        let published_arr = published_jobs
            .as_array()
            .ok_or_else(|| QaError::new("published_jobs must be array"))?;
        let claims_arr = active_claims
            .as_array()
            .ok_or_else(|| QaError::new("active_claims must be array"))?;

        for (id, capacity) in [(&open_role, 1_i64), (&open_known, 1_i64)] {
            let found = published_arr
                .iter()
                .find(|job| job["id"].as_str() == Some(id.as_str()))
                .cloned();
            assert_eq!(
                found,
                Some(json!({
                    "id": id,
                    "status": "published",
                    "capacity": capacity,
                }))
            );
            assert_eq!(
                claims_arr
                    .iter()
                    .filter(|claim| claim["job_id"].as_str() == Some(id.as_str()))
                    .count(),
                0
            );
        }

        let mut actual_costs: Vec<(String, i64)> = claims_arr
            .iter()
            .map(|claim| {
                let id = claim["id"]
                    .as_str()
                    .ok_or_else(|| QaError::new("claim missing id"))?
                    .to_owned();
                let cost = cents(&claim["total_amount"])?;
                Ok((id, cost))
            })
            .collect::<Result<_, QaError>>()?;
        actual_costs.sort_by(|a, b| a.0.cmp(&b.0));
        let expected_costs: Vec<(String, i64)> = confirmed_costs.iter().map(|(k, v)| (k.clone(), *v)).collect();
        assert_eq!(
            actual_costs, expected_costs,
            "Only unreleased confirmed receipt snapshots contribute accepted costs"
        );

        let unknown_positions: i64 = published_arr
            .iter()
            .filter(|job| {
                job["id"].as_str().is_some_and(|id| role_priced_jobs.contains(id))
                    && job["status"].as_str() == Some("published")
            })
            .map(|job| {
                let cap = job["capacity"].as_i64().unwrap_or(0);
                let claimed = claims_arr
                    .iter()
                    .filter(|claim| claim["job_id"] == job["id"])
                    .count() as i64;
                cap - claimed
            })
            .sum();
        let accepted_cents: i64 = confirmed_costs.values().sum();

        let forecast = checked(
            admin
                .client
                .rpc(
                    "finance_forecast",
                    json!({
                        "p_from": "2048-06-01",
                        "p_until": "2048-07-01",
                        "p_pipeline_probability": 0.5,
                    }),
                )
                .await?,
            "finance_forecast",
        )?;
        let months = forecast["months"]
            .as_array()
            .ok_or_else(|| QaError::new("forecast.months must be array"))?;
        let month_keys: Vec<Value> = months
            .iter()
            .map(|m| json!({ "month": m["month"], "currency": m["currency"] }))
            .collect();
        assert_eq!(
            month_keys,
            vec![
                json!({ "month": "2048-06-01", "currency": "AUD" }),
                json!({ "month": "2048-06-01", "currency": "EUR" }),
            ]
        );
        let euro = months
            .iter()
            .find(|row| row["currency"].as_str() == Some("EUR"))
            .ok_or_else(|| QaError::new("missing EUR forecast row"))?;
        let australian = months
            .iter()
            .find(|row| row["currency"].as_str() == Some("AUD"))
            .ok_or_else(|| QaError::new("missing AUD forecast row"))?;
        assert_eq!(
            euro["pipeline_cost_unknown_positions"],
            json!(unknown_positions)
        );
        assert_eq!(euro["pipeline_lecturer_cost_known"], Value::Null);
        assert_eq!(
            json_as_f64(&euro["pipeline_gross_known"])?,
            (77777.0 * (unknown_positions as f64) * 0.5).round() / 100.0,
            "Current captured customer gross is weighted per remaining position"
        );
        assert_eq!(
            json_as_f64(&euro["accepted_lecturer_cost"])?,
            (accepted_cents as f64) / 100.0
        );
        assert_eq!(australian["pipeline_cost_unknown_positions"], json!(0));
        assert_eq!(
            json_as_f64(&australian["pipeline_lecturer_cost_known"])?,
            61.73
        );
        assert_eq!(json_as_f64(&australian["accepted_lecturer_cost"])?, 0.0);

        let denied_forecast = regular
            .client
            .rpc(
                "finance_forecast",
                json!({
                    "p_from": "2048-06-01",
                    "p_until": "2048-07-01",
                }),
            )
            .await?;
        assert_eq!(denied_forecast.error_code(), Some("42501"));

        println!(
            "PASS actual Auth/password-only authentication/REST: recipient role pricing in both directions, exact net/ledger, source privacy, stale role consent, concurrent promotion and unknown open cost; no operational policy mutation."
        );
        Ok(())
    })
    .await
    .expect("api_role_aware_handover failed");
}
