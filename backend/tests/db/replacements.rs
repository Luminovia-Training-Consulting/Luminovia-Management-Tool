//! Ported from `scripts/replacements-db-tests.mjs`.
//! Real transaction/permission/rollback tests; all data is fictional and disposable.

use std::future::Future;
use std::time::Duration;

use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::contracts::rpc_response;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::takeover::takeover_lecturer_fixtures;
use crate::qa::util::random_uuid;

struct ReplacementJob {
    job: String,
    claim: String,
    terms: i64,
}

fn is_lower_uuid_36(value: &str) -> bool {
    value.len() == 36
        && value
            .bytes()
            .all(|b| matches!(b, b'a'..=b'f' | b'0'..=b'9' | b'-'))
}

fn assert_rejects<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected error matching {pattern}"));
    assert!(err.matches(pattern), "expected {pattern}, got: {err}");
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

async fn list_marketplace(db: &TestDatabase, who: &str, aal: &str) -> Result<Vec<Value>, QaError> {
    let raw = db
        .actor_with_aal(who, aal, "select public.replacement_marketplace()")
        .await?;
    let val: Value = serde_json::from_str(&raw)?;
    rpc_response("replacement_marketplace", 200, &val)?;
    val.as_array()
        .cloned()
        .ok_or_else(|| QaError::new("replacement_marketplace: expected array"))
}

async fn list_assignments(db: &TestDatabase, who: &str) -> Result<Vec<Value>, QaError> {
    let raw = db
        .actor(who, "select public.replacement_assignments()")
        .await?;
    let val: Value = serde_json::from_str(&raw)?;
    rpc_response("replacement_assignments", 200, &val)?;
    val.as_array()
        .cloned()
        .ok_or_else(|| QaError::new("replacement_assignments: expected array"))
}

async fn take_replacement(
    db: &TestDatabase,
    offer: &str,
    terms: i64,
    who: &str,
    key: &str,
    version: i64,
) -> Result<Value, QaError> {
    let raw = db
        .actor(
            who,
            &format!("select public.claim_replacement('{offer}',{version},{terms},'{key}')"),
        )
        .await?;
    let val: Value = serde_json::from_str(&raw)?;
    rpc_response("claim_replacement", 200, &val)?;
    Ok(val)
}

async fn request_replacement(
    db: &TestDatabase,
    claim: &str,
    who: &str,
    key: &str,
    mode: &str,
    invited: &[&str],
) -> Result<String, QaError> {
    let invited_sql = invited.iter().map(|id| q(id)).collect::<Vec<_>>().join(",");
    db.actor_with_aal(
        who,
        "aal1",
        &format!(
            "select public.request_replacement('{claim}', 'Fictional scheduling conflict',{},array[{invited_sql}]::uuid[],false,'{key}')",
            q(mode),
        ),
    )
    .await
}

async fn create_job_and_claim(
    db: &TestDatabase,
    manager: &str,
    original: &str,
    day: &mut i64,
) -> Result<ReplacementJob, QaError> {
    *day += 4;
    let base: Timestamp = "2040-01-01T00:00:00Z"
        .parse()
        .map_err(|e| QaError::new(format!("invalid base timestamp: {e}")))?;
    let sessions: Vec<Value> = [1i64, 2]
        .iter()
        .map(|offset| {
            let starts_at = base + SignedDuration::from_hours((*day + offset - 1) * 24 + 8);
            let ends_at = base + SignedDuration::from_hours((*day + offset - 1) * 24 + 10);
            json!({
                "starts_at": starts_at.to_string(),
                "ends_at": ends_at.to_string(),
            })
        })
        .collect();
    let payload = json!({
        "title": "Fictional complete replacement block",
        "customer_name": "Fictional organisation",
        "delivery_type": "online",
        "location": "https://example.invalid/classroom",
        "status": "published",
        "amount": 120,
        "total_amount": 240,
        "currency": "EUR",
        "rate_unit": "per_day",
        "terms": "Fictional immutable accepted terms",
        "requires_contract": false,
        "sessions": sessions,
    });
    let job = db
        .actor_with_aal(
            manager,
            "aal1",
            &format!(
                "select public.create_job({}::jsonb)",
                q(&payload.to_string())
            ),
        )
        .await?;
    let terms_str = db
        .sql(&format!(
            "select terms_version from public.jobs where id='{job}'"
        ))
        .await?;
    let terms = terms_str
        .parse::<i64>()
        .map_err(|e| QaError::new(format!("invalid terms_version '{terms_str}': {e}")))?;
    let claim = db
        .actor_json(
            original,
            &format!(
                "select public.claim_job('{job}','{}',{terms_str})",
                random_uuid()
            ),
        )
        .await?;
    assert_eq!(claim["status"], "confirmed");
    let claim_id = claim["claim_id"]
        .as_str()
        .ok_or_else(|| QaError::new("claim_id missing from claim_job"))?
        .to_owned();
    Ok(ReplacementJob {
        job,
        claim: claim_id,
        terms,
    })
}

