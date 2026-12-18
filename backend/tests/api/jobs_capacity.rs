//! Ported from `scripts/jobs-capacity-api-check.mjs`.
//! Real Auth/password-only authentication/REST capacity proof. SQL is used only for owned fixture cleanup.

use crate::qa::academy::{format_utc_millis, now_ms};
use crate::qa::api::{TestActor, checked, with_api_fixture};
use crate::qa::db::q;
use crate::qa::require_portal_test_mode;
use crate::qa::util::{QaError, random_uuid};
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashSet};
use std::sync::{Arc, Mutex};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use tokio::task::JoinSet;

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

fn has_commission_leak_key(obj: &Value) -> bool {
    obj.as_object().is_some_and(|map| {
        map.keys()
            .any(|k| k.contains("gross") || k.contains("platform") || k.contains("commission"))
    })
}

fn quoted_csv<'a>(ids: impl IntoIterator<Item = &'a str>) -> String {
    ids.into_iter().map(q).collect::<Vec<_>>().join(",")
}

async fn read_metadata(admin: &TestActor, job_id: &str) -> Result<Value, QaError> {
    checked(
        admin
            .client
            .rpc("job_lifecycle", json!({ "p_job_id": job_id }))
            .await?,
        "Read current capacity revision through authenticated API",
    )
}

