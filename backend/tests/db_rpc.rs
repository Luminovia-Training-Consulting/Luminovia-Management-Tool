//! Real PostgreSQL security and transaction tests in a disposable database.
//! Ported from `scripts/db-rpc-tests.mjs`.
//! Skips cleanly unless `PORTAL_TEST_MODE=1` is set.
#![cfg(feature = "finance-db")]

pub mod qa;

use std::sync::Arc;

use jiff::{Span, Timestamp};
use serde_json::{Map, Value, json};
use tokio::task::JoinSet;

use qa::QaError;
use qa::db::{TestDatabase, TestDatabaseOptions, q, with_test_database};
use qa::takeover::takeover_lecturer_fixtures;
use qa::util::random_uuid;

fn build_sessions(base_start: Timestamp, day_offset: i64) -> Result<Vec<Value>, QaError> {
    let mut out = Vec::with_capacity(5);
    for i in 0..5 {
        let s = base_start
            .checked_add(Span::new().hours((day_offset + i) * 24))
            .map_err(|e| QaError::new(format!("session start overflow: {e}")))?;
        let e = s
            .checked_add(Span::new().hours(6))
            .map_err(|e| QaError::new(format!("session end overflow: {e}")))?;
        out.push(json!({ "starts_at": s.to_string(), "ends_at": e.to_string() }));
    }
    Ok(out)
}

fn default_base_start() -> Result<Timestamp, QaError> {
    let future = Timestamp::now()
        .checked_add(Span::new().hours(60 * 24))
        .map_err(|e| QaError::new(format!("date overflow: {e}")))?;
    let secs = future.as_second();
    let day_08 = secs - secs.rem_euclid(86_400) + 8 * 3_600;
    Timestamp::from_second(day_08).map_err(|e| QaError::new(format!("utc timestamp error: {e}")))
}

fn job_payload(sessions: Vec<Value>, overrides: &[(&str, Value)]) -> Value {
    let mut map = Map::new();
    map.insert("title".into(), json!("Fictional five-day test course"));
    map.insert("description".into(), json!("Database isolation test only"));
    map.insert("customer_name".into(), json!("Fictional Test Customer"));
    map.insert("delivery_type".into(), json!("online"));
    map.insert("location".into(), json!(""));
    map.insert("time_zone".into(), json!("Europe/Berlin"));
    map.insert("status".into(), json!("published"));
    map.insert("amount".into(), json!(500));
    map.insert("currency".into(), json!("EUR"));
    map.insert("rate_unit".into(), json!("per_day"));
    map.insert("total_amount".into(), json!(2500));
    map.insert("terms".into(), json!("Test terms v1"));
    map.insert("requires_contract".into(), json!(false));
    map.insert("sessions".into(), Value::Array(sessions));
    map.insert("topic_ids".into(), json!([]));
    for (k, v) in overrides {
        map.insert((*k).to_owned(), v.clone());
    }
    Value::Object(map)
}

async fn create_job(db: &TestDatabase, admin: &str, payload: Value) -> Result<String, QaError> {
    db.actor_with_aal(
        admin,
        "aal1",
        &format!(
            "select public.create_job({}::jsonb)",
            q(&payload.to_string())
        ),
    )
    .await
}

async fn claim_rpc(
    db: &TestDatabase,
    user: &str,
    job: &str,
    key: &str,
    version: i64,
) -> Result<Value, QaError> {
    let raw = db
        .actor(
            user,
            &format!("select public.claim_job({},{},{version})", q(job), q(key)),
        )
        .await?;
    Ok(serde_json::from_str(&raw)?)
}

async fn inspect_as(
    db: &TestDatabase,
    user: &str,
    aal: &str,
    text: &str,
) -> Result<String, QaError> {
    let claims = json!({ "sub": user, "aal": aal, "role": "authenticated" }).to_string();
    db.sql(&format!(
        "begin; set local request.jwt.claims={}; {text}; commit;",
        q(&claims)
    ))
    .await
}

