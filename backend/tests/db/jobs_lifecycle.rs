//! Ported from `scripts/jobs-lifecycle-db-tests.mjs`.
//! Real PostgreSQL lifecycle/revenue/availability regression cases. Native
//! Auth, Storage and realtime are verified separately by the actual API suite.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use jiff::Timestamp;
use serde_json::{Value, json};
use tokio::task::JoinSet;

use crate::qa::QaError;
use crate::qa::academy::format_utc_millis;
use crate::qa::contracts::rpc_response;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::takeover::takeover_lecturer_fixtures;
use crate::qa::util::random_uuid;

const ADMIN: &str = "c6000000-0000-4000-8000-000000000001";
const TEACHER: &str = "c6000000-0000-4000-8000-000000000002";
const PEER: &str = "c6000000-0000-4000-8000-000000000003";
const PARTICIPANT: &str = "c6000000-0000-4000-8000-000000000004";
const LATE_READER: &str = "c6000000-0000-4000-8000-000000000005";

// 2039-01-01T00:00:00Z in epoch milliseconds:
// Date.UTC(2039, 0, day + n, 8) = UTC_2039_01_01_MS + (day + n - 1) * 86_400_000 + 8 * 3_600_000.
fn utc_2039_iso(day_offset_from_jan1: i64, hour: i64) -> Result<String, QaError> {
    let base = "2039-01-01T00:00:00Z"
        .parse::<jiff::Timestamp>()
        .map_err(|e| QaError::new(format!("2039 base timestamp error: {e}")))?
        .as_millisecond();
    let ms = base + (day_offset_from_jan1 - 1) * 86_400_000 + hour * 3_600_000;
    format_utc_millis(ms)
}

fn payload(day: i64) -> Result<Value, QaError> {
    let sessions: Vec<Value> = [1_i64, 2_i64]
        .into_iter()
        .map(|n| {
            Ok(json!({
                "starts_at": utc_2039_iso(day + n, 8)?,
                "ends_at": utc_2039_iso(day + n, 9)?,
            }))
        })
        .collect::<Result<Vec<_>, QaError>>()?;
    Ok(json!({
        "title": "Fictional lifecycle teaching block",
        "customer_name": "Fictional lifecycle customer",
        "delivery_type": "online",
        "status": "published",
        "amount": 100,
        "total_amount": 200,
        "currency": "EUR",
        "rate_unit": "per_day",
        "terms": "Accepted fictional terms",
        "sessions": sessions,
    }))
}

async fn create_job(db: &TestDatabase, day: &mut i64) -> Result<String, QaError> {
    let body = payload(*day)?;
    let result = db
        .actor_with_aal(
            ADMIN,
            "aal1",
            &format!("select public.create_job({}::jsonb)", q(&body.to_string())),
        )
        .await?;
    *day += 3;
    Ok(result)
}

fn is_positive_int_str(s: &str) -> bool {
    !s.is_empty() && !s.starts_with('0') && s.bytes().all(|b| b.is_ascii_digit())
}

async fn quote_version(db: &TestDatabase, job: &str, who: &str) -> Result<String, QaError> {
    let version = db
        .actor(
            who,
            &format!(
                "select item->>'terms_version' from jsonb_array_elements(public.job_offers()) item where item->>'id'='{job}'"
            ),
        )
        .await?;
    assert!(
        is_positive_int_str(&version),
        "A visible offer must supply its consent version (got {version:?})"
    );
    Ok(version)
}

async fn claim_job(
    db: &TestDatabase,
    job: &str,
    who: &str,
    key: Option<&str>,
    reviewed_version: Option<&str>,
) -> Result<Value, QaError> {
    let version = match reviewed_version {
        Some(v) => v.to_owned(),
        None => quote_version(db, job, who).await?,
    };
    assert!(
        is_positive_int_str(&version),
        "Claims must carry a previously observed numeric quote token (got {version:?})"
    );
    let key_owned = key.map_or_else(random_uuid, str::to_owned);
    db.actor_json(
        who,
        &format!("select public.claim_job('{job}','{key_owned}',{version})"),
    )
    .await
}

async fn state(db: &TestDatabase, job: &str, who: &str, aal: &str) -> Result<Value, QaError> {
    let raw = db
        .actor_with_aal(who, aal, &format!("select public.job_lifecycle('{job}')"))
        .await?;
    let val: Value = serde_json::from_str(&raw)?;
    rpc_response("job_lifecycle", 200, &val)?;
    Ok(val)
}

