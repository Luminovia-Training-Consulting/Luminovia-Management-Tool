//! Ported from `scripts/attention-db-tests.mjs`.
//! Real disposable PostgreSQL: daily quiet hours affect attention, not receipts.

use crate::qa::QaError;
use crate::qa::contracts::assert_lms_response;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;
use serde_json::{Value, json};

async fn rpc(db: &TestDatabase, who: &str, name: &str, args: &[String]) -> Result<Value, QaError> {
    let result = db
        .actor_json(who, &format!("select public.{name}({})", args.join(",")))
        .await?;
    assert_lms_response(name, &result)?;
    Ok(result)
}

fn defaults(enabled: bool) -> Value {
    json!({
        "enabled": enabled,
        "start_time": "22:00",
        "end_time": "07:00",
        "time_zone": "UTC",
    })
}

async fn save(
    db: &TestDatabase,
    who: &str,
    payload: &Value,
    version: i64,
) -> Result<Value, QaError> {
    rpc(
        db,
        who,
        "save_attention_preferences",
        &[
            format!("{}::jsonb", q(&payload.to_string())),
            version.to_string(),
        ],
    )
    .await
}

#[tokio::test]
async fn db_attention() {
    if !crate::qa::require_portal_test_mode("db_attention") {
        return;
    }

    with_default_test_database("attention_test", |db| async move {
        let teacher = random_uuid();
        let peer = random_uuid();
        let administrator = random_uuid();

        let users_values = [&teacher, &peer, &administrator]
            .iter()
            .map(|id| format!("({},{})", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "insert into auth.users(id, email)
               values {users_values};
    insert into public.user_roles(user_id, role)
    values ({}, 'lecturer'),
           ({}, 'lecturer'),
           ({}, 'admin');
    update public.profiles
    set time_zone='Australia/Brisbane'
    where id = {};",
            q(&teacher),
            q(&peer),
            q(&administrator),
            q(&teacher),
        ))
        .await?;

        let mut checks: usize = 0;

        // 1. Unconfigured quiet hours follow the own profile zone without writing or changing category preferences
        {
            assert_eq!(
                rpc(&db, &teacher, "attention_preferences", &[]).await?,
                json!({
                    "enabled": false,
                    "start_time": "22:00",
                    "end_time": "07:00",
                    "time_zone": "Australia/Brisbane",
                    "version": 0,
                })
            );
            assert_eq!(
                db.sql("select count(*) from private.attention_preferences")
                    .await?,
                "0"
            );
            assert_eq!(
                rpc(&db, &teacher, "notification_preferences", &[]).await?,
                json!({
                    "chat": true,
                    "forum": true,
                    "events": true,
                    "invoices": true,
                    "job_updates": true,
                    "reminders": true,
                    "version": 1,
                })
            );
            println!(
                "PASS Unconfigured quiet hours follow the own profile zone without writing or changing category preferences"
            );
            checks += 1;
        }

        // 2. Real IANA wall-clock boundaries handle overnight, day windows and both DST folds
        {
            let cases = [
                ("2026-11-15T12:00:00Z", "Australia/Brisbane", 1320, 420, true),
                ("2026-11-15T21:00:00Z", "Australia/Brisbane", 1320, 420, false),
                ("2026-11-15T02:00:00Z", "Australia/Brisbane", 1320, 420, false),
                ("2026-11-15T10:00:00Z", "UTC", 600, 720, true),
                ("2026-11-15T12:00:00Z", "UTC", 600, 720, false),
                ("2026-03-29T00:59:00Z", "Europe/Berlin", 120, 180, false),
                ("2026-03-29T01:00:00Z", "Europe/Berlin", 120, 180, false),
                ("2026-03-29T01:00:00Z", "Europe/Berlin", 90, 210, true),
                ("2026-10-25T00:30:00Z", "Europe/Berlin", 135, 165, true),
                ("2026-10-25T01:30:00Z", "Europe/Berlin", 135, 165, true),
                ("2026-10-25T01:45:00Z", "Europe/Berlin", 135, 165, false),
            ];
            for (at, zone, start, end, expected) in cases {
                assert_eq!(
                    db.sql(&format!(
                        "select private.attention_is_quiet({},{},{start},{end})",
                        q(at),
                        q(zone),
                    ))
                    .await?,
                    if expected { "t" } else { "f" }
                );
            }
            let err = db
                .sql("select private.attention_is_quiet('infinity','UTC',0,60)")
                .await
                .expect_err("expected 22023");
            assert!(err.matches("22023"), "unexpected error: {err}");
            println!(
                "PASS Real IANA wall-clock boundaries handle overnight, day windows and both DST folds"
            );
            checks += 1;
        }

        // 3. Closed typed payloads reject forged owners, invalid clocks/zones and equal endpoints atomically
        {
            let invalid_payloads = [
                json!({ "enabled": true, "start_time": "22:00", "end_time": "07:00", "time_zone": "UTC", "user_id": peer }),
                json!({ "enabled": "true", "start_time": "22:00", "end_time": "07:00", "time_zone": "UTC" }),
                json!({ "enabled": true, "start_time": "24:00", "end_time": "07:00", "time_zone": "UTC" }),
                json!({ "enabled": true, "start_time": "22:00", "end_time": "7:00", "time_zone": "UTC" }),
                json!({ "enabled": true, "start_time": "22:00", "end_time": "07:00", "time_zone": "Not/AZone" }),
                json!({ "enabled": true, "start_time": "22:00", "end_time": "22:00", "time_zone": "UTC" }),
                json!({ "enabled": true, "start_time": "22:00", "end_time": "07:00", "time_zone": null }),
            ];
            for payload in &invalid_payloads {
                let err = save(&db, &teacher, payload, 0)
                    .await
                    .expect_err("expected 22023");
                assert!(err.matches("22023"), "unexpected error: {err}");
            }
            let err = save(&db, &teacher, &defaults(true), -1)
                .await
                .expect_err("expected 22023");
            assert!(err.matches("22023"), "unexpected error: {err}");
            let err = save(&db, &teacher, &defaults(true), 99)
                .await
                .expect_err("expected PT409");
            assert!(err.matches("PT409"), "unexpected error: {err}");

            assert_eq!(
                rpc(&db, &teacher, "attention_preferences", &[]).await?["version"],
                0
            );
            assert_eq!(
                db.sql("select count(*) from private.attention_preferences")
                    .await?,
                "0"
            );
            println!(
                "PASS Closed typed payloads reject forged owners, invalid clocks/zones and equal endpoints atomically"
            );
            checks += 1;
        }

        // 4. Concurrent first saves have one winner instead of a missing-row lock race
        {
            let first_payload = defaults(true);
            let second_payload = json!({
                "enabled": true,
                "start_time": "22:00",
                "end_time": "06:00",
                "time_zone": "UTC",
            });
            let (r1, r2) = tokio::join!(
                save(&db, &teacher, &first_payload, 0),
                save(&db, &teacher, &second_payload, 0),
            );
            let results = [r1, r2];
            assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
            let rejected = results
                .into_iter()
                .find_map(Result::err)
                .expect("expected one rejection");
            assert!(
                rejected.matches("PT409"),
                "expected PT409, got {rejected}"
            );
            assert_eq!(
                rpc(&db, &teacher, "attention_preferences", &[]).await?["version"],
                1
            );
            assert_eq!(
                rpc(&db, &peer, "attention_preferences", &[]).await?["version"],
                0
            );
            println!(
                "PASS Concurrent first saves have one winner instead of a missing-row lock race"
            );
            checks += 1;
        }

        // 5. Private preference ledgers are not directly writable/readable; admin still only reads own settings
        {
            for who in [&teacher, &peer, &administrator] {
                let err = db
                    .actor(who, "select * from private.attention_preferences")
                    .await
                    .expect_err("expected permission denied");
                assert!(
                    err.matches("permission denied"),
                    "expected permission denied, got {err}"
                );
                let err = db
                    .actor(who, "select private.attention_is_quiet(now(),'UTC',0,60)")
                    .await
                    .expect_err("expected permission denied");
                assert!(
                    err.matches("permission denied"),
                    "expected permission denied, got {err}"
                );
            }
            assert_eq!(
                rpc(&db, &administrator, "attention_preferences", &[]).await?["version"],
                0
            );
            assert_eq!(
                db.sql(
                    "select count(*) from pg_proc p join pg_namespace n on n.oid=p.pronamespace where n.nspname in('public','private') and has_function_privilege('anon',p.oid,'EXECUTE') and p.oid not in(to_regprocedure('public.require_portal_access()'),to_regprocedure('private.require_portal_access()'),to_regprocedure('public.installation_capabilities()'),to_regprocedure('private.installation_capability_projection()'),coalesce(to_regprocedure('public.academy_public_branding()')::oid,0),coalesce(to_regprocedure('private.academy_public_branding()')::oid,0),coalesce(to_regprocedure('public.academy_public_brand_links()')::oid,0),coalesce(to_regprocedure('private.academy_public_brand_links()')::oid,0),coalesce(to_regprocedure('public.academy_public_logo()')::oid,0),coalesce(to_regprocedure('private.academy_public_logo()')::oid,0),coalesce(to_regprocedure('public.academy_pwa_icon()')::oid,0),coalesce(to_regprocedure('private.academy_pwa_icon()')::oid,0))"
                )
                .await?,
                "0"
            );
            println!(
                "PASS Private preference ledgers are not directly writable/readable; admin still only reads own settings"
            );
            checks += 1;
        }

        let critical = [random_uuid(), random_uuid(), random_uuid()];

        // 6. Quiet attention excludes optional badges while preserving every inbox item and critical receipt
        {
            let room = random_uuid();
            let messages: Vec<String> = (0..17).map(|_| random_uuid()).collect();
            let optional = messages
                .iter()
                .map(|id| format!("({},'chat_message',{})", q(&teacher), q(id)))
                .collect::<Vec<_>>()
                .join(",");
            let mut dm_pair = [teacher.clone(), peer.clone()];
            dm_pair.sort();
            let dm_key = dm_pair.join(":");
            let msg_values = messages
                .iter()
                .map(|id| {
                    format!(
                        "({},{},{},'Fictional optional chat',{},'fixture')",
                        q(id),
                        q(&room),
                        q(&teacher),
                        q(&random_uuid())
                    )
                })
                .collect::<Vec<_>>()
                .join(",");
            let crit_kinds = ["claim_confirmed", "claim_cancelled", "contract_available"];
            let crit_values = critical
                .iter()
                .enumerate()
                .map(|(i, id)| {
                    format!(
                        "({},{},{},{})",
                        q(id),
                        q(&teacher),
                        q(crit_kinds[i]),
                        q(&random_uuid())
                    )
                })
                .collect::<Vec<_>>()
                .join(",");

            db.sql(&format!(
                "insert into public.chat_rooms(id,kind,owner_id,dm_key)
      values({},'dm',{},{});
      insert into public.chat_members(room_id,user_id)
      values({},{}),({},{});
      insert into public.messages(id,room_id,sender_id,body,client_id,request_hash)
      values{msg_values};
      insert into public.notifications(user_id,kind,resource_id) values{optional};
      insert into public.notifications(id,user_id,kind,resource_id) values{crit_values};
      insert into public.notifications(user_id,kind,resource_id) values({},'claim_confirmed',{});",
                q(&room),
                q(&teacher),
                q(&dm_key),
                q(&room),
                q(&teacher),
                q(&room),
                q(&peer),
                q(&peer),
                q(&random_uuid()),
            ))
            .await?;

            let minute: i64 = db
                .sql("select extract(hour from now() at time zone 'UTC')::integer*60+extract(minute from now() at time zone 'UTC')::integer")
                .await?
                .parse()
                .map_err(|_| QaError::new("failed to parse UTC minute"))?;
            let clock = |value: i64| format!("{:02}:{:02}", value / 60, value % 60);

            let current = save(
                &db,
                &teacher,
                &json!({
                    "enabled": true,
                    "start_time": clock((minute + 1435) % 1440),
                    "end_time": clock((minute + 5) % 1440),
                    "time_zone": "UTC",
                }),
                1,
            )
            .await?;
            assert_eq!(current["version"], 2);

            let inbox = rpc(
                &db,
                &teacher,
                "notification_inbox",
                &[
                    "false".to_owned(),
                    "null".to_owned(),
                    "null".to_owned(),
                    "8".to_owned(),
                ],
            )
            .await?;
            assert_eq!(inbox["items"].as_array().unwrap().len(), 8);
            assert_eq!(inbox["unread_count"], 20);
            assert_eq!(inbox["quiet_active"], true);
            assert_eq!(inbox["attention_count"], 3);
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.notifications where user_id={}",
                    q(&teacher)
                ))
                .await?,
                "20"
            );

            rpc(
                &db,
                &teacher,
                "mark_notifications",
                &[
                    format!("array[{}::uuid]", q(&critical[0])),
                    "null".to_owned(),
                    "true".to_owned(),
                ],
            )
            .await?;
            let read = rpc(&db, &teacher, "notification_inbox", &[]).await?;
            assert_eq!(read["attention_count"], 2);
            assert_eq!(read["unread_count"], 19);
            assert_eq!(
                rpc(&db, &administrator, "notification_inbox", &[]).await?["unread_count"],
                0
            );
            println!(
                "PASS Quiet attention excludes optional badges while preserving every inbox item and critical receipt"
            );
            checks += 1;
        }

        // 7. The original four-flag API keeps its own version and still suppresses chat but retains mandatory receipts
        {
            let notif_prefs = json!({
                "chat": false,
                "forum": true,
                "job_updates": true,
                "reminders": true,
            });
            rpc(
                &db,
                &teacher,
                "save_notification_preferences",
                &[
                    format!("{}::jsonb", q(&notif_prefs.to_string())),
                    "1".to_owned(),
                ],
            )
            .await?;
            assert_eq!(
                rpc(&db, &teacher, "attention_preferences", &[]).await?["version"],
                2
            );
            db.sql(&format!(
                "insert into public.notifications(user_id,kind,resource_id) values({},'chat_message',{}),({},'contract_available',{})",
                q(&teacher),
                q(&random_uuid()),
                q(&teacher),
                q(&random_uuid()),
            ))
            .await?;
            let inbox = rpc(&db, &teacher, "notification_inbox", &[]).await?;
            assert_eq!(inbox["attention_count"], 3);
            assert_eq!(inbox["unread_count"], 20);
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.notifications where user_id={}",
                    q(&teacher)
                ))
                .await?,
                "21"
            );
            assert_eq!(
                rpc(&db, &teacher, "notification_preferences", &[]).await?["version"],
                2
            );
            println!(
                "PASS The original four-flag API keeps its own version and still suppresses chat but retains mandatory receipts"
            );
            checks += 1;
        }

        // 8. Stale later writes leave the saved zone/window untouched and disabling restores the complete counter
        {
            let current = rpc(&db, &teacher, "attention_preferences", &[]).await?;
            let err = save(&db, &teacher, &defaults(false), 1)
                .await
                .expect_err("expected PT409");
            assert!(err.matches("PT409"), "unexpected error: {err}");
            assert_eq!(
                rpc(&db, &teacher, "attention_preferences", &[]).await?,
                current
            );
            save(
                &db,
                &teacher,
                &json!({
                    "enabled": false,
                    "start_time": "22:00",
                    "end_time": "07:00",
                    "time_zone": "Australia/Brisbane",
                }),
                2,
            )
            .await?;
            let inbox = rpc(&db, &teacher, "notification_inbox", &[]).await?;
            assert_eq!(inbox["quiet_active"], false);
            assert!(inbox.get("attention_count").is_none());
            assert_eq!(inbox["unread_count"], 20);
            println!(
                "PASS Stale later writes leave the saved zone/window untouched and disabling restores the complete counter"
            );
            checks += 1;
        }

        // 9. Existing-token suspension removes all attention reads/writes immediately
        {
            db.sql(&format!(
                "update public.profiles set active=false where id={}",
                q(&teacher)
            ))
            .await?;
            let err = rpc(&db, &teacher, "attention_preferences", &[])
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "unexpected error: {err}");
            let err = rpc(&db, &teacher, "notification_inbox", &[])
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "unexpected error: {err}");
            let err = save(&db, &teacher, &defaults(true), 3)
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "unexpected error: {err}");
            assert_eq!(
                rpc(&db, &peer, "attention_preferences", &[]).await?["version"],
                0
            );
            println!(
                "PASS Existing-token suspension removes all attention reads/writes immediately"
            );
            checks += 1;
        }

        println!(
            "{checks} attention PostgreSQL checks passed (actual timezone/DST, privacy, CAS and retained inbox)."
        );
        Ok(())
    })
    .await
    .expect("db_attention failed");
}
