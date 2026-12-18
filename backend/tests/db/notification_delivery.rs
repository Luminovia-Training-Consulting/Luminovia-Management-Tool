//! Ported from `scripts/notification-delivery-db-tests.mjs`.
//! Real disposable PostgreSQL: committed email queue, ownership and SMTP fencing.

use std::collections::HashSet;

use serde_json::{Value, json};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use tokio::task::JoinSet;

use crate::qa::QaError;
use crate::qa::academy::now_ms;
use crate::qa::contracts::assert_lms_response;
use crate::qa::db::{TestDatabase, TestDatabaseOptions, q, with_test_database};
use crate::qa::require_portal_test_mode;
use crate::qa::util::{random_uuid, read_migration_text};

fn sql_jsonb(value: &Value) -> String {
    format!("{}::jsonb", q(&value.to_string()))
}

fn parse_timestamp_ms(raw: &str) -> Result<i64, QaError> {
    let dt = OffsetDateTime::parse(raw, &Rfc3339)
        .map_err(|e| QaError::new(format!("Invalid timestamp {raw:?}: {e}")))?;
    Ok((dt.unix_timestamp_nanos() / 1_000_000) as i64)
}

async fn user_rpc(
    db: &TestDatabase,
    id: &str,
    name: &str,
    args: &[String],
) -> Result<Value, QaError> {
    let result = db
        .actor_json(id, &format!("select public.{name}({})", args.join(",")))
        .await?;
    assert_lms_response(name, &result)?;
    Ok(result)
}

async fn service(db: &TestDatabase, name: &str, args: &[String]) -> Result<Value, QaError> {
    db.sql_json(&format!(
        "begin;set local role service_role;select coalesce(to_jsonb(public.{name}({})),'null'::jsonb);commit;",
        args.join(",")
    ))
    .await
}

async fn outbox_state(db: &TestDatabase, id: &str) -> Result<Value, QaError> {
    db.sql_json(&format!(
        "select to_jsonb(o)\n from private.notification_email_outbox o\n where id = {}",
        q(id)
    ))
    .await
}

async fn save_prefs(db: &TestDatabase, id: &str, updates: Value) -> Result<Value, QaError> {
    let mut current = user_rpc(db, id, "delivery_preferences", &[]).await?;
    let version = current["version"]
        .as_i64()
        .ok_or_else(|| QaError::new("delivery_preferences missing version"))?;
    let current_obj = current
        .as_object_mut()
        .ok_or_else(|| QaError::new("delivery_preferences not an object"))?;
    current_obj.remove("version");
    if let Some(update_obj) = updates.as_object() {
        for (k, v) in update_obj {
            current_obj.insert(k.clone(), v.clone());
        }
    }
    user_rpc(
        db,
        id,
        "save_delivery_preferences",
        &[sql_jsonb(&current), version.to_string()],
    )
    .await
}

async fn insert_notice(db: &TestDatabase, kind: &str, id: &str) -> Result<String, QaError> {
    let key = random_uuid();
    db.sql(&format!(
        "insert into public.notifications(id,user_id,kind,resource_id) values({},{},{},{})",
        q(&key),
        q(id),
        q(kind),
        q(&random_uuid())
    ))
    .await?;
    Ok(key)
}

async fn clean_outbox(db: &TestDatabase) -> Result<(), QaError> {
    db.sql("truncate private.notification_email_outbox").await?;
    Ok(())
}

async fn lease_one(db: &TestDatabase) -> Result<Value, QaError> {
    let rows = service(db, "lease_notification_emails", &["1".to_owned()]).await?;
    let arr = rows
        .as_array()
        .ok_or_else(|| QaError::new("lease_notification_emails did not return array"))?;
    assert_eq!(arr.len(), 1);
    Ok(arr[0].clone())
}

async fn prepare_lease(db: &TestDatabase, lease: &Value) -> Result<Value, QaError> {
    let id = lease["id"]
        .as_str()
        .ok_or_else(|| QaError::new("lease missing id"))?;
    let token = lease["lease_token"]
        .as_str()
        .ok_or_else(|| QaError::new("lease missing lease_token"))?;
    service(db, "prepare_notification_email", &[q(id), q(token)]).await
}

