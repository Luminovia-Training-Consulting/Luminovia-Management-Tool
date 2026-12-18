//! Ported from `scripts/notification-channel-matrix-db-tests.mjs`.
//! Real PostgreSQL upgrade, scoped options and independent delivery gates.

use serde_json::{Map, Value, json};

use crate::qa::{
    self, QaError,
    db::{TestDatabase, TestDatabaseOptions, q, with_test_database},
    util::{random_uuid, read_migration_text},
};

const CATEGORY_NAMES: [&str; 11] = [
    "chat",
    "forum",
    "job_updates",
    "assignments",
    "courses",
    "events",
    "invoices",
    "company_orders",
    "reminders",
    "announcements",
    "other",
];

fn all_map<'a>(names: impl IntoIterator<Item = &'a str>) -> Map<String, Value> {
    names
        .into_iter()
        .map(|name| (name.to_owned(), Value::Bool(true)))
        .collect()
}

fn default_channels() -> Value {
    let email = all_map(CATEGORY_NAMES);
    let push = all_map(
        CATEGORY_NAMES
            .into_iter()
            .filter(|name| *name != "company_orders"),
    );
    json!({
        "email": Value::Object(email),
        "push": Value::Object(push),
    })
}

fn jsonb_arg(value: &Value) -> String {
    format!("{}::jsonb", q(&value.to_string()))
}

fn parse_json_or_null(raw: &str) -> Result<Value, QaError> {
    if raw.trim().is_empty() {
        Ok(Value::Null)
    } else {
        Ok(serde_json::from_str(raw.trim())?)
    }
}

fn is_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

async fn own(db: &TestDatabase, id: &str, call: &str) -> Result<Value, QaError> {
    let raw = db.actor(id, &format!("select public.{call}")).await?;
    parse_json_or_null(&raw)
}

async fn read_prefs(db: &TestDatabase, id: &str) -> Result<Value, QaError> {
    own(db, id, "notification_channel_preferences()").await
}

async fn save_prefs(
    db: &TestDatabase,
    id: &str,
    channels: &Value,
    version: i64,
) -> Result<Value, QaError> {
    own(
        db,
        id,
        &format!(
            "save_notification_channel_preferences({},{version})",
            jsonb_arg(channels)
        ),
    )
    .await
}

async fn service(db: &TestDatabase, call: &str) -> Result<Value, QaError> {
    db.sql_json(&format!(
        "begin;set local role service_role;select coalesce(to_jsonb(public.{call}),'null'::jsonb);commit;"
    ))
    .await
}

async fn notify(
    db: &TestDatabase,
    id: &str,
    resource: &str,
    kind: &str,
) -> Result<String, QaError> {
    db.sql(&format!(
        "\n        insert into public.notifications(user_id,kind,resource_id)\n        values ({},{},{}) returning id\n    ",
        q(id),
        q(kind),
        q(resource)
    ))
    .await
}

async fn queued(db: &TestDatabase, channel: &str, id: &str) -> Result<Value, QaError> {
    db.sql_json(&format!(
        "\n        select coalesce(jsonb_agg(jsonb_build_object('id',id,'state',state)), '[]'::jsonb)\n        from private.notification_{channel}_outbox where notification_id = {}\n    ",
        q(id)
    ))
    .await
}

async fn lease(db: &TestDatabase, channel: &str, id: &str) -> Result<Option<Value>, QaError> {
    let rpc = if channel == "email" {
        "lease_notification_emails(20)"
    } else {
        "lease_notification_push(20)"
    };
    let items = service(db, rpc).await?;
    Ok(items
        .as_array()
        .and_then(|arr| arr.iter().find(|item| item["id"] == id).cloned()))
}

async fn prepare(db: &TestDatabase, channel: &str, row: &Value) -> Result<Value, QaError> {
    let row_id = row["id"]
        .as_str()
        .ok_or_else(|| QaError::new("lease row missing id"))?;
    let lease_token = row["lease_token"]
        .as_str()
        .ok_or_else(|| QaError::new("lease row missing lease_token"))?;
    service(
        db,
        &format!(
            "prepare_notification_{channel}({},{})",
            q(row_id),
            q(lease_token)
        ),
    )
    .await
}