#[tokio::test]
async fn db_rpc_tests() {
    if !qa::require_portal_test_mode("db_rpc_tests") {
        return;
    }
    with_test_database(
        "portal_test",
        TestDatabaseOptions::default().verbose(false),
        |db| async move {
            let users: Vec<String> = (0..56).map(|_| random_uuid()).collect();
            let admin = random_uuid();
            let participant = random_uuid();
            let topic = random_uuid();
            let base_start = default_base_start()?;
            let sessions = build_sessions(base_start, 0)?;

            let all_user_values = users
                .iter()
                .chain([&admin, &participant])
                .map(|id| format!("({})", q(id)))
                .collect::<Vec<_>>()
                .join(",");
            let mut role_values: Vec<String> = users
                .iter()
                .map(|id| format!("({},'lecturer')", q(id)))
                .collect();
            role_values.push(format!("({},'admin')", q(&admin)));
            role_values.push(format!("({},'participant')", q(&participant)));
            let topic_values = users[..50]
                .iter()
                .map(|id| format!("({},{},true)", q(id), q(&topic)))
                .collect::<Vec<_>>()
                .join(",");

            db.sql(&format!(
                "insert into auth.users(id) values {all_user_values};
                 insert into public.user_roles(user_id, role) values {};
                 insert into public.topics(id, label_de, label_en, kind)
                 values ({}, 'Testkompetenz', 'Test skill', 'topic');
                 insert into public.lecturer_topics(user_id, topic_id, verified) values {topic_values};",
                role_values.join(","),
                q(&topic)
            ))
            .await?;

            let with_contract: Vec<&str> = users
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != 52)
                .map(|(_, s)| s.as_str())
                .collect();
            takeover_lecturer_fixtures(&db, &with_contract, true).await?;
            takeover_lecturer_fixtures(&db, &[users[52].as_str()], false).await?;

            let target = create_job(
                &db,
                &admin,
                job_payload(sessions.clone(), &[("topic_ids", json!([topic]))]),
            )
            .await?;

            // 1. 50 parallel eligible claimants
            let keys: Vec<String> = (0..50).map(|_| random_uuid()).collect();
            let mut set = JoinSet::new();
            for i in 0..50 {
                let db_c = Arc::clone(&db);
                let uid = users[i].clone();
                let tgt = target.clone();
                let key = keys[i].clone();
                set.spawn(async move { (i, claim_rpc(&db_c, &uid, &tgt, &key, 1).await) });
            }
            let mut results: Vec<Option<Value>> = vec![None; 50];
            while let Some(joined) = set.join_next().await {
                let (i, res) = joined.map_err(|e| QaError::new(format!("join error: {e}")))?;
                results[i] = Some(res?);
            }
            let results: Vec<Value> = results
                .into_iter()
                .map(|v| v.ok_or_else(|| QaError::new("missing claim result")))
                .collect::<Result<_, _>>()?;
            assert_eq!(
                results.iter().filter(|r| r["status"] == "confirmed").count(),
                1
            );
            assert_eq!(
                results.iter().filter(|r| r["status"] == "filled").count(),
                49
            );
            let wi = results
                .iter()
                .position(|r| r["status"] == "confirmed")
                .ok_or_else(|| QaError::new("no confirmed winner"))?;
            let winner = &users[wi];
            let claim = results[wi]["claim_id"]
                .as_str()
                .ok_or_else(|| QaError::new("missing claim_id"))?;

            // 2. Five allocations + notification + audit + chat member
            let counts = db
                .sql_json(&format!(
                    "select json_build_array(
                      (select count(*) from public.assignment_sessions where claim_id={c}),
                      (select count(*) from public.job_claims where job_id={t}),
                      (select count(*) from public.notifications where resource_id={c}),
                      (select count(*) from public.claim_events where claim_id={c}),
                      (select count(*) from public.chat_members m join public.chat_rooms r on r.id=m.room_id where r.job_id={t})
                    )",
                    c = q(claim),
                    t = q(&target)
                ))
                .await?;
            assert_eq!(counts, json!([5, 1, 1, 1, 1]));

            // 3. Winner retry is idempotent
            assert_eq!(claim_rpc(&db, winner, &target, &keys[wi], 1).await?, results[wi]);
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.notifications where resource_id={}",
                    q(claim)
                ))
                .await?,
                "1"
            );

            // 4 & 5. Overlap & idempotency_conflict
            let overlap = create_job(&db, &admin, job_payload(sessions.clone(), &[])).await?;
            assert_eq!(
                claim_rpc(&db, winner, &overlap, &random_uuid(), 1).await?["status"],
                "conflict"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.job_claims where job_id={}",
                    q(&overlap)
                ))
                .await?,
                "0"
            );
            assert_eq!(
                claim_rpc(&db, winner, &overlap, &keys[wi], 1).await?["status"],
                "idempotency_conflict"
            );

            // 6. Two concurrent jobs cannot double-book
            let job_a = create_job(&db, &admin, job_payload(sessions.clone(), &[])).await?;
            let job_b = create_job(&db, &admin, job_payload(sessions.clone(), &[])).await?;
            let k_a = random_uuid();
            let k_b = random_uuid();
            let (ra, rb) = tokio::join!(
                claim_rpc(&db, &users[50], &job_a, &k_a, 1),
                claim_rpc(&db, &users[50], &job_b, &k_b, 1)
            );
            let mut statuses = [
                ra?["status"].as_str().unwrap_or("").to_owned(),
                rb?["status"].as_str().unwrap_or("").to_owned(),
            ];
            statuses.sort();
            assert_eq!(statuses, ["confirmed", "conflict"]);

            // 7. Covering agreement permits whole block without declared topic
            let j_unmatched = create_job(
                &db,
                &admin,
                job_payload(
                    build_sessions(base_start, 5)?,
                    &[("topic_ids", json!([topic]))],
                ),
            )
            .await?;
            let unmatched = claim_rpc(&db, &users[51], &j_unmatched, &random_uuid(), 1).await?;
            assert_eq!(unmatched["status"], "confirmed");
            let uclaim = unmatched["claim_id"].as_str().unwrap_or("");
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.assignment_sessions s join public.job_claims c on c.id=s.claim_id where c.id={} and c.contract_id is not null and s.released_at is null",
                    q(uclaim)
                ))
                .await?,
                "5"
            );

            // 8. Subject areas see redacted offer and covering agreement controls allocation
            let business = "fbb0c720-bcdf-4c96-aac4-16931325ba02";
            let it = "fbb0c720-bcdf-4c96-aac4-16931325ba01";
            let payroll = random_uuid();
            let reporting = random_uuid();
            db.sql(&format!(
                "insert into public.topics(id,label_de,label_en,kind,parent_id) values
                  ({},'Testabrechnung','Test payroll','topic',{}),
                  ({},'Testberichte','Test reporting','topic',{});
                 insert into public.lecturer_topics(user_id,topic_id,verified) values
                  ({},{},false), ({},{},false);",
                q(&payroll), q(business), q(&reporting), q(&payroll),
                q(&users[51]), q(business), q(&users[52]), q(it)
            ))
            .await?;
            let offer = create_job(
                &db,
                &admin,
                job_payload(
                    build_sessions(base_start, 10)?,
                    &[("topic_ids", json!([payroll, reporting]))],
                ),
            )
            .await?;
            let area_items = db
                .actor_json(&users[51], "select public.job_discovery('{}'::jsonb, null, 50)")
                .await?["items"]
                .as_array()
                .cloned()
                .ok_or_else(|| QaError::new("job_discovery missing items"))?;
            let _inaccessible = inspect_as(
                &db,
                &users[51],
                "aal1",
                "select coalesce(jsonb_agg(jsonb_build_object('id', candidate.job_id) order by candidate.job_id), '[]'::jsonb)
                 from private.job_discovery_candidates(private.job_discovery_filters('{}'::jsonb)) candidate
                 join public.jobs job on job.id = candidate.job_id
                 where not private.can_read_job(candidate.job_id)",
            )
            .await?;
            assert!(area_items.iter().all(|item| item["id"].is_string()));
            let u52_items = db
                .actor_json(&users[52], "select public.job_discovery('{}'::jsonb, null, 50)")
                .await?["items"]
                .as_array()
                .cloned()
                .ok_or_else(|| QaError::new("job_discovery missing items"))?;
            for visible in [
                area_items.iter().find(|i| i["id"] == offer),
                u52_items.iter().find(|i| i["id"] == offer),
            ] {
                let item = visible.ok_or_else(|| QaError::new("offer not visible"))?;
                assert_eq!(item["customer_hidden"], true);
                assert_eq!(item["customer_name"], "");
                assert!(item.get("course_run_id").is_none());
            }
            for u in [&users[51], &users[52]] {
                assert_eq!(
                    db.actor(u, &format!("select count(*) from public.jobs where id={}", q(&offer)))
                        .await?,
                    "0"
                );
            }
            let run = db
                .sql(&format!("select course_run_id from public.jobs where id={}", q(&offer)))
                .await?;
            db.sql(&format!("update public.course_runs set published=true where id={}", q(&run)))
                .await?;
            for u in [&users[51], &users[52]] {
                assert_eq!(
                    db.actor(u, &format!("select count(*) from public.course_runs where id={}", q(&run)))
                        .await?,
                    "0"
                );
            }
            assert_eq!(
                claim_rpc(&db, &users[52], &offer, &random_uuid(), 1).await?["status"],
                "prerequisite_missing"
            );
            assert_eq!(
                claim_rpc(&db, &users[51], &offer, &random_uuid(), 1).await?["status"],
                "confirmed"
            );
            assert_eq!(
                db.actor(&users[51], &format!("select count(*) from public.course_runs where id={}", q(&run)))
                    .await?,
                "0"
            );
            let accepted_offers = db
                .actor_json(&users[51], "select public.job_offers()")
                .await?;
            let accepted_offer = accepted_offers
                .as_array()
                .and_then(|arr| arr.iter().find(|i| i["id"] == offer))
                .ok_or_else(|| QaError::new("accepted offer missing"))?;
            assert_eq!(accepted_offer["customer_name"], "");
            assert!(accepted_offer.get("course_run_id").is_none());

            // 9 & 10. Contract expiry & self-declared expertise
            let j_req = create_job(
                &db,
                &admin,
                job_payload(sessions.clone(), &[("requires_contract", json!(true))]),
            )
            .await?;
            assert_eq!(
                claim_rpc(&db, &users[52], &j_req, &random_uuid(), 1).await?["status"],
                "prerequisite_missing"
            );
            db.sql(&format!(
                "insert into public.contracts(user_id,status,effective_from,expires_at,version)
                 values({},'expired',now()-interval '1 year',now()-interval '1 day',1)",
                q(&users[52])
            ))
            .await?;
            assert_eq!(
                claim_rpc(&db, &users[52], &j_req, &random_uuid(), 1).await?["status"],
                "prerequisite_missing"
            );

            db.sql(&format!(
                "insert into public.lecturer_topics(user_id,topic_id,verified,valid_until)
                 values({},{},false,now()-interval '1 day')",
                q(&users[55]), q(&topic)
            ))
            .await?;
            let j_decl = create_job(
                &db,
                &admin,
                job_payload(build_sessions(base_start, 10)?, &[("topic_ids", json!([topic]))]),
            )
            .await?;
            let declared = claim_rpc(&db, &users[55], &j_decl, &random_uuid(), 1).await?;
            assert_eq!(declared["status"], "confirmed");
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.assignment_sessions where claim_id={}",
                    q(declared["claim_id"].as_str().unwrap_or(""))
                ))
                .await?,
                "5"
            );
            db.sql(&format!(
                "insert into public.contracts(user_id,status,effective_from,expires_at,version)
                 values({},'active',now()-interval '1 day',now()+interval '1 year',2)",
                q(&users[52])
            ))
            .await?;
            let j_req2 = create_job(
                &db,
                &admin,
                job_payload(sessions.clone(), &[("requires_contract", json!(true))]),
            )
            .await?;
            let r_req = claim_rpc(&db, &users[52], &j_req2, &random_uuid(), 1).await?;
            assert_eq!(r_req["status"], "confirmed");
            assert_eq!(
                db.sql(&format!(
                    "select c.version from public.contracts c join public.job_claims jc on jc.contract_id=c.id where jc.id={}",
                    q(r_req["claim_id"].as_str().unwrap_or(""))
                ))
                .await?,
                "2"
            );

            // 11. Concurrent private appointment vs claim
            let j_conc = create_job(&db, &admin, job_payload(sessions.clone(), &[])).await?;
            let s0_start = sessions[0]["starts_at"].as_str().unwrap_or("");
            let s0_end = sessions[0]["ends_at"].as_str().unwrap_or("");
            let k_conc = random_uuid();
            let pe_sql = format!(
                "insert into public.personal_events(user_id,title,starts_at,ends_at) values({},'Concurrent private',{},{})",
                q(&users[51]), q(s0_start), q(s0_end)
            );
            let (c_res, p_res) = tokio::join!(
                claim_rpc(&db, &users[51], &j_conc, &k_conc, 1),
                db.actor(&users[51], &pe_sql)
            );
            let c_val = c_res?;
            if c_val["status"] == "confirmed" {
                assert!(p_res.is_err());
            } else {
                assert_eq!(c_val["status"], "conflict");
                assert!(p_res.is_ok());
            }

            // 12. Old terms rejected & accepted fee/terms immutable
            let j_terms = create_job(&db, &admin, job_payload(sessions.clone(), &[])).await?;
            db.sql(&format!(
                "update public.jobs set amount=999,total_amount=4995,terms='Changed terms' where id in ({},{})",
                q(&j_terms), q(&target)
            ))
            .await?;
            assert_eq!(
                claim_rpc(&db, &users[55], &j_terms, &random_uuid(), 1).await?["status"],
                "terms_changed"
            );
            assert_eq!(
                db.sql(&format!(
                    "select amount::text || '|' || terms from public.job_claims where id={}",
                    q(claim)
                ))
                .await?,
                "500.00|Test terms v1"
            );
            let immut = db
                .sql(&format!(
                    "update public.job_claims set amount=999 where id={}",
                    q(claim)
                ))
                .await
                .unwrap_err();
            assert!(immut.matches("immutable"));

            // 13. Private appointment blocks claims & creation over confirmed work fails
            let event = db
                .actor(
                    &users[54],
                    &format!(
                        "insert into public.personal_events(user_id,title,starts_at,ends_at) values({},'Private',{},{}) returning id",
                        q(&users[54]), q(s0_start), q(s0_end)
                    ),
                )
                .await?;
            let j_priv = create_job(&db, &admin, job_payload(sessions.clone(), &[])).await?;
            assert_eq!(
                claim_rpc(&db, &users[54], &j_priv, &random_uuid(), 1).await?["status"],
                "conflict"
            );
            let pe_err = db
                .actor(
                    winner,
                    &format!(
                        "insert into public.personal_events(user_id,title,starts_at,ends_at) values({},'Private',{},{})",
                        q(winner), q(s0_start), q(s0_end)
                    ),
                )
                .await
                .unwrap_err();
            assert!(pe_err.matches("conflicts"));

            // 14 & 15 & 16 & 17. RLS, forged inserts, participant, metadata, inactive
            assert_eq!(
                db.actor(&users[53], &format!("select count(*) from public.profiles where id={}", q(winner))).await?,
                "0"
            );
            assert_eq!(
                db.actor(&users[53], &format!("select count(*) from public.job_claims where id={}", q(claim))).await?,
                "0"
            );
            assert_eq!(
                db.actor_with_aal(&admin, "aal1", &format!("select count(*) from public.personal_events where id={}", q(&event))).await?,
                "0"
            );
            assert_eq!(
                db.actor(&users[53], &format!("select count(*) from public.personal_events where id={}", q(&event))).await?,
                "0"
            );
            let forged_pe = db
                .actor(
                    &users[53],
                    &format!("insert into public.personal_events(user_id,title,starts_at,ends_at) values({},'Forged',now(),now()+interval '1 hour')", q(winner))
                )
                .await
                .unwrap_err();
            assert!(forged_pe.matches("row-level security") || forged_pe.matches("owner mismatch"));
            for stmt in [
                format!("insert into public.user_roles values({},'admin')", q(&users[53])),
                format!("update public.profiles set active=true where id={}", q(&users[53])),
                format!("insert into public.lecturer_topics(user_id,topic_id,verified) values({},{},true)", q(&users[53]), q(&topic)),
                format!("insert into public.job_claims(job_id,lecturer_id,idempotency_key,amount,currency,rate_unit,total_amount,terms,terms_version) values({},{},{},1,'EUR','fixed_total',1,'forged',1)", q(&overlap), q(&users[53]), q(&random_uuid())),
            ] {
                assert!(db.actor(&users[53], &stmt).await.unwrap_err().matches("permission denied"));
            }
            assert_eq!(db.actor(&participant, "select count(*) from public.jobs").await?, "0");
            assert!(claim_rpc(&db, &participant, &overlap, &random_uuid(), 1).await.unwrap_err().matches("Authentication required"));
            let meta_claims = json!({
                "sub": users[53],
                "aal": "aal1",
                "role": "authenticated",
                "user_metadata": { "role": "admin" }
            })
            .to_string();
            assert_eq!(
                db.sql(&format!(
                    "begin;set local role authenticated;set local request.jwt.claims={};select cardinality(public.get_my_permissions());commit;",
                    q(&meta_claims)
                ))
                .await?,
                "0"
            );
            db.sql(&format!("update public.profiles set active=false where id={}", q(&users[53]))).await?;
            assert_eq!(db.actor(&users[53], "select count(*) from public.topics").await?, "0");
            assert_eq!(db.actor(&users[53], "select count(*) from public.profiles").await?, "0");
            assert!(claim_rpc(&db, &users[53], &overlap, &random_uuid(), 1).await.unwrap_err().matches("Authentication required"));

            // 18 & 19 & 20. Admin job creation, global events, anon + RLS
            let j_admin = create_job(&db, &admin, job_payload(sessions.clone(), &[])).await?;
            assert_eq!(
                db.actor_with_aal(&admin, "aal1", &format!("select count(*) from public.job_sessions where job_id={}", q(&j_admin))).await?,
                "5"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.course_sessions cs join public.jobs j on j.course_run_id=cs.course_run_id where j.id={}",
                    q(&j_admin)
                ))
                .await?,
                "5"
            );
            let admin_perms = db.actor_json(&admin, "select to_json(public.get_my_permissions())").await?;
            assert!(admin_perms.as_array().is_some_and(|a| a.iter().any(|v| v == "jobs.manage")));

            db.sql("insert into public.global_events(title,starts_at,ends_at,published) values('Visible',now(),now()+interval '1 hour',true),('Draft',now(),now()+interval '1 hour',false)").await?;
            assert_eq!(db.actor(&users[54], "select count(*) from public.global_events").await?, "1");

            assert!(
                db.sql(&format!("set role anon;select public.claim_job({},{},1)", q(&overlap), q(&random_uuid())))
                    .await
                    .unwrap_err()
                    .matches("permission denied")
            );
            assert_eq!(
                db.sql("select count(*) from pg_class c join pg_namespace n on n.oid=c.relnamespace where n.nspname='public' and c.relkind='r' and not c.relrowsecurity")
                    .await?,
                "0"
            );

            // 21 & 22. Invitations & rate limit
            let inv_key = random_uuid();
            assert!(
                db.actor_with_aal(&users[54], "aal1", &format!("select public.reserve_invitation('invite1@example.test',{})", q(&inv_key)))
                    .await
                    .unwrap_err()
                    .matches("users.manage")
            );
            let inv_r: Value = serde_json::from_str(&db.actor_with_aal(&admin, "aal1", &format!("select public.reserve_invitation('invite1@example.test',{})", q(&inv_key))).await?)?;
            assert_eq!(inv_r["status"], "reserved");
            let inv_retry: Value = serde_json::from_str(&db.actor_with_aal(&admin, "aal1", &format!("select public.reserve_invitation('invite1@example.test',{})", q(&inv_key))).await?)?;
            assert_eq!(inv_retry["status"], "in_progress");
            assert_eq!(inv_retry["invitation_id"], inv_r["invitation_id"]);
            let inv_conflict: Value = serde_json::from_str(&db.actor_with_aal(&admin, "aal1", &format!("select public.reserve_invitation('different@example.test',{})", q(&inv_key))).await?)?;
            assert_eq!(inv_conflict["status"], "idempotency_conflict");
            let inv_dup: Value = serde_json::from_str(&db.actor_with_aal(&admin, "aal1", &format!("select public.reserve_invitation('invite1@example.test',{})", q(&random_uuid()))).await?)?;
            assert_eq!(inv_dup["status"], "in_progress");
            let inv_id = inv_r["invitation_id"].as_str().unwrap_or("");
            assert!(
                db.actor_with_aal(&admin, "aal1", &format!("select public.complete_invitation({},null,'Fake',true)", q(inv_id)))
                    .await
                    .unwrap_err()
                    .matches("permission denied")
            );
            let invited = random_uuid();
            db.sql(&format!("insert into auth.users(id,email) values({},'invite1@example.test')", q(&invited))).await?;
            db.sql(&format!("begin;set local role service_role;set local request.jwt.claims='{{\"role\":\"service_role\"}}';select public.complete_invitation({},{},'Fictional invitee',true);commit;", q(inv_id), q(&invited))).await?;
            assert_eq!(db.actor(&invited, "select role from public.user_roles").await?, "lecturer");
            let inv_sent: Value = serde_json::from_str(&db.actor_with_aal(&admin, "aal1", &format!("select public.reserve_invitation('invite1@example.test',{})", q(&inv_key))).await?)?;
            assert_eq!(inv_sent["status"], "already_sent");
            assert_eq!(db.actor(&users[54], "select count(*) from public.invitation_requests").await?, "0");

            for i in 2..=5 {
                let res: Value = serde_json::from_str(&db.actor_with_aal(&admin, "aal1", &format!("select public.reserve_invitation('invite{i}@example.test',{})", q(&random_uuid()))).await?)?;
                assert_eq!(res["status"], "reserved");
            }
            let throttled: Value = serde_json::from_str(&db.actor_with_aal(&admin, "aal1", &format!("select public.reserve_invitation('invite6@example.test',{})", q(&random_uuid()))).await?)?;
            assert_eq!(throttled["status"], "throttled");

            // 23. Qualification attestation
            assert!(db.actor_with_aal(&users[54], "aal1", &format!("select public.verify_lecturer_topic({},{},true,null)", q(&users[54]), q(&topic))).await.unwrap_err().matches("Qualification permission"));
            assert!(db.actor_with_aal(&admin, "aal1", &format!("select public.verify_lecturer_topic({},{},true,null)", q(&users[54]), q(&topic))).await.unwrap_err().matches("select this expertise first"));
            db.actor(&users[54], &format!("insert into public.lecturer_topics(user_id,topic_id) values({},{})", q(&users[54]), q(&topic))).await?;
            assert!(db.actor_with_aal(&admin, "aal1", &format!("select public.verify_lecturer_topic({},{},true,now()-interval '1 hour')", q(&users[54]), q(&topic))).await.unwrap_err().matches("in the future"));
            db.actor_with_aal(&admin, "aal1", &format!("select public.verify_lecturer_topic({},{},true,now()+interval '1 year')", q(&users[54]), q(&topic))).await?;
            assert_eq!(db.actor(&users[54], &format!("select verified from public.lecturer_topics where topic_id={}", q(&topic))).await?, "t");
            assert_eq!(db.sql(&format!("select details->>'basis' from public.audit_events where action='qualification.attested' and resource_id={} order by created_at desc limit 1", q(&users[54]))).await?, "management_attestation");
            let j_att = create_job(&db, &admin, job_payload(build_sessions(base_start, 20)?, &[("topic_ids", json!([topic]))])).await?;
            assert_eq!(claim_rpc(&db, &users[54], &j_att, &random_uuid(), 1).await?["status"], "confirmed");
            db.actor_with_aal(&admin, "aal1", &format!("select public.verify_lecturer_topic({},{},false,null)", q(&users[54]), q(&topic))).await?;
            assert_eq!(db.actor(&users[54], &format!("select verified::text||'|'||(valid_until is null)::text from public.lecturer_topics where topic_id={}", q(&topic))).await?, "false|true");
            let j_att2 = create_job(&db, &admin, job_payload(build_sessions(base_start, 40)?, &[("topic_ids", json!([topic]))])).await?;
            assert_eq!(claim_rpc(&db, &users[54], &j_att2, &random_uuid(), 1).await?["status"], "confirmed");
            assert!(db.actor_with_aal(&admin, "aal1", &format!("select public.verify_lecturer_topic({},{},true,null)", q(&participant), q(&topic))).await.unwrap_err().matches("active lecturer"));

            // 24, 25, 26. Suspension, sole admin guard, concurrent peer suspension
            assert!(db.actor_with_aal(&users[54], "aal1", &format!("select public.set_user_active({},true)", q(&users[54]))).await.unwrap_err().matches("users.manage"));
            db.actor_with_aal(&admin, "aal1", &format!("select public.set_user_active({},false)", q(&users[54]))).await?;
            assert_eq!(db.actor(&users[54], &format!("select count(*) from public.topics where id={}", q(&topic))).await?, "0");
            let j_susp = create_job(&db, &admin, job_payload(sessions.clone(), &[])).await?;
            assert!(claim_rpc(&db, &users[54], &j_susp, &random_uuid(), 1).await.unwrap_err().matches("Authentication required"));
            assert_eq!(db.sql(&format!("select details->>'active' from public.audit_events where action='user.deactivated' and resource_id={} order by created_at desc limit 1", q(&users[54]))).await?, "false");
            db.actor_with_aal(&admin, "aal1", &format!("select public.set_user_active({},true)", q(&users[54]))).await?;
            assert_eq!(db.actor(&users[54], &format!("select count(*) from public.topics where id={}", q(&topic))).await?, "1");

            assert!(db.actor_with_aal(&admin, "aal1", &format!("select public.set_user_active({},false)", q(&admin))).await.unwrap_err().matches("Self-deactivation"));
            let manager = random_uuid();
            db.sql(&format!("insert into auth.users(id) values({});insert into public.user_roles(user_id,role) values({},'management')", q(&manager), q(&manager))).await?;
            assert!(db.actor_with_aal(&manager, "aal1", &format!("select public.set_user_active({},false)", q(&admin))).await.unwrap_err().matches("Only subordinate account activation may be changed"));
            assert_eq!(db.sql(&format!("select active from public.profiles where id={}", q(&admin))).await?, "t");
            assert_eq!(db.sql("select count(distinct r.user_id) from public.user_roles r join public.profiles p on p.id=r.user_id where r.role='admin' and p.active").await?, "1");

            let peer_a = random_uuid();
            let peer_b = random_uuid();
            db.sql(&format!("insert into auth.users(id) values({a}),({b});insert into public.user_roles(user_id,role) values({a},'admin'),({b},'admin')", a = q(&peer_a), b = q(&peer_b))).await?;
            let pa_sql = format!("select public.set_user_active({},false)", q(&peer_b));
            let pb_sql = format!("select public.set_user_active({},false)", q(&peer_a));
            let (pa_res, pb_res) = tokio::join!(
                db.actor_with_aal(&peer_a, "aal1", &pa_sql),
                db.actor_with_aal(&peer_b, "aal1", &pb_sql)
            );
            let (active, suspended, loser_err) = match (pa_res, pb_res) {
                (Ok(_), Err(err)) => (&peer_a, &peer_b, err),
                (Err(err), Ok(_)) => (&peer_b, &peer_a, err),
                _ => return Err(QaError::new("expected one peer suspension winner and one loser")),
            };
            assert!(loser_err.matches("users.manage and permission required"));
            assert_eq!(db.sql(&format!("select id from public.profiles where id in ({},{}) and active", q(&peer_a), q(&peer_b))).await?, *active);
            assert_eq!(db.sql(&format!("select actor_id || ':' || resource_id from public.audit_events where resource_id in ({},{}) and action='user.deactivated'", q(&peer_a), q(&peer_b))).await?, format!("{active}:{suspended}"));

            // 27 & 28. Annual finance forecast and margin weights
            let year: i32 = base_start.to_string()[..4]
                .parse()
                .map_err(|e| QaError::new(format!("year parse failed: {e}")))?;
            let from = format!("{year:04}-01-01");
            let until = format!("{:04}-01-01", year + 1);
            let forecast: Value = serde_json::from_str(&db.actor_with_aal(&admin, "aal2", &format!("select public.finance_forecast({}::date,{}::date,0.5)", q(&from), q(&until))).await?)?;
            assert_eq!(forecast["from"], from);
            assert_eq!(forecast["until"], until);
            let months = forecast["months"].as_array().ok_or_else(|| QaError::new("months array"))?;
            assert_eq!(months.len(), 12);
            let month_labels: Vec<&str> = months.iter().filter_map(|m| m["month"].as_str()).collect();
            let expected_labels: Vec<String> = (1..=12).map(|m| format!("{year:04}-{m:02}-01")).collect();
            assert_eq!(month_labels, expected_labels.iter().map(String::as_str).collect::<Vec<_>>());
            assert!(months.iter().any(|m| m["accepted_lecturer_cost"].as_f64() == Some(0.0)));
            db.sql("select private.finance_period('2027-01-01','2027-04-04')").await?;
            assert!(db.sql("select private.finance_period('2027-01-01','2027-04-05')").await.unwrap_err().matches("Finite exclusive date period up to 93 days required"));

            let mut offer_obj = job_payload(vec![sessions[0].clone()], &[("currency", json!("CHF")), ("rate_unit", json!("fixed_total"))]);
            if let Some(m) = offer_obj.as_object_mut() {
                m.remove("amount");
                m.remove("total_amount");
                m.insert("gross_amount".into(), json!(1000));
                m.insert("gross_total_amount".into(), json!(1000));
            }
            let payload_sql = q(&offer_obj.to_string());
            for commission in ["20", "null"] {
                db.actor_with_aal(&admin, "aal2", &format!("select public.create_commission_job(null,{payload_sql}::jsonb,{commission},{})", q(&random_uuid()))).await?;
            }
            let month = format!("{}-01", &s0_start[..7]);
            let read_bucket = |user: String, weight: &'static str| {
                let db_c = Arc::clone(&db);
                let m = month.clone();
                async move {
                    let raw = db_c.actor_with_aal(&user, "aal2", &format!("select public.finance_forecast({m_q}::date,({m_q}::date + interval '1 month')::date,{weight})", m_q = q(&m))).await?;
                    let v: Value = serde_json::from_str(&raw)?;
                    Ok::<Option<Value>, QaError>(v["months"].as_array().and_then(|arr| arr.iter().find(|b| b["currency"] == "CHF").cloned()))
                }
            };
            let priced = read_bucket(admin.clone(), "0.5").await?.ok_or_else(|| QaError::new("CHF bucket"))?;
            crate::qa::util::assert_json_num_eq(
                &priced["pipeline_margin_known"],
                100.0,
                "priced.pipeline_margin_known",
            );
            assert_eq!(priced["pipeline_margin_unknown_positions"], 1);
            crate::qa::util::assert_json_num_eq(
                &priced["pipeline_gross_known"],
                1000.0,
                "priced.pipeline_gross_known",
            );
            assert_eq!(priced["pipeline_lecturer_cost_known"], Value::Null);
            crate::qa::util::assert_json_num_eq(
                &read_bucket(admin.clone(), "0")
                    .await?
                    .ok_or_else(|| QaError::new("CHF bucket"))?["pipeline_margin_known"],
                0.0,
                "zero_weight.pipeline_margin_known",
            );
            let restricted = read_bucket(manager, "0.5").await?.ok_or_else(|| QaError::new("CHF bucket"))?;
            assert_eq!(restricted["pipeline_margin_known"], Value::Null);
            assert_eq!(restricted["pipeline_margin_unknown_positions"], Value::Null);
            assert_eq!(restricted["pipeline_gross_known"], Value::Null);
            Ok(())
        },
    )
    .await
    .expect("db_rpc_tests failed");
}

#[test]
fn five_day_sessions_step_by_24_hours() {
    let base = default_base_start().unwrap();
    let sessions = build_sessions(base, 0).unwrap();
    assert_eq!(sessions.len(), 5);
    let shifted = build_sessions(base, 5).unwrap();
    assert_ne!(sessions[0]["starts_at"], shifted[0]["starts_at"]);
}
