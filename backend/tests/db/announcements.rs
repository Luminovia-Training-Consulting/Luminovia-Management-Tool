//! Ported from `scripts/announcements-db-tests.mjs`.
//! Real isolated PostgreSQL checks for immutable-publication, role, ACK,
//! quiet-attention, and rollback transactions.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use crate::qa::QaError;
use crate::qa::academy::{format_utc_millis, now_ms};
use crate::qa::contracts::rpc_response;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::require_portal_test_mode;
use crate::qa::util::random_uuid;

fn make_payload(extra: Value) -> Result<Value, QaError> {
    let now = now_ms();
    let mut base = json!({
        "title_de": "Fiktive Ankündigung",
        "title_en": "Fictional announcement",
        "body_de": "Fiktiver Hinweis <script> als Text.",
        "body_en": "Fictional <script> content as text.",
        "important": true,
        "audience_roles": ["lecturer"],
        "starts_at": format_utc_millis(now - 60_000)?,
        "ends_at": format_utc_millis(now + 7 * 86_400_000)?,
        "time_zone": "Europe/Berlin",
    });
    if let (Some(base_obj), Some(extra_obj)) = (base.as_object_mut(), extra.as_object()) {
        for (k, v) in extra_obj {
            base_obj.insert(k.clone(), v.clone());
        }
    }
    Ok(base)
}

async fn operate(
    db: &TestDatabase,
    id: Option<&str>,
    action: &str,
    version: i64,
    body: Value,
    key: &str,
    who: &str,
) -> Result<Value, QaError> {
    let id_sql = id.map(q).unwrap_or_else(|| "null".to_owned());
    let raw = db
        .actor_with_aal(
            who,
            "aal1",
            &format!(
                "select public.manage_announcement({id_sql},{},{version},{},{}::jsonb)",
                q(action),
                q(key),
                q(&body.to_string()),
            ),
        )
        .await?;
    let val: Value = serde_json::from_str(&raw)?;
    rpc_response("manage_announcement", 200, &val)?;
    Ok(val)
}

async fn detail(db: &TestDatabase, admin: &str, id: &str) -> Result<Value, QaError> {
    let raw = db
        .actor_with_aal(
            admin,
            "aal1",
            &format!("select public.admin_announcement({})", q(id)),
        )
        .await?;
    let val: Value = serde_json::from_str(&raw)?;
    rpc_response("admin_announcement", 200, &val)?;
    Ok(val)
}

async fn read_announcements(
    db: &TestDatabase,
    who: &str,
    search: &str,
    unack: bool,
    cursor: Option<&Value>,
    limit: i64,
) -> Result<Value, QaError> {
    let cursor_at = cursor
        .and_then(|c| c.get("at"))
        .and_then(Value::as_str)
        .map(q)
        .unwrap_or_else(|| "null".to_owned());
    let cursor_id = cursor
        .and_then(|c| c.get("id"))
        .and_then(Value::as_str)
        .map(q)
        .unwrap_or_else(|| "null".to_owned());
    let raw = db
        .actor(
            who,
            &format!(
                "select public.announcements({},{unack},{cursor_at},{cursor_id},{limit})",
                q(search),
            ),
        )
        .await?;
    let val: Value = serde_json::from_str(&raw)?;
    rpc_response("announcements", 200, &val)?;
    Ok(val)
}

async fn notices(db: &TestDatabase, revision: &str, who: &str) -> Result<Vec<Value>, QaError> {
    let val = db
        .sql_json(&format!(
            "select coalesce(jsonb_agg(to_jsonb(n)), '[]')
                 from public.notifications n
                 where resource_id = {}
                   and user_id = {}
                   and kind = 'portal_announcement'",
            q(revision),
            q(who),
        ))
        .await?;
    val.as_array()
        .cloned()
        .ok_or_else(|| QaError::new("Expected JSON array from notices"))
}

async fn inbox(db: &TestDatabase, who: &str) -> Result<Value, QaError> {
    db.actor_json(who, "select public.notification_inbox()")
        .await
}

async fn acknowledge(db: &TestDatabase, revision: &str, who: &str) -> Result<String, QaError> {
    db.actor(
        who,
        &format!("select public.acknowledge_announcement({})", q(revision)),
    )
    .await
}

