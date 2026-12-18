//! Ported from `scripts/calendar-global-db-tests.mjs`.
//! Real PostgreSQL global publication/CAS/paging/current-role transactions.

use crate::qa::{
    self, QaError,
    contracts::assert_lms_response,
    db::{TestDatabase, q, with_default_test_database},
    util::random_uuid,
};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

fn merge_patch(base: &Value, patch: Value) -> Value {
    let mut map = base.as_object().expect("base object").clone();
    if let Value::Object(p) = patch {
        for (k, v) in p {
            map.insert(k, v);
        }
    }
    Value::Object(map)
}

#[allow(clippy::too_many_arguments)]
async fn mutate_event(
    db: &TestDatabase,
    id: Option<&str>,
    action: &str,
    version: i64,
    payload: &Value,
    key: &str,
    who: &str,
    aal: &str,
) -> Result<Value, QaError> {
    let id_sql = match id {
        Some(v) => q(v),
        None => "null".to_owned(),
    };
    let raw = db
        .actor_with_aal(
            who,
            aal,
            &format!(
                "select public.manage_global_event({id_sql},{},{version},{},{}::jsonb)",
                q(action),
                q(key),
                q(&payload.to_string()),
            ),
        )
        .await?;
    let receipt: Value = serde_json::from_str(&raw)?;
    assert_lms_response("manage_global_event", &receipt)?;
    Ok(receipt)
}

async fn list_events(
    db: &TestDatabase,
    who: &str,
    manage: bool,
    from: &str,
    to: &str,
    extra: &str,
) -> Result<Value, QaError> {
    let raw = db
        .actor_with_aal(
            who,
            "aal1",
            &format!(
                "select public.global_calendar_events({},{},{manage}{extra})",
                q(from),
                q(to),
            ),
        )
        .await?;
    let page: Value = serde_json::from_str(&raw)?;
    assert_lms_response("global_calendar_events", &page)?;
    Ok(page)
}