#[tokio::test]
async fn db_replacements() {
    if !qa::require_portal_test_mode("db_replacements") {
        return;
    }

    with_default_test_database("replacement_test", |db| async move {
        let manager = random_uuid();
        let original = random_uuid();
        let first = random_uuid();
        let second = random_uuid();
        let outsider = random_uuid();
        let inactive = random_uuid();
        let users_sql = [&manager, &original, &first, &second, &outsider, &inactive]
            .iter()
            .map(|id| format!("('{id}','{id}@example.invalid')"))
            .collect::<Vec<_>>()
            .join(",");
        db.sql(&format!(
            "insert into auth.users(id,email) values {users_sql};insert into public.user_roles(user_id,role) values('{manager}','admin'),('{original}','lecturer'),('{first}','lecturer'),('{second}','senior_lecturer'),('{outsider}','participant'),('{inactive}','lecturer');update public.profiles set active=false where id='{inactive}'"
        ))
        .await?;
        takeover_lecturer_fixtures(&db, &[&original, &first, &second], true).await?;

        let mut day = 0i64;
        let mut checks = 0usize;

        assert_eq!(list_assignments(&db, &first).await?, Vec::<Value>::new());

        let c1 = create_job_and_claim(&db, &manager, &original, &mut day).await?;
        check(
            "Only original or permission job management may open an offer; private tables, unauthenticated and suspended deny",
            &mut checks,
            || {
                let db = db.clone();
                let manager = manager.clone();
                let original = original.clone();
                let first = first.clone();
                let outsider = outsider.clone();
                let inactive = inactive.clone();
                async move {
                    let assignments = list_assignments(&db, &original).await?;
                    let projected: Vec<Value> = assignments
                        .iter()
                        .map(|row| json!({ "claim_id": row["claim_id"], "job_id": row["job_id"] }))
                        .collect();
                    assert_eq!(
                        projected,
                        vec![json!({ "claim_id": c1.claim, "job_id": c1.job })]
                    );
                    for who in [&first, &outsider, &inactive] {
                        assert_rejects(
                            request_replacement(&db, &c1.claim, who, &random_uuid(), "open", &[])
                                .await,
                            "42501",
                        );
                    }
                    let mgr_offer = db
                        .actor(
                            &manager,
                            &format!(
                                "select public.request_replacement('{}','Fictional request','open','{{}}',false,'{}')",
                                c1.claim,
                                random_uuid()
                            ),
                        )
                        .await?;
                    assert!(
                        is_lower_uuid_36(&mgr_offer),
                        "expected UUID offer id, got {mgr_offer}"
                    );
                    for who in [&manager, &first] {
                        assert_rejects(
                            db.actor_with_aal(who, "aal1", "select * from private.replacement_offers")
                                .await,
                            "permission denied",
                        );
                    }
                    assert_rejects(
                        db.sql("set role anon;select public.replacement_marketplace()").await,
                        "permission denied",
                    );
                    assert_rejects(list_marketplace(&db, &inactive, "aal1").await, "42501");
                    assert_rejects(list_marketplace(&db, &outsider, "aal1").await, "42501");
                    Ok(())
                }
            },
        )
        .await?;

        let c2 = create_job_and_claim(&db, &manager, &original, &mut day).await?;
        check(
            "Opening/retrying does not release original allocation or expose private cancellation reason",
            &mut checks,
            || {
                let db = db.clone();
                let original = original.clone();
                let first = first.clone();
                async move {
                    let key = random_uuid();
                    let offer =
                        request_replacement(&db, &c2.claim, &original, &key, "open", &[]).await?;
                    assert_eq!(
                        request_replacement(&db, &c2.claim, &original, &key, "open", &[]).await?,
                        offer
                    );
                    assert_eq!(
                        db.sql(&format!(
                            "select status from public.job_claims where id='{}'",
                            c2.claim
                        ))
                        .await?,
                        "confirmed"
                    );
                    assert_eq!(
                        db.sql(&format!(
                            "select count(*) from public.assignment_sessions where claim_id='{}' and released_at is null",
                            c2.claim
                        ))
                        .await?,
                        "2"
                    );
                    let list_first = list_marketplace(&db, &first, "aal1").await?;
                    let visible = list_first
                        .iter()
                        .find(|o| o["id"].as_str() == Some(offer.as_str()))
                        .ok_or_else(|| QaError::new("expected visible offer in marketplace"))?;
                    assert_eq!(visible["reason"], Value::Null);
                    assert_eq!(visible["quote"]["total_amount"].as_f64(), Some(240.0));
                    assert_eq!(visible["can_claim"], true);
                    let list_orig = list_marketplace(&db, &original, "aal1").await?;
                    let orig_visible = list_orig
                        .iter()
                        .find(|o| o["id"].as_str() == Some(offer.as_str()))
                        .ok_or_else(|| QaError::new("expected original offer in marketplace"))?;
                    assert_eq!(orig_visible["reason"], "Fictional scheduling conflict");
                    assert_rejects(
                        request_replacement(&db, &c2.claim, &original, &random_uuid(), "open", &[])
                            .await,
                        "already open",
                    );
                    assert_rejects(
                        request_replacement(
                            &db,
                            &c2.claim,
                            &original,
                            &key,
                            "selected",
                            &[&first],
                        )
                        .await,
                        "idempotency conflict",
                    );
                    Ok(())
                }
            },
        )
        .await?;

        let c3 = create_job_and_claim(&db, &manager, &original, &mut day).await?;
        check(
            "Two concurrent claimants yield one complete winner, immutable old terms, access transfer and idempotent retry",
            &mut checks,
            || {
                let db = db.clone();
                let original = original.clone();
                let first = first.clone();
                let second = second.clone();
                async move {
                    let offer = request_replacement(
                        &db,
                        &c3.claim,
                        &original,
                        &random_uuid(),
                        "open",
                        &[],
                    )
                    .await?;
                    let keys = [random_uuid(), random_uuid()];
                    let before = db
                        .sql_json(&format!(
                            "select to_jsonb(c) from public.job_claims c where id='{}'",
                            c3.claim
                        ))
                        .await?;
                    let (r0, r1) = tokio::join!(
                        take_replacement(&db, &offer, c3.terms, &first, &keys[0], 1),
                        take_replacement(&db, &offer, c3.terms, &second, &keys[1], 1),
                    );
                    let outcomes = [r0?, r1?];
                    assert_eq!(
                        outcomes
                            .iter()
                            .filter(|r| r["status"] == "confirmed")
                            .count(),
                        1
                    );
                    assert_eq!(
                        outcomes
                            .iter()
                            .filter(|r| r["status"] != "confirmed")
                            .count(),
                        1
                    );
                    let index = outcomes
                        .iter()
                        .position(|r| r["status"] == "confirmed")
                        .ok_or_else(|| QaError::new("expected one confirmed outcome"))?;
                    let winner = [&first, &second][index];
                    let result = &outcomes[index];
                    assert_eq!(
                        &take_replacement(&db, &offer, c3.terms, winner, &keys[index], 1).await?,
                        result
                    );
                    let after = db
                        .sql_json(&format!(
                            "select to_jsonb(c) from public.job_claims c where id='{}'",
                            c3.claim
                        ))
                        .await?;
                    let mut expected_after = before.clone();
                    expected_after["status"] = json!("cancelled");
                    assert_eq!(after, expected_after);
                    assert_eq!(
                        db.sql(&format!(
                            "select count(*) from public.job_claims where job_id='{}' and status='confirmed'",
                            c3.job
                        ))
                        .await?,
                        "1"
                    );
                    let new_claim_id = result["claim_id"]
                        .as_str()
                        .ok_or_else(|| QaError::new("winner claim_id missing"))?;
                    assert_eq!(
                        db.sql(&format!(
                            "select count(*) from public.assignment_sessions where claim_id='{new_claim_id}' and released_at is null"
                        ))
                        .await?,
                        "2"
                    );
                    assert_eq!(
                        db.sql(&format!(
                            "select count(*) from public.assignment_sessions where claim_id='{}' and released_at is not null",
                            c3.claim
                        ))
                        .await?,
                        "2"
                    );
                    assert_eq!(
                        db.sql(&format!(
                            "select count(*) from public.chat_members m join public.chat_rooms r on r.id=m.room_id where r.job_id='{}' and m.user_id='{original}' and removed_at is null",
                            c3.job
                        ))
                        .await?,
                        "0"
                    );
                    assert_eq!(
                        db.sql(&format!(
                            "select count(*) from public.chat_members m join public.chat_rooms r on r.id=m.room_id where r.job_id='{}' and m.user_id='{winner}' and removed_at is null",
                            c3.job
                        ))
                        .await?,
                        "1"
                    );
                    assert_eq!(
                        db.sql(&format!(
                            "select count(*) from public.claim_events where claim_id='{new_claim_id}' and event_type='confirmed'"
                        ))
                        .await?,
                        "1"
                    );
                    assert_eq!(
                        db.sql(&format!(
                            "select count(*) from public.notifications where user_id='{original}' and kind='replacement_completed' and resource_id='{offer}'"
                        ))
                        .await?,
                        "1"
                    );
                    Ok(())
                }
            },
        )
        .await?;

        let c4 = create_job_and_claim(&db, &manager, &original, &mut day).await?;
        check(
            "Handover rechecks schedule conflicts and active agreements while topic evidence stays advisory",
            &mut checks,
            || {
                let db = db.clone();
                let original = original.clone();
                let first = first.clone();
                async move {
                    let offer = request_replacement(
                        &db,
                        &c4.claim,
                        &original,
                        &random_uuid(),
                        "open",
                        &[],
                    )
                    .await?;
                    let interval = db
                        .sql_json(&format!(
                            "select jsonb_build_object('start',min(starts_at),'end',max(ends_at)) from public.job_sessions where job_id='{}'",
                            c4.job
                        ))
                        .await?;
                    let start = interval["start"]
                        .as_str()
                        .ok_or_else(|| QaError::new("interval.start missing"))?;
                    let end = interval["end"]
                        .as_str()
                        .ok_or_else(|| QaError::new("interval.end missing"))?;
                    db.actor(
                        &first,
                        &format!(
                            "insert into public.personal_events(user_id,title,starts_at,ends_at,time_zone) values('{first}','Private fictional conflict','{start}','{end}','Europe/Berlin')"
                        ),
                    )
                    .await?;
                    assert_eq!(
                        take_replacement(&db, &offer, c4.terms, &first, &random_uuid(), 1).await?
                            ["status"],
                        "not_eligible"
                    );
                    db.sql(&format!(
                        "delete from public.personal_events where user_id='{first}'"
                    ))
                    .await?;
                    let topic = random_uuid();
                    db.sql(&format!(
                        "insert into public.topics(id,label_de,label_en,kind) values('{topic}','Fiktive Ersatzqualifikation','Fictional replacement qualification','topic')"
                    ))
                    .await?;
                    db.sql(&format!(
                        "insert into public.job_requirements(job_id,topic_id) values('{}','{topic}');insert into public.lecturer_topics(user_id,topic_id,verified,valid_until) values('{first}','{topic}',true,now()-interval '1 day')",
                        c4.job
                    ))
                    .await?;
                    let list1 = list_marketplace(&db, &first, "aal1").await?;
                    assert_eq!(
                        list1
                            .iter()
                            .find(|row| row["id"].as_str() == Some(offer.as_str()))
                            .map(|row| &row["can_claim"]),
                        Some(&json!(true))
                    );
                    db.sql(&format!(
                        "update public.lecturer_topics set valid_until=null,verified=false where user_id='{first}'"
                    ))
                    .await?;
                    let list2 = list_marketplace(&db, &first, "aal1").await?;
                    assert_eq!(
                        list2
                            .iter()
                            .find(|row| row["id"].as_str() == Some(offer.as_str()))
                            .map(|row| &row["can_claim"]),
                        Some(&json!(true))
                    );
                    db.sql(&format!(
                        "delete from public.lecturer_topics where user_id='{first}' and topic_id='{topic}'"
                    ))
                    .await?;
                    let list3 = list_marketplace(&db, &first, "aal1").await?;
                    assert_eq!(
                        list3
                            .iter()
                            .find(|row| row["id"].as_str() == Some(offer.as_str()))
                            .map(|row| &row["can_claim"]),
                        Some(&json!(true))
                    );
                    db.sql(&format!(
                        "update public.contracts set status='expired' where user_id='{first}'"
                    ))
                    .await?;
                    let list4 = list_marketplace(&db, &first, "aal1").await?;
                    assert!(
                        !list4
                            .iter()
                            .any(|row| row["id"].as_str() == Some(offer.as_str()))
                    );
                    assert_eq!(
                        take_replacement(&db, &offer, c4.terms, &first, &random_uuid(), 1).await?
                            ["status"],
                        "not_eligible"
                    );
                    assert_eq!(
                        db.sql(&format!(
                            "select status from public.job_claims where id='{}'",
                            c4.claim
                        ))
                        .await?,
                        "confirmed"
                    );
                    db.sql(&format!(
                        "update public.contracts set status='active' where user_id='{first}'"
                    ))
                    .await?;
                    assert_eq!(
                        take_replacement(&db, &offer, c4.terms, &first, &random_uuid(), 1).await?
                            ["status"],
                        "confirmed"
                    );
                    Ok(())
                }
            },
        )
        .await?;

        let c5 = create_job_and_claim(&db, &manager, &original, &mut day).await?;
        check(
            "Selected invitations exclude other lecturers; cancel is CAS/idempotent and preserves the original",
            &mut checks,
            || {
                let db = db.clone();
                let original = original.clone();
                let first = first.clone();
                let second = second.clone();
                async move {
                    let offer = request_replacement(
                        &db,
                        &c5.claim,
                        &original,
                        &random_uuid(),
                        "selected",
                        &[&first],
                    )
                    .await?;
                    assert!(
                        list_marketplace(&db, &first, "aal1")
                            .await?
                            .iter()
                            .any(|o| o["id"].as_str() == Some(offer.as_str()))
                    );
                    assert!(
                        !list_marketplace(&db, &second, "aal1")
                            .await?
                            .iter()
                            .any(|o| o["id"].as_str() == Some(offer.as_str()))
                    );
                    assert_eq!(
                        take_replacement(&db, &offer, c5.terms, &second, &random_uuid(), 1).await?
                            ["status"],
                        "not_eligible"
                    );
                    let key = random_uuid();
                    assert_eq!(
                        db.actor(
                            &original,
                            &format!("select public.cancel_replacement('{offer}',1,'{key}')")
                        )
                        .await?,
                        offer
                    );
                    assert_eq!(
                        db.actor(
                            &original,
                            &format!("select public.cancel_replacement('{offer}',1,'{key}')")
                        )
                        .await?,
                        offer
                    );
                    assert_eq!(
                        take_replacement(&db, &offer, c5.terms, &first, &random_uuid(), 1).await?
                            ["status"],
                        "unavailable"
                    );
                    assert_rejects(
                        db.actor(
                            &original,
                            &format!(
                                "select public.cancel_replacement('{offer}',1,'{}')",
                                random_uuid()
                            ),
                        )
                        .await,
                        "40001",
                    );
                    assert_eq!(
                        db.sql(&format!(
                            "select status from public.job_claims where id='{}'",
                            c5.claim
                        ))
                        .await?,
                        "confirmed"
                    );
                    Ok(())
                }
            },
        )
        .await?;

        let c6 = create_job_and_claim(&db, &manager, &original, &mut day).await?;
        check(
            "Failed handover rolls back original release, calendar, chat and new claim",
            &mut checks,
            || {
                let db = db.clone();
                let original = original.clone();
                let first = first.clone();
                async move {
                    let offer = request_replacement(
                        &db,
                        &c6.claim,
                        &original,
                        &random_uuid(),
                        "open",
                        &[],
                    )
                    .await?;
                    db.sql(&format!(
                        "create function private.fail_replacement_test() returns trigger language plpgsql as $$begin if new.job_id='{}'::uuid then raise exception 'Fictional handover failure';end if;return new;end;$$;create trigger fail_replacement_test before insert on public.job_claims for each row execute function private.fail_replacement_test()",
                        c6.job
                    ))
                    .await?;
                    assert_rejects(
                        take_replacement(&db, &offer, c6.terms, &first, &random_uuid(), 1).await,
                        "Fictional handover failure",
                    );
                    db.sql(
                        "drop trigger fail_replacement_test on public.job_claims;drop function private.fail_replacement_test()",
                    )
                    .await?;
                    assert_eq!(
                        db.sql(&format!(
                            "select status from public.job_claims where id='{}'",
                            c6.claim
                        ))
                        .await?,
                        "confirmed"
                    );
                    assert_eq!(
                        db.sql(&format!(
                            "select count(*) from public.assignment_sessions where claim_id='{}' and released_at is null",
                            c6.claim
                        ))
                        .await?,
                        "2"
                    );
                    assert_eq!(
                        db.sql(&format!(
                            "select status from private.replacement_offers where id='{offer}'"
                        ))
                        .await?,
                        "open"
                    );
                    assert_eq!(
                        db.sql(&format!(
                            "select count(*) from public.job_claims where job_id='{}'",
                            c6.job
                        ))
                        .await?,
                        "1"
                    );
                    assert_eq!(
                        db.sql(&format!(
                            "select count(*) from public.chat_members m join public.chat_rooms r on r.id=m.room_id where r.job_id='{}' and m.user_id='{original}' and removed_at is null",
                            c6.job
                        ))
                        .await?,
                        "1"
                    );
                    Ok(())
                }
            },
        )
        .await?;

        let c7 = create_job_and_claim(&db, &manager, &original, &mut day).await?;
        let started = create_job_and_claim(&db, &manager, &original, &mut day).await?;
        check(
            "Stale terms, original cancellation and partially started courses never silently hand over",
            &mut checks,
            || {
                let db = db.clone();
                let original = original.clone();
                let first = first.clone();
                async move {
                    let offer = request_replacement(
                        &db,
                        &c7.claim,
                        &original,
                        &random_uuid(),
                        "open",
                        &[],
                    )
                    .await?;
                    assert_eq!(
                        take_replacement(&db, &offer, c7.terms + 1, &first, &random_uuid(), 1)
                            .await?["status"],
                        "terms_changed"
                    );
                    db.actor(
                        &original,
                        &format!(
                            "select public.cancel_job_assignment('{}','Fictional explicit cancellation','{}')",
                            c7.claim,
                            random_uuid()
                        ),
                    )
                    .await?;
                    assert_eq!(
                        take_replacement(&db, &offer, c7.terms, &first, &random_uuid(), 1).await?
                            ["status"],
                        "not_eligible"
                    );
                    db.sql(&format!(
                        "update public.job_sessions set starts_at=now()-interval '1 day',ends_at=now()-interval '23 hours' where id=(select id from public.job_sessions where job_id='{}' order by starts_at limit 1)",
                        started.job
                    ))
                    .await?;
                    assert_rejects(
                        request_replacement(&db, &started.claim, &original, &random_uuid(), "open", &[])
                            .await,
                        "Started or invoiced work",
                    );
                    Ok(())
                }
            },
        )
        .await?;

        let c8 = create_job_and_claim(&db, &manager, &original, &mut day).await?;
        check(
            "Old vacancy deadlines do not prevent an authorised new replacement, and original metadata is retained",
            &mut checks,
            || {
                let db = db.clone();
                let original = original.clone();
                let first = first.clone();
                async move {
                    db.sql(&format!(
                        "update public.jobs set claim_deadline=now()-interval '1 minute' where id='{}'",
                        c8.job
                    ))
                    .await?;
                    let deadline = db
                        .sql(&format!(
                            "select claim_deadline::text from public.jobs where id='{}'",
                            c8.job
                        ))
                        .await?;
                    let offer = request_replacement(
                        &db,
                        &c8.claim,
                        &original,
                        &random_uuid(),
                        "open",
                        &[],
                    )
                    .await?;
                    assert_eq!(
                        take_replacement(&db, &offer, c8.terms, &first, &random_uuid(), 1).await?
                            ["status"],
                        "confirmed"
                    );
                    assert_eq!(
                        db.sql(&format!(
                            "select claim_deadline::text from public.jobs where id='{}'",
                            c8.job
                        ))
                        .await?,
                        deadline
                    );
                    Ok(())
                }
            },
        )
        .await?;

        let c9 = create_job_and_claim(&db, &manager, &original, &mut day).await?;
        check(
            "Concurrent original cancellation and replacement claim serialize without double assignment or partial allocations",
            &mut checks,
            || {
                let db = db.clone();
                let original = original.clone();
                let first = first.clone();
                async move {
                    let offer = request_replacement(
                        &db,
                        &c9.claim,
                        &original,
                        &random_uuid(),
                        "open",
                        &[],
                    )
                    .await?;
                    let cancel_sql = format!(
                        "select public.cancel_job_assignment('{}','Fictional competing cancellation','{}')",
                        c9.claim,
                        random_uuid()
                    );
                    let take_key = random_uuid();
                    let (take_res, cancel_res) = tokio::join!(
                        take_replacement(&db, &offer, c9.terms, &first, &take_key, 1),
                        db.actor(&original, &cancel_sql),
                    );
                    assert!(take_res.is_ok() || cancel_res.is_ok());
                    let winners: i64 = db
                        .sql(&format!(
                            "select count(*) from public.job_claims where job_id='{}' and status='confirmed'",
                            c9.job
                        ))
                        .await?
                        .parse()
                        .map_err(|e| QaError::new(format!("invalid winners count: {e}")))?;
                    assert!(winners == 0 || winners == 1);
                    let active_allocations: i64 = db
                        .sql(&format!(
                            "select count(*) from public.assignment_sessions s join public.job_claims c on c.id=s.claim_id where c.job_id='{}' and s.released_at is null",
                            c9.job
                        ))
                        .await?
                        .parse()
                        .map_err(|e| QaError::new(format!("invalid allocation count: {e}")))?;
                    assert_eq!(active_allocations, winners * 2);
                    Ok(())
                }
            },
        )
        .await?;

        let c10 = create_job_and_claim(&db, &manager, &original, &mut day).await?;
        check(
            "Replacing the lecturer keeps the whole assignment fully staffed",
            &mut checks,
            || {
                let db = db.clone();
                let original = original.clone();
                let first = first.clone();
                let second = second.clone();
                async move {
                    let other = db
                        .actor_json(
                            &second,
                            &format!(
                                "select public.claim_job('{}','{}',{})",
                                c10.job,
                                random_uuid(),
                                c10.terms
                            ),
                        )
                        .await?;
                    assert_eq!(other["status"], "filled");
                    let offer = request_replacement(
                        &db,
                        &c10.claim,
                        &original,
                        &random_uuid(),
                        "open",
                        &[],
                    )
                    .await?;
                    assert_eq!(
                        take_replacement(&db, &offer, c10.terms, &first, &random_uuid(), 1).await?
                            ["status"],
                        "confirmed"
                    );
                    assert_eq!(
                        db.sql(&format!(
                            "select status from public.jobs where id='{}'",
                            c10.job
                        ))
                        .await?,
                        "filled"
                    );
                    assert_eq!(
                        db.sql(&format!(
                            "select count(*) from public.job_claims where job_id='{}' and status='confirmed'",
                            c10.job
                        ))
                        .await?,
                        "1"
                    );
                    Ok(())
                }
            },
        )
        .await?;

        let c11 = create_job_and_claim(&db, &manager, &original, &mut day).await?;
        check(
            "A nested P0002 after new-claim success never reports a rolled-back confirmation",
            &mut checks,
            || {
                let db = db.clone();
                let original = original.clone();
                let first = first.clone();
                async move {
                    let offer = request_replacement(
                        &db,
                        &c11.claim,
                        &original,
                        &random_uuid(),
                        "open",
                        &[],
                    )
                    .await?;
                    db.sql(&format!(
                        "create function private.fail_completion_test() returns trigger language plpgsql as $$begin if new.id='{offer}'::uuid and new.status='completed' then raise exception using errcode='P0002',message='Fictional missing handover dependency';end if;return new;end;$$;create trigger fail_completion_test before update on private.replacement_offers for each row execute function private.fail_completion_test()"
                    ))
                    .await?;
                    assert_rejects(
                        take_replacement(&db, &offer, c11.terms, &first, &random_uuid(), 1).await,
                        "P0002",
                    );
                    db.sql(
                        "drop trigger fail_completion_test on private.replacement_offers;drop function private.fail_completion_test()",
                    )
                    .await?;
                    assert_eq!(
                        db.sql(&format!(
                            "select status from public.job_claims where id='{}'",
                            c11.claim
                        ))
                        .await?,
                        "confirmed"
                    );
                    assert_eq!(
                        db.sql(&format!(
                            "select status from private.replacement_offers where id='{offer}'"
                        ))
                        .await?,
                        "open"
                    );
                    assert_eq!(
                        db.sql(&format!(
                            "select count(*) from public.job_claims where job_id='{}'",
                            c11.job
                        ))
                        .await?,
                        "1"
                    );
                    assert_eq!(
                        db.sql(&format!(
                            "select count(*) from public.assignment_sessions where claim_id='{}' and released_at is null",
                            c11.claim
                        ))
                        .await?,
                        "2"
                    );
                    Ok(())
                }
            },
        )
        .await?;

        let c12 = create_job_and_claim(&db, &manager, &original, &mut day).await?;
        check(
            "Teaching cannot start while a claimant waits on the job lock and still be transferred",
            &mut checks,
            || {
                let db = db.clone();
                let manager = manager.clone();
                let first = first.clone();
                async move {
                    let old = db
                        .sql(&format!(
                            "select min(starts_at)::text from public.job_sessions where job_id='{}'",
                            c12.job
                        ))
                        .await?;
                    let start = db
                        .sql("select (clock_timestamp()+interval '2 seconds')::text")
                        .await?;
                    db.sql(&format!(
                        "update public.job_sessions set starts_at={},ends_at={}::timestamptz+interval '1 hour' where job_id='{}' and starts_at={};update public.assignment_sessions set starts_at={},ends_at={}::timestamptz+interval '1 hour' where claim_id='{}' and starts_at={};update public.course_sessions set starts_at={},ends_at={}::timestamptz+interval '1 hour' where course_run_id=(select course_run_id from public.jobs where id='{}') and starts_at={}",
                        q(&start),
                        q(&start),
                        c12.job,
                        q(&old),
                        q(&start),
                        q(&start),
                        c12.claim,
                        q(&old),
                        q(&start),
                        q(&start),
                        c12.job,
                        q(&old),
                    ))
                    .await?;
                    // Short-notice replacement needs an independent management decision;
                    // the post-lock teaching-start refusal remains the behavior under test.
                    let offer = request_replacement(
                        &db,
                        &c12.claim,
                        &manager,
                        &random_uuid(),
                        "open",
                        &[],
                    )
                    .await?;
                    let name = format!("replacement-lock-{}", random_uuid());
                    let blocker_db = db.clone();
                    let blocker_sql = format!(
                        "begin;set local application_name={};select id from public.jobs where id='{}' for update;select pg_sleep(3);commit;",
                        q(&name),
                        c12.job,
                    );
                    let blocker = tokio::spawn(async move { blocker_db.sql(&blocker_sql).await });

                    let body_res: Result<(), QaError> = async {
                        let mut locked = false;
                        for _attempt in 0..80 {
                            if db
                                .sql(&format!(
                                    "select exists(select 1 from pg_stat_activity where application_name={} and wait_event='PgSleep')",
                                    q(&name)
                                ))
                                .await?
                                == "t"
                            {
                                locked = true;
                                break;
                            }
                            tokio::time::sleep(Duration::from_millis(10)).await;
                        }
                        assert!(locked, "The independent job lock must actually be held");
                        assert_eq!(
                            db.sql(&format!(
                                "select clock_timestamp()<{}::timestamptz",
                                q(&start)
                            ))
                            .await?,
                            "t",
                            "Claim must begin before the teaching boundary"
                        );
                        assert_eq!(
                            take_replacement(&db, &offer, c12.terms, &first, &random_uuid(), 1)
                                .await?["status"],
                            "unavailable"
                        );
                        Ok(())
                    }
                    .await;

                    let blocker_res = blocker
                        .await
                        .map_err(|e| QaError::new(format!("blocker panicked: {e}")))?;
                    body_res?;
                    blocker_res?;

                    assert_eq!(
                        db.sql(&format!(
                            "select status from public.job_claims where id='{}'",
                            c12.claim
                        ))
                        .await?,
                        "confirmed"
                    );
                    assert_eq!(
                        db.sql(&format!(
                            "select count(*) from public.assignment_sessions where claim_id='{}' and released_at is null",
                            c12.claim
                        ))
                        .await?,
                        "2"
                    );
                    Ok(())
                }
            },
        )
        .await?;

        let c13 = create_job_and_claim(&db, &manager, &original, &mut day).await?;
        let other = create_job_and_claim(&db, &manager, &original, &mut day).await?;
        check(
            "A replay after later cancellation never reports a live confirmation, and revoked roles cannot reuse receipts",
            &mut checks,
            || {
                let db = db.clone();
                let manager = manager.clone();
                let original = original.clone();
                let first = first.clone();
                async move {
                    let offer = request_replacement(
                        &db,
                        &c13.claim,
                        &original,
                        &random_uuid(),
                        "open",
                        &[],
                    )
                    .await?;
                    let key = random_uuid();
                    let result =
                        take_replacement(&db, &offer, c13.terms, &first, &key, 1).await?;
                    assert_eq!(result["status"], "confirmed");
                    let result_claim_id = result["claim_id"]
                        .as_str()
                        .ok_or_else(|| QaError::new("claim_id missing from take result"))?;
                    db.actor(
                        &first,
                        &format!(
                            "select public.cancel_job_assignment('{result_claim_id}','Fictional later cancellation','{}')",
                            random_uuid()
                        ),
                    )
                    .await?;
                    assert_eq!(
                        take_replacement(&db, &offer, c13.terms, &first, &key, 1).await?
                            ["status"],
                        "cancelled"
                    );
                    db.sql(&format!(
                        "delete from public.user_roles where user_id='{first}'"
                    ))
                    .await?;
                    assert_rejects(
                        take_replacement(&db, &offer, c13.terms, &first, &key, 1).await,
                        "42501",
                    );

                    let manager_key = random_uuid();
                    request_replacement(&db, &other.claim, &manager, &manager_key, "open", &[])
                        .await?;
                    db.sql(&format!(
                        "delete from public.user_roles where user_id='{manager}'"
                    ))
                    .await?;
                    assert_rejects(
                        request_replacement(&db, &other.claim, &manager, &manager_key, "open", &[])
                            .await,
                        "42501",
                    );
                    let list_orig = list_marketplace(&db, &original, "aal1").await?;
                    let own_offer = list_orig
                        .iter()
                        .find(|item| item["job_id"].as_str() == Some(other.job.as_str()))
                        .ok_or_else(|| QaError::new("expected own_offer in marketplace"))?;
                    let own_offer_id = own_offer["id"]
                        .as_str()
                        .ok_or_else(|| QaError::new("own_offer.id missing"))?;
                    db.sql(&format!(
                        "delete from public.user_roles where user_id='{original}'"
                    ))
                    .await?;
                    assert_rejects(list_marketplace(&db, &original, "aal1").await, "42501");
                    assert_rejects(
                        db.actor(
                            &original,
                            &format!(
                                "select public.cancel_replacement('{own_offer_id}',1,'{}')",
                                random_uuid()
                            ),
                        )
                        .await,
                        "42501",
                    );
                    Ok(())
                }
            },
        )
        .await?;

        println!("\n{checks} replacement PostgreSQL groups passed.");
        Ok(())
    })
    .await
    .expect("db_replacements failed");
}