async fn action(
    db: &TestDatabase,
    job: &str,
    action_type: &str,
    values: Value,
    key: Option<&str>,
    version: Option<i64>,
) -> Result<String, QaError> {
    let ver = match version {
        Some(v) => v,
        None => state(db, job, ADMIN, "aal1").await?["version"]
            .as_i64()
            .expect("job_lifecycle version"),
    };
    let key_owned = key.map_or_else(random_uuid, str::to_owned);
    let raw = db
        .actor_with_aal(
            ADMIN,
            "aal1",
            &format!(
                "select public.manage_job_offer('{job}',{},{ver},'{key_owned}',{}::jsonb)",
                q(action_type),
                q(&values.to_string()),
            ),
        )
        .await?;
    rpc_response("manage_job_offer", 200, &Value::String(raw.clone()))?;
    Ok(raw)
}

async fn cancel(
    db: &TestDatabase,
    id: &str,
    who: &str,
    reason: &str,
    key: Option<&str>,
    aal: &str,
) -> Result<String, QaError> {
    let key_owned = key.map_or_else(random_uuid, str::to_owned);
    db.actor_with_aal(
        who,
        aal,
        &format!(
            "select public.cancel_job_assignment('{id}',{},'{key_owned}')",
            q(reason)
        ),
    )
    .await
}

fn json_deep_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(na), Value::Number(nb)) => {
            if na == nb {
                return true;
            }
            match (na.as_f64(), nb.as_f64()) {
                (Some(fa), Some(fb)) => fa == fb,
                _ => false,
            }
        }
        (Value::Array(aa), Value::Array(ab)) => {
            aa.len() == ab.len() && aa.iter().zip(ab.iter()).all(|(x, y)| json_deep_eq(x, y))
        }
        (Value::Object(oa), Value::Object(ob)) => {
            oa.len() == ob.len()
                && oa
                    .iter()
                    .all(|(k, v)| ob.get(k).is_some_and(|vb| json_deep_eq(v, vb)))
        }
        _ => a == b,
    }
}

fn assert_json_deep_eq(left: &Value, right: &Value, context: &str) {
    assert!(
        json_deep_eq(left, right),
        "{context}: JSON values differ:\n  left:  {left}\n  right: {right}"
    );
}

fn as_f64_field(v: &Value, key: &str) -> f64 {
    v.get(key)
        .and_then(|val| {
            val.as_f64()
                .or_else(|| val.as_str().and_then(|s| s.parse::<f64>().ok()))
        })
        .unwrap_or_else(|| panic!("expected numeric field '{key}' in {v}"))
}

fn assert_num_eq(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-9,
        "expected {expected}, got {actual}"
    );
}

