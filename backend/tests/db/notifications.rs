//! Real isolated PostgreSQL: notification ownership, current links and preferences.
//! Ported from `scripts/notifications-db-tests.mjs`.

use std::collections::HashSet;

use serde_json::{Value, json};

use crate::qa;
use crate::qa::db::{TestDatabase, q};

async fn rpc(
    db: &TestDatabase,
    who: &str,
    name: &str,
    args: &[&str],
) -> Result<Value, qa::QaError> {
    let joined = args.join(",");
    let value = db
        .actor(who, &format!("select public.{name}({joined})"))
        .await?;
    let result: Value = serde_json::from_str(&value)?;
    if name != "claim_job" {
        qa::contracts::assert_lms_response(name, &result)?;
    }
    Ok(result)
}

async fn seed_session(
    db: &TestDatabase,
    id: &str,
    who: &str,
    start: &str,
    end: &str,
    released: bool,
) -> Result<(), qa::QaError> {
    let job = qa::util::random_uuid();
    let claim = qa::util::random_uuid();
    let released_sql = if released { "now()" } else { "null" };
    db.sql(&format!(
        "insert into public.jobs(id, title, customer_name, delivery_type, status, amount, currency, rate_unit, total_amount, terms)
                     values ({job_q}, 'Fictional reminder course', 'Fictional reminder client', 'online', 'filled', 100, 'EUR', 'fixed_total', 100, 'Fictional reminder terms');
                    insert into public.job_claims(id, job_id, lecturer_id, idempotency_key, amount, currency, rate_unit, total_amount, terms, terms_version)
                    values ({claim_q}, {job_q}, {who_q}, {req_q}, 100, 'EUR', 'fixed_total', 100, 'Fictional reminder terms', 1);
                    insert into public.assignment_sessions(id, claim_id, lecturer_id, starts_at, ends_at, released_at)
                    values ({id_q}, {claim_q}, {who_q}, {start}, {end}, {released_sql})",
        job_q = q(&job),
        claim_q = q(&claim),
        who_q = q(who),
        req_q = q(&qa::util::random_uuid()),
        id_q = q(id),
    ))
    .await?;
    Ok(())
}

