//! Ported from `scripts/platform-json-preferences-db-tests.mjs`.
//! Exercises own preferences and transactional announcement publication through a real plan.

use std::sync::Arc;

use serde_json::{Value, json};

use crate::qa::{
    self, QaError,
    academy::{format_utc_millis, now_ms},
    db::{TestDatabase, TestDatabaseOptions, q, with_test_database},
    util::random_uuid,
};

fn assert_rejects_with(res: Result<impl std::fmt::Debug, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching {pattern}"));
    assert!(
        err.matches(pattern),
        "expected error matching '{pattern}', got: {err}"
    );
}

fn is_sha256_hex(val: &Value) -> bool {
    val.as_str()
        .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
}

fn read_op(kind: &str, id: Option<&str>) -> Value {
    match id {
        Some(id_val) => json!({
            "key": kind,
            "kind": kind,
            "action": "read",
            "id": id_val,
        }),
        None => json!({
            "key": kind,
            "kind": kind,
            "action": "read",
        }),
    }
}

fn edit_op(original: &Value, values: Value) -> Value {
    let mut obj = match json!({
        "key": original["key"],
        "kind": original["kind"],
        "action": "update",
        "revision": original["revision"],
        "values": values,
    }) {
        Value::Object(map) => map,
        _ => unreachable!(),
    };
    if let Some(id_val) = original.get("id").filter(|v| !v.is_null()) {
        obj.insert("id".to_owned(), id_val.clone());
    }
    Value::Object(obj)
}

fn by_kind<'a>(entries: &'a [Value], kind: &str) -> Result<&'a Value, QaError> {
    entries
        .iter()
        .find(|entry| entry["kind"].as_str() == Some(kind))
        .ok_or_else(|| QaError::new(format!("missing result entry for kind '{kind}'")))
}

async fn run_plan(
    db: &TestDatabase,
    who: &str,
    operations: &[Value],
    apply: bool,
    request: &str,
) -> Result<Value, QaError> {
    let body = json!({
        "format": "luminovia.platform.plan",
        "version": 1,
        "operations": operations,
    });
    db.actor_json(
        who,
        &format!(
            "select public.platform_json_plan({},{},{apply})",
            q(&body.to_string()),
            q(request),
        ),
    )
    .await
}

async fn run_one(
    db: &TestDatabase,
    who: &str,
    op: Value,
    apply: bool,
    request: &str,
) -> Result<Value, QaError> {
    let res = run_plan(db, who, &[op], apply, request).await?;
    Ok(res["results"][0].clone())
}

async fn call_native(db: &TestDatabase, who: &str, expression: &str) -> Result<Value, QaError> {
    db.actor_json(who, &format!("select public.{expression}"))
        .await
}