async fn wait_pg_barrier(
    db: &TestDatabase,
    name: &str,
    event: &str,
    err_msg: &str,
) -> Result<(), QaError> {
    for _ in 0..40 {
        let count = db
            .sql(&format!(
                "select count(*)
                             from pg_stat_activity
                             where application_name = {}
                               and {event}",
                q(name),
            ))
            .await?;
        if count == "1" {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    Err(QaError::new(err_msg))
}

fn assert_rejects<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching '{pattern}'"));
    assert!(
        err.matches(pattern),
        "expected error matching '{pattern}', got: {err}"
    );
}

#[tokio::test]
async fn db_announcements() {
    if !require_portal_test_mode("db_announcements") {
        return;
    }

    with_default_test_database("announcements", |db: Arc<TestDatabase>| async move {
        let mut checks = 0_usize;

        let admin = random_uuid();
        let peer_admin = random_uuid();
        let manager = random_uuid();
        let teacher = random_uuid();
        let peer = random_uuid();
        let client = random_uuid();
        let learner = random_uuid();

        let fixtures = [
            (&admin, "admin"),
            (&peer_admin, "admin"),
            (&manager, "management"),
            (&teacher, "lecturer"),
            (&peer, "lecturer"),
            (&client, "client"),
            (&learner, "participant"),
        ];

        let users_values = fixtures
            .iter()
            .enumerate()
            .map(|(i, (id, _))| format!("({},'announcement-{i}@example.invalid')", q(id)))
            .collect::<Vec<_>>()
            .join(",");
        let roles_values = fixtures
            .iter()
            .map(|(id, role)| format!("({},{})", q(id), q(role)))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "insert into auth.users(id, email)
         values {users_values};
        insert into public.user_roles(user_id, role)
        values {roles_values}",
        ))
        .await?;

        let mut announcement = Value::Null;
        let mut published: Value;

        // 1. Only current permission administrator or management may create or inspect management data
        {
            for who in [&admin, &peer_admin, &manager] {
                let extra = if who == &admin {
                    json!({})
                } else {
                    json!({ "important": false })
                };
                let created = operate(
                    &db,
                    None,
                    "save",
                    0,
                    make_payload(extra)?,
                    &random_uuid(),
                    who,
                )
                .await?;
                assert_eq!(created["version"], 1);
                if who == &admin {
                    announcement = created;
                }
            }
            for who in [&teacher, &client, &learner] {
                assert_rejects(
                    operate(
                        &db,
                        None,
                        "save",
                        0,
                        make_payload(json!({}))?,
                        &random_uuid(),
                        who,
                    )
                    .await,
                    "42501",
                );
            }
            let ann_id = announcement["id"].as_str().unwrap();
            assert_rejects(
                db.actor(
                    &teacher,
                    &format!("select public.admin_announcement({})", q(ann_id)),
                )
                .await,
                "42501",
            );
            checks += 1;
            println!("PASS Only current permission administrator or management may create or inspect management data");
        }

        // 2. Drafts stay private and revisions reject updates even before publication
        {
            let draft_id = announcement["draft"]["id"].as_str().unwrap();
            assert_eq!(
                read_announcements(&db, &teacher, "", false, None, 20).await?["items"]
                    .as_array()
                    .unwrap()
                    .len(),
                0
            );
            assert_rejects(acknowledge(&db, draft_id, &teacher).await, "42501");
            assert_rejects(
                db.actor(
                    &teacher,
                    &format!("select public.announcement({})", q(draft_id)),
                )
                .await,
                "42501",
            );
            assert_rejects(
                db.sql(&format!(
                    "update private.announcement_revisions
                     set body_de='Forbidden'
                     where id = {}",
                    q(draft_id),
                ))
                .await,
                "immutable",
            );
            assert_rejects(
                db.actor(&teacher, "select * from private.announcement_revisions")
                    .await,
                "permission denied",
            );
            checks += 1;
            println!("PASS Drafts stay private and revisions reject updates even before publication");
        }

        // 3. Publication and request retries deliver exactly once to actual current roles
        {
            let key = random_uuid();
            let ann_id = announcement["id"].as_str().unwrap();
            let ann_ver = announcement["version"].as_i64().unwrap();
            published = operate(
                &db,
                Some(ann_id),
                "publish",
                ann_ver,
                json!({}),
                &key,
                &admin,
            )
            .await?;
            assert_eq!(
                operate(
                    &db,
                    Some(ann_id),
                    "publish",
                    ann_ver,
                    json!({}),
                    &key,
                    &admin,
                )
                .await?,
                published
            );
            let read_res = read_announcements(&db, &teacher, "", false, None, 20).await?;
            let items = read_res["items"].as_array().unwrap();
            assert_eq!(items.len(), 1);
            let pub_id = published["published"]["id"].as_str().unwrap();
            assert_eq!(items[0]["id"], pub_id);
            assert_eq!(items[0]["body_de"], make_payload(json!({}))?["body_de"]);
            let exact_raw = db
                .actor(
                    &teacher,
                    &format!("select public.announcement({})", q(pub_id)),
                )
                .await?;
            let exact: Value = serde_json::from_str(&exact_raw)?;
            rpc_response("announcement", 200, &exact)?;
            assert_eq!(exact, items[0]);
            assert!(!items[0].as_object().unwrap().contains_key("draft_revision_id"));
            for who in [&teacher, &peer] {
                assert_eq!(notices(&db, pub_id, who).await?.len(), 1);
            }
            assert_eq!(
                read_announcements(&db, &client, "", false, None, 20).await?["items"]
                    .as_array()
                    .unwrap()
                    .len(),
                0
            );
            assert_eq!(notices(&db, pub_id, &client).await?.len(), 0);
            assert_rejects(
                read_announcements(&db, &learner, "", false, None, 20).await,
                "Account inactive",
            );
            assert_rejects(
                operate(
                    &db,
                    Some(ann_id),
                    "archive",
                    ann_ver,
                    json!({}),
                    &key,
                    &admin,
                )
                .await,
                "idempotency conflict",
            );
            checks += 1;
            println!("PASS Publication and request retries deliver exactly once to actual current roles");
        }

        // 4. Saving a new draft cannot mutate or expose the active published snapshot
        {
            let previous = read_announcements(&db, &teacher, "", false, None, 20).await?["items"][0]
                .clone();
            let pub_ann_id = published["id"].as_str().unwrap();
            let pub_ver = published["version"].as_i64().unwrap();
            announcement = operate(
                &db,
                Some(pub_ann_id),
                "save",
                pub_ver,
                make_payload(json!({
                    "title_de": "Vertraulicher neuer Entwurf",
                    "body_de": "Unveröffentlichtes Geheimnis",
                }))?,
                &random_uuid(),
                &admin,
            )
            .await?;
            assert_ne!(announcement["draft"]["id"], published["published"]["id"]);
            assert_eq!(
                read_announcements(&db, &teacher, "", false, None, 20).await?["items"][0],
                previous
            );
            let serialized = serde_json::to_string(
                &read_announcements(&db, &teacher, "", false, None, 20).await?,
            )?;
            assert!(!serialized.contains("Geheimnis"));
            let draft_id = announcement["draft"]["id"].as_str().unwrap();
            assert_rejects(acknowledge(&db, draft_id, &teacher).await, "42501");
            let fixture_notice = random_uuid();
            db.sql(&format!(
                "insert into public.notifications(id, user_id, kind, resource_id)
                 values ({}, {}, 'portal_announcement', {})",
                q(&fixture_notice),
                q(&teacher),
                q(draft_id),
            ))
            .await?;
            let teacher_inbox = inbox(&db, &teacher).await?;
            let target = teacher_inbox["items"]
                .as_array()
                .unwrap()
                .iter()
                .find(|item| item["id"].as_str() == Some(fixture_notice.as_str()))
                .expect("fixture notice must appear in inbox");
            assert_eq!(target["href"], Value::Null);
            assert_eq!(target["title"], "");
            db.sql(&format!(
                "delete
                 from public.notifications
                 where id = {}",
                q(&fixture_notice),
            ))
            .await?;
            checks += 1;
            println!("PASS Saving a new draft cannot mutate or expose the active published snapshot");
        }

        // 5. ACK is own, server-confirmed and idempotent; a newly published revision resurfaces
        {
            let old = published["published"]["id"].as_str().unwrap().to_owned();
            let first = acknowledge(&db, &old, &teacher).await?;
            assert_eq!(acknowledge(&db, &old, &teacher).await?, first);
            assert_eq!(
                read_announcements(&db, &teacher, "", true, None, 20).await?["items"]
                    .as_array()
                    .unwrap()
                    .len(),
                0
            );
            assert_eq!(
                read_announcements(&db, &peer, "", true, None, 20).await?["items"]
                    .as_array()
                    .unwrap()
                    .len(),
                1
            );
            let old_notices = notices(&db, &old, &teacher).await?;
            assert!(
                old_notices[0]["read_at"]
                    .as_str()
                    .is_some_and(|s| !s.is_empty())
            );
            published = operate(
                &db,
                Some(announcement["id"].as_str().unwrap()),
                "publish",
                announcement["version"].as_i64().unwrap(),
                json!({}),
                &random_uuid(),
                &admin,
            )
            .await?;
            assert_eq!(
                read_announcements(&db, &teacher, "", true, None, 20).await?["items"][0]["id"],
                published["published"]["id"]
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*)
                     from private.announcement_acknowledgements
                     where user_id = {}
                       and revision_id = {}",
                    q(&teacher),
                    q(&old),
                ))
                .await?,
                "1"
            );
            let old_id = notices(&db, &old, &teacher).await?[0]["id"]
                .as_str()
                .unwrap()
                .to_owned();
            let teacher_inbox = inbox(&db, &teacher).await?;
            let old_notice = teacher_inbox["items"]
                .as_array()
                .unwrap()
                .iter()
                .find(|item| item["id"].as_str() == Some(old_id.as_str()))
                .expect("old notice must appear in inbox");
            assert_eq!(old_notice["href"], Value::Null);
            assert_eq!(old_notice["title"], "");
            checks += 1;
            println!("PASS ACK is own, server-confirmed and idempotent; a newly published revision resurfaces");
        }

        // 6. Concurrent saves with the same revision have one committed winner and one exact stale error
        {
            let current = detail(&db, &admin, published["id"].as_str().unwrap()).await?;
            let cur_id = current["id"].as_str().unwrap();
            let cur_ver = current["version"].as_i64().unwrap();
            let body_a = make_payload(json!({ "title_de": "Fiktiver Entwurf A" }))?;
            let body_b = make_payload(json!({ "title_de": "Fiktiver Entwurf B" }))?;
            let key_a = random_uuid();
            let key_b = random_uuid();
            let (res_a, res_b) = tokio::join!(
                operate(&db, Some(cur_id), "save", cur_ver, body_a, &key_a, &admin),
                operate(&db, Some(cur_id), "save", cur_ver, body_b, &key_b, &admin),
            );
            let results = [res_a, res_b];
            assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
            let denied = results
                .iter()
                .find_map(|r| r.as_ref().err())
                .expect("expected one concurrent rejection");
            assert!(denied.matches("40001"), "expected 40001, got: {denied}");
            assert_eq!(detail(&db, &admin, cur_id).await?["version"], cur_ver + 1);
            assert_eq!(
                read_announcements(&db, &teacher, "", false, None, 20).await?["items"][0]["id"],
                published["published"]["id"]
            );
            checks += 1;
            println!("PASS Concurrent saves with the same revision have one committed winner and one exact stale error");
        }

        // 7. Archive/recover hides and restores the same publication without rebroadcasting or losing ACKs
        {
            let mut current = detail(&db, &admin, published["id"].as_str().unwrap()).await?;
            let cur_id = current["id"].as_str().unwrap().to_owned();
            let cur_ver = current["version"].as_i64().unwrap();
            let revision = current["published"]["id"].as_str().unwrap().to_owned();
            let before = notices(&db, &revision, &teacher).await?;
            let key = random_uuid();
            let archived = operate(
                &db,
                Some(&cur_id),
                "archive",
                cur_ver,
                json!({}),
                &key,
                &admin,
            )
            .await?;
            assert_eq!(
                operate(
                    &db,
                    Some(&cur_id),
                    "archive",
                    cur_ver,
                    json!({}),
                    &key,
                    &admin,
                )
                .await?,
                archived
            );
            assert_eq!(
                read_announcements(&db, &teacher, "", false, None, 20).await?["items"]
                    .as_array()
                    .unwrap()
                    .len(),
                0
            );
            assert_rejects(acknowledge(&db, &revision, &teacher).await, "42501");
            current = operate(
                &db,
                Some(&cur_id),
                "recover",
                archived["version"].as_i64().unwrap(),
                json!({}),
                &random_uuid(),
                &admin,
            )
            .await?;
            assert_eq!(current["published"]["id"], revision);
            assert_eq!(
                read_announcements(&db, &teacher, "", false, None, 20).await?["items"][0]["id"],
                revision
            );
            assert_eq!(notices(&db, &revision, &teacher).await?, before);
            checks += 1;
            println!("PASS Archive/recover hides and restores the same publication without rebroadcasting or losing ACKs");
        }

        // 8. Future publication is explicitly manual and a failed draft transaction leaves no parent or request
        {
            let future = operate(
                &db,
                None,
                "save",
                0,
                make_payload(json!({
                    "important": false,
                    "starts_at": format_utc_millis(now_ms() + 86_400_000)?,
                }))?,
                &random_uuid(),
                &admin,
            )
            .await?;
            let future_id = future["id"].as_str().unwrap();
            let future_ver = future["version"].as_i64().unwrap();
            assert_rejects(
                operate(
                    &db,
                    Some(future_id),
                    "publish",
                    future_ver,
                    json!({}),
                    &random_uuid(),
                    &admin,
                )
                .await,
                "no scheduler is active",
            );
            assert_eq!(detail(&db, &admin, future_id).await?, future);
            let before = db
                .sql("select count(*) from private.portal_announcements")
                .await?;
            let key = random_uuid();
            assert_rejects(
                operate(
                    &db,
                    None,
                    "save",
                    0,
                    make_payload(json!({ "body_de": "" }))?,
                    &key,
                    &admin,
                )
                .await,
                "check constraint",
            );
            assert_eq!(
                db.sql("select count(*) from private.portal_announcements")
                    .await?,
                before
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*)
                     from private.announcement_requests
                     where request_id = {}",
                    q(&key),
                ))
                .await?,
                "0"
            );
            assert_rejects(
                operate(
                    &db,
                    None,
                    "save",
                    0,
                    make_payload(json!({ "audience_roles": ["superuser"] }))?,
                    &random_uuid(),
                    &admin,
                )
                .await,
                "22023",
            );
            assert_rejects(
                operate(
                    &db,
                    None,
                    "save",
                    0,
                    make_payload(json!({ "time_zone": "Moon/Crater" }))?,
                    &random_uuid(),
                    &admin,
                )
                .await,
                "22023",
            );
            checks += 1;
            println!("PASS Future publication is explicitly manual and a failed draft transaction leaves no parent or request");
        }

        // 9. A failing publication side effect rolls back state, history, notifications and audit, then the same key can retry
        {
            let draft = operate(
                &db,
                None,
                "save",
                0,
                make_payload(json!({}))?,
                &random_uuid(),
                &admin,
            )
            .await?;
            let key = random_uuid();
            let draft_id = draft["id"].as_str().unwrap();
            let draft_rev_id = draft["draft"]["id"].as_str().unwrap();
            let draft_ver = draft["version"].as_i64().unwrap();
            db.sql(&format!(
                "create function private.fixture_reject_announcement() returns trigger language plpgsql as $$begin if new.kind='portal_announcement' and new.resource_id={}::uuid then raise exception 'Fictional publication failure';end if;return new;end;$$;create trigger fixture_reject_announcement before insert on public.notifications for each row execute function private.fixture_reject_announcement()",
                q(draft_rev_id),
            ))
            .await?;
            let pub_res = operate(
                &db,
                Some(draft_id),
                "publish",
                draft_ver,
                json!({}),
                &key,
                &admin,
            )
            .await;
            db.sql("drop trigger fixture_reject_announcement on public.notifications;drop function private.fixture_reject_announcement()").await?;
            assert_rejects(pub_res, "Fictional publication failure");
            assert_eq!(detail(&db, &admin, draft_id).await?, draft);
            assert_eq!(
                db.sql(&format!(
                    "select count(*)
                     from private.announcement_publications
                     where revision_id = {}",
                    q(draft_rev_id),
                ))
                .await?,
                "0"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*)
                     from public.audit_events
                     where action ='announcement.published' and resource_id={}",
                    q(draft_id),
                ))
                .await?,
                "0"
            );
            assert_eq!(notices(&db, draft_rev_id, &teacher).await?, Vec::<Value>::new());
            let retried = operate(
                &db,
                Some(draft_id),
                "publish",
                draft_ver,
                json!({}),
                &key,
                &admin,
            )
            .await?;
            assert_eq!(retried["published"]["id"], draft["draft"]["id"]);
            checks += 1;
            println!("PASS A failing publication side effect rolls back state, history, notifications and audit, then the same key can retry");
        }

        // 10. Current database role loss and suspension revoke old-token read/ACK/notification destinations
        {
            let revision = published["published"]["id"].as_str().unwrap();
            db.sql(&format!(
                "delete
                 from public.user_roles
                 where user_id = {};
                insert into public.user_roles(user_id, role)
                values ({}, 'client')",
                q(&teacher),
                q(&teacher),
            ))
            .await?;
            assert!(
                !read_announcements(&db, &teacher, "", false, None, 20).await?["items"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|item| item["id"].as_str() == Some(revision))
            );
            assert_rejects(acknowledge(&db, revision, &teacher).await, "42501");
            let notice_id = notices(&db, revision, &teacher).await?[0]["id"]
                .as_str()
                .unwrap()
                .to_owned();
            let teacher_inbox = inbox(&db, &teacher).await?;
            let target = teacher_inbox["items"]
                .as_array()
                .unwrap()
                .iter()
                .find(|item| item["id"].as_str() == Some(notice_id.as_str()))
                .expect("notice must appear in inbox");
            assert_eq!(target["href"], Value::Null);
            assert_eq!(target["title"], "");
            db.sql(&format!(
                "delete
                 from public.user_roles
                 where user_id = {};
                insert into public.user_roles(user_id, role)
                values ({}, 'lecturer');
                update public.profiles
                set active= false
                where id = {}",
                q(&teacher),
                q(&teacher),
                q(&teacher),
            ))
            .await?;
            assert_rejects(
                read_announcements(&db, &teacher, "", false, None, 20).await,
                "42501",
            );
            assert_rejects(acknowledge(&db, revision, &teacher).await, "42501");
            db.sql(&format!(
                "update public.profiles
                 set active= true
                 where id = {}",
                q(&teacher),
            ))
            .await?;
            checks += 1;
            println!("PASS Current database role loss and suspension revoke old-token read/ACK/notification destinations");
        }

        // 11. Quiet attention preserves important current publications and existing mandatory receipts without altering old category preferences
        {
            let utc_dt = jiff::tz::TimeZone::UTC.to_datetime(jiff::Timestamp::now());
            let minute = i32::from(utc_dt.hour()) * 60 + i32::from(utc_dt.minute());
            let clock = |value: i32| format!("{:02}:{:02}", value / 60, value % 60);
            let quiet = json!({
                "enabled": true,
                // Keep the excluded minute roughly twelve hours away so a slow CI run
                // cannot cross the quiet-window boundary during this assertion.
                "start_time": clock((minute + 720) % 1440),
                "end_time": clock((minute + 719) % 1440),
                "time_zone": "UTC",
            });
            db.actor(
                &client,
                &format!(
                    "select public.save_attention_preferences({}::jsonb,0)",
                    q(&quiet.to_string()),
                ),
            )
            .await?;
            db.actor(
                &client,
                "select public.save_notification_preferences('{\"chat\":false,\"forum\":false,\"job_updates\":false,\"reminders\":false}',1)",
            )
            .await?;
            let mut draft = operate(
                &db,
                None,
                "save",
                0,
                make_payload(json!({ "audience_roles": ["client"] }))?,
                &random_uuid(),
                &admin,
            )
            .await?;
            draft = operate(
                &db,
                Some(draft["id"].as_str().unwrap()),
                "publish",
                draft["version"].as_i64().unwrap(),
                json!({}),
                &random_uuid(),
                &admin,
            )
            .await?;
            let mut page = inbox(&db, &client).await?;
            assert_eq!(page["quiet_active"], true);
            assert_eq!(page["attention_count"], 1);
            assert_eq!(page["unread_count"], 1);
            acknowledge(&db, draft["published"]["id"].as_str().unwrap(), &client).await?;
            page = inbox(&db, &client).await?;
            assert_eq!(page["attention_count"], 0);
            assert_eq!(page["items"].as_array().unwrap().len(), 1);
            db.sql(&format!(
                "insert into public.notifications(user_id, kind, resource_id)
                 values ({}, 'contract_available', {})",
                q(&client),
                q(&random_uuid()),
            ))
            .await?;
            page = inbox(&db, &client).await?;
            assert_eq!(page["attention_count"], 1);
            operate(
                &db,
                Some(draft["id"].as_str().unwrap()),
                "archive",
                draft["version"].as_i64().unwrap(),
                json!({}),
                &random_uuid(),
                &admin,
            )
            .await?;
            page = inbox(&db, &client).await?;
            assert_eq!(page["attention_count"], 1);
            assert_eq!(
                db.actor_json(&client, "select public.notification_preferences()")
                    .await?["chat"],
                false
            );
            checks += 1;
            println!("PASS Quiet attention preserves important current publications and existing mandatory receipts without altering old category preferences");
        }

        // 12. Admin and ordinary pages use bounded stable tuple cursors and literal search
        {
            for i in 0..5 {
                let draft = operate(
                    &db,
                    None,
                    "save",
                    0,
                    make_payload(json!({
                        "title_de": format!("Fictional page {i}"),
                        "title_en": format!("Fictional page {i}"),
                        "important": false,
                    }))?,
                    &random_uuid(),
                    &admin,
                )
                .await?;
                operate(
                    &db,
                    Some(draft["id"].as_str().unwrap()),
                    "publish",
                    draft["version"].as_i64().unwrap(),
                    json!({}),
                    &random_uuid(),
                    &admin,
                )
                .await?;
            }
            let mut cursor: Option<Value> = None;
            let mut found = Vec::new();
            loop {
                let page = read_announcements(
                    &db,
                    &teacher,
                    "Fictional page",
                    false,
                    cursor.as_ref(),
                    2,
                )
                .await?;
                let items = page["items"].as_array().unwrap();
                assert!(items.len() <= 2);
                for item in items {
                    found.push(item["id"].as_str().unwrap().to_owned());
                }
                let next = &page["next_cursor"];
                if next.is_null() {
                    break;
                }
                cursor = Some(next.clone());
            }
            assert_eq!(found.len(), 5);
            let unique: HashSet<&str> = found.iter().map(String::as_str).collect();
            assert_eq!(unique.len(), 5);
            assert_eq!(
                read_announcements(&db, &teacher, "%", false, None, 20).await?["items"]
                    .as_array()
                    .unwrap()
                    .len(),
                0
            );
            let admin_raw = db
                .actor_with_aal(
                    &admin,
                    "aal1",
                    "select public.admin_announcements('Fictional page','published',null,null,2)",
                )
                .await?;
            let admin_page: Value = serde_json::from_str(&admin_raw)?;
            rpc_response("admin_announcements", 200, &admin_page)?;
            let admin_items = admin_page["items"].as_array().unwrap();
            assert_eq!(admin_items.len(), 2);
            assert_eq!(admin_page["has_more"], true);
            assert!(!admin_page["next_cursor"].is_null());
            assert!(
                admin_items
                    .iter()
                    .all(|item| !item.as_object().unwrap().contains_key("body_de"))
            );
            assert_rejects(
                db.actor_with_aal(
                    &admin,
                    "aal1",
                    "select public.admin_announcements('','',null,null,51)",
                )
                .await,
                "22023",
            );
            checks += 1;
            println!("PASS Admin and ordinary pages use bounded stable tuple cursors and literal search");
        }

        // 13. Actual display expiry hides publication and redacts its notice without deleting retained history
        {
            let now = now_ms();
            let mut draft = operate(
                &db,
                None,
                "save",
                0,
                make_payload(json!({
                    "starts_at": format_utc_millis(now - 2_000)?,
                    "ends_at": format_utc_millis(now + 1_500)?,
                }))?,
                &random_uuid(),
                &admin,
            )
            .await?;
            draft = operate(
                &db,
                Some(draft["id"].as_str().unwrap()),
                "publish",
                draft["version"].as_i64().unwrap(),
                json!({}),
                &random_uuid(),
                &admin,
            )
            .await?;
            let draft_pub_id = draft["published"]["id"].as_str().unwrap();
            assert!(
                read_announcements(&db, &teacher, "", false, None, 20).await?["items"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|item| item["id"].as_str() == Some(draft_pub_id))
            );
            db.sql("select pg_sleep(2)").await?;
            assert!(
                !read_announcements(&db, &teacher, "", false, None, 20).await?["items"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|item| item["id"].as_str() == Some(draft_pub_id))
            );
            assert_rejects(acknowledge(&db, draft_pub_id, &teacher).await, "42501");
            let notice_id = notices(&db, draft_pub_id, &teacher).await?[0]["id"]
                .as_str()
                .unwrap()
                .to_owned();
            let teacher_inbox = inbox(&db, &teacher).await?;
            let notice = teacher_inbox["items"]
                .as_array()
                .unwrap()
                .iter()
                .find(|item| item["id"].as_str() == Some(notice_id.as_str()))
                .expect("notice must appear in inbox");
            assert_eq!(notice["href"], Value::Null);
            assert_eq!(notice["title"], "");
            assert_eq!(
                db.sql(&format!(
                    "select count(*)
                     from private.announcement_publications
                     where revision_id = {}",
                    q(draft_pub_id),
                ))
                .await?,
                "1"
            );
            checks += 1;
            println!("PASS Actual display expiry hides publication and redacts its notice without deleting retained history");
        }

        // 14. A management write blocked behind a committed role withdrawal rechecks current permission before any resource mutation
        {
            let tag = format!("ann_revoke_{}", random_uuid().replace('-', ""));
            let write_tag = format!("ann_write_{}", random_uuid().replace('-', ""));
            let before = db
                .sql("select count(*) from private.portal_announcements")
                .await?;
            let key = random_uuid();
            let revoke_sql = format!(
                "set application_name={};begin;select 1 from public.profiles where id={} for update;delete from public.user_roles where user_id={};insert into public.user_roles(user_id,role) values({},'lecturer');select pg_sleep(3);commit;",
                q(&tag),
                q(&manager),
                q(&manager),
                q(&manager),
            );
            let revoked_task = tokio::spawn({
                let db = Arc::clone(&db);
                async move { db.sql(&revoke_sql).await }
            });

            let mut writer_task: Option<tokio::task::JoinHandle<Result<String, QaError>>> = None;
            let body_json = make_payload(json!({}))?.to_string();
            let step_result: Result<(), QaError> = async {
                wait_pg_barrier(
                    &db,
                    &tag,
                    "wait_event='PgSleep'",
                    "Expected actual PostgreSQL barrier was not observed",
                )
                .await?;
                let write_sql = format!(
                    "set local application_name={};select public.manage_announcement(null,'save',0,{},{}::jsonb)",
                    q(&write_tag),
                    q(&key),
                    q(&body_json),
                );
                writer_task = Some(tokio::spawn({
                    let db = Arc::clone(&db);
                    let manager = manager.clone();
                    async move { db.actor_with_aal(&manager, "aal1", &write_sql).await }
                }));
                wait_pg_barrier(
                    &db,
                    &write_tag,
                    "wait_event_type='Lock'",
                    "Expected actual PostgreSQL barrier was not observed",
                )
                .await?;
                Ok(())
            }
            .await;

            let revoked_res = revoked_task
                .await
                .map_err(|e| QaError::new(format!("revoked task panicked: {e}")))?;
            let writer_res = match writer_task {
                Some(task) => Some(
                    task.await
                        .map_err(|e| QaError::new(format!("writer task panicked: {e}")))?,
                ),
                None => None,
            };
            step_result?;
            assert!(revoked_res.is_ok(), "revoked task failed: {revoked_res:?}");
            assert_rejects(writer_res.expect("writer task ran"), "42501");

            assert_eq!(
                db.sql("select count(*) from private.portal_announcements")
                    .await?,
                before
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*)
                     from private.announcement_requests
                     where request_id = {}",
                    q(&key),
                ))
                .await?,
                "0"
            );
            db.sql(&format!(
                "delete
                 from public.user_roles
                 where user_id = {};
                insert into public.user_roles(user_id, role)
                values ({}, 'management')",
                q(&manager),
                q(&manager),
            ))
            .await?;
            checks += 1;
            println!("PASS A management write blocked behind a committed role withdrawal rechecks current permission before any resource mutation");
        }

        // 15. An ACK blocked behind audience-role withdrawal cannot acknowledge or mark a private publication read afterward
        {
            let tag = format!("ann_ack_revoke_{}", random_uuid().replace('-', ""));
            let write_tag = format!("ann_ack_{}", random_uuid().replace('-', ""));
            let revision = published["published"]["id"].as_str().unwrap().to_owned();
            let before = notices(&db, &revision, &teacher).await?;
            let revoke_sql = format!(
                "set application_name={};begin;select 1 from public.profiles where id={} for update;delete from public.user_roles where user_id={};insert into public.user_roles(user_id,role) values({},'client');select pg_sleep(3);commit;",
                q(&tag),
                q(&teacher),
                q(&teacher),
                q(&teacher),
            );
            let revoked_task = tokio::spawn({
                let db = Arc::clone(&db);
                async move { db.sql(&revoke_sql).await }
            });

            let mut writer_task: Option<tokio::task::JoinHandle<Result<String, QaError>>> = None;
            let step_result: Result<(), QaError> = async {
                wait_pg_barrier(
                    &db,
                    &tag,
                    "wait_event='PgSleep'",
                    "Expected actual ACK barrier was not observed",
                )
                .await?;
                let write_sql = format!(
                    "set local application_name={};select public.acknowledge_announcement({})",
                    q(&write_tag),
                    q(&revision),
                );
                writer_task = Some(tokio::spawn({
                    let db = Arc::clone(&db);
                    let teacher = teacher.clone();
                    async move { db.actor(&teacher, &write_sql).await }
                }));
                wait_pg_barrier(
                    &db,
                    &write_tag,
                    "wait_event_type='Lock'",
                    "Expected actual ACK barrier was not observed",
                )
                .await?;
                Ok(())
            }
            .await;

            let revoked_res = revoked_task
                .await
                .map_err(|e| QaError::new(format!("revoked task panicked: {e}")))?;
            let writer_res = match writer_task {
                Some(task) => Some(
                    task.await
                        .map_err(|e| QaError::new(format!("writer task panicked: {e}")))?,
                ),
                None => None,
            };
            step_result?;
            assert!(revoked_res.is_ok(), "revoked task failed: {revoked_res:?}");
            assert_rejects(writer_res.expect("writer task ran"), "42501");

            assert_eq!(notices(&db, &revision, &teacher).await?, before);
            assert_eq!(
                db.sql(&format!(
                    "select count(*)
                     from private.announcement_acknowledgements
                     where user_id = {}
                       and revision_id = {}",
                    q(&teacher),
                    q(&revision),
                ))
                .await?,
                "0"
            );
            db.sql(&format!(
                "delete
                 from public.user_roles
                 where user_id = {};
                insert into public.user_roles(user_id, role)
                values ({}, 'lecturer')",
                q(&teacher),
                q(&teacher),
            ))
            .await?;
            checks += 1;
            println!("PASS An ACK blocked behind audience-role withdrawal cannot acknowledge or mark a private publication read afterward");
        }

        // 16. Anonymous execution, mutable private tables and internal helper invocation remain denied
        {
            for signature in [
                "private.immutable_announcement_snapshot()",
                "private.can_read_announcement_revision(uuid)",
                "private.announcement_admin_record(uuid)",
            ] {
                assert_eq!(
                    db.sql(&format!(
                        "select has_function_privilege('authenticated',{},'EXECUTE')",
                        q(signature),
                    ))
                    .await?,
                    "f"
                );
            }
            assert_eq!(
                db.sql(
                    "select has_function_privilege('anon','public.announcements(text,boolean,timestamptz,uuid,integer)','EXECUTE')",
                )
                .await?,
                "f"
            );
            assert_rejects(
                db.actor(&teacher, "select * from private.portal_announcements")
                    .await,
                "permission denied",
            );
            let actions = db
                .actor_with_aal(&admin, "aal1", "select public.admin_audit_events()")
                .await?;
            let actions_json: Value = serde_json::from_str(&actions)?;
            assert!(
                actions_json["actions"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|a| a.as_str() == Some("announcement.published"))
            );
            assert!(
                actions_json["items"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|item| {
                        item["action"]
                            .as_str()
                            .is_some_and(|a| a.starts_with("announcement."))
                    })
                    .all(|item| !item.as_object().unwrap().contains_key("details"))
            );
            checks += 1;
            println!("PASS Anonymous execution, mutable private tables and internal helper invocation remain denied");
        }

        println!("{checks} announcement PostgreSQL groups passed.");
        Ok(())
    })
    .await
    .expect("db_announcements failed");
}