#[tokio::test]
async fn db_jobs_lifecycle() {
    if !crate::qa::require_portal_test_mode("db_jobs_lifecycle") {
        return;
    }

    with_default_test_database("job_lifecycle", |db: Arc<TestDatabase>| async move {
        let mut checks = 0_usize;

        db.sql(&format!(
            "insert into auth.users(id,email) values\
             ('{ADMIN}','lifecycle-admin@example.invalid'),\
             ('{TEACHER}','lifecycle-teacher@example.invalid'),\
             ('{PEER}','lifecycle-peer@example.invalid'),\
             ('{PARTICIPANT}','lifecycle-participant@example.invalid'),\
             ('{LATE_READER}','lifecycle-late-reader@example.invalid');\
             insert into public.user_roles(user_id,role) values\
             ('{ADMIN}','admin'),('{TEACHER}','lecturer'),('{PEER}','lecturer'),\
             ('{PARTICIPANT}','participant'),('{LATE_READER}','lecturer');"
        ))
        .await?;
        takeover_lecturer_fixtures(&db, &[TEACHER, PEER, LATE_READER], true).await?;
        db.actor_with_aal(ADMIN, "aal1", "select public.configure_compensation_policy(31,73,0)")
            .await?;

        let mut day: i64 = 1;

        // Check 1: Only active managers with permission can mutate offers; foreign and participant cancellation/read fail
        {
            let job = create_job(&db, &mut day).await?;
            let c = claim_job(&db, &job, TEACHER, None, None).await?;
            let claim_id = c["claim_id"].as_str().unwrap();

            let err = db
                .actor(
                    ADMIN,
                    &format!(
                        "select public.manage_job_offer('{job}','archived',1,'{}')",
                        random_uuid()
                    ),
                )
                .await
                .expect_err("expected 40001");
            assert!(err.matches("40001"), "{err}");

            let err = cancel(&db, claim_id, PEER, "Fictional scheduling change", None, "aal1")
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            let err = cancel(
                &db,
                claim_id,
                PARTICIPANT,
                "Fictional scheduling change",
                None,
                "aal1",
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            let err = state(&db, &job, PARTICIPANT, "aal1")
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            let err = cancel(&db, claim_id, TEACHER, "no", None, "aal1")
                .await
                .expect_err("expected 22023");
            assert!(err.matches("22023"), "{err}");

            checks += 1;
            println!(
                "PASS Only active managers with permission can mutate offers; foreign and participant cancellation/read fail"
            );
        }

        // Check 2: Eligible cancellation reopens the job, preserves accepted evidence, releases calendar and revokes course chat
        {
            let job = create_job(&db, &mut day).await?;
            let c = claim_job(&db, &job, TEACHER, None, None).await?;
            let claim_id = c["claim_id"].as_str().unwrap();

            let before = db
                .sql_json(&format!(
                    "select to_jsonb(c)::text from public.job_claims c where id='{claim_id}'"
                ))
                .await?;
            let old = db
                .sql(&format!(
                    "select jsonb_agg(to_jsonb(s)-'released_at' order by s.starts_at)::text from public.assignment_sessions s where claim_id='{claim_id}'"
                ))
                .await?;
            cancel(&db, claim_id, TEACHER, "Fictional scheduling change", None, "aal1").await?;
            let after = db
                .sql_json(&format!(
                    "select to_jsonb(c)::text from public.job_claims c where id='{claim_id}'"
                ))
                .await?;
            let mut expected_after = before.clone();
            expected_after["status"] = json!("cancelled");
            assert_json_deep_eq(&after, &expected_after, "cancelled job_claim");
            assert_eq!(
                db.sql(&format!(
                    "select jsonb_agg(to_jsonb(s)-'released_at' order by s.starts_at)::text from public.assignment_sessions s where claim_id='{claim_id}'"
                ))
                .await?,
                old
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.assignment_sessions where claim_id='{claim_id}' and released_at is not null"
                ))
                .await?,
                "2"
            );
            assert_eq!(
                db.sql(&format!("select status from public.jobs where id='{job}'"))
                    .await?,
                "published"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.chat_members m join public.chat_rooms r on r.id=m.room_id where r.job_id='{job}' and m.user_id='{TEACHER}' and m.removed_at is null"
                ))
                .await?,
                "0"
            );
            db.actor(
                TEACHER,
                &format!(
                    "insert into public.personal_events(title,starts_at,ends_at) select 'Fictional now-free interval',starts_at,ends_at from public.assignment_sessions where claim_id='{claim_id}' order by starts_at limit 1"
                ),
            )
            .await?;
            assert_eq!(
                state(&db, &job, TEACHER, "aal1").await?["claims"][0]["status"],
                "cancelled"
            );

            checks += 1;
            println!(
                "PASS Eligible cancellation reopens the job, preserves accepted evidence, releases calendar and revokes course chat"
            );
        }

        // Check 3: Repeated cancellation is idempotent; changed request payload cannot reuse its key
        {
            let job = create_job(&db, &mut day).await?;
            let c = claim_job(&db, &job, TEACHER, None, None).await?;
            let claim_id = c["claim_id"].as_str().unwrap().to_owned();
            let key = random_uuid();

            let mut set = JoinSet::new();
            for _ in 0..5 {
                let db = db.clone();
                let cid = claim_id.clone();
                let k = key.clone();
                set.spawn(async move {
                    cancel(&db, &cid, TEACHER, "Fictional retry reason", Some(&k), "aal1").await
                });
            }
            while let Some(res) = set.join_next().await {
                res.map_err(|e| QaError::new(e.to_string()))??;
            }

            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.claim_events where claim_id='{claim_id}' and event_type='cancelled'"
                ))
                .await?,
                "1"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.notifications where resource_id='{claim_id}' and kind='claim_cancelled'"
                ))
                .await?,
                "1"
            );
            let err = cancel(
                &db,
                &claim_id,
                TEACHER,
                "Different retry reason",
                Some(&key),
                "aal1",
            )
            .await
            .expect_err("expected idempotency conflict");
            assert!(err.matches("idempotency conflict"), "{err}");

            checks += 1;
            println!(
                "PASS Repeated cancellation is idempotent; changed request payload cannot reuse its key"
            );
        }

        // Check 4: Reopening requires a reason and cannot edit accepted history or silently use the legacy status API
        {
            let job = create_job(&db, &mut day).await?;
            let c = claim_job(&db, &job, TEACHER, None, None).await?;
            let claim_id = c["claim_id"].as_str().unwrap();

            db.sql(&format!(
                "delete \
                 from public.user_roles \
                 where user_id in ('{TEACHER}', '{PEER}', '{LATE_READER}') \
                   and role in ('lecturer', 'senior_lecturer')"
            ))
            .await?;
            cancel(&db, claim_id, ADMIN, "Fictional scheduling change", None, "aal1").await?;
            assert_eq!(
                db.sql(&format!(
                    "select status from public.jobs where id = '{job}'"
                ))
                .await?,
                "draft"
            );

            let err = action(&db, &job, "reopen", json!({}), None, None)
                .await
                .expect_err("expected reason error");
            assert!(err.matches("reason"), "{err}");

            let err = action(
                &db,
                &job,
                "edit",
                json!({ "terms": "Changed accepted terms" }),
                None,
                None,
            )
            .await
            .expect_err("expected frozen error");
            assert!(err.matches("frozen"), "{err}");

            let err = db
                .actor_with_aal(
                    ADMIN,
                    "aal1",
                    &format!("select public.set_job_status('{job}','published')"),
                )
                .await
                .expect_err("expected frozen error");
            assert!(err.matches("frozen"), "{err}");

            db.sql(&format!(
                "insert into public.user_roles(user_id,role) values('{PEER}','lecturer') on conflict do nothing"
            ))
            .await?;
            action(
                &db,
                &job,
                "reopen",
                json!({ "reason": "Fictional replacement lecturer required" }),
                None,
                None,
            )
            .await?;
            let replacement = claim_job(&db, &job, PEER, None, None).await?;
            db.sql(&format!(
                "insert into public.user_roles(user_id,role) values('{TEACHER}','lecturer'),('{LATE_READER}','lecturer') on conflict do nothing"
            ))
            .await?;
            assert_eq!(replacement["status"], "confirmed");
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.job_claims where job_id='{job}'"
                ))
                .await?,
                "2"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.assignment_sessions s join public.job_claims c on c.id=s.claim_id where c.job_id='{job}'"
                ))
                .await?,
                "4"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.chat_members m join public.chat_rooms r on r.id=m.room_id where r.job_id='{job}' and m.user_id='{PEER}' and m.removed_at is null"
                ))
                .await?,
                "1"
            );

            checks += 1;
            println!(
                "PASS Reopening requires a reason and cannot edit accepted history or silently use the legacy status API"
            );
        }

        // Check 5: Own re-claim reactivates only the new course membership and old idempotency returns cancelled history
        {
            let job = create_job(&db, &mut day).await?;
            let key = random_uuid();
            let c = claim_job(&db, &job, TEACHER, Some(&key), None).await?;
            cancel(
                &db,
                c["claim_id"].as_str().unwrap(),
                TEACHER,
                "Fictional scheduling change",
                None,
                "aal1",
            )
            .await?;
            assert_eq!(
                claim_job(&db, &job, TEACHER, Some(&key), None).await?["status"],
                "cancelled"
            );
            assert_eq!(
                claim_job(&db, &job, TEACHER, None, None).await?["status"],
                "confirmed"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.chat_members m join public.chat_rooms r on r.id=m.room_id where r.job_id='{job}' and m.user_id='{TEACHER}' and m.removed_at is null"
                ))
                .await?,
                "1"
            );

            checks += 1;
            println!(
                "PASS Own re-claim reactivates only the new course membership and old idempotency returns cancelled history"
            );
        }

        // Check 6: Every automatic release renews its optional notice; exact retries and disabled preferences do not
        {
            let job = create_job(&db, &mut day).await?;
            let notice = || async {
                db.sql_json(&format!(
                    "select to_jsonb(n) from public.notifications n where user_id='{TEACHER}' and kind='job_reopened' and resource_id='{job}'"
                ))
                .await
            };
            let mark_read = || async {
                let n = notice().await?;
                let nid = n["id"].as_str().unwrap();
                db.actor(
                    TEACHER,
                    &format!("select public.mark_notifications(array['{nid}'::uuid],null,true)"),
                )
                .await
            };
            let original_preferences = db
                .actor_json(TEACHER, "select public.notification_preferences()")
                .await?;
            let original_job_updates = original_preferences["job_updates"]
                .as_bool()
                .expect("job_updates boolean");

            let set_updates = {
                let db = db.clone();
                move |enabled: bool| {
                    let db = db.clone();
                    async move {
                        let mut current = db
                            .actor_json(TEACHER, "select public.notification_preferences()")
                            .await?;
                        let version = current["version"].as_i64().unwrap();
                        let obj = current.as_object_mut().unwrap();
                        obj.remove("version");
                        obj.insert("job_updates".to_owned(), json!(enabled));
                        db.actor(
                            TEACHER,
                            &format!(
                                "select public.save_notification_preferences({}::jsonb,{version})",
                                q(&current.to_string())
                            ),
                        )
                        .await
                    }
                }
            };

            let body_res: Result<(), QaError> = async {
                let first_claim = claim_job(&db, &job, TEACHER, None, None).await?;
                let first_claim_id = first_claim["claim_id"].as_str().unwrap();
                let first_key = random_uuid();
                let first_cancellation = cancel(
                    &db,
                    first_claim_id,
                    TEACHER,
                    "Fictional first automatic release",
                    Some(&first_key),
                    "aal1",
                )
                .await?;
                assert_eq!(
                    cancel(
                        &db,
                        first_claim_id,
                        TEACHER,
                        "Fictional first automatic release",
                        Some(&first_key),
                        "aal1",
                    )
                    .await?,
                    first_cancellation
                );
                mark_read().await?;
                let first = notice().await?;
                assert!(first["read_at"].as_str().is_some_and(|s| !s.is_empty()));

                let second_claim = claim_job(&db, &job, TEACHER, None, None).await?;
                let second_claim_id = second_claim["claim_id"].as_str().unwrap();
                let second_key = random_uuid();
                let second_cancellation = cancel(
                    &db,
                    second_claim_id,
                    TEACHER,
                    "Fictional second automatic release",
                    Some(&second_key),
                    "aal1",
                )
                .await?;
                let renewed = notice().await?;
                assert_eq!(
                    renewed["id"], first["id"],
                    "One notice row is reused, rather than duplicated"
                );
                assert_eq!(renewed["read_at"], Value::Null);

                let renewed_at = renewed["created_at"]
                    .as_str()
                    .unwrap()
                    .parse::<Timestamp>()
                    .map_err(|e| QaError::new(format!("parse renewed created_at: {e}")))?;
                let first_at = first["created_at"]
                    .as_str()
                    .unwrap()
                    .parse::<Timestamp>()
                    .map_err(|e| QaError::new(format!("parse first created_at: {e}")))?;
                assert!(renewed_at > first_at);

                assert_eq!(
                    db.sql(&format!(
                        "select count(*) from public.audit_events where action='job.reopened_after_assignment_release' and resource_id='{job}'"
                    ))
                    .await?,
                    "2"
                );

                mark_read().await?;
                let read_again = notice().await?;
                assert_eq!(
                    cancel(
                        &db,
                        second_claim_id,
                        TEACHER,
                        "Fictional second automatic release",
                        Some(&second_key),
                        "aal1",
                    )
                    .await?,
                    second_cancellation
                );
                assert_json_deep_eq(
                    &notice().await?,
                    &read_again,
                    "A successful-operation retry cannot mark the notice unread again or move its time",
                );
                assert_eq!(
                    db.sql(&format!(
                        "select count(*) from public.audit_events where action='job.reopened_after_assignment_release' and resource_id='{job}'"
                    ))
                    .await?,
                    "2"
                );

                let third_claim = claim_job(&db, &job, TEACHER, None, None).await?;
                set_updates(false).await?;
                cancel(
                    &db,
                    third_claim["claim_id"].as_str().unwrap(),
                    TEACHER,
                    "Fictional optional notices disabled",
                    None,
                    "aal1",
                )
                .await?;
                assert_json_deep_eq(
                    &notice().await?,
                    &read_again,
                    "Disabled optional updates do not renew an existing receipt",
                );
                assert_eq!(
                    db.sql(&format!(
                        "select count(*) from public.audit_events where action='job.reopened_after_assignment_release' and resource_id='{job}'"
                    ))
                    .await?,
                    "3"
                );
                assert_eq!(
                    db.sql(&format!(
                        "select count(*) from public.job_claims where job_id='{job}' and status='cancelled'"
                    ))
                    .await?,
                    "3"
                );
                assert_eq!(
                    db.sql(&format!(
                        "select count(*) from public.assignment_sessions s join public.job_claims c on c.id=s.claim_id where c.job_id='{job}' and s.released_at is not null"
                    ))
                    .await?,
                    "6"
                );
                Ok(())
            }
            .await;

            let restore_res = set_updates(original_job_updates).await;
            body_res?;
            restore_res?;

            checks += 1;
            println!(
                "PASS Every automatic release renews its optional notice; exact retries and disabled preferences do not"
            );
        }

        // Check 7: Fifty competing reopened claims still yield one winner and an entire two-session block
        {
            let job = create_job(&db, &mut day).await?;
            let c = claim_job(&db, &job, TEACHER, None, None).await?;
            cancel(
                &db,
                c["claim_id"].as_str().unwrap(),
                TEACHER,
                "Fictional scheduling change",
                None,
                "aal1",
            )
            .await?;

            let (v_teacher, v_peer, v_late) = tokio::join!(
                quote_version(&db, &job, TEACHER),
                quote_version(&db, &job, PEER),
                quote_version(&db, &job, LATE_READER),
            );
            let mut versions: HashMap<&str, String> = HashMap::new();
            versions.insert(TEACHER, v_teacher?);
            versions.insert(PEER, v_peer?);
            versions.insert(LATE_READER, v_late?);

            let mut claim_set = JoinSet::new();
            for i in 0..50_usize {
                let db = db.clone();
                let job_id = job.clone();
                let who = if i % 2 == 1 { TEACHER } else { PEER };
                let ver = versions[who].clone();
                claim_set.spawn(async move {
                    claim_job(&db, &job_id, who, None, Some(&ver)).await
                });
            }
            let mut results = Vec::with_capacity(50);
            while let Some(res) = claim_set.join_next().await {
                results.push(res.map_err(|e| QaError::new(e.to_string()))??);
            }

            assert_eq!(
                results.iter().filter(|x| x["status"] == "confirmed").count(),
                1
            );
            assert_eq!(results.iter().filter(|x| x["status"] == "filled").count(), 49);
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.assignment_sessions s join public.job_claims c on c.id=s.claim_id where c.job_id='{job}' and c.status='confirmed' and s.released_at is null"
                ))
                .await?,
                "2"
            );
            assert_eq!(
                db.actor(
                    LATE_READER,
                    &format!(
                        "select exists(select 1 from jsonb_array_elements(public.job_offers()) item where item->>'id'='{job}')"
                    ),
                )
                .await?,
                "f"
            );
            assert_eq!(
                claim_job(&db, &job, LATE_READER, None, Some(&versions[LATE_READER]))
                    .await?["status"],
                "filled"
            );

            checks += 1;
            println!(
                "PASS Fifty competing reopened claims still yield one winner and an entire two-session block"
            );
        }

        // Check 8: Unaccepted text/deadline editing is versioned, rejects stale/nonfinite deadlines and reconsents changed terms
        {
            let job = create_job(&db, &mut day).await?;
            let original = state(&db, &job, ADMIN, "aal1").await?;
            let original_version = original["version"].as_i64().unwrap();
            action(&db, &job, "draft", json!({}), None, None).await?;

            let err = action(
                &db,
                &job,
                "edit",
                json!({ "title": "Stale write" }),
                None,
                Some(original_version),
            )
            .await
            .expect_err("expected 40001");
            assert!(err.matches("40001"), "{err}");

            let err = action(
                &db,
                &job,
                "edit",
                json!({ "claim_deadline": "infinity" }),
                None,
                None,
            )
            .await
            .expect_err("expected Deadline error");
            assert!(err.matches("Deadline"), "{err}");

            action(
                &db,
                &job,
                "edit",
                json!({
                    "title": "Reviewed fictional offer",
                    "terms": "Reviewed new terms",
                    "claim_deadline": "2038-12-01T12:00:00Z",
                }),
                None,
                None,
            )
            .await?;
            assert_eq!(
                db.sql(&format!("select terms_version from public.jobs where id='{job}'"))
                    .await?,
                "2"
            );
            action(&db, &job, "published", json!({}), None, None).await?;
            let stale_claim = db
                .actor_json(
                    TEACHER,
                    &format!("select public.claim_job('{job}','{}',1)", random_uuid()),
                )
                .await?;
            assert_eq!(stale_claim["status"], "terms_changed");

            checks += 1;
            println!(
                "PASS Unaccepted text/deadline editing is versioned, rejects stale/nonfinite deadlines and reconsents changed terms"
            );
        }

        // Check 9: Safe duplicate is an idempotent unpublished new run without claims, chat or documents
        {
            let job = create_job(&db, &mut day).await?;
            let c = claim_job(&db, &job, TEACHER, None, None).await?;
            let key = random_uuid();
            let v = state(&db, &job, ADMIN, "aal1").await?["version"]
                .as_i64()
                .unwrap();

            let duplicate = action(
                &db,
                &job,
                "duplicate",
                json!({ "title": "Fictional clean duplicate" }),
                Some(&key),
                Some(v),
            )
            .await?;
            assert_eq!(
                action(
                    &db,
                    &job,
                    "duplicate",
                    json!({ "title": "Fictional clean duplicate" }),
                    Some(&key),
                    Some(v),
                )
                .await?,
                duplicate
            );
            assert_ne!(duplicate, job);
            assert_eq!(
                db.sql(&format!(
                    "select status from public.jobs where id='{duplicate}'"
                ))
                .await?,
                "draft"
            );
            assert_eq!(
                db.sql(&format!(
                    "select (a.course_run_id<>b.course_run_id)::text from public.jobs a,public.jobs b where a.id='{job}' and b.id='{duplicate}'"
                ))
                .await?,
                "true"
            );
            for table in ["job_claims", "chat_rooms", "documents"] {
                assert_eq!(
                    db.sql(&format!(
                        "select count(*) from public.{table} where job_id='{duplicate}'"
                    ))
                    .await?,
                    "0"
                );
            }
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.job_sessions where job_id='{duplicate}'"
                ))
                .await?,
                "2"
            );
            assert_eq!(
                state(&db, &job, ADMIN, "aal1").await?["claims"][0]["id"],
                c["claim_id"]
            );

            checks += 1;
            println!(
                "PASS Safe duplicate is an idempotent unpublished new run without claims, chat or documents"
            );
        }

        // Check 10: Commission cancellation and replacement retain immutable ledger history without doubling active client spend
        {
            let mut offer = payload(day)?;
            let obj = offer.as_object_mut().unwrap();
            let amount = obj.remove("amount").unwrap().as_f64().unwrap();
            let total_amount = obj.remove("total_amount").unwrap().as_f64().unwrap();
            obj.insert("gross_amount".to_owned(), json!(amount * 2.0));
            obj.insert("gross_total_amount".to_owned(), json!(total_amount * 2.0));
            obj.insert("requires_contract".to_owned(), json!(false));
            day += 3;

            let job = db
                .actor_with_aal(
                    ADMIN,
                    "aal1",
                    &format!(
                        "select public.create_commission_job(null,{}::jsonb,null,'{}')",
                        q(&offer.to_string()),
                        random_uuid()
                    ),
                )
                .await?;
            let c = claim_job(&db, &job, TEACHER, None, None).await?;
            let claim_id = c["claim_id"].as_str().unwrap();
            let before = db
                .sql(&format!(
                    "select to_jsonb(l)::text from private.claim_revenue_ledger l where claim_id='{claim_id}'"
                ))
                .await?;
            cancel(&db, claim_id, TEACHER, "Fictional scheduling change", None, "aal1").await?;
            assert_eq!(
                db.sql(&format!(
                    "select to_jsonb(l)::text from private.claim_revenue_ledger l where claim_id='{claim_id}'"
                ))
                .await?,
                before
            );
            let org = db
                .sql(&format!(
                    "select organisation_id from private.job_commission_offers where job_id='{job}'"
                ))
                .await?;
            let summary = || async {
                let raw = db
                    .actor_with_aal(
                        ADMIN,
                        "aal1",
                        &format!(
                            "select to_jsonb(s)::text from public.client_spend_summary() s where organisation_id='{org}'"
                        ),
                    )
                    .await?;
                Ok::<Value, QaError>(serde_json::from_str(&raw)?)
            };
            assert_num_eq(as_f64_field(&summary().await?, "assigned_count"), 0.0);

            let next = claim_job(&db, &job, PEER, None, None).await?;
            assert_eq!(next["status"], "confirmed");
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.claim_revenue_ledger where job_id='{job}'"
                ))
                .await?,
                "2"
            );
            let sum_after = summary().await?;
            assert_num_eq(as_f64_field(&sum_after, "assigned_count"), 1.0);
            assert_num_eq(as_f64_field(&sum_after, "gross_assigned_amount"), 400.0);

            let report_raw = db
                .actor_with_aal(
                    ADMIN,
                    "aal1",
                    &format!(
                        "select coalesce(jsonb_agg(to_jsonb(r)),'[]') from public.commission_report('{org}') r"
                    ),
                )
                .await?;
            let report: Vec<Value> = serde_json::from_str(&report_raw)?;
            assert_eq!(report.len(), 1);
            assert_eq!(report[0]["claim_id"], next["claim_id"]);

            checks += 1;
            println!(
                "PASS Commission cancellation and replacement retain immutable ledger history without doubling active client spend"
            );
        }

        // Check 11: Started and invoiced work cannot be cancelled through the scheduling workflow
        {
            let job = create_job(&db, &mut day).await?;
            let c = claim_job(&db, &job, TEACHER, None, None).await?;
            let claim_id = c["claim_id"].as_str().unwrap();
            db.sql(&format!(
                "update public.assignment_sessions set starts_at=starts_at-interval '20 years',ends_at=ends_at-interval '20 years' where claim_id='{claim_id}'"
            ))
            .await?;
            let err = cancel(&db, claim_id, TEACHER, "Fictional scheduling change", None, "aal1")
                .await
                .expect_err("expected Started work error");
            assert!(err.matches("Started work"), "{err}");

            let job2 = create_job(&db, &mut day).await?;
            let c2 = claim_job(&db, &job2, TEACHER, None, None).await?;
            let claim2_id = c2["claim_id"].as_str().unwrap();
            let document = random_uuid();
            let version = random_uuid();
            let key = random_uuid();
            let hash = "1".repeat(64);
            db.sql(&format!(
                "insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id) values('{document}','{TEACHER}','{TEACHER}','personal','invoice','Fictional.pdf','application/pdf',100,'clean','{key}');\
                 insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,sha256,status) values('{version}','{document}','{TEACHER}','{key}',1,'{TEACHER}/{document}/{version}','Fictional.pdf','application/pdf',100,'{hash}','clean');\
                 update public.documents set current_version_id='{version}' where id='{document}'"
            ))
            .await?;
            db.sql(&format!(
                "update public.assignment_sessions \
                 set starts_at=starts_at-interval '25 years',ends_at=ends_at-interval '25 years' \
                 where claim_id='{claim2_id}'"
            ))
            .await?;
            db.actor(
                TEACHER,
                &format!(
                    "select public.submit_invoice('Fictional lifecycle invoice',array['{claim2_id}'::uuid],'{version}',current_date,current_date+7,'{}')",
                    random_uuid()
                ),
            )
            .await?;
            let err = cancel(&db, claim2_id, TEACHER, "Fictional scheduling change", None, "aal1")
                .await
                .expect_err("expected Invoiced work error");
            assert!(err.matches("Invoiced work"), "{err}");
            assert_eq!(
                state(&db, &job2, ADMIN, "aal1").await?["claims"][0]["can_cancel"],
                false
            );

            checks += 1;
            println!(
                "PASS Started and invoiced work cannot be cancelled through the scheduling workflow"
            );
        }

        // Check 12: Invoice submission serializes with cancellation after its accepted-claim check
        {
            let prepare_invoice = |claim_id: String| {
                let db = db.clone();
                async move {
                    let document = random_uuid();
                    let version = random_uuid();
                    let key = random_uuid();
                    let hash = "2".repeat(64);
                    db.sql(&format!(
                        "insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id) values('{document}','{TEACHER}','{TEACHER}','personal','invoice','Fictional race.pdf','application/pdf',100,'clean','{key}');\
                         insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,sha256,status) values('{version}','{document}','{TEACHER}','{key}',1,'{TEACHER}/{document}/{version}','Fictional race.pdf','application/pdf',100,'{hash}','clean');\
                         update public.documents set current_version_id='{version}' where id='{document}'"
                    ))
                    .await?;
                    Ok::<String, QaError>(format!(
                        "select public.submit_invoice('Fictional race invoice',array['{claim_id}'::uuid],'{version}',current_date,current_date+7,'{}')",
                        random_uuid()
                    ))
                }
            };

            let job = create_job(&db, &mut day).await?;
            let c = claim_job(&db, &job, TEACHER, None, None).await?;
            let claim_id = c["claim_id"].as_str().unwrap().to_owned();
            let submit_sql = prepare_invoice(claim_id.clone()).await?;
            db.sql(&format!(
                "update public.assignment_sessions \
                 set starts_at=starts_at-interval '30 years',ends_at=ends_at-interval '30 years' \
                 where claim_id='{claim_id}'"
            ))
            .await?;

            db.sql(
                "create function public.test_invoice_barrier() returns trigger language plpgsql as $$begin perform pg_sleep(3);return new;end$$;\
                 create trigger test_invoice_barrier before insert on public.invoices for each row execute function public.test_invoice_barrier()",
            )
            .await?;

            let race_res: Result<(), QaError> = async {
                let db_for_invoice = db.clone();
                let invoice_handle = tokio::spawn(async move {
                    db_for_invoice.actor(TEACHER, &submit_sql).await
                });

                let mut paused = false;
                for _ in 0..60 {
                    if db
                        .sql(
                            "select exists(select 1 from pg_stat_activity where datname=current_database() and pid<>pg_backend_pid() and wait_event='PgSleep')",
                        )
                        .await?
                        == "t"
                    {
                        paused = true;
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                assert!(
                    paused,
                    "Invoice reached the controlled post-validation barrier"
                );

                let (invoice_join_res, cancel_res) = tokio::join!(
                    invoice_handle,
                    cancel(
                        &db,
                        &claim_id,
                        TEACHER,
                        "Fictional scheduling change",
                        None,
                        "aal1"
                    ),
                );
                let invoice_res = invoice_join_res.map_err(|e| QaError::new(e.to_string()))?;
                invoice_res?;
                let cancel_err = cancel_res.expect_err("expected cancellation rejection");
                assert!(cancel_err.matches("Invoiced work"), "{cancel_err}");

                assert_eq!(
                    db.sql(&format!(
                        "select status from public.job_claims where id='{claim_id}'"
                    ))
                    .await?,
                    "confirmed"
                );
                assert_eq!(
                    db.sql(&format!(
                        "select count(*) from public.invoice_items where claim_id='{claim_id}'"
                    ))
                    .await?,
                    "1"
                );
                Ok(())
            }
            .await;

            let cleanup_res = db
                .sql("drop trigger test_invoice_barrier on public.invoices;drop function public.test_invoice_barrier()")
                .await;
            race_res?;
            cleanup_res?;

            let other_job = create_job(&db, &mut day).await?;
            let other = claim_job(&db, &other_job, TEACHER, None, None).await?;
            let other_claim_id = other["claim_id"].as_str().unwrap().to_owned();
            let later_submit_sql = prepare_invoice(other_claim_id.clone()).await?;
            cancel(
                &db,
                &other_claim_id,
                TEACHER,
                "Fictional scheduling change",
                None,
                "aal1",
            )
            .await?;
            let err = db
                .actor(TEACHER, &later_submit_sql)
                .await
                .expect_err("expected invoice_review_required: cancelled assignment block");
            assert!(
                err.matches("invoice_review_required: cancelled assignment block"),
                "{err}"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.invoice_items where claim_id='{other_claim_id}'"
                ))
                .await?,
                "0"
            );

            checks += 1;
            println!(
                "PASS Invoice submission serializes with cancellation after its accepted-claim check"
            );
        }

        println!("{checks} job lifecycle PostgreSQL checks passed.");
        Ok(())
    })
    .await
    .expect("db_jobs_lifecycle failed");
}