#[tokio::test]
async fn db_platform_json_preferences() {
    if !qa::require_portal_test_mode("db_platform_json_preferences") {
        return;
    }

    with_test_database(
        "platform_json_preferences",
        TestDatabaseOptions::default().verbose(true),
        |db: Arc<TestDatabase>| async move {
            let admin = random_uuid();
            let manager = random_uuid();
            let lecturer = random_uuid();
            let actors = [
                (admin.as_str(), "admin"),
                (manager.as_str(), "management"),
                (lecturer.as_str(), "lecturer"),
            ];
            let users_sql = actors
                .iter()
                .map(|(id, _)| {
                    format!("({},{},now())", q(id), q(&format!("{id}@example.invalid")))
                })
                .collect::<Vec<_>>()
                .join(",");
            let roles_sql = actors
                .iter()
                .map(|(id, role)| format!("({},{})", q(id), q(role)))
                .collect::<Vec<_>>()
                .join(",");

            db.sql(&format!(
                "\n    insert into auth.users(id,email,email_confirmed_at) values\n      {users_sql};\n    insert into public.user_roles(user_id,role) values\n      {roles_sql};\n    update public.profiles set phone='+49 30 555 0100' where id={};\n  ",
                q(&admin),
            ))
            .await?;

            let changes: [(&str, Value); 8] = [
                (
                    "notification_preferences",
                    json!({ "chat": false, "events": false }),
                ),
                ("contact_visibility", json!({ "email_visible": true })),
                (
                    "ui_preferences",
                    json!({ "language": "en", "theme": "dark" }),
                ),
                (
                    "calendar_colors",
                    json!({ "personal_event_color": "#E1EDDA" }),
                ),
                (
                    "dashboard_preferences",
                    json!({ "hidden_widgets": ["activity"] }),
                ),
                (
                    "attention_preferences",
                    json!({
                        "enabled": true,
                        "start_time": "20:00",
                        "end_time": "06:00",
                        "time_zone": "Europe/Berlin",
                    }),
                ),
                ("profile_topic_preferences", json!({ "visible": false })),
                (
                    "delivery_preferences",
                    json!({
                        "email_enabled": false,
                        "quiet_start": "21:00",
                        "quiet_end": "07:00",
                    }),
                ),
            ];
            let reads: Vec<Value> = changes
                .iter()
                .map(|(kind, _)| read_op(kind, None))
                .collect();

            let original_res = run_plan(&db, &admin, &reads, false, &random_uuid()).await?;
            let original = original_res["results"]
                .as_array()
                .ok_or_else(|| QaError::new("original.results must be array"))?
                .clone();
            let other_res = run_plan(&db, &manager, &reads, false, &random_uuid()).await?;
            let other = other_res["results"]
                .as_array()
                .ok_or_else(|| QaError::new("other.results must be array"))?
                .clone();

            let contact = by_kind(&original, "contact_visibility")?;
            assert_eq!(
                contact["values"],
                json!({ "email_visible": false, "phone_visible": false })
            );
            assert_eq!(contact.get("id"), None);
            assert_eq!(
                by_kind(&original, "delivery_preferences")?["values"]["quiet_start"],
                Value::Null
            );
            assert!(
                original
                    .iter()
                    .zip(other.iter())
                    .all(|(entry, other_entry)| {
                        is_sha256_hex(&entry["revision"])
                            && entry["revision"] != other_entry["revision"]
                    })
            );

            assert_rejects_with(
                run_one(
                    &db,
                    &lecturer,
                    read_op("ui_preferences", None),
                    false,
                    &random_uuid(),
                )
                .await,
                "42501",
            );
            assert_rejects_with(
                run_one(
                    &db,
                    &manager,
                    read_op("contact_visibility", Some(&admin)),
                    false,
                    &random_uuid(),
                )
                .await,
                "22023",
            );
            let change_for = |kind: &str| -> Result<Value, QaError> {
                changes
                    .iter()
                    .find(|(k, _)| *k == kind)
                    .map(|(_, v)| v.clone())
                    .ok_or_else(|| QaError::new(format!("unknown kind '{kind}'")))
            };
            assert_rejects_with(
                run_one(
                    &db,
                    &manager,
                    edit_op(contact, change_for("contact_visibility")?),
                    true,
                    &random_uuid(),
                )
                .await,
                "PT409",
            );
            assert_rejects_with(
                run_one(
                    &db,
                    &admin,
                    edit_op(
                        contact,
                        json!({ "email_address": "alternate@example.invalid" }),
                    ),
                    true,
                    &random_uuid(),
                )
                .await,
                "22023",
            );

            let operations: Vec<Value> = original
                .iter()
                .map(|entry| {
                    let kind = entry["kind"]
                        .as_str()
                        .ok_or_else(|| QaError::new("entry.kind missing"))?;
                    Ok(edit_op(entry, change_for(kind)?))
                })
                .collect::<Result<Vec<_>, QaError>>()?;

            assert_rejects_with(
                run_plan(
                    &db,
                    &admin,
                    &[
                        operations[0].clone(),
                        edit_op(
                            by_kind(&original, "calendar_colors")?,
                            json!({ "personal_event_color": "#050505" }),
                        ),
                    ],
                    true,
                    &random_uuid(),
                )
                .await,
                "22023",
            );
            assert_eq!(
                run_plan(&db, &admin, &reads, false, &random_uuid()).await?["results"],
                Value::Array(original.clone())
            );

            let rehearsal = run_plan(&db, &admin, &operations, false, &random_uuid()).await?;
            assert_eq!(rehearsal["applied"], json!(false));
            let rehearsal_results = rehearsal["results"]
                .as_array()
                .ok_or_else(|| QaError::new("rehearsal.results must be array"))?;
            assert_eq!(
                by_kind(rehearsal_results, "contact_visibility")?["values"]["email_visible"],
                json!(true)
            );
            assert_eq!(
                run_plan(&db, &admin, &reads, false, &random_uuid()).await?["results"],
                Value::Array(original.clone())
            );

            let request = random_uuid();
            let saved = run_plan(&db, &admin, &operations, true, &request).await?;
            assert_eq!(
                run_plan(&db, &admin, &operations, true, &request).await?,
                saved
            );
            let saved_results = saved["results"]
                .as_array()
                .ok_or_else(|| QaError::new("saved.results must be array"))?;
            assert!(saved_results.iter().all(|entry| {
                entry.get("values").is_none_or(Value::is_null)
                    && is_sha256_hex(&entry["revision"])
            }));

            let current_res = run_plan(&db, &admin, &reads, false, &random_uuid()).await?;
            let current = current_res["results"]
                .as_array()
                .ok_or_else(|| QaError::new("current.results must be array"))?;
            for entry in current {
                let kind = entry["kind"]
                    .as_str()
                    .ok_or_else(|| QaError::new("entry.kind missing"))?;
                let before = by_kind(&original, kind)?;
                let mut merged = before["values"]
                    .as_object()
                    .ok_or_else(|| QaError::new("before.values must be object"))?
                    .clone();
                if let Value::Object(patch) = change_for(kind)? {
                    for (k, v) in patch {
                        merged.insert(k, v);
                    }
                }
                assert_eq!(entry["values"], Value::Object(merged));
                assert_ne!(entry["revision"], before["revision"]);
            }
            assert_eq!(
                run_plan(&db, &manager, &reads, false, &random_uuid()).await?["results"],
                Value::Array(other)
            );
            assert_rejects_with(
                run_one(&db, &admin, operations[0].clone(), true, &random_uuid()).await,
                "PT409",
            );
            assert_eq!(
                call_native(&db, &admin, "notification_preferences()").await?["events"],
                json!(false)
            );
            assert_eq!(
                call_native(&db, &admin, "ui_preferences()").await?["theme"],
                json!("dark")
            );
            assert_eq!(
                call_native(&db, &admin, "get_my_calendar_color_preferences()").await?
                    ["personal_event_color"],
                json!("#E1EDDA")
            );

            // A normal UI save invalidates the plan digest. Concurrent plan writes also
            // use the same profile lock, so stale revisions cannot overwrite each other.
            let reviewed_ui = run_one(
                &db,
                &admin,
                read_op("ui_preferences", None),
                false,
                &random_uuid(),
            )
            .await?;
            call_native(
                &db,
                &admin,
                &format!("save_ui_preferences({})", q(r#"{"theme":"light"}"#)),
            )
            .await?;
            assert_rejects_with(
                run_one(
                    &db,
                    &admin,
                    edit_op(&reviewed_ui, json!({ "theme": "system" })),
                    true,
                    &random_uuid(),
                )
                .await,
                "PT409",
            );
            let fresh_ui = run_one(
                &db,
                &admin,
                read_op("ui_preferences", None),
                false,
                &random_uuid(),
            )
            .await?;
            let k1 = random_uuid();
            let k2 = random_uuid();
            let (r1, r2) = tokio::join!(
                run_one(
                    &db,
                    &admin,
                    edit_op(&fresh_ui, json!({ "theme": "dark" })),
                    true,
                    &k1,
                ),
                run_one(
                    &db,
                    &admin,
                    edit_op(&fresh_ui, json!({ "sidebar_collapsed": true })),
                    true,
                    &k2,
                ),
            );
            match (r1, r2) {
                (Ok(_), Err(err)) | (Err(err), Ok(_)) => {
                    assert!(err.matches("PT409"), "expected PT409, got: {err}");
                }
                (Ok(_), Ok(_)) => panic!("expected one concurrent UI plan write to fail"),
                (Err(e1), Err(e2)) => {
                    panic!("expected one concurrent UI plan write to succeed; errors: {e1}; {e2}")
                }
            }
            println!(
                "PASS own preference scope, partial updates, no raw contact details, native CAS and atomic rehearsal"
            );

            db.sql(&format!(
                "\n      update private.push_configuration set enabled=true;\n      insert into private.push_subscriptions(user_id,endpoint,p256dh,auth_secret,device_token,label)\n      values ({},'https://fcm.googleapis.com/fixture/announcement','fixture','fixture',gen_random_uuid(),'Fictional device');\n    ",
                q(&manager),
            ))
            .await?;

            let day_ms = 86_400_000_i64;
            let now = now_ms();
            let announcement = json!({
                "title_de": "Fiktive Ankündigung",
                "title_en": "Fictional announcement",
                "body_de": "Fiktiver Hinweis",
                "body_en": "Fictional notice",
                "important": true,
                "audience_roles": ["management"],
                "time_zone": "Europe/Berlin",
                "starts_at": format_utc_millis(now - day_ms)?,
                "ends_at": format_utc_millis(now + day_ms)?,
            });
            let draft = call_native(
                &db,
                &admin,
                &format!(
                    "manage_announcement(null,'save',0,{},{})",
                    q(&random_uuid()),
                    q(&announcement.to_string()),
                ),
            )
            .await?;
            let draft_id = draft["id"]
                .as_str()
                .ok_or_else(|| QaError::new("draft.id missing"))?;
            let draft_rev_id = draft["draft"]["id"]
                .as_str()
                .ok_or_else(|| QaError::new("draft.draft.id missing"))?;

            let publication = read_op("announcement_publication", Some(draft_id));
            let initial_pub =
                run_one(&db, &admin, publication.clone(), false, &random_uuid()).await?;
            let publish = edit_op(&initial_pub, json!({ "operation": "publish" }));

            let side_effects = || {
                let db = db.clone();
                let rev_q = q(draft_rev_id);
                let stmt = format!(
                    "select jsonb_build_array(\n    (select count(*) from private.announcement_publications where revision_id={rev_q}),\n    (select count(*) from public.notifications where kind='portal_announcement' and resource_id={rev_q}),\n    (select count(*) from private.notification_email_outbox queue join public.notifications notice on notice.id=queue.notification_id\n      where notice.kind='portal_announcement' and notice.resource_id={rev_q}),\n    (select count(*) from private.notification_push_outbox queue join public.notifications notice on notice.id=queue.notification_id\n      where notice.kind='portal_announcement' and notice.resource_id={rev_q})\n  )"
                );
                async move { db.sql_json(&stmt).await }
            };

            let current_pub_for_bad =
                run_one(&db, &admin, publication.clone(), false, &random_uuid()).await?;
            assert_rejects_with(
                run_one(
                    &db,
                    &admin,
                    edit_op(
                        &current_pub_for_bad,
                        json!({ "operation": "publish", "recipient": lecturer }),
                    ),
                    true,
                    &random_uuid(),
                )
                .await,
                "22023",
            );
            assert_eq!(side_effects().await?, json!([0, 0, 0, 0]));

            let proposed = run_one(&db, &admin, publish.clone(), false, &random_uuid()).await?;
            assert_eq!(proposed["values"]["has_publication"], json!(true));
            assert_eq!(
                run_one(&db, &admin, publication.clone(), false, &random_uuid()).await?["values"]
                    ["has_publication"],
                json!(false)
            );
            assert_eq!(side_effects().await?, json!([0, 0, 0, 0]));

            let publication_request = random_uuid();
            let posted = run_one(&db, &admin, publish.clone(), true, &publication_request).await?;
            assert_eq!(
                run_one(&db, &admin, publish.clone(), true, &publication_request).await?,
                posted
            );
            assert_eq!(side_effects().await?, json!([1, 1, 1, 1]));
            assert_eq!(
                db.sql(&format!(
                    "select user_id from public.notifications where kind='portal_announcement' and resource_id={}",
                    q(draft_rev_id)
                ))
                .await?,
                manager
            );
            assert_rejects_with(
                run_one(&db, &admin, publish, true, &random_uuid()).await,
                "PT409",
            );

            let current_publication =
                run_one(&db, &admin, publication.clone(), false, &random_uuid()).await?;
            assert_eq!(
                current_publication["values"]["has_unpublished_changes"],
                json!(false)
            );
            run_one(
                &db,
                &admin,
                edit_op(&current_publication, json!({ "operation": "archive" })),
                true,
                &random_uuid(),
            )
            .await?;
            assert_eq!(
                run_one(&db, &admin, publication.clone(), false, &random_uuid()).await?["values"]
                    ["archived"],
                json!(true)
            );
            assert_rejects_with(
                call_native(&db, &manager, &format!("announcement({})", q(draft_rev_id))).await,
                "42501",
            );
            let archived_pub =
                run_one(&db, &admin, publication.clone(), false, &random_uuid()).await?;
            run_one(
                &db,
                &admin,
                edit_op(&archived_pub, json!({ "operation": "recover" })),
                true,
                &random_uuid(),
            )
            .await?;
            assert_eq!(
                run_one(&db, &admin, publication, false, &random_uuid()).await?["values"]
                    ["archived"],
                json!(false)
            );
            assert_eq!(side_effects().await?, json!([1, 1, 1, 1]));
            println!(
                "PASS announcement rehearsal rolls back visibility and both outboxes; apply and archive use native lifecycle"
            );

            Ok(())
        },
    )
    .await
    .expect("db_platform_json_preferences failed");
}