#[tokio::test]
async fn api_jobs_capacity() {
    if !require_portal_test_mode("api_jobs_capacity") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let admin = fixture.actor("capacity-admin", "admin").await?;
        let client = fixture.actor("capacity-client", "client").await?;
        let mut teachers = Vec::with_capacity(10);
        for i in 0..10 {
            teachers.push(
                fixture
                    .actor(&format!("capacity-teacher-{i}"), "lecturer")
                    .await?,
            );
        }

        let mut cv_set = JoinSet::new();
        for teacher in &teachers {
            let f = Arc::clone(&fixture);
            let id = teacher.id.clone();
            cv_set.spawn(async move { f.seed_clean_cv(&id).await });
        }
        while let Some(res) = cv_set.join_next().await {
            res.map_err(|e| QaError::new(format!("seed_clean_cv panicked: {e}")))??;
        }

        let mut contract_set = JoinSet::new();
        for teacher in &teachers {
            let f = Arc::clone(&fixture);
            let id = teacher.id.clone();
            contract_set.spawn(async move { f.seed_active_contract(&id).await });
        }
        while let Some(res) = contract_set.join_next().await {
            res.map_err(|e| QaError::new(format!("seed_active_contract panicked: {e}")))??;
        }

        let mut users = vec![admin.id.clone(), client.id.clone()];
        users.extend(teachers.iter().map(|t| t.id.clone()));

        let jobs: Arc<Mutex<BTreeSet<String>>> = Arc::new(Mutex::new(BTreeSet::new()));
        let runs: Arc<Mutex<BTreeSet<String>>> = Arc::new(Mutex::new(BTreeSet::new()));
        let templates: Arc<Mutex<BTreeSet<String>>> = Arc::new(Mutex::new(BTreeSet::new()));
        let organisations: Arc<Mutex<BTreeSet<String>>> = Arc::new(Mutex::new(BTreeSet::new()));

        // Discover only this unique administrator's offers as well as returned IDs,
        // so cleanup also handles a response lost after a successful transaction.
        {
            let cleanup_fixture = Arc::clone(&fixture);
            let admin_id = admin.id.clone();
            let cleanup_users = users.clone();
            let jobs_ref = Arc::clone(&jobs);
            let runs_ref = Arc::clone(&runs);
            let templates_ref = Arc::clone(&templates);
            let orgs_ref = Arc::clone(&organisations);

            fixture.defer(async move {
                let mut local_jobs = { jobs_ref.lock().expect("jobs mutex").clone() };
                let mut local_runs = { runs_ref.lock().expect("runs mutex").clone() };
                let mut local_templates = { templates_ref.lock().expect("templates mutex").clone() };
                let mut local_orgs = { orgs_ref.lock().expect("organisations mutex").clone() };

                let discovered_jobs = checked(
                    cleanup_fixture
                        .service
                        .from("jobs")
                        .select("id,course_run_id")
                        .eq("created_by", &admin_id)
                        .execute()
                        .await?,
                    "Discover own capacity fixtures for cleanup",
                )?;
                if let Some(arr) = discovered_jobs.as_array() {
                    for job in arr {
                        if let Some(id) = job["id"].as_str() {
                            local_jobs.insert(id.to_owned());
                        }
                        if let Some(run_id) = job["course_run_id"].as_str() {
                            local_runs.insert(run_id.to_owned());
                        }
                    }
                }
                if !local_runs.is_empty() {
                    let run_list: Vec<&str> = local_runs.iter().map(String::as_str).collect();
                    let discovered_runs = checked(
                        cleanup_fixture
                            .service
                            .from("course_runs")
                            .select("template_id,organisation_id")
                            .in_list("id", &run_list)
                            .execute()
                            .await?,
                        "Discover own generated capacity sources",
                    )?;
                    if let Some(arr) = discovered_runs.as_array() {
                        for run in arr {
                            if let Some(tid) = run["template_id"].as_str() {
                                local_templates.insert(tid.to_owned());
                            }
                            if let Some(oid) = run["organisation_id"].as_str() {
                                local_orgs.insert(oid.to_owned());
                            }
                        }
                    }
                }

                let people = quoted_csv(cleanup_users.iter().map(String::as_str));
                let job_ids = quoted_csv(local_jobs.iter().map(String::as_str));
                let run_ids = quoted_csv(local_runs.iter().map(String::as_str));
                let template_ids = quoted_csv(local_templates.iter().map(String::as_str));
                let organisation_ids = quoted_csv(local_orgs.iter().map(String::as_str));

                let jobs_sql = if local_jobs.is_empty() {
                    String::new()
                } else {
                    format!(
                        "\n      delete from private.claim_revenue_ledger where job_id in({job_ids});\
                         \n      delete from private.job_commission_offers where job_id in({job_ids});\
                         \n      delete from private.course_run_job_requests where job_id in({job_ids});\
                         \n      delete from public.chat_members where room_id in(select id from public.chat_rooms where job_id in({job_ids}));\
                         \n      delete from public.chat_rooms where job_id in({job_ids});\
                         \n      delete from public.claim_events where claim_id in(select id from public.job_claims where job_id in({job_ids}));\
                         \n      delete from public.assignment_sessions where claim_id in(select id from public.job_claims where job_id in({job_ids}));\
                         \n      delete from public.job_claims where job_id in({job_ids});\
                         \n      delete from public.job_requirements where job_id in({job_ids});\
                         \n      delete from public.job_sessions where job_id in({job_ids});\
                         \n      delete from public.jobs where id in({job_ids});"
                    )
                };
                let runs_sql = if local_runs.is_empty() {
                    String::new()
                } else {
                    format!(
                        "\n      delete from public.course_enrolments where course_run_id in({run_ids});\
                         \n      delete from public.course_sessions where course_run_id in({run_ids});\
                         \n      delete from public.course_runs where id in({run_ids});"
                    )
                };
                let templates_sql = if local_templates.is_empty() {
                    String::new()
                } else {
                    format!(
                        "\n      delete from public.course_template_topics where template_id in({template_ids});\
                         \n      delete from public.course_templates where id in({template_ids});"
                    )
                };
                let orgs_sql = if local_orgs.is_empty() {
                    String::new()
                } else {
                    format!(
                        "\n      delete from public.client_organisation_memberships where organisation_id in({organisation_ids});\
                         \n      delete from public.organisation_private_details where organisation_id in({organisation_ids});\
                         \n      delete from public.organisations where id in({organisation_ids});"
                    )
                };

                let stmt = format!(
                    "begin;\n      delete from private.job_lifecycle_requests where actor_id in({people});\n      delete from public.notifications where user_id in({people});\n      delete from private.client_course_requests where requested_by in({people});{jobs_sql}{runs_sql}{templates_sql}{orgs_sql}\n      commit;"
                );
                cleanup_fixture.sql(&stmt).await?;
                Ok(())
            });
        }

        // Shared fixture factory: complete session blocks, input terms, current version and owned cleanup IDs.
        let base = now_ms() + 180 * 86_400_000;
        let sessions = |offset: i64| -> Result<Vec<Value>, QaError> {
            let mut list = Vec::with_capacity(2);
            for day in [0_i64, 1_i64] {
                let start = base + (offset + day) * 86_400_000;
                list.push(json!({
                    "starts_at": format_utc_millis(start)?,
                    "ends_at": format_utc_millis(start + 3_600_000)?,
                }));
            }
            Ok(list)
        };
        let suffix = fixture.suffix.clone();
        let request_payload = |offset: i64| -> Result<Value, QaError> {
            Ok(json!({
                "title": format!("Fictional actual capacity {suffix} {offset}"),
                "description": "One complete two-day block for the lecturer.",
                "delivery_type": "online",
                "location": "",
                "time_zone": "Europe/Berlin",
                "gross_amount": 100.01,
                "gross_total_amount": 100.01,
                "currency": "EUR",
                "rate_unit": "fixed_total",
                "sessions": sessions(offset)?,
                "topic_ids": [],
            }))
        };
        let mut offer_payload = request_payload(0)?;
        offer_payload["status"] = json!("published");
        offer_payload["terms"] = json!("Immutable fictional per-position agreement.");
        offer_payload["requires_contract"] = json!(false);

        let mut create_args = json!({
            "p_payload": offer_payload.clone(),
            "p_capacity": 1,
            "p_request_id": random_uuid(),
        });
        let track = |id: String| -> String {
            jobs.lock().expect("jobs mutex").insert(id.clone());
            id
        };
        let mut checks = 0_usize;
        let mut pass = |message: &str| {
            checks += 1;
            println!("PASS {message}");
        };

        fixture.password_only(&admin.client).await?;
        assert_eq!(
            admin
                .client
                .rpc("create_capacity_job", create_args.clone())
                .await?
                .error_code(),
            Some("22023"),
            "The permissioned password-only admin reaches validation; gross pricing requires an organisation"
        );
        assert!(
            admin
                .client
                .rpc_empty("job_board")
                .await?
                .data
                .as_ref()
                .is_some_and(Value::is_array)
        );
        for capacity in [0_i64, 2, 21] {
            let mut bad_args = create_args.clone();
            bad_args["p_capacity"] = json!(capacity);
            assert_eq!(
                admin
                    .client
                    .rpc("create_capacity_job", bad_args)
                    .await?
                    .error_code(),
                Some("22023")
            );
        }
        for who in [&teachers[0], &client] {
            assert_eq!(
                who.client
                    .rpc("create_capacity_job", create_args.clone())
                    .await?
                    .error_code(),
                Some("42501")
            );
            assert_eq!(
                who.client.rpc_empty("job_board").await?.error_code(),
                Some("42501")
            );
        }

        let organisation = checked(
            admin
                .client
                .rpc(
                    "save_organisation",
                    json!({
                        "p_id": Value::Null,
                        "p_payload": {
                            "name": format!("Fictional capacity customer {}", fixture.suffix),
                            "time_zone": "Europe/Berlin",
                        },
                    }),
                )
                .await?,
            "Create scoped actual customer",
        )?
        .as_str()
        .expect("organisation UUID")
        .to_owned();
        organisations
            .lock()
            .expect("organisations mutex")
            .insert(organisation.clone());

        checked(
            admin
                .client
                .rpc(
                    "manage_client_organisation",
                    json!({
                        "p_user_id": client.id,
                        "p_organisation_id": organisation,
                    }),
                )
                .await?,
            "Grant actual client membership",
        )?;

        create_args["p_organisation_id"] = json!(organisation);
        let job = track(
            checked(
                admin
                    .client
                    .rpc("create_capacity_job", create_args.clone())
                    .await?,
                "Create one priced lecturer assignment atomically",
            )?
            .as_str()
            .expect("job UUID")
            .to_owned(),
        );
        assert_eq!(
            checked(
                admin
                    .client
                    .rpc("create_capacity_job", create_args.clone())
                    .await?,
                "Retry exactly the same creation",
            )?,
            job
        );
        let mut changed_cap = create_args;
        changed_cap["p_capacity"] = json!(2);
        assert_eq!(
            admin
                .client
                .rpc("create_capacity_job", changed_cap)
                .await?
                .error_code(),
            Some("22023"),
            "The same request key cannot change its position count"
        );

        let before = read_metadata(&admin, &job).await?;
        assert_eq!(before["capacity"], 1);
        assert_eq!(before["confirmed_count"], 0);
        assert_eq!(before["open_positions"], 1);
        assert_eq!(before["capacity_basis"], "per_position");
        assert_eq!(before["can_set_capacity"], false);
        assert_eq!(json_f64(&before["gross_budget"]), 100.01);
        assert_eq!(
            admin
                .client
                .rpc(
                    "set_job_capacity",
                    json!({
                        "p_job_id": job,
                        "p_capacity": 2,
                        "p_expected_version": before["version"],
                        "p_request_id": random_uuid(),
                    }),
                )
                .await?
                .error_code(),
            Some("PGRST202")
        );
        pass(
            "real password-only authentication/role enforcement, idempotent creation and the fixed lecturer capacity",
        );

        let published_policy = checked(
            admin
                .client
                .rpc("commission_offer_policy", json!({ "p_job_id": job }))
                .await?,
            "Read the captured lecturer policy for this exact published offer",
        )?;
        let lecturer_percent = json_f64(&published_policy["regular_lecturer_percent"]);
        assert!(
            lecturer_percent.is_finite() && (0.0..100.0).contains(&lecturer_percent),
            "unexpected regular_lecturer_percent: {lecturer_percent}"
        );
        let lecturer_basis_points = (lecturer_percent * 100.0).round();
        let gross_cents = (json_f64(&offer_payload["gross_total_amount"]) * 100.0).round();
        let net_cents = (gross_cents * lecturer_basis_points / 10_000.0).round();
        let expected_net = net_cents / 100.0;
        let expected_platform = (gross_cents - net_cents) / 100.0;
        let expected_platform_percent = (10_000.0 - lecturer_basis_points) / 100.0;

        let offers = checked(
            teachers[0].client.rpc_empty("job_offers").await?,
            "Read actual lecturer-visible net offer",
        )?;
        let offer = offers
            .as_array()
            .expect("job_offers array")
            .iter()
            .find(|row| row["id"].as_str() == Some(job.as_str()))
            .cloned()
            .ok_or_else(|| QaError::new("Published offer missing from job_offers"))?;
        assert_eq!(json_f64(&offer["amount"]), expected_net);
        assert_eq!(json_f64(&offer["total_amount"]), expected_net);
        assert_eq!(offer["capacity"], 1);
        assert!(!has_commission_leak_key(&offer));

        let mut attempts = Vec::with_capacity(50);
        for index in 0..50 {
            attempts.push((
                teachers[index % teachers.len()].clone(),
                json!({
                    "p_job_id": job,
                    "p_idempotency_key": random_uuid(),
                    "p_terms_version": offer["terms_version"],
                }),
            ));
        }

        // Exercise all fifty HTTP calls concurrently. Wait for every result before
        // cleanup so no in-flight claimant can outlive its fixture.
        let mut claim_set = JoinSet::new();
        for (index, (who, args)) in attempts.iter().enumerate() {
            let client_ref = who.client.clone();
            let args_clone = args.clone();
            claim_set.spawn(async move {
                let res = client_ref.rpc("claim_job", args_clone).await;
                let parsed = match res {
                    Ok(resp) => checked(resp, "One of fifty HTTP claims"),
                    Err(err) => Err(err),
                };
                (index, parsed)
            });
        }
        let mut settled: Vec<(usize, Result<Value, QaError>)> = Vec::with_capacity(50);
        while let Some(joined) = claim_set.join_next().await {
            let item = joined.map_err(|e| QaError::new(format!("Claim task panicked: {e}")))?;
            settled.push(item);
        }
        settled.sort_by_key(|(idx, _)| *idx);

        // Even a failed HTTP response must settle before cleanup can delete an
        // offer that another in-flight claim is still trying to lock.
        let mut failures = Vec::new();
        let mut results = Vec::with_capacity(50);
        for (_idx, outcome) in settled {
            match outcome {
                Ok(val) => results.push(val),
                Err(err) => failures.push(err.to_string()),
            }
        }
        if !failures.is_empty() {
            return Err(QaError::new(format!(
                "All fifty HTTP requests settled; at least one claim request failed: {}",
                failures.join("; ")
            )));
        }

        let mut winners: Vec<(&TestActor, &Value, Value)> = Vec::new();
        for (index, result) in results.iter().enumerate() {
            if result["status"] == "confirmed" {
                winners.push((&attempts[index].0, &attempts[index].1, result.clone()));
            }
        }
        let winner_ids: Vec<&str> = winners.iter().map(|(who, _, _)| who.id.as_str()).collect();
        assert_eq!(winners.len(), 1);
        assert_eq!(winner_ids.iter().copied().collect::<HashSet<_>>().len(), 1);
        assert!(results.iter().all(|result| {
            matches!(
                result["status"].as_str(),
                Some("confirmed" | "filled" | "already_assigned")
            )
        }));

        let claims = checked(
            admin
                .client
                .from("job_claims")
                .select("*")
                .eq("job_id", &job)
                .execute()
                .await?,
            "Read the committed snapshot through manager RLS",
        )?;
        let claims_arr = claims.as_array().expect("claims array");
        assert_eq!(claims_arr.len(), 1);
        assert!(claims_arr.iter().all(|claim| claim["status"] == "confirmed"));
        assert_eq!(
            claims_arr
                .iter()
                .map(|claim| claim["lecturer_id"].as_str().expect("lecturer_id"))
                .collect::<HashSet<_>>(),
            winner_ids.iter().copied().collect::<HashSet<_>>()
        );

        let mut allocation_count = 0_usize;
        let expected_intervals = {
            let mut pairs: Vec<(i64, i64)> = offer_payload["sessions"]
                .as_array()
                .expect("offer sessions array")
                .iter()
                .map(|s| {
                    Ok((
                        parse_rfc3339_ms(s["starts_at"].as_str().expect("starts_at"))?,
                        parse_rfc3339_ms(s["ends_at"].as_str().expect("ends_at"))?,
                    ))
                })
                .collect::<Result<Vec<_>, QaError>>()?;
            pairs.sort();
            pairs
        };

        for (who, args, result) in &winners {
            let own = checked(
                who.client
                    .from("job_claims")
                    .select("*")
                    .eq("job_id", &job)
                    .execute()
                    .await?,
                "One accepted position per lecturer",
            )?;
            let own_arr = own.as_array().expect("own claims array");
            assert_eq!(own_arr.len(), 1);
            assert_eq!(own_arr[0]["id"], result["claim_id"]);
            assert_eq!(json_f64(&own_arr[0]["total_amount"]), expected_net);
            assert_eq!(own_arr[0]["terms"], offer["terms"]);
            let offer_tv = offer["terms_version"].as_i64().expect("offer terms_version");
            assert_eq!(own_arr[0]["terms_version"], (offer_tv % 1_000_000) / 10);
            assert!(!has_commission_leak_key(&own_arr[0]));

            let claim_id = own_arr[0]["id"].as_str().expect("own claim id");
            let intervals = checked(
                who.client
                    .from("assignment_sessions")
                    .select("*")
                    .eq("claim_id", claim_id)
                    .execute()
                    .await?,
                "The confirmed lecturer receives the complete two-day block",
            )?;
            let intervals_arr = intervals.as_array().expect("intervals array");
            assert_eq!(intervals_arr.len(), 2);
            assert!(
                intervals_arr
                    .iter()
                    .all(|interval| interval["released_at"].is_null())
            );
            let mut actual_intervals: Vec<(i64, i64)> = intervals_arr
                .iter()
                .map(|interval| {
                    Ok((
                        parse_rfc3339_ms(interval["starts_at"].as_str().expect("starts_at"))?,
                        parse_rfc3339_ms(interval["ends_at"].as_str().expect("ends_at"))?,
                    ))
                })
                .collect::<Result<Vec<_>, QaError>>()?;
            actual_intervals.sort();
            assert_eq!(actual_intervals, expected_intervals);
            allocation_count += intervals_arr.len();

            assert_eq!(
                checked(
                    who.client.rpc("claim_job", (*args).clone()).await?,
                    "Retry winning HTTP request",
                )?,
                *result
            );
            let alerts = checked(
                who.client
                    .from("notifications")
                    .select("id")
                    .eq("kind", "claim_confirmed")
                    .eq("resource_id", claim_id)
                    .execute()
                    .await?,
                "One committed confirmation despite retries",
            )?;
            assert_eq!(alerts.as_array().expect("alerts array").len(), 1);
        }
        assert_eq!(allocation_count, 2);

        let mut state = read_metadata(&admin, &job).await?;
        assert_eq!(state["confirmed_count"], 1);
        assert_eq!(state["open_positions"], 0);
        assert_eq!(json_f64(&state["gross_budget"]), 100.01);

        let board = checked(admin.client.rpc_empty("job_board").await?, "Actual board metadata")?;
        let board_row = board
            .as_array()
            .expect("job_board array")
            .iter()
            .find(|row| row["id"].as_str() == Some(job.as_str()))
            .expect("board row for job");
        assert_eq!(board_row["status"], "filled");
        assert_eq!(board_row["capacity"], 1);
        assert_eq!(board_row["confirmed_count"], 1);
        assert_eq!(board_row["can_transition"], false);

        assert_eq!(
            checked(
                winners[0]
                    .0
                    .client
                    .rpc("job_lifecycle", json!({ "p_job_id": job }))
                    .await?,
                "Lecturer metadata excludes gross budget",
            )?["gross_budget"],
            Value::Null
        );
        assert_eq!(
            winners[0]
                .0
                .client
                .rpc_empty("commission_report")
                .await?
                .error_code(),
            Some("42501")
        );
        pass(
            "fifty concurrent HTTP calls confirm one lecturer for both intervals and send a single notification",
        );

        // Check client spending and the finance report independently. The report
        // includes an offer row when no position is currently accepted.
        let summary = |expected_ids: Vec<String>| {
            let client_c = client.client.clone();
            let org = organisation.clone();
            let job_id = job.clone();
            async move {
                let rows = checked(
                    client_c.rpc_empty("client_spend_summary").await?,
                    "Actual scoped client spend",
                )?;
                let row = rows
                    .as_array()
                    .expect("spend summary array")
                    .iter()
                    .find(|entry| entry["organisation_id"].as_str() == Some(org.as_str()))
                    .expect("organisation spend summary row");
                assert_eq!(json_f64(&row["request_count"]) as i64, 1);
                assert_eq!(
                    json_f64(&row["assigned_count"]) as usize,
                    expected_ids.len()
                );
                assert_eq!(json_f64(&row["gross_total_amount"]), 100.01);
                assert_eq!(
                    (json_f64(&row["gross_assigned_amount"]) * 100.0).round() as usize,
                    expected_ids.len() * 10001
                );
                let row_teachers = row["teachers"].as_array().expect("teachers array");
                let expected_set: HashSet<&str> =
                    expected_ids.iter().map(String::as_str).collect();
                assert_eq!(
                    row_teachers
                        .iter()
                        .map(|t| t["id"].as_str().expect("teacher id"))
                        .collect::<HashSet<_>>(),
                    expected_set
                );
                assert_eq!(row_teachers.len(), expected_ids.len());

                let requests = checked(
                    client_c
                        .rpc("client_requests", json!({ "p_organisation_id": org }))
                        .await?,
                    "One course request with all current lecturers",
                )?;
                let req_arr = requests.as_array().expect("client_requests array");
                assert_eq!(req_arr.len(), 1);
                assert_eq!(req_arr[0]["job_id"], job_id);
                assert_eq!(json_f64(&req_arr[0]["gross_total_amount"]), 100.01);
                let assigned = req_arr[0]["assigned_lecturers"]
                    .as_array()
                    .expect("assigned_lecturers array");
                assert_eq!(
                    assigned
                        .iter()
                        .map(|t| t["id"].as_str().expect("assigned lecturer id"))
                        .collect::<HashSet<_>>(),
                    expected_set
                );
                assert_eq!(assigned.len(), expected_ids.len());
                Ok::<(), QaError>(())
            }
        };

        let check_report = |expected_claim_id: Option<String>,
                            expected_lecturer_id: Option<String>| {
            let admin_c = admin.client.clone();
            let org = organisation.clone();
            let job_id = job.clone();
            async move {
                let all_rows = checked(
                    admin_c
                        .rpc("commission_report", json!({ "p_organisation_id": org }))
                        .await?,
                    "Actual offered and accepted revenue report",
                )?;
                let rows: Vec<&Value> = all_rows
                    .as_array()
                    .expect("commission_report array")
                    .iter()
                    .filter(|row| row["job_id"].as_str() == Some(job_id.as_str()))
                    .collect();
                assert_eq!(rows.len(), 1);
                let row = rows[0];
                assert_eq!(row["capacity"], 1);
                assert_eq!(row["pricing_model"], "commission");
                assert_eq!(json_f64(&row["gross_total_amount"]), 100.01);
                assert_eq!(
                    row["claim_id"].as_str().map(str::to_owned),
                    expected_claim_id
                );
                assert_eq!(
                    row["lecturer_id"].as_str().map(str::to_owned),
                    expected_lecturer_id
                );
                if expected_claim_id.is_none() {
                    assert_eq!(row["accepted_at"], Value::Null);
                    return Ok::<(), QaError>(());
                }
                assert_eq!(json_f64(&row["platform_percent"]), expected_platform_percent);
                // Accepted shares follow the captured lecturer policy and preserve exact cents.
                assert_eq!(json_f64(&row["platform_total_amount"]), expected_platform);
                assert_eq!(json_f64(&row["lecturer_net_total_amount"]), expected_net);
                Ok(())
            }
        };

        summary(winner_ids.iter().map(|s| (*s).to_owned()).collect()).await?;
        check_report(
            claims_arr[0]["id"].as_str().map(str::to_owned),
            Some(winner_ids[0].to_owned()),
        )
        .await?;

        assert_eq!(
            admin
                .client
                .rpc(
                    "set_job_commission",
                    json!({
                        "p_job_id": job,
                        "p_gross_amount": 200,
                        "p_gross_total_amount": 200,
                        "p_platform_percent": 75,
                    }),
                )
                .await?
                .error_code(),
            Some("22023")
        );
        pass(
            "Gross budget stays EUR 100.01, lecturer net follows the captured policy and the client counts one order",
        );

        let cancelled_who = winners[0].0;
        let cancelled_claim_id = winners[0].2["claim_id"].as_str().expect("cancelled claim_id");
        let accepted = claims_arr
            .iter()
            .find(|claim| claim["id"].as_str() == Some(cancelled_claim_id))
            .cloned()
            .expect("accepted claim");
        let accepted_id = accepted["id"].as_str().expect("accepted id");
        let cancelled_intervals = checked(
            cancelled_who
                .client
                .from("assignment_sessions")
                .select("*")
                .eq("claim_id", accepted_id)
                .order("id", true)
                .execute()
                .await?,
            "Record exact accepted interval history",
        )?;
        let cancelled_intervals_arr = cancelled_intervals
            .as_array()
            .expect("cancelled_intervals array");
        let cancellation_reason = "Fictional future position needs a replacement";
        let cancellation = json!({
            "p_claim_id": accepted_id,
            "p_reason": cancellation_reason,
            "p_request_id": random_uuid(),
        });

        assert_eq!(
            checked(
                cancelled_who
                    .client
                    .rpc("cancel_job_assignment", cancellation.clone())
                    .await?,
                "Cancel one actual position",
            )?,
            accepted["id"]
        );
        assert_eq!(
            checked(
                cancelled_who
                    .client
                    .rpc("cancel_job_assignment", cancellation)
                    .await?,
                "Retry cancellation without another event",
            )?,
            accepted["id"]
        );

        let mut expected_cancelled = accepted.clone();
        expected_cancelled["status"] = json!("cancelled");
        assert_eq!(
            checked(
                cancelled_who
                    .client
                    .from("job_claims")
                    .select("*")
                    .eq("id", accepted_id)
                    .single()
                    .execute()
                    .await?,
                "Retain exact cancelled snapshot",
            )?,
            expected_cancelled
        );

        let released = checked(
            cancelled_who
                .client
                .from("assignment_sessions")
                .select("*")
                .eq("claim_id", accepted_id)
                .order("id", true)
                .execute()
                .await?,
            "Released intervals retain original identity and times",
        )?;
        let released_arr = released.as_array().expect("released array");
        assert_eq!(released_arr.len(), 2);
        for i in 0..released_arr.len() {
            assert!(!released_arr[i]["released_at"].is_null());
            let mut expected_interval = cancelled_intervals_arr[i].clone();
            expected_interval["released_at"] = released_arr[i]["released_at"].clone();
            assert_eq!(released_arr[i], expected_interval);
        }

        state = read_metadata(&admin, &job).await?;
        assert_eq!(state["confirmed_count"], 0);
        assert_eq!(
            state["open_positions"],
            1,
            "One released future position reopens for eligible lecturers"
        );
        let history = state["claims"]
            .as_array()
            .expect("state.claims")
            .iter()
            .find(|claim| claim["id"] == accepted["id"])
            .expect("accepted claim history");
        let events = history["events"].as_array().expect("claim events");
        assert_eq!(
            events.iter().filter(|e| e["type"] == "cancelled").count(),
            1
        );
        assert_eq!(
            events
                .iter()
                .find(|e| e["type"] == "cancelled")
                .expect("cancelled event")["reason"],
            cancellation_reason
        );

        summary(Vec::new()).await?;
        check_report(None, None).await?;

        let substitute = teachers
            .iter()
            .find(|teacher| !winner_ids.contains(&teacher.id.as_str()))
            .expect("substitute teacher");
        let substitute_args = json!({
            "p_job_id": job,
            "p_idempotency_key": random_uuid(),
            "p_terms_version": offer["terms_version"],
        });

        assert_eq!(
            checked(
                admin
                    .client
                    .from("jobs")
                    .select("status")
                    .eq("id", &job)
                    .single()
                    .execute()
                    .await?,
                "Read the automatically republished offer",
            )?["status"],
            "published"
        );
        assert_eq!(
            checked(
                substitute
                    .client
                    .from("job_claims")
                    .select("id")
                    .eq("job_id", &job)
                    .execute()
                    .await?,
                "Reopening creates no automatic claim for the substitute",
            )?,
            json!([])
        );
        assert_eq!(
            checked(
                substitute
                    .client
                    .from("assignment_sessions")
                    .select("id")
                    .eq("lecturer_id", &substitute.id)
                    .execute()
                    .await?,
                "Reopening reserves no automatic or partial interval",
            )?,
            json!([])
        );

        let reopening_audit = checked(
            fixture
                .service
                .from("audit_events")
                .select("actor_id,details")
                .eq("resource_id", &job)
                .eq("action", "job.reopened_after_assignment_release")
                .execute()
                .await?,
            "One committed automatic reopening audit despite cancellation retries",
        )?;
        assert_eq!(
            reopening_audit,
            json!([{
                "actor_id": cancelled_who.id,
                "details": { "claim_id": accepted["id"], "available_positions": 1 },
            }])
        );
        assert_eq!(read_metadata(&admin, &job).await?, state);

        let replacement = checked(
            substitute.client.rpc("claim_job", substitute_args).await?,
            "Replacement lecturer claims the full released position",
        )?;
        assert_eq!(replacement["status"], "confirmed");
        summary(vec![substitute.id.clone()]).await?;
        check_report(
            replacement["claim_id"].as_str().map(str::to_owned),
            Some(substitute.id.clone()),
        )
        .await?;

        assert_eq!(
            checked(
                cancelled_who
                    .client
                    .from("job_claims")
                    .select("*")
                    .eq("id", accepted_id)
                    .single()
                    .execute()
                    .await?,
                "Replacement never rewrites former accepted terms",
            )?,
            expected_cancelled
        );

        let final_claims = checked(
            admin
                .client
                .from("job_claims")
                .select("*")
                .eq("job_id", &job)
                .execute()
                .await?,
            "All original and replacement history remains",
        )?;
        let final_claims_arr = final_claims.as_array().expect("final_claims array");
        assert_eq!(final_claims_arr.len(), 2);
        assert_eq!(
            final_claims_arr
                .iter()
                .filter(|claim| claim["status"] == "confirmed")
                .count(),
            1
        );
        assert_eq!(
            final_claims_arr
                .iter()
                .filter(|claim| claim["status"] == "cancelled")
                .count(),
            1
        );

        let final_state = read_metadata(&admin, &job).await?;
        assert_eq!(final_state["confirmed_count"], 1);
        assert_eq!(final_state["open_positions"], 0);
        let active_session_count: usize = final_state["claims"]
            .as_array()
            .expect("final_state.claims")
            .iter()
            .flat_map(|claim| claim["sessions"].as_array().expect("claim.sessions"))
            .filter(|interval| interval["released_at"].is_null())
            .count();
        assert_eq!(active_session_count, 2);
        pass(
            "reasoned cancellation and automatic reopening preserve snapshots, avoid duplicate spending and require a new claim",
        );

        // Existing client and course building-block source totals describe one offer, not a fee for an
        // arbitrary new number of positions. Exercise those real creation paths too.
        let request = checked(
            client
                .client
                .rpc(
                    "create_client_request",
                    json!({
                        "p_organisation_id": organisation,
                        "p_payload": request_payload(5)?,
                        "p_client_id": random_uuid(),
                    }),
                )
                .await?,
            "Create actual client-originated request",
        )?;
        let client_job = track(
            checked(
                admin
                    .client
                    .rpc(
                        "publish_client_request",
                        json!({
                            "p_request_id": request,
                            "p_requires_contract": false,
                            "p_terms": "Fictional legacy client total remains one position",
                        }),
                    )
                    .await?,
                "Publish legacy client total",
            )?
            .as_str()
            .expect("clientJob UUID")
            .to_owned(),
        );

        let block = checked(
            admin
                .client
                .from("building_blocks")
                .select("default_template_id")
                .eq("code", "LPC3")
                .single()
                .execute()
                .await?,
            "Read canonical course building-block source without modifying it",
        )?;
        let template = checked(
            admin
                .client
                .rpc(
                    "duplicate_course_template",
                    json!({
                        "p_id": block["default_template_id"],
                        "p_title": format!("Fictional capacity course building-block {}", fixture.suffix),
                    }),
                )
                .await?,
            "Duplicate owned course building-block source fixture",
        )?
        .as_str()
        .expect("template UUID")
        .to_owned();
        templates
            .lock()
            .expect("templates mutex")
            .insert(template.clone());

        let run = checked(
            admin
                .client
                .rpc(
                    "save_course_run",
                    json!({
                        "p_id": Value::Null,
                        "p_payload": {
                            "template_id": template,
                            "organisation_id": organisation,
                            "delivery_type": "online",
                            "time_zone": "Europe/Berlin",
                            "venue": "Fictional capacity course building-block room",
                            "sessions": sessions(10)?,
                            "published": false,
                        },
                    }),
                )
                .await?,
            "Create owned course building-block course run",
        )?
        .as_str()
        .expect("run UUID")
        .to_owned();
        runs.lock().expect("runs mutex").insert(run.clone());

        let defaults = checked(
            admin
                .client
                .rpc("course_run_job_defaults", json!({ "p_course_run_id": run }))
                .await?,
            "Read immutable course building-block source revision",
        )?;
        let course_job = track(
            checked(
                admin
                    .client
                    .rpc(
                        "create_course_run_job",
                        json!({
                            "p_course_run_id": run,
                            "p_payload": {
                                "source_revision": defaults["source_revision"],
                                "gross_amount": 100.01,
                                "gross_total_amount": 100.01,
                                "currency": "EUR",
                                "rate_unit": "fixed_total",
                                "terms": "Fictional source total remains one position",
                                "requires_contract": false,
                                "status": "published",
                            },
                            "p_client_id": random_uuid(),
                        }),
                    )
                    .await?,
                "Create actual course building-block-source offer",
            )?
            .as_str()
            .expect("courseJob UUID")
            .to_owned(),
        );

        for single_job in [&client_job, &course_job] {
            let single = read_metadata(&admin, single_job).await?;
            assert_eq!(single["capacity"], 1);
            assert_eq!(single["capacity_basis"], "single_position");
            assert_eq!(single["open_positions"], 1);
        }
        assert_eq!(
            admin
                .client
                .rpc(
                    "create_course_run_job",
                    json!({
                        "p_course_run_id": run,
                        "p_payload": {
                            "source_revision": defaults["source_revision"],
                            "gross_amount": 100.01,
                            "gross_total_amount": 100.01,
                            "currency": "EUR",
                            "rate_unit": "fixed_total",
                            "capacity": 2,
                        },
                        "p_client_id": random_uuid(),
                    }),
                )
                .await?
                .error_code(),
            Some("22023")
        );
        pass(
            "actual client and course building-block creation retain capacity one and reject retroactive budget multiplication",
        );
        println!("{checks} real Auth/password-only authentication/REST job capacity checks passed.");
        Ok(())
    })
    .await
    .expect("api_jobs_capacity failed");
}