#[tokio::test]
async fn db_notifications() {
    if !qa::require_portal_test_mode("db_notifications") {
        return;
    }

    qa::db::with_default_test_database("notification_test", |db| async move {
        let mut checks = 0_usize;

        let teacher = qa::util::random_uuid();
        let peer = qa::util::random_uuid();
        let admin = qa::util::random_uuid();

        let user_values = [&teacher, &peer, &admin]
            .iter()
            .map(|id| format!("({},{})", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        db.sql(&format!(
            "insert into auth.users(id,email) values {user_values};
    insert into public.user_roles(user_id,role) values({},'lecturer'),({},'lecturer'),({},'admin');",
            q(&teacher),
            q(&peer),
            q(&admin),
        ))
        .await?;

        // 1. Existing and new profiles have independent enabled defaults
        {
            for id in [&teacher, &peer, &admin] {
                assert_eq!(
                    rpc(&db, id, "notification_preferences", &[]).await?,
                    json!({
                        "chat": true,
                        "events": true,
                        "forum": true,
                        "invoices": true,
                        "job_updates": true,
                        "reminders": true,
                        "version": 1,
                    })
                );
            }
            assert_eq!(
                db.actor(
                    &teacher,
                    &format!(
                        "select count(*) from public.notifications where user_id={}",
                        q(&peer)
                    ),
                )
                .await?,
                "0"
            );
            let err = db
                .actor(&teacher, "select * from private.notification_preferences")
                .await
                .expect_err("expected permission denied");
            assert!(err.matches("permission denied"), "{err}");

            checks += 1;
            println!("PASS Existing and new profiles have independent enabled defaults");
        }

        let own = qa::util::random_uuid();
        let foreign = qa::util::random_uuid();
        db.sql(&format!(
            "insert into public.notifications(id, user_id, kind, resource_id)
         values ({}, {}, 'activity', {}),
                ({}, {}, 'activity', {});",
            q(&own),
            q(&teacher),
            q(&qa::util::random_uuid()),
            q(&foreign),
            q(&peer),
            q(&qa::util::random_uuid()),
        ))
        .await?;

        // 2. Inbox and administrator stay scoped to the current account
        {
            let inbox = rpc(&db, &teacher, "notification_inbox", &[]).await?;
            let items = inbox["items"].as_array().ok_or("items must be array")?;
            assert_eq!(items.len(), 1);
            assert_eq!(items[0]["id"], own);
            assert_eq!(items[0]["href"], Value::Null);
            assert_eq!(inbox["unread_count"], 1);
            assert_eq!(
                rpc(&db, &admin, "notification_inbox", &[]).await?["items"]
                    .as_array()
                    .ok_or("items must be array")?
                    .len(),
                0
            );
            let err = db
                .actor(
                    &teacher,
                    &format!(
                        "select public.notification_inbox(false,'infinity',{},40)",
                        q(&own)
                    ),
                )
                .await
                .expect_err("expected 22023");
            assert!(err.matches("22023"), "{err}");

            checks += 1;
            println!("PASS Inbox and administrator stay scoped to the current account");
        }

        // 3. A mixed own/foreign read-state batch rolls back entirely
        {
            let err = db
                .actor(
                    &teacher,
                    &format!(
                        "select public.mark_notifications(array[{}::uuid,{}::uuid],null,true)",
                        q(&own),
                        q(&foreign)
                    ),
                )
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            assert_eq!(
                rpc(&db, &teacher, "notification_inbox", &[]).await?["unread_count"],
                1
            );

            let own_array = format!("array[{}::uuid]", q(&own));
            rpc(
                &db,
                &teacher,
                "mark_notifications",
                &[&own_array, "null", "true"],
            )
            .await?;
            assert_eq!(
                rpc(&db, &teacher, "notification_inbox", &[]).await?["unread_count"],
                0
            );
            rpc(
                &db,
                &teacher,
                "mark_notifications",
                &[&own_array, "null", "false"],
            )
            .await?;
            assert_eq!(
                rpc(&db, &teacher, "notification_inbox", &[]).await?["unread_count"],
                1
            );

            checks += 1;
            println!("PASS A mixed own/foreign read-state batch rolls back entirely");
        }

        // 4. Snapshot mark-all never acknowledges a later arrival
        {
            let snapshot = rpc(&db, &teacher, "notification_inbox", &[]).await?;
            let later = qa::util::random_uuid();
            db.sql(&format!(
                "insert into public.notifications(id, user_id, kind, resource_id)
                 values ({}, {}, 'activity', {});",
                q(&later),
                q(&teacher),
                q(&qa::util::random_uuid()),
            ))
            .await?;
            let as_of = snapshot["as_of"].as_str().ok_or("missing snapshot.as_of")?;
            let as_of_q = q(as_of);
            rpc(
                &db,
                &teacher,
                "mark_notifications",
                &["null", &as_of_q, "true"],
            )
            .await?;
            let unread = rpc(&db, &teacher, "notification_inbox", &["true"]).await?;
            let unread_ids: Vec<&str> = unread["items"]
                .as_array()
                .ok_or("unread.items must be array")?
                .iter()
                .filter_map(|item| item["id"].as_str())
                .collect();
            assert_eq!(unread_ids, vec![later.as_str()]);

            checks += 1;
            println!("PASS Snapshot mark-all never acknowledges a later arrival");
        }

        // 5. Concurrent preference updates have one winner and a stale-write error
        {
            let payload_json = serde_json::to_string(&json!({
                "chat": false,
                "forum": false,
                "job_updates": false,
                "reminders": false,
            }))?;
            let payload = format!("{}::jsonb", q(&payload_json));
            let stmt = format!("select public.save_notification_preferences({payload},1)");
            let (r1, r2) = tokio::join!(db.actor(&teacher, &stmt), db.actor(&teacher, &stmt));
            let results = [r1, r2];
            let ok_count = results.iter().filter(|r| r.is_ok()).count();
            assert_eq!(ok_count, 1);
            let err = results
                .into_iter()
                .find_map(Result::err)
                .expect("expected PT409 error");
            assert!(err.matches("PT409"), "{err}");

            assert_eq!(
                rpc(&db, &teacher, "notification_preferences", &[]).await?["version"],
                2
            );
            assert_eq!(
                rpc(&db, &peer, "notification_preferences", &[]).await?["chat"],
                true
            );

            let err = db
                .actor(
                    &teacher,
                    r#"select public.save_notification_preferences('{"chat":"false","forum":true,"job_updates":true,"reminders":true}',2)"#,
                )
                .await
                .expect_err("expected 22023");
            assert!(err.matches("22023"), "{err}");

            checks += 1;
            println!("PASS Concurrent preference updates have one winner and a stale-write error");
        }

        // 6. Disabled optional notifications stop future inserts while receipts remain
        {
            for kind in [
                "chat_message",
                "forum_reply",
                "job_reopened",
                "session_reminder",
                "contract_expiring",
                "claim_confirmed",
                "claim_cancelled",
            ] {
                db.sql(&format!(
                    "insert into public.notifications(user_id, kind, resource_id)
                     values ({}, {}, {})",
                    q(&teacher),
                    q(kind),
                    q(&qa::util::random_uuid()),
                ))
                .await?;
            }
            let inbox = rpc(&db, &teacher, "notification_inbox", &[]).await?;
            let kinds: Vec<&str> = inbox["items"]
                .as_array()
                .ok_or("items must be array")?
                .iter()
                .filter_map(|item| item["kind"].as_str())
                .collect();
            assert!(kinds.contains(&"claim_confirmed"));
            assert!(kinds.contains(&"claim_cancelled"));
            for kind in [
                "chat_message",
                "forum_reply",
                "job_reopened",
                "session_reminder",
                "contract_expiring",
            ] {
                assert!(!kinds.contains(&kind), "unexpected kind {kind}");
            }

            checks += 1;
            println!("PASS Disabled optional notifications stop future inserts while receipts remain");
        }

        // 7. Available-contract receipts stay mandatory and resolve only the recipient's own contract
        {
            let own_contract = qa::util::random_uuid();
            let foreign_contract = qa::util::random_uuid();
            db.sql(&format!(
                "insert into public.contracts(id,user_id,status,effective_from,version,title) values({},{},'active',now(),900,'Fictional newly available agreement'),({},{},'active',now(),900,'Fictional foreign private agreement');insert into public.notifications(user_id,kind,resource_id) values({},'contract_available',{}),({},'contract_available',{})",
                q(&own_contract),
                q(&teacher),
                q(&foreign_contract),
                q(&peer),
                q(&teacher),
                q(&own_contract),
                q(&teacher),
                q(&foreign_contract),
            ))
            .await?;

            // The preceding test disabled every optional category. A real contract
            // receipt must still be delivered; a forged resource never gains access.
            let preferences = rpc(&db, &teacher, "notification_preferences", &[]).await?;
            assert_eq!(preferences["reminders"], false);
            assert_eq!(preferences["job_updates"], false);

            let inbox = rpc(&db, &teacher, "notification_inbox", &[]).await?;
            let notices: Vec<&Value> = inbox["items"]
                .as_array()
                .ok_or("items must be array")?
                .iter()
                .filter(|item| item["kind"] == "contract_available")
                .collect();
            assert_eq!(notices.len(), 2);

            let actual = notices
                .iter()
                .copied()
                .find(|item| item["title"] == "Fictional newly available agreement")
                .ok_or("missing actual contract_available notice")?;
            assert_eq!(actual["href"], "/contracts");

            let foreign_notice = notices
                .iter()
                .copied()
                .find(|item| item["id"] != actual["id"])
                .ok_or("missing foreign contract_available notice")?;
            assert_eq!(foreign_notice["href"], Value::Null);
            assert_eq!(foreign_notice["title"], "");
            assert_eq!(
                rpc(&db, &admin, "notification_inbox", &[]).await?["items"]
                    .as_array()
                    .ok_or("items must be array")?
                    .len(),
                0
            );

            checks += 1;
            println!("PASS Available-contract receipts stay mandatory and resolve only the recipient's own contract");
        }

        // 8. Current chat authorization hides a revoked notice while retaining its row
        {
            let room = db
                .actor(&teacher, &format!("select public.create_dm({})", q(&peer)))
                .await?;
            db.actor(
                &teacher,
                &format!(
                    "select public.send_message({},'Fictional private message',{},null)",
                    q(&room),
                    q(&qa::util::random_uuid()),
                ),
            )
            .await?;

            let before = rpc(&db, &peer, "notification_inbox", &[]).await?;
            let notice = before["items"]
                .as_array()
                .ok_or("items must be array")?
                .iter()
                .find(|item| item["kind"] == "chat_message")
                .ok_or("missing chat_message notice")?;
            assert_eq!(notice["href"], format!("/chats?room={room}"));
            let notice_id = notice["id"].as_str().ok_or("missing notice id")?;

            db.sql(&format!(
                "update public.chat_members set removed_at=now() where room_id={} and user_id={}",
                q(&room),
                q(&peer),
            ))
            .await?;
            let after = rpc(&db, &peer, "notification_inbox", &[]).await?;
            let revoked = after["items"]
                .as_array()
                .ok_or("items must be array")?
                .iter()
                .find(|item| item["id"] == notice_id);
            assert!(revoked.is_none());
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.notifications where id={}",
                    q(notice_id)
                ))
                .await?,
                "1"
            );

            checks += 1;
            println!("PASS Current chat authorization hides a revoked notice while retaining its row");
        }

        // 9. Total unread count and stable cursors cover more than the displayed page
        {
            db.sql(&format!(
                "insert into public.notifications(user_id,kind,resource_id) select {},'activity',gen_random_uuid() from generate_series(1,45);",
                q(&admin)
            ))
            .await?;

            let first = rpc(
                &db,
                &admin,
                "notification_inbox",
                &["false", "null", "null", "20"],
            )
            .await?;
            assert_eq!(first["unread_count"], 45);
            let first_items = first["items"]
                .as_array()
                .ok_or("first.items must be array")?;
            assert_eq!(first_items.len(), 20);
            let last = first_items.last().ok_or("empty first_items")?;
            let last_created = last["created_at"]
                .as_str()
                .ok_or("missing last.created_at")?;
            let last_id = last["id"].as_str().ok_or("missing last.id")?;
            let last_created_q = q(last_created);
            let last_id_q = q(last_id);
            let second = rpc(
                &db,
                &admin,
                "notification_inbox",
                &["false", &last_created_q, &last_id_q, "20"],
            )
            .await?;
            let second_items = second["items"]
                .as_array()
                .ok_or("second.items must be array")?;

            let unique_ids: HashSet<&str> = first_items
                .iter()
                .chain(second_items.iter())
                .filter_map(|item| item["id"].as_str())
                .collect();
            assert_eq!(unique_ids.len(), 40);

            let err = db
                .actor(&admin, "select public.notification_inbox(false,null,null,1000)")
                .await
                .expect_err("expected 22023");
            assert!(err.matches("22023"), "{err}");

            checks += 1;
            println!("PASS Total unread count and stable cursors cover more than the displayed page");
        }

        // 10. Actual reminder refresh respects 24-hour/30-day horizons, released history, ownership and dedup
        {
            db.actor(
                &teacher,
                r#"select public.save_notification_preferences('{"chat":true,"forum":true,"job_updates":true,"reminders":true}',2)"#,
            )
            .await?;

            let due_session = qa::util::random_uuid();
            let released_session = qa::util::random_uuid();
            let due_contract = qa::util::random_uuid();

            seed_session(
                &db,
                &due_session,
                &teacher,
                "now()+interval '2 hours'",
                "now()+interval '3 hours'",
                false,
            )
            .await?;
            seed_session(
                &db,
                &qa::util::random_uuid(),
                &teacher,
                "now()+interval '26 hours'",
                "now()+interval '27 hours'",
                false,
            )
            .await?;
            seed_session(
                &db,
                &qa::util::random_uuid(),
                &teacher,
                "now()-interval '2 hours'",
                "now()-interval '1 hour'",
                false,
            )
            .await?;
            seed_session(
                &db,
                &released_session,
                &teacher,
                "now()+interval '4 hours'",
                "now()+interval '5 hours'",
                true,
            )
            .await?;
            seed_session(
                &db,
                &qa::util::random_uuid(),
                &peer,
                "now()+interval '2 hours'",
                "now()+interval '3 hours'",
                false,
            )
            .await?;

            db.sql(&format!(
                "insert into public.contracts(id, user_id, status, effective_from, expires_at, version, title, revoked_at)
                 values ({}, {}, 'active', now() - interval '1 day', now() + interval '29 days', 1, 'PRIVATE fictional expiring agreement', null),
                        ({}, {}, 'active', now() - interval '1 day', now() + interval '31 days', 2, 'Outside horizon', null),
                        ({}, {}, 'active', now() - interval '1 day', now() + interval '10 days', 3, 'Revoked agreement', now()),
                        ({}, {}, 'active', now() + interval '1 day', now() + interval '10 days', 4, 'Future agreement', null),
                        ({}, {}, 'active', now() - interval '1 day', now() + interval '5 days', 1, 'Peer private agreement', null)",
                q(&due_contract),
                q(&teacher),
                q(&qa::util::random_uuid()),
                q(&teacher),
                q(&qa::util::random_uuid()),
                q(&teacher),
                q(&qa::util::random_uuid()),
                q(&teacher),
                q(&qa::util::random_uuid()),
                q(&peer),
            ))
            .await?;

            assert_eq!(rpc(&db, &teacher, "refresh_my_notifications", &[]).await?, 2);
            let inbox = rpc(&db, &teacher, "notification_inbox", &[]).await?;
            let reminders: Vec<&Value> = inbox["items"]
                .as_array()
                .ok_or("items must be array")?
                .iter()
                .filter(|item| {
                    matches!(
                        item["kind"].as_str(),
                        Some("session_reminder" | "contract_expiring")
                    )
                })
                .collect();

            let mut actual_resources: Vec<String> = serde_json::from_value(
                db.sql_json(&format!(
                    "select jsonb_agg(resource_id order by resource_id) from public.notifications where user_id={} and kind in('session_reminder','contract_expiring')",
                    q(&teacher),
                ))
                .await?,
            )?;
            actual_resources.sort();
            let mut expected_resources = vec![due_session.clone(), due_contract.clone()];
            expected_resources.sort();
            assert_eq!(actual_resources, expected_resources);

            assert!(
                reminders
                    .iter()
                    .all(|item| item["href"].as_str().is_some_and(|h| !h.is_empty()))
            );
            assert_eq!(reminders.len(), 2);
            assert_eq!(rpc(&db, &teacher, "refresh_my_notifications", &[]).await?, 0);

            db.sql(&format!(
                "update private.notification_preferences set last_refresh_at=now()-interval '2 minutes' where user_id={}",
                q(&teacher)
            ))
            .await?;
            assert_eq!(rpc(&db, &teacher, "refresh_my_notifications", &[]).await?, 0);

            let foreign_notice = qa::util::random_uuid();
            let released_notice = qa::util::random_uuid();
            db.sql(&format!(
                "insert into public.notifications(id,user_id,kind,resource_id) values({},{},'contract_expiring',{}),({},{},'session_reminder',{})",
                q(&foreign_notice),
                q(&peer),
                q(&due_contract),
                q(&released_notice),
                q(&teacher),
                q(&released_session),
            ))
            .await?;

            let teacher_inbox = rpc(&db, &teacher, "notification_inbox", &[]).await?;
            let stale_link = teacher_inbox["items"]
                .as_array()
                .ok_or("items must be array")?
                .iter()
                .find(|item| item["id"] == released_notice)
                .ok_or("missing stale_link")?;
            assert_eq!(stale_link["href"], Value::Null);
            assert_eq!(stale_link["title"], "");

            let peer_inbox = rpc(&db, &peer, "notification_inbox", &[]).await?;
            let foreign_link = peer_inbox["items"]
                .as_array()
                .ok_or("items must be array")?
                .iter()
                .find(|item| item["id"] == foreign_notice)
                .ok_or("missing foreign_link")?;
            assert_eq!(foreign_link["href"], Value::Null);
            assert_eq!(foreign_link["title"], "");

            checks += 1;
            println!("PASS Actual reminder refresh respects 24-hour/30-day horizons, released history, ownership and dedup");
        }

        let matching_topic_a = qa::util::random_uuid();
        let matching_topic_b = qa::util::random_uuid();
        let matching_peer_admin = qa::util::random_uuid();
        let matching_admin = qa::util::random_uuid();
        let expiring_lecturer = qa::util::random_uuid();

        // 11. Deferred publication matches self-declared topics without requiring optional attestation
        {
            db.sql(&format!(
                "insert into public.topics(id,label_de,label_en,kind) values({},'Fictional matching A','Fictional matching A','topic'),({},'Fictional matching B','Fictional matching B','topic');insert into public.lecturer_topics(user_id,topic_id,verified,valid_until) values({},{},true,null),({},{},true,now()+interval '1 year'),({},{},true,null),({},{},false,null)",
                q(&matching_topic_a),
                q(&matching_topic_b),
                q(&teacher),
                q(&matching_topic_a),
                q(&teacher),
                q(&matching_topic_b),
                q(&peer),
                q(&matching_topic_a),
                q(&peer),
                q(&matching_topic_b),
            ))
            .await?;

            db.sql(&format!(
                "insert into auth.users(id,email) values({},'matching-peer-admin@example.invalid'),({},'matching-admin@example.invalid'),({},'matching-expiring@example.invalid');insert into public.user_roles(user_id,role) values({},'admin'),({},'admin'),({},'lecturer');insert into public.lecturer_topics(user_id,topic_id,verified,valid_until) select people.id,topic.id,true,case when people.id={}::uuid then now()+interval '1 day' else null end from (values({}::uuid),({}::uuid),({}::uuid))people(id) cross join (values({}::uuid),({}::uuid))topic(id)",
                q(&matching_peer_admin),
                q(&matching_admin),
                q(&expiring_lecturer),
                q(&matching_peer_admin),
                q(&matching_admin),
                q(&expiring_lecturer),
                q(&expiring_lecturer),
                q(&matching_peer_admin),
                q(&matching_admin),
                q(&expiring_lecturer),
                q(&matching_topic_a),
                q(&matching_topic_b),
            ))
            .await?;

            let job = qa::util::random_uuid();
            db.sql(&format!(
                "begin;insert into public.jobs(id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms,created_by) values({},'Final requirements job','Fictional matching client','online','published',100,'EUR','fixed_total',100,'Fictional matching terms',{});insert into public.job_sessions(job_id,starts_at,ends_at) values({},now()+interval '30 days',now()+interval '30 days 1 hour');insert into public.job_requirements(job_id,topic_id) values({},{}),({},{});commit",
                q(&job),
                q(&admin),
                q(&job),
                q(&job),
                q(&matching_topic_a),
                q(&job),
                q(&matching_topic_b),
            ))
            .await?;

            let actual_users: Vec<String> = serde_json::from_value(
                db.sql_json(&format!(
                    "select jsonb_agg(user_id order by user_id) from public.notifications where kind='job_matching' and resource_id={}",
                    q(&job)
                ))
                .await?,
            )?;
            let mut expected_users = vec![teacher.clone(), peer.clone(), expiring_lecturer.clone()];
            expected_users.sort();
            assert_eq!(actual_users, expected_users);

            db.sql(&format!(
                "update public.jobs set status='draft' where id={};update public.jobs set status='published' where id={}",
                q(&job),
                q(&job),
            ))
            .await?;
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.notifications where kind='job_matching' and resource_id={}",
                    q(&job)
                ))
                .await?,
                "3"
            );

            checks += 1;
            println!("PASS Deferred publication matches self-declared topics without requiring optional attestation");
        }

        // 12. Complete claims and semantic no-op updates do not repeat matching-notification fanout
        {
            // Test-only instrumentation counts real INSERT attempts BEFORE preference
            // filtering and ON CONFLICT. Counting stored rows would hide wasted scans.
            db.sql(
                "create table public.test_matching_attempts(n integer not null);insert into public.test_matching_attempts values(0);create function public.test_count_matching_attempt() returns trigger language plpgsql security definer set search_path='' as $$begin if new.kind='job_matching' then update public.test_matching_attempts set n=n+1;end if;return new;end$$;create trigger aaa_test_matching_attempt before insert on public.notifications for each row execute function public.test_count_matching_attempt()",
            )
            .await?;

            let body_res: Result<(), qa::QaError> = async {
                let offer_json = serde_json::to_string(&json!({
                    "title": "Fictional fanout instrumentation",
                    "customer_name": "Fictional fanout client",
                    "delivery_type": "online",
                    "status": "published",
                    "amount": 100,
                    "total_amount": 100,
                    "currency": "EUR",
                    "rate_unit": "fixed_total",
                    "terms": "Fictional per-position terms",
                    "topic_ids": [matching_topic_a],
                    "sessions": [{"starts_at": "2068-02-01T08:00:00Z", "ends_at": "2068-02-01T09:00:00Z"}],
                }))?;

                let job = db
                    .actor_with_aal(
                        &admin,
                        "aal1",
                        &format!(
                            "select public.create_capacity_job({}::jsonb,1,{})",
                            q(&offer_json),
                            q(&qa::util::random_uuid()),
                        ),
                    )
                    .await?;
                let attempts: i64 = db
                    .sql("select n from public.test_matching_attempts")
                    .await?
                    .parse()
                    .map_err(|e| qa::QaError::new(format!("parse attempts: {e}")))?;
                assert!(
                    attempts > 0,
                    "Initial deferred publication still fans out using final requirements"
                );

                db.sql("update public.test_matching_attempts set n=0").await?;
                db.sql(&format!(
                    "insert into public.user_roles(user_id,role) values ({},'lecturer')",
                    q(&matching_peer_admin)
                ))
                .await?;
                qa::takeover::takeover_lecturer_fixtures(&db, &[&matching_peer_admin], true)
                    .await?;
                let job_q = q(&job);
                let claim_key_q = q(&qa::util::random_uuid());
                let confirmed = rpc(
                    &db,
                    &matching_peer_admin,
                    "claim_job",
                    &[&job_q, &claim_key_q, "1"],
                )
                .await?;
                assert_eq!(confirmed["status"], "confirmed");
                assert_eq!(
                    db.sql(&format!("select status from public.jobs where id={job_q}"))
                        .await?,
                    "filled"
                );
                assert_eq!(
                    db.sql("select n from public.test_matching_attempts").await?,
                    "0",
                    "A committed claim does not retry a publication broadcast"
                );

                let open = db
                    .actor_with_aal(
                        &admin,
                        "aal1",
                        &format!(
                            "select public.create_capacity_job({}::jsonb,1,{})",
                            q(&offer_json),
                            q(&qa::util::random_uuid()),
                        ),
                    )
                    .await?;
                db.sql("update public.test_matching_attempts set n=0").await?;
                db.sql(&format!(
                    "update public.jobs set capacity=capacity,status=status where id={};update public.job_requirements set topic_id=topic_id where job_id={}",
                    q(&open),
                    q(&open),
                ))
                .await?;
                assert_eq!(
                    db.sql("select n from public.test_matching_attempts").await?,
                    "0",
                    "No-op job/requirement writes do not fan out"
                );

                db.sql(&format!(
                    "update public.jobs set claim_deadline='2068-01-31T08:00:00Z' where id={}",
                    q(&open)
                ))
                .await?;
                let attempts_after_deadline: i64 = db
                    .sql("select n from public.test_matching_attempts")
                    .await?
                    .parse()
                    .map_err(|e| qa::QaError::new(format!("parse attempts: {e}")))?;
                assert!(
                    attempts_after_deadline > 0,
                    "Meaningful deadline changes still re-evaluate matching"
                );

                db.sql("update public.test_matching_attempts set n=0").await?;
                db.sql(&format!(
                    "insert into public.job_requirements(job_id,topic_id)values({},{})",
                    q(&open),
                    q(&matching_topic_b),
                ))
                .await?;
                let attempts_after_req: i64 = db
                    .sql("select n from public.test_matching_attempts")
                    .await?
                    .parse()
                    .map_err(|e| qa::QaError::new(format!("parse attempts: {e}")))?;
                assert!(
                    attempts_after_req > 0,
                    "Meaningful qualification changes still re-evaluate matching"
                );

                Ok(())
            }
            .await;

            let cleanup_res = db
                .sql(
                    "drop trigger aaa_test_matching_attempt on public.notifications;drop function public.test_count_matching_attempt();drop table public.test_matching_attempts",
                )
                .await;
            body_res?;
            cleanup_res?;

            checks += 1;
            println!("PASS Complete claims and semantic no-op updates do not repeat matching-notification fanout");
        }

        // 13. A later failure rolls back even matching notices already fired by an immediate constraint check
        {
            let job = qa::util::random_uuid();
            let err = db
                .sql(&format!(
                    "begin;insert into public.jobs(id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms,created_by) values({},'Rollback matching job','Fictional matching client','online','published',100,'EUR','fixed_total',100,'Fictional matching terms',{});insert into public.job_sessions(job_id,starts_at,ends_at) values({},now()+interval '40 days',now()+interval '40 days 1 hour');insert into public.job_requirements(job_id,topic_id) values({},{}),({},{});set constraints all immediate;do $$begin if not exists(select 1 from public.notifications where kind='job_matching' and resource_id={} and user_id={})then raise exception 'Expected an actual in-transaction notice';end if;end$$;select 1/0;commit",
                    q(&job),
                    q(&admin),
                    q(&job),
                    q(&job),
                    q(&matching_topic_a),
                    q(&job),
                    q(&matching_topic_b),
                    q(&job),
                    q(&teacher),
                ))
                .await
                .expect_err("expected division by zero");
            assert!(err.matches("division by zero"), "{err}");

            assert_eq!(
                db.sql(&format!("select count(*) from public.jobs where id={}", q(&job)))
                    .await?,
                "0"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.notifications where resource_id={}",
                    q(&job)
                ))
                .await?,
                "0"
            );

            checks += 1;
            println!("PASS A later failure rolls back even matching notices already fired by an immediate constraint check");
        }

        // 14. Disabled optional delivery still retains a real committed claim receipt
        {
            db.actor(
                &teacher,
                r#"select public.save_notification_preferences('{"chat":false,"forum":false,"job_updates":false,"reminders":false}',3)"#,
            )
            .await?;

            let job_json = serde_json::to_string(&json!({
                "title": "Critical receipt course",
                "customer_name": "Fictional receipt client",
                "delivery_type": "online",
                "status": "published",
                "amount": 100,
                "total_amount": 100,
                "currency": "EUR",
                "rate_unit": "fixed_total",
                "terms": "Immutable receipt terms",
                "sessions": [{"starts_at": "2069-01-01T08:00:00Z", "ends_at": "2069-01-01T09:00:00Z"}],
            }))?;
            let job = db
                .actor_with_aal(
                    &admin,
                    "aal1",
                    &format!("select public.create_job({}::jsonb)", q(&job_json)),
                )
                .await?;
            qa::takeover::takeover_lecturer_fixtures(&db, &[&teacher], false).await?;
            db.sql(&format!(
                "insert into public.contracts(user_id,status,effective_from,version)
                select {},'active',now(),coalesce(max(version),0)+1
                from public.contracts where user_id={}",
                q(&teacher),
                q(&teacher),
            ))
            .await?;

            let job_q = q(&job);
            let claim_key_q = q(&qa::util::random_uuid());
            let accepted = rpc(&db, &teacher, "claim_job", &[&job_q, &claim_key_q, "1"]).await?;
            assert_eq!(accepted["status"], "confirmed");
            let claim_id = accepted["claim_id"].as_str().ok_or("missing claim_id")?;
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.notifications where user_id={} and kind='claim_confirmed' and resource_id={}",
                    q(&teacher),
                    q(claim_id),
                ))
                .await?,
                "1"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.notifications where user_id={} and kind='job_matching' and resource_id={}",
                    q(&teacher),
                    q(&job),
                ))
                .await?,
                "0"
            );
            assert_eq!(rpc(&db, &teacher, "refresh_my_notifications", &[]).await?, 0);

            checks += 1;
            println!("PASS Disabled optional delivery still retains a real committed claim receipt");
        }

        // 15. Inactive actors and anonymous calls cannot read or mutate preferences
        {
            db.sql(&format!(
                "update public.profiles set active=false where id={}",
                q(&teacher)
            ))
            .await?;
            for statement in [
                "select public.notification_preferences()",
                "select public.notification_inbox()",
                "select public.refresh_my_notifications()",
            ] {
                let err = db
                    .actor(&teacher, statement)
                    .await
                    .expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");
            }
            assert_eq!(
                db.sql(
                    "select has_function_privilege('anon','public.notification_inbox(boolean,timestamptz,uuid,integer)','execute')"
                )
                .await?,
                "f"
            );

            checks += 1;
            println!("PASS Inactive actors and anonymous calls cannot read or mutate preferences");
        }

        println!("{checks} notification PostgreSQL checks passed.");
        Ok(())
    })
    .await
    .expect("db_notifications failed");
}
