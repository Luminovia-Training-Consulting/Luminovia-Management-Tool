//! Ported from `scripts/jobs-capacity-db-tests.mjs`.
//! Real PostgreSQL slot/currency/budget/concurrency checks.

use std::future::Future;

use serde_json::{Value, json};
use tokio::task::JoinSet;

use crate::qa;
use crate::qa::QaError;
use crate::qa::academy::format_utc_millis;
use crate::qa::contracts::rpc_response;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::takeover::takeover_lecturer_fixtures;
use crate::qa::util::random_uuid;

fn assert_rejects<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected error matching {pattern}"));
    assert!(err.matches(pattern), "expected {pattern}, got: {err}");
}

fn json_num(value: &Value) -> Result<f64, QaError> {
    if let Some(n) = value.as_f64() {
        return Ok(n);
    }
    if let Some(s) = value.as_str() {
        return s
            .parse::<f64>()
            .map_err(|err| QaError::new(format!("Invalid numeric string {s:?}: {err}")));
    }
    Err(QaError::new(format!(
        "Expected numeric JSON value, got {value}"
    )))
}

fn utc_2042_iso(day: i64, hour: i64) -> Result<String, QaError> {
    let base = "2042-01-01T00:00:00Z"
        .parse::<jiff::Timestamp>()
        .map_err(|err| QaError::new(format!("Invalid 2042 base timestamp: {err}")))?
        .as_millisecond();
    let ms = base + (day - 1) * 86_400_000 + hour * 3_600_000;
    format_utc_millis(ms)
}

fn build_body(day: &mut i64, gross: bool, currency: &str) -> Result<Value, QaError> {
    *day += 3;
    let d = *day;
    let sessions: Vec<Value> = [0_i64, 1_i64]
        .into_iter()
        .map(|n| {
            Ok(json!({
                "starts_at": utc_2042_iso(d + n, 8)?,
                "ends_at": utc_2042_iso(d + n, 9)?,
            }))
        })
        .collect::<Result<Vec<_>, QaError>>()?;
    let mut obj = json!({
        "title": "Fictional per-position teaching offer",
        "description": "One entire multi-day block per lecturer position",
        "customer_name": "Fictional position academy",
        "delivery_type": "online",
        "time_zone": "Europe/Berlin",
        "status": "published",
        "currency": currency,
        "rate_unit": "fixed_total",
        "terms": "Immutable fictional position agreement",
        "requires_contract": false,
        "sessions": sessions,
    });
    if let Some(map) = obj.as_object_mut() {
        if gross {
            map.insert("gross_amount".to_owned(), json!(100.01));
            map.insert("gross_total_amount".to_owned(), json!(100.01));
        } else {
            map.insert("amount".to_owned(), json!(50));
            map.insert("total_amount".to_owned(), json!(50));
        }
    }
    Ok(obj)
}

async fn create_capacity_job(
    db: &TestDatabase,
    manager: &str,
    capacity: i64,
    key: &str,
    payload: &Value,
) -> Result<String, QaError> {
    let job = db
        .actor_with_aal(
            manager,
            "aal1",
            &format!(
                "select public.create_capacity_job({}::jsonb,{capacity},'{key}')",
                q(&payload.to_string()),
            ),
        )
        .await?;
    rpc_response("create_capacity_job", 200, &Value::String(job.clone()))?;
    Ok(job)
}

async fn meta(db: &TestDatabase, job: &str, who: &str, aal: &str) -> Result<Value, QaError> {
    let raw = db
        .actor_with_aal(who, aal, &format!("select public.job_lifecycle('{job}')"))
        .await?;
    Ok(serde_json::from_str(&raw)?)
}

async fn claim_job(db: &TestDatabase, job: &str, who: &str, key: &str) -> Result<Value, QaError> {
    let version = db
        .sql(&format!(
            "select case when exists(select 1 from private.job_commission_offers where job_id = '{job}' and pricing_mode = 'role_split') then private.role_quote_version(terms_version, '{who}') else terms_version end\n             \
             from public.jobs\n             \
             where id = '{job}'"
        ))
        .await?;
    db.actor_json(
        who,
        &format!("select public.claim_job('{job}','{key}',{version})"),
    )
    .await
}

