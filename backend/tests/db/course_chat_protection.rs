//! Verify course-wide chat protection and current authority in isolated fictional installations.
//!
//! Ported from `scripts/course-chat-protection-db-tests.mjs`.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::academy::{format_utc_millis, now_ms};
use crate::qa::contracts::ContractValidator;
use crate::qa::db::{q, with_default_test_database};
use crate::qa::util::random_uuid;

fn gate(endpoint: &str, method: &str) -> String {
    format!(
        "set local request.path = {}; set local request.method = {}; select public.require_portal_access();",
        q(&format!("/rpc/{endpoint}")),
        q(method),
    )
}

fn day_offset(now: i64, offset: i64) -> Result<String, QaError> {
    format_utc_millis(now + offset * 86_400_000)
}

fn assert_rejects_match<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err("expected SQL/RPC rejection");
    assert!(
        err.matches(pattern),
        "expected error matching '{pattern}', got {err}"
    );
}

async fn run_course_chat_protection_edition(edition: &str) -> Result<(), QaError> {
    let edition_owned = edition.to_owned();
    with_default_test_database("course_chat_guards", move |db| async move {
        let edition = edition_owned.as_str();
        let release = "a".repeat(40);
        let installation = random_uuid();
        let admin = random_uuid();
        let direct_peer = random_uuid();
        let client = random_uuid();
        let foreign = random_uuid();
        let learner = random_uuid();
        let company = random_uuid();
        let other = random_uuid();
        let template = random_uuid();
        let course = random_uuid();
        let sibling = random_uuid();
        let separate = random_uuid();
        let room = random_uuid();
        let linked_room = random_uuid();
        let separate_room = random_uuid();
        let direct_room = random_uuid();

        if edition != "internal" {
            let now = now_ms();
            let terms = json!({
                "installation_id": installation,
                "edition": edition,
                "release_commit": release,
                "issued_at": day_offset(now, -2)?,
                "starts_at": day_offset(now, -1)?,
                "expires_at": day_offset(now, 3)?,
                "grace_until": day_offset(now, 5)?,
                "modules": ["lms"],
                "limits": {
                    "seat_count": 10,
                    "storage_bytes": 100000,
                    "api_requests_per_minute": 30,
                },
            });
            let terms_json = serde_json::to_string(&terms)?;
            db.sql(&format!(
                "\n        select private.provision_customer_installation({},{});\n        select private.apply_verified_installation_licence({}::jsonb);\n        select private.configure_academy_course_access({},{},true);\n      ",
                q(&installation),
                q(edition),
                q(&terms_json),
                q(&installation),
                q(&release),
            ))
            .await?;
        }

        db.sql(&format!(
            "\n      insert into auth.users(id,email,email_confirmed_at) values\n        ({},'chat-admin@example.invalid',now()),\n        ({},'chat-peer@example.invalid',now()),\n        ({},'chat-client@example.invalid',now()),\n        ({},'chat-foreign@example.invalid',now()),\n        ({},'chat-learner@example.invalid',now());\n      insert into public.user_roles(user_id,role) values\n        ({},'admin'),({},'lecturer'),({},'client'),({},'client'),({},'participant');\n      insert into public.organisations(id,name) values ({},'Fictional company'),({},'Other fictional company');\n      insert into public.client_organisation_memberships(user_id,organisation_id)\n        values ({},{}),({},{});\n      insert into public.course_templates(id,title) values ({},'Fictional course');\n      insert into public.course_runs(id,template_id,organisation_id) values\n        ({},{},{}),({},{},{}),({},{},{});\n      insert into private.company_premium_settings(organisation_id,enabled)\n        values ({},true),({},true) on conflict(organisation_id) do update set enabled = true;\n      insert into public.chat_rooms(id,kind,course_run_id,title) values\n        ({},'participant_course',{},'Fictional room'),\n        ({},'participant_course',{},'Linked room'),\n        ({},'participant_course',{},'Independent room');\n      insert into public.chat_rooms(id,kind,dm_key) values ({},'dm',{});\n      insert into public.chat_members(room_id,user_id) values\n        ({},{}),({},{}),({},{}),\n        ({},{}),({},{});\n    ",
            q(&admin),
            q(&direct_peer),
            q(&client),
            q(&foreign),
            q(&learner),
            q(&admin),
            q(&direct_peer),
            q(&client),
            q(&foreign),
            q(&learner),
            q(&company),
            q(&other),
            q(&client),
            q(&company),
            q(&foreign),
            q(&other),
            q(&template),
            q(&course),
            q(&template),
            q(&company),
            q(&sibling),
            q(&template),
            q(&company),
            q(&separate),
            q(&template),
            q(&other),
            q(&company),
            q(&other),
            q(&room),
            q(&course),
            q(&linked_room),
            q(&sibling),
            q(&separate_room),
            q(&separate),
            q(&direct_room),
            q(&random_uuid()),
            q(&room),
            q(&admin),
            q(&linked_room),
            q(&admin),
            q(&separate_room),
            q(&admin),
            q(&direct_room),
            q(&admin),
            q(&direct_room),
            q(&direct_peer),
        ))
        .await?;

        let read = |who: &str, target: Option<&str>| {
            let db = db.clone();
            let who = who.to_owned();
            let target_sql = target.map_or_else(|| "null".to_owned(), q);
            async move {
                let value = db
                    .actor_json(
                        &who,
                        &format!(
                            "{}select public.course_chat_protection({target_sql})",
                            gate("course_chat_protection", "POST")
                        ),
                    )
                    .await?;
                ContractValidator::portal().validate_rpc_response(
                    "course_chat_protection",
                    200,
                    &value,
                )?;
                Ok::<Value, QaError>(value)
            }
        };

        let toggle = |who: &str, global: bool, enabled: bool, revision: i64, target: Option<&str>| {
            let db = db.clone();
            let who = who.to_owned();
            let target_sql = target.map_or_else(|| "null".to_owned(), q);
            async move {
                let value = db
                    .actor_json(
                        &who,
                        &format!(
                            "{}select public.set_course_chat_protection({target_sql},{global},{enabled},{revision})",
                            gate("set_course_chat_protection", "POST")
                        ),
                    )
                    .await?;
                ContractValidator::portal().validate_rpc_response(
                    "set_course_chat_protection",
                    200,
                    &value,
                )?;
                Ok::<Value, QaError>(value)
            }
        };

        let send = |target: &str, request: String, content: &str, raw: bool| {
            let db = db.clone();
            let endpoint = if raw || target == direct_room {
                "send_message"
            } else {
                "send_course_chat_message"
            };
            let stmt = format!(
                "{}select public.{endpoint}({},{},{})",
                gate(endpoint, "POST"),
                q(target),
                q(content),
                q(&request),
            );
            let admin_id = admin.clone();
            async move { db.actor(&admin_id, &stmt).await }
        };

        let off = json!({ "enabled": false, "version": 0 });
        let on = json!({ "enabled": true, "version": 1 });

        assert_eq!(
            read(&admin, Some(&course)).await?,
            json!({
                "global": off,
                "company": off,
                "global_enforced": false,
                "can_write": true,
            })
        );
        assert_eq!(
            read(&client, Some(&course)).await?,
            json!({
                "global": Value::Null,
                "company": off,
                "global_enforced": false,
                "can_write": true,
            })
        );
        assert_rejects_match(read(&learner, Some(&course)).await, "42501");
        assert_rejects_match(read(&foreign, Some(&course)).await, "42501");
        assert_rejects_match(read(&client, None).await, "42501");
        assert_rejects_match(toggle(&client, true, true, 0, Some(&course)).await, "42501");
        assert_rejects_match(
            toggle(&foreign, false, true, 0, Some(&course)).await,
            "42501",
        );

        // The internal LMS requires an unambiguous company. Dedicated editions
        // keep their per-company checks and existing licence boundary.
        db.sql(&format!(
            "insert into public.client_organisation_memberships(user_id, organisation_id)\n      values ({}, {})",
            q(&client),
            q(&other),
        ))
        .await?;
        for target in [&course, &separate] {
            if edition == "internal" {
                assert_rejects_match(read(&client, Some(target)).await, "42501");
                assert_rejects_match(toggle(&client, false, true, 0, Some(target)).await, "42501");
            } else {
                assert_eq!(read(&client, Some(target)).await?["company"], off);
                assert_eq!(
                    toggle(&client, false, false, 0, Some(target)).await?["company"],
                    off
                );
            }
            assert_eq!(read(&admin, Some(target)).await?["company"], off);
        }
        db.sql(&format!(
            "update public.client_organisation_memberships set removed_at=now()\n      where user_id={} and organisation_id={}",
            q(&client),
            q(&other),
        ))
        .await?;
        assert_eq!(read(&client, Some(&course)).await?["company"], off);
        assert_rejects_match(read(&client, Some(&separate)).await, "42501");

        for role in ["anon", "service_role"] {
            assert_rejects_match(
                db.sql(&format!(
                    "begin; set local role {role}; select public.course_chat_protection(); commit;"
                ))
                .await,
                "42501",
            );
        }
        assert_eq!(
            toggle(&client, false, true, 0, Some(&course)).await?["company"]["version"],
            1
        );
        assert_eq!(
            toggle(&client, false, true, 0, Some(&course)).await?["company"],
            on
        );
        assert_rejects_match(
            toggle(&client, false, false, 0, Some(&course)).await,
            "PT409",
        );
        assert_eq!(read(&client, Some(&sibling)).await?["company"], on);
        assert_eq!(read(&foreign, Some(&separate)).await?["company"], off);

        let first_request = random_uuid();
        let first = send(&room, first_request.clone(), "Fictional course message", false).await?;
        let stored_body = db
            .sql(&format!("select body from public.messages where id={}", q(&first)))
            .await?;
        assert!(
            stored_body.starts_with("chat-v1:"),
            "expected chat-v1: prefix, got {stored_body}"
        );
        assert_ne!(stored_body, "Fictional course message");

        let authorized_history = db
            .actor_json(
                &admin,
                &format!(
                    "{}select public.course_chat_messages({},null,null,50)",
                    gate("course_chat_messages", "POST"),
                    q(&room),
                ),
            )
            .await?;
        let history_items = authorized_history
            .as_array()
            .ok_or_else(|| QaError::new("course_chat_messages must return array"))?;
        assert!(history_items.iter().any(|message| {
            message["id"].as_str() == Some(first.as_str())
                && message["body"].as_str() == Some("Fictional course message")
        }));

        for i in 0..6 {
            let target = if i % 2 != 0 { &linked_room } else { &room };
            send(target, random_uuid(), "Fictional course message", false).await?;
        }

        let (res_room, res_linked) = tokio::join!(
            send(&room, random_uuid(), "Fictional course message", false),
            send(
                &linked_room,
                random_uuid(),
                "Parallel send",
                edition == "internal"
            ),
        );
        let competing = [res_room, res_linked];
        assert_eq!(competing.iter().filter(|r| r.is_ok()).count(), 1);
        let rejected = competing
            .into_iter()
            .find_map(Result::err)
            .expect("expected 1 PT429 rejection");
        assert!(rejected.matches("PT429"), "expected PT429, got {rejected}");

        assert_eq!(
            send(&room, first_request.clone(), "Fictional course message", false).await?,
            first
        );
        assert_rejects_match(
            send(&room, first_request, "Changed retry", false).await,
            "22023",
        );
        assert_rejects_match(
            send(&linked_room, random_uuid(), "Fictional course message", false).await,
            "PT429",
        );
        assert!(
            !send(
                &separate_room,
                random_uuid(),
                "Fictional course message",
                false
            )
            .await?
            .is_empty()
        );

        if edition == "internal" {
            assert!(
                !send(&direct_room, random_uuid(), "Fictional course message", false)
                    .await?
                    .is_empty()
            );
        } else {
            let digest = "a".repeat(64);
            let draft = db
                .actor_json(
                    &admin,
                    &format!(
                        "{}select public.reserve_academy_course_chat_file({},'fixture.txt','text/plain',8,{},{})",
                        gate("reserve_academy_course_chat_file", "POST"),
                        q(&room),
                        q(&random_uuid()),
                        q(&digest),
                    ),
                )
                .await?;
            let draft_doc_id = draft["document_id"]
                .as_str()
                .ok_or_else(|| QaError::new("missing draft.document_id"))?
                .to_owned();
            let draft_ver_id = draft["version_id"]
                .as_str()
                .ok_or_else(|| QaError::new("missing draft.version_id"))?
                .to_owned();
            let scan = |action: &str, lease: Option<&str>| {
                let db = db.clone();
                let lease_sql = lease.map_or_else(|| "null".to_owned(), q);
                let digest_sql = if action == "end" {
                    "null".to_owned()
                } else {
                    q(&digest)
                };
                let scanner_sql = if action == "clean" {
                    q("Academy file validation v1 (no malware scan)")
                } else {
                    "null".to_owned()
                };
                let stmt = format!(
                    "begin; set local role service_role; {}select public.academy_course_material_scan({},{},{},{lease_sql},{digest_sql},{scanner_sql}); commit;",
                    gate("academy_course_material_scan", "POST"),
                    q(&draft_doc_id),
                    q(&draft_ver_id),
                    q(action),
                );
                async move { db.sql(&stmt).await }
            };
            let lease = scan("begin", None).await?;
            scan("clean", Some(&lease)).await?;
            scan("end", Some(&lease)).await?;
            assert_rejects_match(
                db.actor(
                    &admin,
                    &format!(
                        "{}select public.send_course_chat_attachment({},'',{},{},{})",
                        gate("send_course_chat_attachment", "POST"),
                        q(&room),
                        q(&random_uuid()),
                        q(&draft_doc_id),
                        q(&draft_ver_id),
                    ),
                )
                .await,
                "PT429",
            );
        }

        assert_eq!(toggle(&admin, true, true, 0, None).await?["global"], on);
        assert_eq!(
            read(&foreign, Some(&separate)).await?["global_enforced"],
            true
        );
        assert_eq!(
            toggle(&client, false, false, 1, Some(&course)).await?["global_enforced"],
            true
        );
        assert_rejects_match(
            send(&room, random_uuid(), "Fictional course message", false).await,
            "PT429",
        );
        db.sql(&format!(
            "update public.messages set created_at=clock_timestamp()-interval '61 seconds' where id={}",
            q(&first)
        ))
        .await?;
        assert!(
            !send(&room, random_uuid(), "Fictional course message", false)
                .await?
                .is_empty()
        );
        assert_rejects_match(
            send(&room, random_uuid(), "Fictional course message", false).await,
            "PT429",
        );

        db.sql(&format!(
            "update public.client_organisation_memberships set removed_at=now() where user_id={}",
            q(&client)
        ))
        .await?;
        assert_rejects_match(read(&client, Some(&course)).await, "42501");
        assert_rejects_match(
            toggle(&client, false, true, 2, Some(&course)).await,
            "42501",
        );

        if edition != "internal" {
            db.sql(
                "update private.installation_verified_licence set expires_at=now()-interval '1 minute'",
            )
            .await?;
            assert_eq!(read(&admin, Some(&course)).await?["can_write"], false);
            assert_rejects_match(
                toggle(&admin, true, false, 1, Some(&course)).await,
                "42501",
            );
            assert_rejects_match(
                send(&room, random_uuid(), "Fictional course message", false).await,
                "42501",
            );
            db.sql(&format!(
                "select private.configure_academy_course_access({},{},false)",
                q(&installation),
                q(&release),
            ))
            .await?;
            assert_rejects_match(read(&admin, Some(&course)).await, "42501");
        }

        assert_eq!(
            db.sql("select count(*) from public.audit_events where action = 'course_chat.protection_changed'")
                .await?,
            "3"
        );
        assert_eq!(
            db.sql(
                "select has_table_privilege('authenticated','private.course_chat_protection_settings','select')"
            )
            .await?,
            "f"
        );

        println!(
            "PASS {edition} selective chat protection, company isolation, global precedence, concurrency, retries, retention and revocation"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn db_course_chat_protection_internal() {
    if !qa::require_portal_test_mode("db_course_chat_protection_internal") {
        return;
    }
    run_course_chat_protection_edition("internal")
        .await
        .expect("db_course_chat_protection_internal failed");
}

#[tokio::test]
async fn db_course_chat_protection_self_hosted() {
    if !qa::require_portal_test_mode("db_course_chat_protection_self_hosted") {
        return;
    }
    run_course_chat_protection_edition("customer-self-hosted")
        .await
        .expect("db_course_chat_protection_self_hosted failed");
}

#[tokio::test]
async fn db_course_chat_protection_managed() {
    if !qa::require_portal_test_mode("db_course_chat_protection_managed") {
        return;
    }
    run_course_chat_protection_edition("customer-managed")
        .await
        .expect("db_course_chat_protection_managed failed");
}