#[tokio::test]
async fn db_notification_channel_matrix() {
    if !qa::require_portal_test_mode("db_notification_channel_matrix") {
        return;
    }

    with_test_database(
        "notification_channel_matrix",
        TestDatabaseOptions::migrations_through("20261128124100"),
        |db| async move {
            let defaults = default_channels();
            let lecturer = random_uuid();
            let administrator = random_uuid();
            let historical = random_uuid();
            let after_email_off = random_uuid();
            let after_push_off = random_uuid();
            let first_offer = random_uuid();
            let company_order = random_uuid();
            let other = random_uuid();

            db.sql(&format!(
                "\n        insert into auth.users(id,email,email_confirmed_at)\n        values ({},{},now()),\n          ({},{},now());\n        insert into public.user_roles(user_id,role)\n        values ({},'lecturer'),({},'admin');\n        update private.push_configuration set enabled = true;\n        insert into private.push_subscriptions(user_id,endpoint,p256dh,auth_secret,device_token,label)\n        values ({},'https://fcm.googleapis.com/fixture/matrix','fixture','fixture',\n          gen_random_uuid(),'Fictional device');\n    ",
                q(&lecturer),
                q(&format!("{lecturer}@example.invalid")),
                q(&administrator),
                q(&format!("{administrator}@example.invalid")),
                q(&lecturer),
                q(&administrator),
                q(&lecturer),
            ))
            .await?;

            let history_id = notify(&db, &lecturer, &historical, "claim_confirmed").await?;
            let legacy_email = queued(&db, "email", &history_id).await?[0].clone();
            let legacy_push = queued(&db, "push", &history_id).await?[0].clone();
            assert_eq!(legacy_email["state"], "pending");
            assert_eq!(legacy_push["state"], "pending");

            db.sql(read_migration_text(
                "20261128124200_notification_channel_matrix.sql",
            )?)
            .await?;
            assert_eq!(
                read_prefs(&db, &lecturer).await?,
                json!({"version": 0, "channels": defaults})
            );
            assert_eq!(
                queued(&db, "email", &history_id).await?,
                json!([legacy_email])
            );
            assert_eq!(
                queued(&db, "push", &history_id).await?,
                json!([legacy_push])
            );

            for denied in [
                db.sql(
                    "begin;set local role anon;select public.notification_channel_preferences();rollback;",
                )
                .await,
                db.sql(
                    "begin;set local role service_role;select public.notification_channel_preferences();rollback;",
                )
                .await,
                db.actor(
                    &lecturer,
                    "select delivery_channels from private.notification_preferences",
                )
                .await,
                db.actor(
                    &lecturer,
                    &format!(
                        "\n        select private.notification_channel_selected({},'claim_confirmed','email')\n    ",
                        q(&administrator)
                    ),
                )
                .await,
            ] {
                let err = denied.expect_err("expected 42501 denial");
                assert!(err.matches("42501"), "expected 42501, got: {err}");
            }

            assert_eq!(
                db.sql(
                    "\n        select prosecdef from pg_proc where oid = 'public.notification_channel_preferences()'::regprocedure\n    ",
                )
                .await?,
                "f"
            );

            let mut str_bool_email = defaults["email"].clone();
            str_bool_email["chat"] = json!("true");
            let mut company_orders_push = defaults["push"].clone();
            company_orders_push["company_orders"] = json!(true);
            let mut extra_key_email = defaults["email"].clone();
            extra_key_email["made_up"] = json!(true);
            let mut null_key_email = defaults["email"].clone();
            null_key_email["other"] = Value::Null;

            for invalid in [
                Value::Null,
                json!({
                    "email": defaults["email"],
                    "push": defaults["push"],
                    "user_id": administrator,
                }),
                json!({
                    "email": defaults["email"],
                    "push": ["chat"],
                }),
                json!({
                    "email": str_bool_email,
                    "push": defaults["push"],
                }),
                json!({
                    "email": defaults["email"],
                    "push": company_orders_push,
                }),
                json!({
                    "email": extra_key_email,
                    "push": defaults["push"],
                }),
                json!({
                    "email": null_key_email,
                    "push": defaults["push"],
                }),
            ] {
                let err = save_prefs(&db, &lecturer, &invalid, 0)
                    .await
                    .expect_err("invalid channel preferences must fail with 22023");
                assert!(err.matches("22023"), "expected 22023, got: {err}");
            }
            let err = save_prefs(&db, &lecturer, &defaults, -1)
                .await
                .expect_err("negative version must fail with 22023");
            assert!(err.matches("22023"), "expected 22023, got: {err}");
            assert_eq!(read_prefs(&db, &lecturer).await?["version"], 0);

            let mut email_off_map = defaults["email"].clone();
            email_off_map["assignments"] = json!(false);
            email_off_map["job_updates"] = json!(false);
            email_off_map["company_orders"] = json!(false);
            email_off_map["other"] = json!(false);
            let email_off = json!({
                "email": email_off_map,
                "push": defaults["push"],
            });

            let legacy_email_id = legacy_email["id"]
                .as_str()
                .ok_or_else(|| QaError::new("legacy_email missing id"))?;
            let legacy_push_id = legacy_push["id"]
                .as_str()
                .ok_or_else(|| QaError::new("legacy_push missing id"))?;
            let leased_email = lease(&db, "email", legacy_email_id)
                .await?
                .ok_or_else(|| QaError::new("expected leased_email"))?;
            let leased_push = lease(&db, "push", legacy_push_id)
                .await?
                .ok_or_else(|| QaError::new("expected leased_push"))?;

            assert_eq!(
                save_prefs(&db, &lecturer, &email_off, 0).await?,
                json!({"version": 1, "channels": email_off})
            );
            let err = save_prefs(&db, &lecturer, &defaults, 0)
                .await
                .expect_err("stale version must fail with PT409");
            assert!(err.matches("PT409"), "expected PT409, got: {err}");
            assert_eq!(prepare(&db, "email", &leased_email).await?, Value::Null);
            assert_eq!(
                queued(&db, "email", &history_id).await?[0]["state"],
                "suppressed"
            );
            assert!(is_truthy(
                &prepare(&db, "push", &leased_push).await?["subscription"]
            ));

            let push_only_id = notify(&db, &lecturer, &after_email_off, "claim_cancelled").await?;
            assert_eq!(queued(&db, "email", &push_only_id).await?, json!([]));
            let push_only = queued(&db, "push", &push_only_id).await?[0].clone();
            assert_eq!(push_only["state"], "pending");
            let inbox = own(&db, &lecturer, "notification_inbox()").await?;
            assert!(
                inbox["items"]
                    .as_array()
                    .is_some_and(|items| items.iter().any(|item| item["id"] == push_only_id))
            );

            // Specialized external producers write the same outboxes as regular events.
            // Direct inserts here prove the common gate covers a producer's write.
            for (resource, kind) in [
                (&first_offer, "course_offer_published"),
                (&company_order, "customer_order_submitted"),
                (&other, "fixture_future_deliverable_kind"),
            ] {
                let notice = notify(&db, &lecturer, resource, kind).await?;
                db.sql(&format!(
                    "\n            insert into private.notification_email_outbox(notification_id,occurrence_at)\n            select id,created_at from public.notifications where id = {}\n            on conflict do nothing\n        ",
                    q(&notice)
                ))
                .await?;
                assert_eq!(queued(&db, "email", &notice).await?, json!([]), "{kind}");
            }

            let legacy = own(&db, &lecturer, "notification_preferences()").await?;
            let legacy_version = legacy["version"]
                .as_i64()
                .ok_or_else(|| QaError::new("legacy notification_preferences missing version"))?;
            let mut legacy_fields = legacy
                .as_object()
                .ok_or_else(|| QaError::new("legacy notification_preferences not object"))?
                .clone();
            legacy_fields.remove("version");
            legacy_fields.insert("forum".to_owned(), json!(false));
            let legacy_payload = Value::Object(legacy_fields);
            own(
                &db,
                &lecturer,
                &format!(
                    "save_notification_preferences({},{legacy_version})",
                    jsonb_arg(&legacy_payload)
                ),
            )
            .await?;
            assert_eq!(
                read_prefs(&db, &lecturer).await?,
                json!({"version": 1, "channels": email_off})
            );
            assert_eq!(
                read_prefs(&db, &administrator).await?,
                json!({"version": 0, "channels": defaults})
            );

            let push_only_outbox_id = push_only["id"]
                .as_str()
                .ok_or_else(|| QaError::new("push_only missing id"))?;
            let leased_push_only = lease(&db, "push", push_only_outbox_id)
                .await?
                .ok_or_else(|| QaError::new("expected leased_push_only"))?;
            let mut push_off_map = defaults["push"].clone();
            push_off_map["assignments"] = json!(false);
            let push_off = json!({
                "email": defaults["email"],
                "push": push_off_map,
            });
            assert_eq!(
                save_prefs(&db, &lecturer, &push_off, 1).await?,
                json!({"version": 2, "channels": push_off})
            );
            assert_eq!(prepare(&db, "push", &leased_push_only).await?, Value::Null);
            assert_eq!(
                queued(&db, "push", &push_only_id).await?[0]["state"],
                "suppressed"
            );
            assert_eq!(queued(&db, "email", &push_only_id).await?, json!([]));

            let email_only_id = notify(&db, &lecturer, &after_push_off, "claim_confirmed").await?;
            assert_eq!(queued(&db, "push", &email_only_id).await?, json!([]));
            let email_only = queued(&db, "email", &email_only_id).await?[0].clone();
            let email_only_outbox_id = email_only["id"]
                .as_str()
                .ok_or_else(|| QaError::new("email_only missing id"))?;
            let leased_email_only = lease(&db, "email", email_only_outbox_id)
                .await?
                .ok_or_else(|| QaError::new("expected leased_email_only"))?;
            assert_eq!(
                prepare(&db, "email", &leased_email_only).await?["recipient"],
                format!("{lecturer}@example.invalid")
            );

            db.sql(&format!(
                "update public.profiles set active=false where id={}",
                q(&lecturer)
            ))
            .await?;
            let err = read_prefs(&db, &lecturer)
                .await
                .expect_err("inactive user cannot read channel preferences");
            assert!(err.matches("42501"), "expected 42501, got: {err}");
            let err = save_prefs(&db, &lecturer, &defaults, 2)
                .await
                .expect_err("inactive user cannot save channel preferences");
            assert!(err.matches("42501"), "expected 42501, got: {err}");

            println!(
                "PASS Notification channel matrix upgrade, ACL, CAS, legacy writes, enqueue, and independent mail/push opt-outs."
            );
            Ok(())
        },
    )
    .await
    .expect("db_notification_channel_matrix failed");
}