async fn cancel_assignment(
    db: &TestDatabase,
    claim_id: &str,
    who: &str,
) -> Result<String, QaError> {
    db.actor(
        who,
        &format!(
            "select public.cancel_job_assignment('{claim_id}','Fictional position cancellation','{}')",
            random_uuid(),
        ),
    )
    .await
}

async fn check<F, Fut>(name: &str, checks: &mut usize, run: F) -> Result<(), QaError>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<(), QaError>>,
{
    run().await?;
    *checks += 1;
    println!("PASS {name}");
    Ok(())
}

#[tokio::test]
async fn db_jobs_capacity() {
    if !qa::require_portal_test_mode("db_jobs_capacity") {
        return;
    }

    with_default_test_database("job_capacity", |db| async move {
        let manager = random_uuid();
        let client = random_uuid();
        let teachers: Vec<String> = (0..12).map(|_| random_uuid()).collect();

        let teacher_user_values = teachers
            .iter()
            .enumerate()
            .map(|(i, id)| format!("('{id}','capacity-{i}@example.invalid')"))
            .collect::<Vec<_>>()
            .join(",");
        let teacher_role_values = teachers
            .iter()
            .map(|id| format!("('{id}','lecturer')"))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "insert into auth.users(id, email)\n         \
             values ('{manager}', 'capacity-admin@example.invalid'),\n                \
             ('{client}', 'capacity-client@example.invalid'), {teacher_user_values};\n        \
             insert into public.user_roles(user_id, role)\n        \
             values ('{manager}', 'admin'),\n               \
             ('{client}', 'client'), {teacher_role_values}",
        ))
        .await?;

        let teacher_refs: Vec<&str> = teachers.iter().map(String::as_str).collect();
        takeover_lecturer_fixtures(&db, &teacher_refs, true).await?;
        db.actor_with_aal(
            &manager,
            "aal1",
            "select public.configure_compensation_policy(31,73,0)",
        )
        .await?;

        let mut day = 0_i64;
        let mut checks = 0_usize;

        check(
            "Single-lecturer creation is atomic/idempotent and rejects invalid capacity or missing permission",
            &mut checks,
            || async {
                for capacity in [0_i64, 2, 21] {
                    let payload = build_body(&mut day, false, "EUR")?;
                    assert_rejects(
                        create_capacity_job(&db, &manager, capacity, &random_uuid(), &payload)
                            .await,
                        "22023",
                    );
                }
                let forbidden_payload = build_body(&mut day, false, "EUR")?;
                assert_rejects(
                    db.actor(
                        &teachers[0],
                        &format!(
                            "select public.create_capacity_job('{}'::jsonb,1,'{}')",
                            forbidden_payload,
                            random_uuid(),
                        ),
                    )
                    .await,
                    "42501",
                );
                let payload = build_body(&mut day, false, "EUR")?;
                let key = random_uuid();
                let job = create_capacity_job(&db, &manager, 1, &key, &payload).await?;
                assert_eq!(
                    create_capacity_job(&db, &manager, 1, &key, &payload).await?,
                    job
                );
                assert_rejects(
                    create_capacity_job(&db, &manager, 2, &key, &payload).await,
                    "22023",
                );
                let state = meta(&db, &job, &manager, "aal1").await?;
                assert_eq!(state["capacity"], 1);
                assert_eq!(state["confirmed_count"], 0);
                assert_eq!(state["open_positions"], 1);
                Ok(())
            },
        )
        .await?;

        check(
            "Job creation and legacy totals retain single-position meaning",
            &mut checks,
            || async {
                let payload = build_body(&mut day, false, "EUR")?;
                let job = db
                    .actor_with_aal(
                        &manager,
                        "aal1",
                        &format!("select public.create_job({}::jsonb)", q(&payload.to_string())),
                    )
                    .await?;
                let state = meta(&db, &job, &manager, "aal1").await?;
                assert_eq!(state["capacity"], 1);
                assert_eq!(state["capacity_basis"], "single_position");
                assert_rejects(
                    db.sql(&format!(
                        "update public.jobs\n                     set capacity=3\n                     where id = '{job}'"
                    ))
                    .await,
                    "22023",
                );
                Ok(())
            },
        )
        .await?;

        check(
            "Fifty concurrent claims confirm one lecturer for every session",
            &mut checks,
            || async {
                let payload = build_body(&mut day, false, "EUR")?;
                let job = create_capacity_job(&db, &manager, 1, &random_uuid(), &payload).await?;
                let mut set = JoinSet::new();
                for i in 0..50_usize {
                    let db = db.clone();
                    let job = job.clone();
                    let who = teachers[i % teachers.len()].clone();
                    let key = random_uuid();
                    set.spawn(async move { claim_job(&db, &job, &who, &key).await });
                }
                let mut results = Vec::with_capacity(50);
                while let Some(res) = set.join_next().await {
                    let val = res
                        .map_err(|err| QaError::new(format!("claim task panicked: {err}")))??;
                    results.push(val);
                }
                assert_eq!(
                    results.iter().filter(|r| r["status"] == "confirmed").count(),
                    1
                );
                assert!(results.iter().all(|r| matches!(
                    r["status"].as_str(),
                    Some("confirmed" | "filled" | "already_assigned")
                )));
                assert_eq!(
                    db.sql(&format!(
                        "select count(distinct lecturer_id)\n                     \
                         from public.job_claims\n                     \
                         where job_id = '{job}'\n                       \
                         and status = 'confirmed'"
                    ))
                    .await?,
                    "1"
                );
                assert_eq!(
                    db.sql(&format!(
                        "select count(*)\n                     \
                         from public.assignment_sessions a\n                              \
                         join public.job_claims c on c.id = a.claim_id\n                     \
                         where c.job_id = '{job}'\n                       \
                         and a.released_at is null"
                    ))
                    .await?,
                    "2"
                );
                assert_eq!(
                    db.sql(&format!(
                        "select status\n                           \
                         from public.jobs\n                           \
                         where id = '{job}'"
                    ))
                    .await?,
                    "filled"
                );
                assert_eq!(
                    meta(&db, &job, &manager, "aal1").await?["open_positions"],
                    0
                );
                Ok(())
            },
        )
        .await?;

        check(
            "An overlapping interval prevents the full claim",
            &mut checks,
            || async {
                let payload = build_body(&mut day, false, "EUR")?;
                let job = create_capacity_job(&db, &manager, 1, &random_uuid(), &payload).await?;
                let times = db
                    .sql_json(&format!(
                        "select json_build_array(starts_at, ends_at)::text\n                           \
                         from public.job_sessions\n                           \
                         where job_id = '{job}'\n                           \
                         order by starts_at limit 1"
                    ))
                    .await?;
                let starts_at = times[0]
                    .as_str()
                    .ok_or_else(|| QaError::new("expected starts_at"))?;
                let ends_at = times[1]
                    .as_str()
                    .ok_or_else(|| QaError::new("expected ends_at"))?;
                let event_id = db
                    .actor(
                        &teachers[1],
                        &format!(
                            "insert into public.personal_events(user_id, title, starts_at, ends_at, time_zone)\n                 \
                             values ('{}', 'Fictional position conflict',\n                         \
                             {}::timestamptz, {}::timestamptz, 'UTC')\n                 \
                             returning id",
                            teachers[1],
                            q(starts_at),
                            q(ends_at),
                        ),
                    )
                    .await?;
                assert!(
                    event_id.len() == 36
                        && event_id
                            .bytes()
                            .all(|b| b.is_ascii_hexdigit() || b == b'-'),
                    "expected UUID event_id, got {event_id:?}"
                );
                assert_eq!(
                    db.sql(&format!(
                        "select count(*) from public.personal_events\n                           \
                         where id = '{event_id}' and user_id = '{}'",
                        teachers[1],
                    ))
                    .await?,
                    "1",
                    "The lecturer's private conflict event must be persisted before claiming"
                );
                assert_eq!(
                    claim_job(&db, &job, &teachers[1], &random_uuid()).await?["status"],
                    "conflict"
                );
                assert_eq!(
                    meta(&db, &job, &manager, "aal1").await?["confirmed_count"],
                    0
                );
                let key = random_uuid();
                let winner = claim_job(&db, &job, &teachers[0], &key).await?;
                assert_eq!(winner["status"], "confirmed");
                assert_eq!(claim_job(&db, &job, &teachers[0], &key).await?, winner);
                assert_eq!(
                    claim_job(&db, &job, &teachers[2], &random_uuid()).await?["status"],
                    "filled"
                );
                Ok(())
            },
        )
        .await?;

        check(
            "Capacity remains one and accepted monetary quotes are preserved",
            &mut checks,
            || async {
                let payload = build_body(&mut day, false, "EUR")?;
                let job = create_capacity_job(&db, &manager, 1, &random_uuid(), &payload).await?;
                let initial = meta(&db, &job, &manager, "aal1").await?;
                assert_eq!(initial["can_set_capacity"], false);
                assert_eq!(
                    db.sql("select to_regprocedure('public.set_job_capacity(uuid,integer,integer,uuid)') is null")
                        .await?,
                    "t"
                );
                let c = claim_job(&db, &job, &teachers[2], &random_uuid()).await?;
                assert_eq!(c["status"], "confirmed");
                assert_eq!(meta(&db, &job, &manager, "aal1").await?["capacity"], 1);
                let claim_id = c["claim_id"]
                    .as_str()
                    .ok_or_else(|| QaError::new("expected claim_id"))?;
                assert_eq!(
                    db.sql(&format!(
                        "select total_amount\n                     \
                         from public.job_claims\n                     \
                         where id = '{claim_id}'"
                    ))
                    .await?,
                    "50.00"
                );
                Ok(())
            },
        )
        .await?;

        check(
            "The company budget stays exact, with successful release and full reassignment",
            &mut checks,
            || async {
                let payload = build_body(&mut day, true, "EUR")?;
                let job = create_capacity_job(&db, &manager, 1, &random_uuid(), &payload).await?;
                let org = db
                    .sql(&format!(
                        "select organisation_id\n                 \
                         from private.job_commission_offers\n                 \
                         where job_id = '{job}'"
                    ))
                    .await?;
                db.actor_with_aal(
                    &manager,
                    "aal1",
                    &format!("select public.manage_client_organisation('{client}','{org}')"),
                )
                .await?;
                let confirmed = claim_job(&db, &job, &teachers[0], &random_uuid()).await?;
                assert_eq!(confirmed["status"], "confirmed");
                assert_eq!(
                    json_num(&meta(&db, &job, &manager, "aal1").await?["gross_budget"])?,
                    100.01
                );
                assert_eq!(
                    meta(&db, &job, &teachers[0], "aal1").await?["gross_budget"],
                    Value::Null
                );

                let summary = || {
                    let db = db.clone();
                    let client = client.clone();
                    let org = org.clone();
                    async move {
                        db.actor_json(
                            &client,
                            &format!(
                                "select to_jsonb(s)\n                         \
                                 from public.client_spend_summary() s\n                         \
                                 where organisation_id = '{org}'"
                            ),
                        )
                        .await
                    }
                };

                let mut total = summary().await?;
                assert_eq!(json_num(&total["request_count"])?, 1.0);
                assert_eq!(json_num(&total["assigned_count"])?, 1.0);
                assert_eq!(json_num(&total["gross_total_amount"])?, 100.01);
                assert_eq!(json_num(&total["gross_assigned_amount"])?, 100.01);
                assert_eq!(total["teachers"].as_array().map(Vec::len), Some(1));

                let mut requests = db
                    .actor_json(
                        &client,
                        &format!(
                            "select jsonb_agg(to_jsonb(r))\n                     \
                             from public.client_requests('{org}') r"
                        ),
                    )
                    .await?;
                assert_eq!(requests.as_array().map(Vec::len), Some(1));
                assert_eq!(
                    requests[0]["assigned_lecturers"].as_array().map(Vec::len),
                    Some(1)
                );
                assert_eq!(json_num(&requests[0]["gross_total_amount"])?, 100.01);

                let confirmed_claim_id = confirmed["claim_id"]
                    .as_str()
                    .ok_or_else(|| QaError::new("expected confirmed claim_id"))?;
                let snapshot = db
                    .sql(&format!(
                        "select to_jsonb(l)\n                 \
                         from private.claim_revenue_ledger l\n                 \
                         where claim_id = '{confirmed_claim_id}'"
                    ))
                    .await?;
                cancel_assignment(&db, confirmed_claim_id, &teachers[0]).await?;
                assert_eq!(
                    db.sql(&format!(
                        "select to_jsonb(l)\n                     \
                         from private.claim_revenue_ledger l\n                     \
                         where claim_id = '{confirmed_claim_id}'"
                    ))
                    .await?,
                    snapshot
                );
                assert_eq!(
                    meta(&db, &job, &manager, "aal1").await?["confirmed_count"],
                    0
                );
                // A future release with eligible lecturers reopens immediately.
                assert_eq!(
                    meta(&db, &job, &manager, "aal1").await?["open_positions"],
                    1
                );
                assert_eq!(
                    db.sql(&format!("select status from public.jobs where id='{job}'"))
                        .await?,
                    "published"
                );
                assert_eq!(
                    db.sql(&format!(
                        "select count(*) from public.audit_events where action='job.reopened_after_assignment_release' and resource_id='{job}'"
                    ))
                    .await?,
                    "1"
                );

                total = summary().await?;
                assert_eq!(json_num(&total["gross_assigned_amount"])?, 0.0);
                assert_eq!(json_num(&total["request_count"])?, 1.0);
                assert_eq!(
                    claim_job(&db, &job, &teachers[4], &random_uuid()).await?["status"],
                    "confirmed"
                );
                assert_eq!(
                    meta(&db, &job, &manager, "aal1").await?["confirmed_count"],
                    1
                );
                total = summary().await?;
                assert_eq!(json_num(&total["gross_assigned_amount"])?, 100.01);
                assert_eq!(total["teachers"].as_array().map(Vec::len), Some(1));
                let has_first_teacher = total["teachers"]
                    .as_array()
                    .is_some_and(|list| list.iter().any(|t| t["id"] == teachers[0]));
                assert!(!has_first_teacher);

                requests = db
                    .actor_json(
                        &client,
                        &format!(
                            "select jsonb_agg(to_jsonb(r))\n                     \
                             from public.client_requests('{org}') r"
                        ),
                    )
                    .await?;
                assert_eq!(requests.as_array().map(Vec::len), Some(1));
                assert_eq!(
                    requests[0]["assigned_lecturers"].as_array().map(Vec::len),
                    Some(1)
                );
                Ok(())
            },
        )
        .await?;

        check(
            "Explicit management owners and future lecturer ownership stay usable",
            &mut checks,
            || async {
                let managed_payload = build_body(&mut day, false, "EUR")?;
                let managed =
                    create_capacity_job(&db, &manager, 1, &random_uuid(), &managed_payload).await?;
                let first = claim_job(&db, &managed, &teachers[3], &random_uuid()).await?;
                let first_claim_id = first["claim_id"]
                    .as_str()
                    .ok_or_else(|| QaError::new("expected first claim_id"))?;
                let managed_room = db
                    .sql(&format!(
                        "select id\n                 \
                         from public.chat_rooms\n                 \
                         where job_id = '{managed}'\n                   \
                         and kind = 'lecturer_course'"
                    ))
                    .await?;
                db.actor(
                    &teachers[3],
                    &format!("select public.manage_chat_member('{managed_room}','{manager}',false)"),
                )
                .await?;
                // Fixture represents an explicitly assigned manager owner, whose authority
                // must survive another lecturer's cancellation without an admin bypass.
                db.sql(&format!(
                    "update public.chat_rooms\n                 \
                     set owner_id='{manager}'\n                 \
                     where id = '{managed_room}'"
                ))
                .await?;
                cancel_assignment(&db, first_claim_id, &teachers[3]).await?;
                assert_eq!(
                    db.sql(&format!(
                        "select owner_id\n                     \
                         from public.chat_rooms\n                     \
                         where id = '{managed_room}'"
                    ))
                    .await?,
                    manager
                );
                db.actor_with_aal(
                    &manager,
                    "aal1",
                    &format!(
                        "select public.manage_chat_member('{managed_room}','{}',false)",
                        teachers[8]
                    ),
                )
                .await?;

                let last_payload = build_body(&mut day, false, "EUR")?;
                let last_job =
                    create_capacity_job(&db, &manager, 1, &random_uuid(), &last_payload).await?;
                let last = claim_job(&db, &last_job, &teachers[5], &random_uuid()).await?;
                let last_claim_id = last["claim_id"]
                    .as_str()
                    .ok_or_else(|| QaError::new("expected last claim_id"))?;
                let last_room = db
                    .sql(&format!(
                        "select id\n                 \
                         from public.chat_rooms\n                 \
                         where job_id = '{last_job}'\n                   \
                         and kind = 'lecturer_course'"
                    ))
                    .await?;
                cancel_assignment(&db, last_claim_id, &teachers[5]).await?;
                assert_eq!(
                    db.sql(&format!(
                        "select owner_id is null\n                     \
                         from public.chat_rooms\n                     \
                         where id = '{last_room}'"
                    ))
                    .await?,
                    "t"
                );
                assert_eq!(
                    db.sql(&format!("select status from public.jobs where id='{last_job}'"))
                        .await?,
                    "published"
                );
                assert_eq!(
                    meta(&db, &last_job, &manager, "aal1").await?["open_positions"],
                    1
                );
                assert_eq!(
                    db.sql(&format!(
                        "select count(*) from public.audit_events where action='job.reopened_after_assignment_release' and resource_id='{last_job}'"
                    ))
                    .await?,
                    "1"
                );
                assert_eq!(
                    claim_job(&db, &last_job, &teachers[9], &random_uuid()).await?["status"],
                    "confirmed"
                );
                assert_eq!(
                    db.sql(&format!(
                        "select owner_id\n                     \
                         from public.chat_rooms\n                     \
                         where id = '{last_room}'"
                    ))
                    .await?,
                    teachers[9]
                );
                db.actor(
                    &teachers[9],
                    &format!(
                        "select public.manage_chat_member('{last_room}','{}',false)",
                        teachers[10]
                    ),
                )
                .await?;
                let sent = db
                    .actor(
                        &teachers[9],
                        &format!(
                            "select public.send_message('{last_room}','Fictional reopened owner','{}')",
                            random_uuid()
                        ),
                    )
                    .await?;
                assert!(!sent.is_empty());
                Ok(())
            },
        )
        .await?;

        check(
            "Whole replacement releases the original only when the complete job can be confirmed",
            &mut checks,
            || async {
                let payload = build_body(&mut day, false, "EUR")?;
                let job = create_capacity_job(&db, &manager, 1, &random_uuid(), &payload).await?;
                let original = claim_job(&db, &job, &teachers[0], &random_uuid()).await?;
                assert_eq!(original["status"], "confirmed");
                let original_claim_id = original["claim_id"]
                    .as_str()
                    .ok_or_else(|| QaError::new("expected original claim_id"))?;
                let candidates = db
                    .actor_json(
                        &manager,
                        &format!("select public.job_replacement_candidates('{original_claim_id}','')"),
                    )
                    .await?;
                let candidate = candidates
                    .as_array()
                    .and_then(|list| list.iter().find(|c| c["id"] == teachers[1]))
                    .ok_or_else(|| QaError::new("expected replacement candidate"))?
                    .clone();
                assert_eq!(candidate["eligibility"], "eligible");
                let candidate_terms_version = candidate["terms_version"]
                    .as_i64()
                    .ok_or_else(|| QaError::new("expected candidate terms_version"))?;
                let version = meta(&db, &job, &manager, "aal1").await?["version"]
                    .as_i64()
                    .ok_or_else(|| QaError::new("expected job version"))?;

                let replace = |key: &str| {
                    let db = db.clone();
                    let manager = manager.clone();
                    let original_claim_id = original_claim_id.to_owned();
                    let replacement_teacher = teachers[1].clone();
                    let key = key.to_owned();
                    async move {
                        db.actor_json(
                            &manager,
                            &format!(
                                "select public.replace_job_lecturer('{original_claim_id}','{replacement_teacher}',\n                    \
                                 {candidate_terms_version},{version},'{key}','Fictional whole assignment handover')"
                            ),
                        )
                        .await
                    }
                };

                let event = random_uuid();
                db.sql(&format!(
                    "insert into public.personal_events(id,user_id,title,starts_at,ends_at)\n                \
                     select '{event}','{}','Fictional overlapping lesson',starts_at,ends_at\n                \
                     from public.job_sessions where job_id='{job}' order by starts_at desc limit 1",
                    teachers[1],
                ))
                .await?;
                assert_eq!(replace(&random_uuid()).await?["status"], "conflict");
                assert_eq!(
                    db.sql(&format!(
                        "select status from public.job_claims where id='{original_claim_id}'"
                    ))
                    .await?,
                    "confirmed"
                );
                db.sql(&format!(
                    "delete from public.personal_events where id='{event}'"
                ))
                .await?;
                let key = random_uuid();
                let replacement = replace(&key).await?;
                assert_eq!(replacement["status"], "confirmed");
                assert_eq!(replace(&key).await?, replacement);
                assert_eq!(
                    db.sql(&format!(
                        "select status from public.job_claims where id='{original_claim_id}'"
                    ))
                    .await?,
                    "cancelled"
                );
                let replacement_claim_id = replacement["claim_id"]
                    .as_str()
                    .ok_or_else(|| QaError::new("expected replacement claim_id"))?;
                assert_eq!(
                    db.sql(&format!(
                        "select count(*) from public.assignment_sessions\n                \
                         where claim_id='{replacement_claim_id}' and released_at is null"
                    ))
                    .await?,
                    "2"
                );
                assert_eq!(
                    meta(&db, &job, &manager, "aal1").await?["confirmed_count"],
                    1
                );
                assert_rejects(
                    db.actor(
                        &manager,
                        &format!(
                            "select public.save_assignment_change(null,'{replacement_claim_id}',\n                    \
                             '{{\"reason\":\"Fictional new fee request\",\"changes\":{{\"amount\":55,\"total_amount\":55}}}}',0,'{}')",
                            random_uuid(),
                        ),
                    )
                    .await,
                    "22023",
                );
                Ok(())
            },
        )
        .await?;

        check(
            "Board metadata is management/permission-only and accepted rows cannot transition by dragging or legacy API",
            &mut checks,
            || async {
                assert_rejects(
                    db.actor(&teachers[0], "select public.job_board()").await,
                    "42501",
                );
                let board_raw = db
                    .actor_with_aal(&manager, "aal1", "select public.job_board()")
                    .await?;
                let board: Value = serde_json::from_str(&board_raw)?;
                rpc_response("job_board", 200, &board)?;
                let rows = board
                    .as_array()
                    .ok_or_else(|| QaError::new("expected job_board array"))?;
                assert!(rows.iter().any(|row| row["can_transition"] == false));
                assert!(rows.iter().all(|row| {
                    let cap = row["capacity"].as_i64().unwrap_or(0);
                    let cnt = row["confirmed_count"].as_i64().unwrap_or(-1);
                    cap >= 1 && cnt >= 0 && cnt <= cap
                }));
                let row = rows
                    .iter()
                    .find(|x| x["confirmed_count"].as_i64().is_some_and(|c| c > 0))
                    .ok_or_else(|| QaError::new("expected a job_board row with confirmed_count > 0"))?;
                let row_id = row["id"]
                    .as_str()
                    .ok_or_else(|| QaError::new("expected row.id"))?;
                let row_version = row["version"]
                    .as_i64()
                    .ok_or_else(|| QaError::new("expected row.version"))?;
                assert_rejects(
                    db.actor_with_aal(
                        &manager,
                        "aal1",
                        &format!(
                            "select public.manage_job_offer('{row_id}','published',{row_version},'{}')",
                            random_uuid(),
                        ),
                    )
                    .await,
                    "Cancel confirmed",
                );
                assert_rejects(
                    db.actor_with_aal(
                        &manager,
                        "aal1",
                        &format!("select public.set_job_status('{row_id}','published')"),
                    )
                    .await,
                    "frozen",
                );
                Ok(())
            },
        )
        .await?;

        println!("{checks} job capacity PostgreSQL checks passed.");
        Ok(())
    })
    .await
    .expect("db_jobs_capacity failed");
}