async fn finish_lease(
    db: &TestDatabase,
    lease: &Value,
    result: &str,
    code: Option<&str>,
) -> Result<Value, QaError> {
    let id = lease["id"]
        .as_str()
        .ok_or_else(|| QaError::new("lease missing id"))?;
    let token = lease["lease_token"]
        .as_str()
        .ok_or_else(|| QaError::new("lease missing lease_token"))?;
    service(
        db,
        "finish_notification_email",
        &[
            q(id),
            q(token),
            q(result),
            code.map(q).unwrap_or_else(|| "null".to_owned()),
        ],
    )
    .await
}

fn assert_rejects_match<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err("expected SQL/RPC rejection");
    assert!(
        err.matches(pattern),
        "expected error matching {pattern:?}, got: {err}"
    );
}

#[tokio::test]
async fn db_notification_delivery() {
    if !require_portal_test_mode("db_notification_delivery") {
        return;
    }

    with_test_database(
        "notification_delivery_test",
        TestDatabaseOptions::migrations_through("20261115213550"),
        |db| async move {
            let teacher = random_uuid();
            let peer = random_uuid();
            let admin = random_uuid();
            let mut checks = 0_usize;

            let users_values = [&teacher, &peer, &admin]
                .into_iter()
                .map(|id| format!("({},{})", q(id), q(&format!("{id}@example.invalid"))))
                .collect::<Vec<_>>()
                .join(",");
            db.sql(&format!(
                "insert into auth.users(id, email)\n\
                 values {users_values};\n\
                 insert into public.user_roles(user_id,role) values({t},'lecturer'),({p},'lecturer'),({a},'admin');\n\
                 insert into public.notifications(user_id,kind,resource_id) values({t},'claim_cancelled',{r});",
                t = q(&teacher),
                p = q(&peer),
                a = q(&admin),
                r = q(&random_uuid()),
            ))
            .await?;

            db.sql(read_migration_text(
                "20261116091007_notification_email_outbox.sql",
            )?)
            .await?;

            let preferences = json!({
                "email_enabled": true,
                "quiet_start": null,
                "quiet_end": null,
                "time_zone": "Europe/Berlin",
            });

            // 1. Email defaults off; existing inbox history is never replayed
            {
                assert_eq!(
                    db.sql("select count(*) from private.notification_email_outbox")
                        .await?,
                    "0"
                );
                let mut expected_default = preferences.clone();
                expected_default["email_enabled"] = json!(false);
                expected_default["version"] = json!(1);
                assert_eq!(
                    user_rpc(&db, &teacher, "delivery_preferences", &[]).await?,
                    expected_default
                );
                insert_notice(&db, "claim_cancelled", &teacher).await?;
                assert_eq!(
                    service(&db, "lease_notification_emails", &[]).await?,
                    json!([])
                );
                save_prefs(&db, &teacher, preferences.clone()).await?;
                assert_eq!(
                    service(&db, "lease_notification_emails", &[]).await?,
                    json!([])
                );
                assert_eq!(
                    user_rpc(&db, &peer, "delivery_preferences", &[]).await?["email_enabled"],
                    false
                );
                println!("PASS Email defaults off; existing inbox history is never replayed");
                checks += 1;
            }

            // 2. Own preferences use CAS; forged actors and fields are rejected
            {
                let current = user_rpc(&db, &teacher, "delivery_preferences", &[]).await?;
                let current_version = current["version"]
                    .as_i64()
                    .ok_or_else(|| QaError::new("delivery_preferences missing version"))?;
                let save_args = [sql_jsonb(&preferences), current_version.to_string()];
                let (r1, r2) = tokio::join!(
                    user_rpc(&db, &teacher, "save_delivery_preferences", &save_args),
                    user_rpc(&db, &teacher, "save_delivery_preferences", &save_args),
                );
                let results = [r1, r2];
                let ok_count = results.iter().filter(|r| r.is_ok()).count();
                assert_eq!(ok_count, 1);
                let err = results
                    .into_iter()
                    .find_map(Result::err)
                    .expect("one CAS call must reject");
                assert!(err.matches("40001"), "{err}");

                let mut forged = preferences.clone();
                forged["user_id"] = json!(peer);
                assert_rejects_match(
                    user_rpc(
                        &db,
                        &teacher,
                        "save_delivery_preferences",
                        &[sql_jsonb(&forged), (current_version + 1).to_string()],
                    )
                    .await,
                    "22023",
                );
                assert_eq!(
                    user_rpc(&db, &admin, "delivery_preferences", &[]).await?["email_enabled"],
                    false
                );
                for table in ["delivery_preferences", "notification_email_outbox"] {
                    assert_rejects_match(
                        db.actor(&admin, &format!("select * from private.{table}"))
                            .await,
                        "permission denied",
                    );
                }
                println!("PASS Own preferences use CAS; forged actors and fields are rejected");
                checks += 1;
            }

            // 3. Quiet-hour pair, exact time and IANA zone validation fail closed
            {
                for invalid in [
                    json!({ "quiet_start": "22:00" }),
                    json!({ "quiet_start": "22:00", "quiet_end": "22:00" }),
                    json!({ "quiet_start": "24:00", "quiet_end": "06:00" }),
                    json!({ "quiet_start": "22:00:01", "quiet_end": "06:00" }),
                    json!({ "time_zone": "Invalid/Unknown" }),
                    json!({ "email_enabled": "true" }),
                ] {
                    let current = user_rpc(&db, &teacher, "delivery_preferences", &[]).await?;
                    let current_version = current["version"]
                        .as_i64()
                        .ok_or_else(|| QaError::new("delivery_preferences missing version"))?;
                    let mut merged = preferences.clone();
                    if let (Some(base), Some(patch)) = (merged.as_object_mut(), invalid.as_object()) {
                        for (k, v) in patch {
                            base.insert(k.clone(), v.clone());
                        }
                    }
                    assert_rejects_match(
                        user_rpc(
                            &db,
                            &teacher,
                            "save_delivery_preferences",
                            &[sql_jsonb(&merged), current_version.to_string()],
                        )
                        .await,
                        "22023",
                    );
                }
                println!("PASS Quiet-hour pair, exact time and IANA zone validation fail closed");
                checks += 1;
            }

            // 4. A rolled-back business event leaves neither notification nor mail
            {
                clean_outbox(&db).await?;
                let id = random_uuid();
                db.sql(&format!(
                    "begin;insert into public.notifications(id,user_id,kind,resource_id) values({},{},'claim_cancelled',{});rollback;",
                    q(&id),
                    q(&teacher),
                    q(&random_uuid())
                ))
                .await?;
                assert_eq!(
                    db.sql(&format!(
                        "select count(*) from public.notifications where id={}",
                        q(&id)
                    ))
                    .await?,
                    "0"
                );
                assert_eq!(
                    service(&db, "lease_notification_emails", &[]).await?,
                    json!([])
                );
                println!("PASS A rolled-back business event leaves neither notification nor mail");
                checks += 1;
            }

            // 5. A committed event queues once; read-state edits do not resend
            {
                clean_outbox(&db).await?;
                let id = insert_notice(&db, "claim_cancelled", &teacher).await?;
                db.actor(
                    &teacher,
                    &format!("update public.notifications set read_at=now() where id={}", q(&id)),
                )
                .await?;
                assert_eq!(
                    db.sql("select count(*) from private.notification_email_outbox")
                        .await?,
                    "1"
                );
                db.sql(&format!(
                    "update public.notifications set created_at=created_at+interval '1 second' where id={}",
                    q(&id)
                ))
                .await?;
                assert_eq!(
                    db.sql("select count(*) from private.notification_email_outbox")
                        .await?,
                    "2"
                );
                assert_rejects_match(
                    db.actor(
                        &teacher,
                        &format!(
                            "update public.notifications set created_at=now() where id={}",
                            q(&id)
                        ),
                    )
                    .await,
                    "permission denied",
                );
                println!("PASS A committed event queues once; read-state edits do not resend");
                checks += 1;
            }

            // 6. Service-only worker API rejects authenticated, anon and forged JWT role
            {
                let prep_args = format!("{},{}", q(&random_uuid()), q(&random_uuid()));
                let fin_args = format!("{},{},'accepted',null", q(&random_uuid()), q(&random_uuid()));
                for (fn_name, args) in [
                    ("lease_notification_emails", "1"),
                    ("refresh_notification_reminders", "1"),
                    ("prepare_notification_email", prep_args.as_str()),
                    ("finish_notification_email", fin_args.as_str()),
                ] {
                    assert_rejects_match(
                        db.actor_with_aal(
                            &admin,
                            "aal1",
                            &format!("select public.{fn_name}({args})"),
                        )
                        .await,
                        "permission denied",
                    );
                    assert_rejects_match(
                        db.sql(&format!(
                            "begin;set local role anon;select public.{fn_name}({args});commit;"
                        ))
                        .await,
                        "permission denied",
                    );
                    assert_rejects_match(
                        db.sql(&format!(
                            "begin;set local role authenticated;set local request.jwt.claims='{{\"role\":\"service_role\"}}';select public.{fn_name}({args});commit;"
                        ))
                        .await,
                        "permission denied",
                    );
                }
                assert_rejects_match(
                    db.sql("select private.lease_notification_emails(1)").await,
                    "42501",
                );
                assert_rejects_match(
                    service(&db, "lease_notification_emails", &["101".to_owned()]).await,
                    "22023",
                );
                assert_rejects_match(
                    service(&db, "lease_notification_emails", &["null".to_owned()]).await,
                    "22023",
                );
                assert_rejects_match(
                    db.actor(
                        &teacher,
                        &format!(
                            "select private.email_category_enabled({},'claim_cancelled')",
                            q(&teacher)
                        ),
                    )
                    .await,
                    "permission denied",
                );
                println!("PASS Service-only worker API rejects authenticated, anon and forged JWT role");
                checks += 1;
            }

            // 7. Concurrent workers lease each of 50 occurrences exactly once
            {
                clean_outbox(&db).await?;
                db.sql(&format!(
                    "insert into public.notifications(user_id,kind,resource_id) select {}::uuid,'claim_cancelled',gen_random_uuid() from generate_series(1,50)",
                    q(&teacher)
                ))
                .await?;
                let mut set = JoinSet::new();
                for _ in 0..10 {
                    let db_c = db.clone();
                    set.spawn(async move {
                        service(&db_c, "lease_notification_emails", &["5".to_owned()]).await
                    });
                }
                let mut rows = Vec::new();
                while let Some(res) = set.join_next().await {
                    let batch = res.map_err(|e| QaError::new(format!("lease task panicked: {e}")))??;
                    let arr = batch
                        .as_array()
                        .ok_or_else(|| QaError::new("lease batch not an array"))?;
                    rows.extend(arr.iter().cloned());
                }
                assert_eq!(rows.len(), 50);
                let ids: HashSet<&str> = rows
                    .iter()
                    .map(|row| row["id"].as_str().expect("row id"))
                    .collect();
                let tokens: HashSet<&str> = rows
                    .iter()
                    .map(|row| row["lease_token"].as_str().expect("row lease_token"))
                    .collect();
                assert_eq!(ids.len(), 50);
                assert_eq!(tokens.len(), 50);
                assert_eq!(
                    service(&db, "lease_notification_emails", &[]).await?,
                    json!([])
                );
                println!("PASS Concurrent workers lease each of 50 occurrences exactly once");
                checks += 1;
            }

            // 8. Prepare returns current address and generic locale payload with stable Message-ID
            {
                clean_outbox(&db).await?;
                insert_notice(&db, "claim_cancelled", &teacher).await?;
                let lease = lease_one(&db).await?;
                db.sql(&format!(
                    "update auth.users set email='changed@example.invalid' where id={t};update public.profiles set locale='en' where id={t}",
                    t = q(&teacher)
                ))
                .await?;
                let mut wrong_lease = lease.clone();
                wrong_lease["lease_token"] = json!(random_uuid());
                assert_eq!(prepare_lease(&db, &wrong_lease).await?, Value::Null);
                let prepared = prepare_lease(&db, &lease).await?;
                let lease_id = lease["id"].as_str().expect("lease id");
                let mut expected_prepared = lease.clone();
                expected_prepared["recipient"] = json!("changed@example.invalid");
                expected_prepared["locale"] = json!("en");
                expected_prepared["kind"] = json!("claim_cancelled");
                expected_prepared["message_id"] =
                    json!(format!("<luminovia-notification.{lease_id}@luminovia.org>"));
                assert_eq!(prepared, expected_prepared);
                assert_eq!(outbox_state(&db, lease_id).await?["state"], "sending");
                assert_eq!(prepare_lease(&db, &lease).await?, Value::Null);
                assert_eq!(finish_lease(&db, &lease, "accepted", None).await?, json!(true));
                assert_eq!(finish_lease(&db, &lease, "accepted", None).await?, json!(true));
                assert_eq!(finish_lease(&db, &lease, "retry", None).await?, json!(false));
                assert_eq!(outbox_state(&db, lease_id).await?["state"], "accepted");
                assert_eq!(
                    service(&db, "lease_notification_emails", &[]).await?,
                    json!([])
                );
                println!("PASS Prepare returns current address and generic locale payload with stable Message-ID");
                checks += 1;
            }

            // 9. Opt-out, suspension, invalid recipient and changed categories suppress before SMTP
            {
                for change in ["optout", "inactive", "invalid", "category"] {
                    clean_outbox(&db).await?;
                    insert_notice(
                        &db,
                        if change == "category" {
                            "chat_message"
                        } else {
                            "claim_cancelled"
                        },
                        &teacher,
                    )
                    .await?;
                    let lease = lease_one(&db).await?;
                    let lease_id = lease["id"].as_str().expect("lease id");
                    match change {
                        "optout" => {
                            save_prefs(&db, &teacher, json!({ "email_enabled": false })).await?;
                        }
                        "inactive" => {
                            db.sql(&format!(
                                "update public.profiles set active=false where id={}",
                                q(&teacher)
                            ))
                            .await?;
                        }
                        "invalid" => {
                            db.sql(&format!(
                                "update auth.users set email=E'bad\\nheader@example.invalid' where id={}",
                                q(&teacher)
                            ))
                            .await?;
                        }
                        "category" => {
                            db.sql(&format!(
                                "update private.notification_preferences set chat=false where user_id={}",
                                q(&teacher)
                            ))
                            .await?;
                        }
                        _ => unreachable!(),
                    }
                    assert_eq!(prepare_lease(&db, &lease).await?, Value::Null);
                    assert_eq!(outbox_state(&db, lease_id).await?["state"], "suppressed");
                    db.sql(&format!(
                        "update public.profiles set active=true where id={t};update auth.users set email='safe@example.invalid' where id={t};update private.notification_preferences set chat=true where user_id={t}",
                        t = q(&teacher)
                    ))
                    .await?;
                    save_prefs(&db, &teacher, preferences.clone()).await?;
                }
                println!("PASS Opt-out, suspension, invalid recipient and changed categories suppress before SMTP");
                checks += 1;
            }

            // 10. Quiet intervals handle same-day, midnight, Berlin DST and Brisbane instants
            {
                let quiet = |zone: &str, start: &str, end: &str, now: &str| {
                    let db_c = db.clone();
                    let sql_stmt = format!(
                        "begin;set local time zone 'UTC';select private.email_quiet_until({},{}::time,{}::time,{}::timestamptz)::text;commit;",
                        q(zone),
                        q(start),
                        q(end),
                        q(now),
                    );
                    async move { db_c.sql(&sql_stmt).await }
                };
                assert_eq!(
                    quiet("Europe/Berlin", "22:00", "07:00", "2026-03-28T22:00:00Z").await?,
                    "2026-03-29 05:00:00+00"
                );
                assert_eq!(
                    quiet("Europe/Berlin", "22:00", "07:00", "2026-10-24T22:00:00Z").await?,
                    "2026-10-25 06:00:00+00"
                );
                assert_eq!(
                    quiet("Australia/Brisbane", "22:00", "07:00", "2026-03-28T13:00:00Z").await?,
                    "2026-03-28 21:00:00+00"
                );
                assert_eq!(
                    quiet("Australia/Brisbane", "09:00", "11:00", "2026-03-28T00:00:00Z").await?,
                    "2026-03-28 01:00:00+00"
                );
                assert_eq!(
                    quiet("Europe/Berlin", "22:00", "07:00", "2026-03-29T05:00:00Z").await?,
                    ""
                );
                println!("PASS Quiet intervals handle same-day, midnight, Berlin DST and Brisbane instants");
                checks += 1;
            }

            // 11. Quiet time defers the occurrence without consuming delivery attempts
            {
                clean_outbox(&db).await?;
                insert_notice(&db, "claim_cancelled", &teacher).await?;
                let lease = lease_one(&db).await?;
                let lease_id = lease["id"].as_str().expect("lease id");
                db.sql(&format!(
                    "update private.delivery_preferences set time_zone='UTC',quiet_start=(date_trunc('hour',now() at time zone 'UTC')-interval '1 hour')::time,quiet_end=(date_trunc('hour',now() at time zone 'UTC')+interval '1 hour')::time where user_id={}",
                    q(&teacher)
                ))
                .await?;
                assert_eq!(prepare_lease(&db, &lease).await?, Value::Null);
                let row = outbox_state(&db, lease_id).await?;
                assert_eq!(row["state"], "pending");
                assert_eq!(row["attempts"], 0);
                assert_eq!(row["error_code"], "quiet_hours");
                let available_at = row["available_at"]
                    .as_str()
                    .ok_or_else(|| QaError::new("row missing available_at"))?;
                assert!(parse_timestamp_ms(available_at)? > now_ms());
                assert_eq!(
                    service(&db, "lease_notification_emails", &[]).await?,
                    json!([])
                );
                save_prefs(&db, &teacher, preferences.clone()).await?;
                println!("PASS Quiet time defers the occurrence without consuming delivery attempts");
                checks += 1;
            }

            // 12. Expired pre-send lease recovers with a new fencing token
            {
                clean_outbox(&db).await?;
                insert_notice(&db, "claim_cancelled", &teacher).await?;
                let stale = lease_one(&db).await?;
                let stale_id = stale["id"].as_str().expect("stale id");
                db.sql(&format!(
                    "update private.notification_email_outbox set lease_until=now()-interval '1 second' where id={}",
                    q(stale_id)
                ))
                .await?;
                let current = lease_one(&db).await?;
                assert_eq!(stale["id"], current["id"]);
                assert_ne!(stale["lease_token"], current["lease_token"]);
                assert_eq!(prepare_lease(&db, &stale).await?, Value::Null);
                assert_eq!(finish_lease(&db, &stale, "accepted", None).await?, json!(false));
                assert!(!prepare_lease(&db, &current).await?.is_null());
                assert_eq!(
                    finish_lease(&db, &current, "accepted", None).await?,
                    json!(true)
                );
                println!("PASS Expired pre-send lease recovers with a new fencing token");
                checks += 1;
            }

            // 13. Expired sending lease becomes uncertain and is never automatically resent
            {
                clean_outbox(&db).await?;
                insert_notice(&db, "claim_cancelled", &teacher).await?;
                let lease = lease_one(&db).await?;
                let lease_id = lease["id"].as_str().expect("lease id");
                assert!(!prepare_lease(&db, &lease).await?.is_null());
                db.sql(&format!(
                    "update private.notification_email_outbox set lease_until=now()-interval '1 second' where id={}",
                    q(lease_id)
                ))
                .await?;
                assert_eq!(finish_lease(&db, &lease, "accepted", None).await?, json!(false));
                assert_eq!(
                    service(&db, "lease_notification_emails", &[]).await?,
                    json!([])
                );
                assert_eq!(outbox_state(&db, lease_id).await?["state"], "uncertain");
                assert_eq!(finish_lease(&db, &lease, "retry", None).await?, json!(false));
                println!("PASS Expired sending lease becomes uncertain and is never automatically resent");
                checks += 1;
            }

            // 14. Safe retries back off, retain Message-ID and stop after five attempts
            {
                clean_outbox(&db).await?;
                insert_notice(&db, "claim_cancelled", &teacher).await?;
                let mut first_message: Option<String> = None;
                for attempt in 1..=5_i64 {
                    let lease = lease_one(&db).await?;
                    let lease_id = lease["id"].as_str().expect("lease id");
                    let payload = prepare_lease(&db, &lease).await?;
                    let msg_id = payload["message_id"]
                        .as_str()
                        .ok_or_else(|| QaError::new("payload missing message_id"))?
                        .to_owned();
                    let expected_msg = first_message.get_or_insert_with(|| msg_id.clone());
                    assert_eq!(&msg_id, expected_msg);
                    assert_eq!(
                        finish_lease(&db, &lease, "retry", Some("smtp_connect_failed")).await?,
                        json!(true)
                    );
                    assert_eq!(
                        finish_lease(&db, &lease, "retry", Some("smtp_connect_failed")).await?,
                        json!(true)
                    );
                    let row = outbox_state(&db, lease_id).await?;
                    assert_eq!(row["attempts"], attempt);
                    assert_eq!(
                        row["state"],
                        if attempt == 5 { "failed" } else { "pending" }
                    );
                    assert_eq!(
                        service(&db, "lease_notification_emails", &[]).await?,
                        json!([])
                    );
                    if attempt < 5 {
                        let available_at = row["available_at"]
                            .as_str()
                            .ok_or_else(|| QaError::new("row missing available_at"))?;
                        assert!(parse_timestamp_ms(available_at)? > now_ms() + 20_000);
                        db.sql(&format!(
                            "update private.notification_email_outbox set available_at=now() where id={}",
                            q(lease_id)
                        ))
                        .await?;
                    }
                }
                println!("PASS Safe retries back off, retain Message-ID and stop after five attempts");
                checks += 1;
            }

            // 15. Explicit uncertainty and permanent rejection are terminal; raw errors are rejected
            {
                for outcome in ["uncertain", "failed"] {
                    clean_outbox(&db).await?;
                    insert_notice(&db, "claim_cancelled", &teacher).await?;
                    let lease = lease_one(&db).await?;
                    let lease_id = lease["id"].as_str().expect("lease id");
                    prepare_lease(&db, &lease).await?;
                    assert_rejects_match(
                        finish_lease(
                            &db,
                            &lease,
                            outcome,
                            Some("private smtp error with email@example.invalid"),
                        )
                        .await,
                        "22023",
                    );
                    assert_eq!(
                        finish_lease(&db, &lease, outcome, Some("smtp_rejected")).await?,
                        json!(true)
                    );
                    assert_eq!(outbox_state(&db, lease_id).await?["state"], outcome);
                    assert_eq!(
                        service(&db, "lease_notification_emails", &[]).await?,
                        json!([])
                    );
                }
                println!("PASS Explicit uncertainty and permanent rejection are terminal; raw errors are rejected");
                checks += 1;
            }

            // 16. Scheduled reminders generate current opted-in sessions/contracts once, with stale reminders suppressed
            {
                clean_outbox(&db).await?;
                let due_session = random_uuid();
                let due_contract = random_uuid();
                let seed_session = |id: String, who: String, start: &'static str, released: bool| {
                    let db_c = db.clone();
                    async move {
                        let job = random_uuid();
                        let claim = random_uuid();
                        let released_sql = if released { "now()" } else { "null" };
                        db_c.sql(&format!(
                            "insert into public.jobs(id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms) values({j},'Fictional scheduled reminder','Fictional client','online','filled',100,'EUR','fixed_total',100,'Fictional terms');\n\
                             insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,currency,rate_unit,total_amount,terms,terms_version) values({c},{j},{w},{ik},100,'EUR','fixed_total',100,'Fictional terms',1);\n\
                             insert into public.assignment_sessions(id,claim_id,lecturer_id,starts_at,ends_at,released_at) values({i},{c},{w},{start},{start}+interval '1 hour',{rel});",
                            j = q(&job),
                            c = q(&claim),
                            w = q(&who),
                            ik = q(&random_uuid()),
                            i = q(&id),
                            start = start,
                            rel = released_sql,
                        ))
                        .await
                    }
                };
                seed_session(
                    due_session.clone(),
                    teacher.clone(),
                    "now()+interval '2 hours'",
                    false,
                )
                .await?;
                seed_session(
                    random_uuid(),
                    teacher.clone(),
                    "now()+interval '26 hours'",
                    false,
                )
                .await?;
                seed_session(
                    random_uuid(),
                    teacher.clone(),
                    "now()+interval '4 hours'",
                    true,
                )
                .await?;
                seed_session(
                    random_uuid(),
                    peer.clone(),
                    "now()+interval '2 hours'",
                    false,
                )
                .await?;
                db.sql(&format!(
                    "insert into public.contracts(id,user_id,status,effective_from,expires_at,version,title,revoked_at) values\n\
                     ({dc},{t},'active',now()-interval '1 day',now()+interval '29 days',800,'PRIVATE fictional expiring agreement',null),\n\
                     ({c1},{t},'active',now()-interval '1 day',now()+interval '31 days',801,'Outside horizon',null),\n\
                     ({c2},{t},'active',now()-interval '1 day',now()+interval '10 days',802,'Revoked agreement',now()),\n\
                     ({c3},{p},'active',now()-interval '1 day',now()+interval '5 days',800,'Peer private agreement',null)",
                    dc = q(&due_contract),
                    t = q(&teacher),
                    c1 = q(&random_uuid()),
                    c2 = q(&random_uuid()),
                    c3 = q(&random_uuid()),
                    p = q(&peer),
                ))
                .await?;
                assert_eq!(
                    service(&db, "refresh_notification_reminders", &[]).await?,
                    json!(2)
                );
                assert_eq!(
                    service(&db, "refresh_notification_reminders", &[]).await?,
                    json!(0)
                );
                let queued = db
                    .sql_json("select jsonb_agg(n.resource_id order by n.resource_id) from private.notification_email_outbox o join public.notifications n on n.id=o.notification_id")
                    .await?;
                let mut queued_ids: Vec<String> = queued
                    .as_array()
                    .ok_or_else(|| QaError::new("queued not an array"))?
                    .iter()
                    .map(|v| {
                        v.as_str()
                            .map(str::to_owned)
                            .ok_or_else(|| QaError::new("queued item not string"))
                    })
                    .collect::<Result<_, _>>()?;
                queued_ids.sort();
                let mut expected_ids = vec![due_session.clone(), due_contract.clone()];
                expected_ids.sort();
                assert_eq!(queued_ids, expected_ids);

                let leases = service(&db, "lease_notification_emails", &[]).await?;
                let leases_arr = leases
                    .as_array()
                    .ok_or_else(|| QaError::new("leases not an array"))?;
                assert_eq!(leases_arr.len(), 2);
                db.sql(&format!(
                    "update public.assignment_sessions set released_at=now() where id={};update public.contracts set revoked_at=now() where id={}",
                    q(&due_session),
                    q(&due_contract)
                ))
                .await?;
                for lease in leases_arr {
                    let lease_id = lease["id"].as_str().expect("lease id");
                    assert_eq!(prepare_lease(&db, lease).await?, Value::Null);
                    assert_eq!(outbox_state(&db, lease_id).await?["state"], "suppressed");
                }
                assert_rejects_match(
                    service(&db, "refresh_notification_reminders", &["101".to_owned()]).await,
                    "22023",
                );
                println!("PASS Scheduled reminders generate current opted-in sessions/contracts once, with stale reminders suppressed");
                checks += 1;
            }

            // 17. Deleted notices and opted-out accounts cannot leave sendable stale deliveries
            {
                clean_outbox(&db).await?;
                let id = insert_notice(&db, "claim_cancelled", &teacher).await?;
                let lease = lease_one(&db).await?;
                db.sql(&format!("delete from public.notifications where id={}", q(&id)))
                    .await?;
                assert_eq!(prepare_lease(&db, &lease).await?, Value::Null);
                assert_eq!(finish_lease(&db, &lease, "accepted", None).await?, json!(false));
                assert_eq!(
                    service(&db, "lease_notification_emails", &[]).await?,
                    json!([])
                );
                db.sql(&format!(
                    "update public.profiles set active=false where id={}",
                    q(&teacher)
                ))
                .await?;
                assert_rejects_match(
                    user_rpc(&db, &teacher, "delivery_preferences", &[]).await,
                    "42501",
                );
                insert_notice(&db, "claim_cancelled", &teacher).await?;
                assert_eq!(
                    service(&db, "lease_notification_emails", &[]).await?,
                    json!([])
                );
                println!("PASS Deleted notices and opted-out accounts cannot leave sendable stale deliveries");
                checks += 1;
            }

            println!("{checks} notification delivery SQL groups passed.");
            Ok(())
        },
    )
    .await
    .expect("db_notification_delivery failed");
}