async fn wait_for_sql_condition(db: &TestDatabase, condition: &str) -> Result<(), QaError> {
    for _ in 0..600 {
        if db.sql(condition).await? == "t" {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    Err(QaError::new("Controlled barrier not reached"))
}

#[tokio::test]
async fn db_calendar_global() {
    if !qa::require_portal_test_mode("db_calendar_global") {
        return;
    }

    with_default_test_database("calendar_global", |db: Arc<TestDatabase>| async move {
        let admin = random_uuid();
        let manager = random_uuid();
        let teacher = random_uuid();
        let peer = random_uuid();
        let learner = random_uuid();
        let client = random_uuid();

        let users_values = [&admin, &manager, &teacher, &peer, &learner, &client]
            .into_iter()
            .enumerate()
            .map(|(i, id)| format!("({},'global-{i}@example.invalid')", q(id)))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "insert into auth.users(id, email)
         values {users_values};
        insert into public.user_roles(user_id, role)
        values ('{admin}', 'admin'),
               ('{manager}', 'management'),
               ('{teacher}', 'lecturer'),
               ('{peer}', 'lecturer'),
               ('{learner}', 'participant'),
               ('{client}', 'client')"
        ))
        .await?;

        let body = json!({
            "title": "Fictional publication %_",
            "description": "Fictional <script> plain description",
            "link_url": "https://example.invalid/course?q=1#part",
            "starts_at": "2060-03-28T00:30:00Z",
            "ends_at": "2060-03-28T02:30:00Z",
            "time_zone": "Europe/Berlin",
        });

        let mut groups = 0_usize;
        let default_from = "2060-03-01T00:00Z";
        let default_to = "2060-04-10T00:00Z";

        // Group 1
        let mut event: Value;
        {
            for who in [&teacher, &peer, &learner, &client] {
                let err = mutate_event(
                    &db,
                    None,
                    "save",
                    0,
                    &body,
                    &random_uuid(),
                    who,
                    "aal1",
                )
                .await
                .expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");
            }
            event = mutate_event(
                &db,
                None,
                "save",
                0,
                &body,
                &random_uuid(),
                &admin,
                "aal1",
            )
            .await?;
            for who in [&teacher, &client] {
                let page = list_events(&db, who, false, default_from, default_to, "").await?;
                assert_eq!(page["items"].as_array().expect("items").len(), 0);
            }
            let err = list_events(&db, &learner, false, default_from, default_to, "")
                .await
                .expect_err("expected Calendar access denied");
            assert!(err.matches("Calendar access denied"), "{err}");

            let admin_page =
                list_events(&db, &admin, true, default_from, default_to, "").await?;
            assert_eq!(admin_page["items"][0]["id"], event["id"]);

            let event_id = event["id"].as_str().expect("event id");
            assert_eq!(
                db.actor(
                    &teacher,
                    &format!(
                        "select count(*)
                     from public.global_events
                     where id = '{event_id}'"
                    ),
                )
                .await?,
                "0"
            );

            let err = list_events(&db, &teacher, true, default_from, default_to, "")
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            groups += 1;
            println!(
                "PASS Current courses.manage permission authorizes password-only admins; active ordinary accounts receive only explicit publications"
            );
        }

        // Group 2
        {
            let key = random_uuid();
            let draft_payload = merge_patch(&body, json!({ "title": "Fictional idempotent draft" }));
            let saved = mutate_event(&db, None, "save", 0, &draft_payload, &key, &admin, "aal1").await?;
            assert_eq!(
                mutate_event(&db, None, "save", 0, &draft_payload, &key, &admin, "aal1").await?,
                saved
            );
            let changed_payload = merge_patch(&body, json!({ "title": "Changed" }));
            let err = mutate_event(&db, None, "save", 0, &changed_payload, &key, &admin, "aal1")
                .await
                .expect_err("expected 22023");
            assert!(err.matches("22023"), "{err}");

            let saved_id = saved["id"].as_str().expect("saved id");
            assert_eq!(
                db.sql(&format!(
                    "select count(*)
                     from public.audit_events
                     where resource_id = '{saved_id}'"
                ))
                .await?,
                "1"
            );

            let event_id = event["id"].as_str().expect("event id").to_owned();
            let event_ver = event["version"].as_i64().expect("event version");
            event = mutate_event(
                &db,
                Some(&event_id),
                "publish",
                event_ver,
                &json!({}),
                &random_uuid(),
                &admin,
                "aal1",
            )
            .await?;
            let list_page =
                list_events(&db, &teacher, false, default_from, default_to, "").await?;
            assert_eq!(list_page["items"][0]["description"], body["description"]);

            let err = mutate_event(
                &db,
                Some(&event_id),
                "archive",
                1,
                &json!({}),
                &random_uuid(),
                &admin,
                "aal1",
            )
            .await
            .expect_err("expected 40001");
            assert!(err.matches("40001"), "{err}");

            let list_page =
                list_events(&db, &teacher, false, default_from, default_to, "").await?;
            assert_eq!(list_page["items"][0]["id"], event["id"]);

            groups += 1;
            println!(
                "PASS Idempotency binds content, preserves one audit and exact CAS blocks stale operations"
            );
        }

        // Group 3
        {
            let event_id = event["id"].as_str().expect("event id").to_owned();
            let replaced = merge_patch(
                &body,
                json!({ "description": "Fictional unpublished replacement" }),
            );
            event = mutate_event(
                &db,
                Some(&event_id),
                "save",
                event["version"].as_i64().expect("version"),
                &replaced,
                &random_uuid(),
                &admin,
                "aal1",
            )
            .await?;
            assert_eq!(event["published"], false);
            assert_eq!(
                list_events(&db, &teacher, false, default_from, default_to, "").await?["items"]
                    .as_array()
                    .expect("items")
                    .len(),
                0
            );

            event = mutate_event(
                &db,
                Some(&event_id),
                "publish",
                event["version"].as_i64().expect("version"),
                &json!({}),
                &random_uuid(),
                &admin,
                "aal1",
            )
            .await?;
            assert_eq!(
                list_events(&db, &teacher, false, default_from, default_to, "").await?["items"][0]
                    ["description"],
                "Fictional unpublished replacement"
            );

            event = mutate_event(
                &db,
                Some(&event_id),
                "unpublish",
                event["version"].as_i64().expect("version"),
                &json!({}),
                &random_uuid(),
                &admin,
                "aal1",
            )
            .await?;
            assert_eq!(
                list_events(&db, &teacher, false, default_from, default_to, "").await?["items"]
                    .as_array()
                    .expect("items")
                    .len(),
                0
            );

            event = mutate_event(
                &db,
                Some(&event_id),
                "archive",
                event["version"].as_i64().expect("version"),
                &json!({}),
                &random_uuid(),
                &admin,
                "aal1",
            )
            .await?;
            let err = mutate_event(
                &db,
                Some(&event_id),
                "publish",
                event["version"].as_i64().expect("version"),
                &json!({}),
                &random_uuid(),
                &admin,
                "aal1",
            )
            .await
            .expect_err("expected 22023");
            assert!(err.matches("22023"), "{err}");

            event = mutate_event(
                &db,
                Some(&event_id),
                "recover",
                event["version"].as_i64().expect("version"),
                &json!({}),
                &random_uuid(),
                &admin,
                "aal1",
            )
            .await?;
            assert_eq!(event["archived_at"], Value::Null);
            assert_eq!(event["published"], false);

            groups += 1;
            println!(
                "PASS Edit withdraws publication; archives retain identity and recover only as draft"
            );
        }

        // Group 4
        {
            let event_id = event["id"].as_str().expect("event id").to_owned();
            let event_ver = event["version"].as_i64().expect("version");
            let patches = [
                json!({ "title": "" }),
                json!({ "time_zone": "Fake/Zone" }),
                json!({ "starts_at": "infinity" }),
                json!({ "ends_at": body["starts_at"] }),
                json!({ "starts_at": "2060-03-28T00:30:00" }),
                json!({ "user_id": peer }),
                json!({ "link_url": "javascript:alert(1)" }),
                json!({ "link_url": "http://example.invalid" }),
                json!({ "link_url": "https://name:secret@example.invalid" }),
                json!({ "link_url": "https://example.invalid\\@evil.invalid" }),
                json!({ "link_url": "https://example.invalid:99999/" }),
                json!({ "link_url": "https://999.999.999.999/" }),
                json!({ "link_url": "https://example..invalid/" }),
                json!({ "link_url": "https://example.invalid/\nsecret" }),
            ];
            for patch in patches {
                let merged = merge_patch(&body, patch);
                let err = mutate_event(
                    &db,
                    Some(&event_id),
                    "save",
                    event_ver,
                    &merged,
                    &random_uuid(),
                    &admin,
                    "aal1",
                )
                .await
                .expect_err("expected 22023");
                assert!(err.matches("22023"), "{err}");
            }

            let admin_list = list_events(&db, &admin, true, default_from, default_to, "").await?;
            let found = admin_list["items"]
                .as_array()
                .expect("items")
                .iter()
                .find(|x| x["id"] == event["id"])
                .expect("event in admin list");
            assert_eq!(found["version"], event["version"]);
            assert_eq!(
                db.sql(
                    "select bool_and(details = '{}'::jsonb)
                     from public.audit_events
                     where action like 'calendar.global_%'"
                )
                .await?,
                "t"
            );

            groups += 1;
            println!(
                "PASS Closed payloads, finite intervals, explicit offsets, IANA zones and HTTPS links reject invalid writes atomically"
            );
        }

        // Group 5
        {
            db.sql(
                "insert into public.global_events(id, title, starts_at, ends_at, published, updated_at)
                 select('c8000000-0000-4000-8000-' || lpad(n::text, 12, '0'))::uuid,'Fictional page %_ ' || n, '2060-03-28T08:00Z', '2060-03-28T09:00Z', true, '2040-01-01T00:00Z'
                 from generate_series(1, 1005) n",
            )
            .await?;
            let mut seen: Vec<String> = Vec::new();
            let mut cursor: Option<(String, String)> = None;
            loop {
                let extra = match &cursor {
                    Some((at, id)) => format!(", 'page %_',{},{},100", q(at), q(id)),
                    None => ", 'page %_',null,null,100".to_owned(),
                };
                let page =
                    list_events(&db, &teacher, false, default_from, default_to, &extra).await?;
                let items = page["items"].as_array().expect("items");
                assert!(items.len() <= 100);
                for item in items {
                    seen.push(item["id"].as_str().expect("item id").to_owned());
                }
                let next = &page["next_cursor"];
                assert_eq!(page["has_more"].as_bool(), Some(!next.is_null()));
                if next.is_null() {
                    break;
                }
                cursor = Some((
                    next["at"].as_str().expect("cursor at").to_owned(),
                    next["id"].as_str().expect("cursor id").to_owned(),
                ));
            }
            assert_eq!(seen.len(), 1005);
            let unique: HashSet<&String> = seen.iter().collect();
            assert_eq!(unique.len(), 1005);
            let mut sorted_desc = seen.clone();
            sorted_desc.sort();
            sorted_desc.reverse();
            assert_eq!(seen, sorted_desc);

            assert_eq!(
                list_events(
                    &db,
                    &teacher,
                    false,
                    default_from,
                    default_to,
                    ", 'page %X_'"
                )
                .await?["items"]
                    .as_array()
                    .expect("items")
                    .len(),
                0
            );

            let bad_uuid = random_uuid();
            let bad_cases = [
                ("infinity", "2060-04-01T00:00Z", String::new()),
                ("2060-01-01", "2061-01-01", String::new()),
                ("2060-04-01", "2060-03-01", String::new()),
                ("2060-03-01", "2060-04-01", ", '',null,null,101".to_owned()),
                (
                    "2060-03-01",
                    "2060-04-01",
                    format!(", '',null,'{bad_uuid}',50"),
                ),
            ];
            for (from, to, extra) in bad_cases {
                let err = list_events(&db, &teacher, false, from, to, &extra)
                    .await
                    .expect_err("expected 22023");
                assert!(err.matches("22023"), "{err}");
            }

            assert_eq!(
                list_events(
                    &db,
                    &teacher,
                    false,
                    "2060-03-28T09:00Z",
                    "2060-03-28T10:00Z",
                    "",
                )
                .await?["items"]
                    .as_array()
                    .expect("items")
                    .len(),
                0,
                "End is exclusive"
            );

            groups += 1;
            println!(
                "PASS More than1000 same-timestamp events page completely, literally and with bounded validated ranges"
            );
        }

        // Group 6
        {
            let event_id = event["id"].as_str().expect("event id");
            let event_ver = event["version"].as_i64().expect("version");
            let payload_a = merge_patch(&body, json!({ "title": "Manager A" }));
            let payload_b = merge_patch(&body, json!({ "title": "Manager B" }));
            let key_a = random_uuid();
            let key_b = random_uuid();
            let (ra, rb) = tokio::join!(
                mutate_event(
                    &db,
                    Some(event_id),
                    "save",
                    event_ver,
                    &payload_a,
                    &key_a,
                    &admin,
                    "aal1",
                ),
                mutate_event(
                    &db,
                    Some(event_id),
                    "save",
                    event_ver,
                    &payload_b,
                    &key_b,
                    &manager,
                    "aal1",
                ),
            );
            let (ok_count, err) = match (ra, rb) {
                (Ok(_), Err(e)) | (Err(e), Ok(_)) => (1_usize, e),
                (Ok(_), Ok(_)) => panic!("expected exactly one CAS success"),
                (Err(e1), Err(e2)) => panic!("expected one success, got errors: {e1} and {e2}"),
            };
            assert_eq!(ok_count, 1);
            assert!(err.matches("40001"), "{err}");

            groups += 1;
            println!(
                "PASS Competing managers commit exactly one CAS update without overwriting accepted version"
            );
        }

        // Group 7
        {
            let label = "global_event_role_revocation";
            let revoke_handle = {
                let db = Arc::clone(&db);
                let admin = admin.clone();
                let manager = manager.clone();
                tokio::spawn(async move {
                    db.actor_with_aal(
                        &admin,
                        "aal1",
                        &format!(
                            "select set_config('application_name','{label}',true);select public.set_account_roles('{manager}',array['guest']);select pg_sleep(15)"
                        ),
                    )
                    .await
                })
            };

            wait_for_sql_condition(
                &db,
                &format!(
                    "select exists(select 1 from pg_stat_activity where datname = current_database() and application_name = '{label}' and wait_event = 'PgSleep')"
                ),
            )
            .await?;

            let save_handle = {
                let db = Arc::clone(&db);
                let manager = manager.clone();
                let forbidden_payload =
                    merge_patch(&body, json!({ "title": "Forbidden after revocation" }));
                tokio::spawn(async move {
                    db.actor_with_aal(
                        &manager,
                        "aal1",
                        &format!(
                            "select set_config('application_name','{label}_waiting',true);select public.manage_global_event(null,'save',0,'{}',{})",
                            random_uuid(),
                            q(&forbidden_payload.to_string()),
                        ),
                    )
                    .await
                })
            };

            wait_for_sql_condition(
                &db,
                &format!(
                    "select exists(select 1 from pg_stat_activity where datname = current_database() and application_name = '{label}_waiting' and wait_event_type = 'Lock')"
                ),
            )
            .await?;

            revoke_handle
                .await
                .map_err(|e| QaError::new(e.to_string()))??;
            let save_err = save_handle
                .await
                .map_err(|e| QaError::new(e.to_string()))?
                .expect_err("expected 42501 after role withdrawal");
            assert!(save_err.matches("42501"), "{save_err}");

            assert_eq!(
                db.sql(
                    "select count(*)from public.global_events where title='Forbidden after revocation'",
                )
                .await?,
                "0"
            );

            groups += 1;
            println!(
                "PASS Role withdrawal wins before a waiting write; fresh authorization follows profile lock"
            );
        }

        // Group 8
        {
            let actions = [
                "calendar.global_save",
                "calendar.global_publish",
                "calendar.global_unpublish",
                "calendar.global_archive",
                "calendar.global_recover",
            ];
            for action in actions {
                let raw = db
                    .actor_with_aal(
                        &admin,
                        "aal1",
                        &format!("select public.admin_audit_events(p_action=>{})", q(action)),
                    )
                    .await?;
                let result: Value = serde_json::from_str(&raw)?;
                let items = result["items"].as_array().expect("audit items");
                assert!(!items.is_empty());
                for item in items {
                    let obj = item.as_object().expect("audit item object");
                    assert_eq!(obj.get("action").and_then(Value::as_str), Some(action));
                    assert!(!obj.contains_key("details"));
                    assert!(!obj.contains_key("description"));
                    assert!(!obj.contains_key("link_url"));
                }
                let action_list: Vec<&str> = result["actions"]
                    .as_array()
                    .expect("actions array")
                    .iter()
                    .filter_map(Value::as_str)
                    .collect();
                for prior in [
                    "announcement.draft_saved",
                    "announcement.published",
                    "announcement.archived",
                    "announcement.recovered",
                    "qualification.attested",
                    "taxonomy.created",
                ] {
                    assert!(
                        action_list.contains(&prior),
                        "expected prior action {prior} in {action_list:?}"
                    );
                }
            }
            assert_eq!(
                db.sql(
                    "select has_function_privilege('authenticated','private.admin_audit_actions()','execute')"
                )
                .await?,
                "f"
            );

            groups += 1;
            println!(
                "PASS Audit projection preserves prior actions and exposes only five safe calendar action metadata families"
            );
        }

        // Group 9
        {
            db.actor(
                &teacher,
                "insert into public.personal_events(user_id,title,starts_at,ends_at)values(auth.uid(),'PRIVATE calendar marker','2060-03-28T08:00Z','2060-03-28T09:00Z')",
            )
            .await?;
            assert_eq!(
                db.actor_with_aal(
                    &admin,
                    "aal1",
                    &format!(
                        "select count(*)
                     from public.personal_events
                     where user_id = '{teacher}'"
                    ),
                )
                .await?,
                "0"
            );
            let admin_items = list_events(&db, &admin, true, default_from, default_to, "").await?;
            assert!(
                !admin_items["items"]
                    .as_array()
                    .expect("items")
                    .iter()
                    .any(|x| x["title"].as_str().is_some_and(|t| t.contains("PRIVATE")))
            );

            db.sql(&format!(
                "update public.profiles
                       set active= false
                       where id = '{peer}'"
            ))
            .await?;
            let err = list_events(&db, &peer, false, default_from, default_to, "")
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            assert_eq!(
                db.sql(
                    "select has_function_privilege('authenticated','private.valid_global_event_link(text)','execute')"
                )
                .await?,
                "f"
            );
            assert_eq!(
                db.sql(
                    "select has_function_privilege('anon','public.manage_global_event(uuid,text,int,uuid,jsonb)','execute')"
                )
                .await?,
                "f"
            );
            let err = db
                .actor(&teacher, "select *from private.global_event_requests")
                .await
                .expect_err("expected permission denied");
            assert!(err.matches("permission denied"), "{err}");

            groups += 1;
            println!(
                "PASS Personal events remain private, old suspended sessions deny reads and internal helper has no EXECUTE"
            );
        }

        println!("{groups} global-calendar PostgreSQL groups passed.");
        Ok(())
    })
    .await
    .expect("db_calendar_global failed");
}
