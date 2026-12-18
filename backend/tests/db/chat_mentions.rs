//! Ported from `scripts/chat-mentions-db-tests.mjs`.
//! Real PostgreSQL mention/version/notification/ACL transactions in an owned UUID database.

use std::collections::BTreeSet;

use serde_json::Value;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::qa;
use crate::qa::QaError;
use crate::qa::contracts::ContractValidator;
use crate::qa::db::{q, with_default_test_database};
use crate::qa::util::random_uuid;

#[tokio::test]
async fn db_chat_mentions() {
    if !qa::require_portal_test_mode("db_chat_mentions") {
        return;
    }

    let checks = with_default_test_database("chat_mentions", |db| async move {
        let mut checks: usize = 0;
        let author = random_uuid();
        let target = random_uuid();
        let third = random_uuid();
        let outsider = random_uuid();
        let admin = random_uuid();
        let ids = [&author, &target, &third, &outsider, &admin];

        let user_values = ids
            .iter()
            .enumerate()
            .map(|(i, id)| format!("({},'mentions-{i}@example.invalid')", q(id)))
            .collect::<Vec<_>>()
            .join(",");
        let role_values = ids
            .iter()
            .map(|id| {
                let role = if *id == &admin { "admin" } else { "lecturer" };
                format!("({},'{role}')", q(id))
            })
            .collect::<Vec<_>>()
            .join(",");
        db.sql(&format!(
            "insert into auth.users(id, email)\n         values {user_values};\n        insert into public.user_roles(user_id, role)\n        values {role_values}"
        ))
        .await?;

        let room = db
            .actor(
                &author,
                &format!(
                    "select public.create_chat_group('Fictional mention team',array[{},{}]::uuid[],'topic')",
                    q(&target),
                    q(&third),
                ),
            )
            .await?;

        let portal = ContractValidator::portal();

        let list = |who: &str, which: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let stmt = format!(
                "select coalesce(jsonb_agg(to_jsonb(m)), '[]')\n                 from public.chat_messages_with_mentions({}) m",
                q(which)
            );
            async move {
                let val = db.actor_json(&who, &stmt).await?;
                portal.validate_rpc_response("chat_messages_with_mentions", 200, &val)?;
                val.as_array()
                    .cloned()
                    .ok_or_else(|| QaError::new("expected array from chat_messages_with_mentions"))
            }
        };

        let candidates = |who: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let stmt = format!("select public.chat_mention_candidates({})", q(&room));
            async move {
                let val = db.actor_json(&who, &stmt).await?;
                portal.validate_rpc_response("chat_mention_candidates", 200, &val)?;
                val.as_array()
                    .cloned()
                    .ok_or_else(|| QaError::new("expected array from chat_mention_candidates"))
            }
        };

        let send = |body: &str, targets: &[&str], key: &str, who: &str, which: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let targets_sql = targets.iter().map(|t| q(t)).collect::<Vec<_>>().join(",");
            let stmt = format!(
                "select public.send_message_with_mentions({},{},{},null,array[{targets_sql}]::uuid[])",
                q(which),
                q(body),
                q(key),
            );
            async move { db.actor(&who, &stmt).await }
        };

        let edit = |id: &str, body: &str, version: i64, targets: &[&str], key: &str, who: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let targets_sql = targets.iter().map(|t| q(t)).collect::<Vec<_>>().join(",");
            let stmt = format!(
                "select public.edit_message_with_mentions({},{},{version},{},array[{targets_sql}]::uuid[])",
                q(id),
                q(body),
                q(key),
            );
            async move {
                let val = db.actor_json(&who, &stmt).await?;
                portal.validate_rpc_response("edit_message_with_mentions", 200, &val)?;
                Ok::<Value, QaError>(val)
            }
        };

        let notice = |id: &str, who: &str| {
            let db = db.clone();
            let stmt = format!(
                "select coalesce(jsonb_agg(to_jsonb(n)), '[]')\n                 from public.notifications n\n                 where resource_id = {}\n                   and user_id = {}\n                   and kind = 'chat_message'",
                q(id),
                q(who),
            );
            async move {
                let val = db.sql_json(&stmt).await?;
                val.as_array()
                    .cloned()
                    .ok_or_else(|| QaError::new("expected array from notice"))
            }
        };

        // Check 1: Candidates are current authorized room members, never self or unrelated profiles
        let cand_ids: BTreeSet<String> = candidates(&author)
            .await?
            .into_iter()
            .filter_map(|x| x["user_id"].as_str().map(str::to_owned))
            .collect();
        let expected_cands: BTreeSet<String> =
            [target.clone(), third.clone()].into_iter().collect();
        assert_eq!(cand_ids, expected_cands);

        let err = candidates(&outsider)
            .await
            .expect_err("outsider candidates should fail");
        assert!(err.matches("42501"), "{err}");
        let err = send("Forbidden guessed mention", &[&outsider], &random_uuid(), &author, &room)
            .await
            .expect_err("outsider mention should fail");
        assert!(err.matches("42501"), "{err}");
        let err = send("Forbidden self mention", &[&author], &random_uuid(), &author, &room)
            .await
            .expect_err("self mention should fail");
        assert!(err.matches("22023"), "{err}");
        let err = send("Duplicate mention", &[&target, &target], &random_uuid(), &author, &room)
            .await
            .expect_err("duplicate mention should fail");
        assert!(err.matches("22023"), "{err}");
        assert_eq!(list(&author, &room).await?.len(), 0);
        checks += 1;
        println!(
            "PASS Candidates are current authorized room members, never self or unrelated profiles"
        );

        // Check 2: Actual structured send is atomic and idempotent, including the mention target list
        let key = random_uuid();
        let message = send("Fictional <script> lesson", &[&target], &key, &author, &room).await?;
        assert_eq!(
            send("Fictional <script> lesson", &[&target], &key, &author, &room).await?,
            message
        );
        let retry_receipt = db
            .sql(&format!(
                "select payload::text from private.chat_mention_requests\n                 where actor_id={} and request_id={}",
                q(&author),
                q(&key)
            ))
            .await?;
        assert!(retry_receipt.contains("chat-v1:"));
        assert!(!retry_receipt.contains("Fictional") && !retry_receipt.contains("script"));
        assert_eq!(
            db.sql(
                "select has_table_privilege('authenticated','private.chat_mention_requests','select')"
            )
            .await?,
            "f"
        );
        let err = send("Fictional <script> lesson", &[&third], &key, &author, &room)
            .await
            .expect_err("mismatched retry should fail");
        assert!(err.matches("idempotency conflict"), "{err}");
        let rows = list(&author, &room).await?;
        assert_eq!(rows.len(), 1);
        let row = &rows[0];
        assert_eq!(row["id"], message);
        assert_eq!(row["content_version"], 1);
        let mentions = row["mentions"].as_array().expect("mentions array");
        assert_eq!(mentions.len(), 1);
        assert_eq!(mentions[0]["user_id"], target);
        assert_eq!(notice(&message, &target).await?.len(), 1);
        assert_eq!(
            db.actor(
                &author,
                &format!(
                    "select count(*)\n                     from public.messages\n                     where room_id = {}",
                    q(&room)
                ),
            )
            .await?,
            "1"
        );
        checks += 1;
        println!(
            "PASS Actual structured send is atomic and idempotent, including the mention target list"
        );

        // Check 3: First mention renews an already-read general notice once, including a muted target
        let message = db
            .actor(
                &author,
                &format!(
                    "select public.send_message({},'Fictional ordinary message',{})",
                    q(&room),
                    q(&random_uuid())
                ),
            )
            .await?;
        db.sql(&format!(
            "update public.notifications\n                 set read_at='2020-01-01T00:00:00Z',\n                     created_at='2020-01-01T00:00:00Z'\n                 where resource_id = {}\n                   and user_id = {}",
            q(&message),
            q(&target)
        ))
        .await?;
        db.actor(
            &target,
            &format!("select public.mark_chat_read({},null,true)", q(&room)),
        )
        .await?;
        let before = notice(&message, &target).await?[0].clone();
        let key = random_uuid();
        let result = edit(
            &message,
            "Fictional first explicit mention",
            1,
            &[&target],
            &key,
            &author,
        )
        .await?;
        assert_eq!(result["version"], 2);
        let mut updated = notice(&message, &target).await?[0].clone();
        assert_eq!(updated["id"], before["id"]);
        assert_eq!(updated["read_at"], Value::Null);
        let updated_ts = OffsetDateTime::parse(
            updated["created_at"]
                .as_str()
                .ok_or_else(|| QaError::new("missing updated created_at"))?,
            &Rfc3339,
        )
        .map_err(|e| QaError::new(format!("invalid created_at: {e}")))?;
        let before_ts = OffsetDateTime::parse(
            before["created_at"]
                .as_str()
                .ok_or_else(|| QaError::new("missing before created_at"))?,
            &Rfc3339,
        )
        .map_err(|e| QaError::new(format!("invalid before created_at: {e}")))?;
        assert!(updated_ts > before_ts);

        db.sql(&format!(
            "update public.notifications\n                 set read_at=clock_timestamp()\n                 where id = {}",
            q(updated["id"].as_str().unwrap_or_default())
        ))
        .await?;
        updated = notice(&message, &target).await?[0].clone();
        assert_eq!(
            edit(
                &message,
                "Fictional first explicit mention",
                1,
                &[&target],
                &key,
                &author,
            )
            .await?,
            result
        );
        assert_eq!(notice(&message, &target).await?[0], updated);
        edit(
            &message,
            "Fictional same mention revised",
            2,
            &[&target],
            &random_uuid(),
            &author,
        )
        .await?;
        assert_eq!(notice(&message, &target).await?[0], updated);
        edit(
            &message,
            "Fictional mention removed",
            3,
            &[],
            &random_uuid(),
            &author,
        )
        .await?;
        edit(
            &message,
            "Fictional mention re-added",
            4,
            &[&target],
            &random_uuid(),
            &author,
        )
        .await?;
        assert_eq!(notice(&message, &target).await?[0], updated);
        assert_eq!(
            db.sql(&format!(
                "select count(*)\n                     from private.chat_mention_versions\n                     where message_id = {}\n                       and user_id = {}",
                q(&message),
                q(&target)
            ))
            .await?,
            "3"
        );
        checks += 1;
        println!(
            "PASS First mention renews an already-read general notice once, including a muted target"
        );

        // Check 4: Room mute yields to explicit mentions, global chat preferences suppress insertion and renewal
        let muted = send(
            "Fictional muted mention",
            &[&target],
            &random_uuid(),
            &author,
            &room,
        )
        .await?;
        assert_eq!(notice(&muted, &target).await?.len(), 1);
        db.sql(&format!(
            "update private.notification_preferences\n                 set chat= false\n                 where user_id = {}",
            q(&target)
        ))
        .await?;
        let off = send(
            "Fictional disabled mention",
            &[&target],
            &random_uuid(),
            &author,
            &room,
        )
        .await?;
        assert_eq!(notice(&off, &target).await?, Vec::<Value>::new());
        db.sql(&format!(
            "update private.notification_preferences\n                 set chat= true\n                 where user_id = {};\n                update public.chat_members\n                set muted= false\n                where room_id = {}\n                  and user_id = {}",
            q(&target),
            q(&room),
            q(&target)
        ))
        .await?;
        let ordinary = db
            .actor(
                &author,
                &format!(
                    "select public.send_message({},'Fictional preference renewal',{})",
                    q(&room),
                    q(&random_uuid())
                ),
            )
            .await?;
        db.sql(&format!(
            "update public.notifications\n                 set read_at=clock_timestamp()\n                 where resource_id = {}\n                   and user_id = {};\n                update private.notification_preferences\n                set chat= false\n                where user_id = {}",
            q(&ordinary),
            q(&target),
            q(&target)
        ))
        .await?;
        let previous = notice(&ordinary, &target).await?[0].clone();
        edit(
            &ordinary,
            "Fictional mention blocked by preferences",
            1,
            &[&target],
            &random_uuid(),
            &author,
        )
        .await?;
        assert_eq!(notice(&ordinary, &target).await?[0], previous);
        db.sql(&format!(
            "update private.notification_preferences\n                 set chat= true\n                 where user_id = {}",
            q(&target)
        ))
        .await?;
        checks += 1;
        println!(
            "PASS Room mute yields to explicit mentions, global chat preferences suppress insertion and renewal"
        );

        // Check 5: Edits enforce sender, optimistic version, valid current targets and existing edit-window rules
        let err = edit(
            &message,
            "Fictional foreign edit",
            5,
            &[&target],
            &random_uuid(),
            &third,
        )
        .await
        .expect_err("foreign edit must fail");
        assert!(err.matches("42501"), "{err}");
        let err = edit(
            &message,
            "Fictional stale edit",
            1,
            &[&target],
            &random_uuid(),
            &author,
        )
        .await
        .expect_err("stale edit must fail");
        assert!(err.matches("40001"), "{err}");
        let err = edit(
            &message,
            "Fictional forged target",
            5,
            &[&outsider],
            &random_uuid(),
            &author,
        )
        .await
        .expect_err("forged target must fail");
        assert!(err.matches("42501"), "{err}");
        let current_row = list(&author, &room)
            .await?
            .into_iter()
            .find(|x| x["id"] == message)
            .expect("message row present");
        assert_eq!(current_row["content_version"], 5);

        let expired = send(
            "Fictional expired edit",
            &[],
            &random_uuid(),
            &author,
            &room,
        )
        .await?;
        db.sql(&format!(
            "update public.messages\n                 set created_at=clock_timestamp() - interval '16 minutes'\n                 where id={}",
            q(&expired)
        ))
        .await?;
        let err = edit(
            &expired,
            "Fictional too late",
            1,
            &[&target],
            &random_uuid(),
            &author,
        )
        .await
        .expect_err("expired edit must fail");
        assert!(err.matches("edit window has closed"), "{err}");
        checks += 1;
        println!(
            "PASS Edits enforce sender, optimistic version, valid current targets and existing edit-window rules"
        );

        // Check 6: Legacy edits create a new version without silently retaining old mentions
        db.actor(
            &author,
            &format!(
                "select public.edit_message({},'Fictional legacy edit still supported')",
                q(&message)
            ),
        )
        .await?;
        let row = list(&author, &room)
            .await?
            .into_iter()
            .find(|x| x["id"] == message)
            .expect("message row present");
        assert_eq!(row["content_version"], 6);
        assert_eq!(row["mentions"], serde_json::json!([]));
        let legacy = db
            .actor(&author, &format!("select public.chat_messages({})", q(&room)))
            .await?;
        assert!(legacy.contains("Fictional legacy edit still supported"));
        checks += 1;
        println!("PASS Legacy edits create a new version without silently retaining old mentions");

        // Check 7: Removal and role changes revoke candidates, reads and retries with existing tokens
        let key = random_uuid();
        let id = send("Fictional revoked retry", &[&third], &key, &author, &room).await?;
        db.actor(
            &author,
            &format!(
                "select public.manage_chat_member({},{},true)",
                q(&room),
                q(&third)
            ),
        )
        .await?;
        assert!(!candidates(&author).await?.iter().any(|x| x["user_id"] == third));
        let revoked_row = list(&author, &room)
            .await?
            .into_iter()
            .find(|x| x["id"] == id)
            .expect("id row present");
        assert_eq!(revoked_row["mentions"], serde_json::json!([]));
        let err = send("Fictional revoked retry", &[&third], &key, &author, &room)
            .await
            .expect_err("revoked target retry must fail");
        assert!(err.matches("42501"), "{err}");
        let err = list(&third, &room)
            .await
            .expect_err("removed member list must fail");
        assert!(err.matches("42501"), "{err}");
        db.actor(
            &author,
            &format!(
                "select public.manage_chat_member({},{},false)",
                q(&room),
                q(&third)
            ),
        )
        .await?;
        db.sql(&format!(
            "delete\n                 from public.user_roles\n                 where user_id = {};\n                insert into public.user_roles(user_id, role)\n                values ({}, 'participant')",
            q(&third),
            q(&third)
        ))
        .await?;
        assert!(!candidates(&author).await?.iter().any(|x| x["user_id"] == third));
        let err = send(
            "Fictional wrong role",
            &[&third],
            &random_uuid(),
            &author,
            &room,
        )
        .await
        .expect_err("wrong role mention must fail");
        assert!(err.matches("42501"), "{err}");
        checks += 1;
        println!(
            "PASS Removal and role changes revoke candidates, reads and retries with existing tokens"
        );

        // Check 8: Deleting a message retains version history but exposes no current mentions or body
        let id = send(
            "Fictional tombstone mention",
            &[&target],
            &random_uuid(),
            &author,
            &room,
        )
        .await?;
        db.actor(&author, &format!("select public.delete_message({})", q(&id)))
            .await?;
        let row = list(&author, &room)
            .await?
            .into_iter()
            .find(|x| x["id"] == id)
            .expect("deleted row present");
        assert_eq!(row["body"], "");
        assert_eq!(row["mentions"], serde_json::json!([]));
        assert!(!row["deleted_at"].is_null());
        assert_eq!(row["content_version"], 2);
        assert_eq!(
            db.sql(&format!(
                "select count(*)\n                     from private.chat_mention_versions\n                     where message_id = {}",
                q(&id)
            ))
            .await?,
            "1"
        );
        checks += 1;
        println!(
            "PASS Deleting a message retains version history but exposes no current mentions or body"
        );

        // Check 9: Moderation metadata follows actual membership and never grants an administrator access to foreign DMs
        let dm = db
            .actor(&author, &format!("select public.create_dm({})", q(&target)))
            .await?;
        send("Fictional private DM", &[], &random_uuid(), &author, &dm).await?;
        assert!(
            list(&author, &dm)
                .await?
                .iter()
                .all(|x| x["can_moderate"] == false)
        );
        let err = list(&admin, &dm)
            .await
            .expect_err("admin must not read foreign DM");
        assert!(err.matches("42501"), "{err}");
        let row = list(&author, &room)
            .await?
            .into_iter()
            .find(|x| x["id"] == message)
            .expect("message row present");
        assert_eq!(row["can_moderate"], true);
        let target_row = list(&target, &room)
            .await?
            .into_iter()
            .find(|x| x["id"] == message)
            .expect("target row present");
        assert_eq!(target_row["can_moderate"], false);
        checks += 1;
        println!(
            "PASS Moderation metadata follows actual membership and never grants an administrator access to foreign DMs"
        );

        // Check 10: Concurrent different edits have exactly one committed version and first-mention notice
        let id = send(
            "Fictional concurrent edit baseline",
            &[],
            &random_uuid(),
            &author,
            &room,
        )
        .await?;
        let (e1, e2) = tokio::join!(
            edit(
                &id,
                "Fictional competing edit A",
                1,
                &[&target],
                &random_uuid(),
                &author,
            ),
            edit(
                &id,
                "Fictional competing edit B",
                1,
                &[&target],
                &random_uuid(),
                &author,
            ),
        );
        let results = [e1, e2];
        assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
        let rejection = results
            .iter()
            .find_map(|r| r.as_ref().err())
            .expect("one concurrent edit must fail");
        assert!(rejection.matches("40001"), "{rejection}");
        let row = list(&author, &room)
            .await?
            .into_iter()
            .find(|x| x["id"] == id)
            .expect("concurrent edit row present");
        assert_eq!(row["content_version"], 2);
        assert_eq!(
            row["mentions"].as_array().expect("mentions array").len(),
            1
        );
        assert_eq!(notice(&id, &target).await?.len(), 1);
        assert_eq!(
            db.sql(&format!(
                "select count(*)\n                     from private.chat_mention_versions\n                     where message_id = {}",
                q(&id)
            ))
            .await?,
            "1"
        );
        checks += 1;
        println!(
            "PASS Concurrent different edits have exactly one committed version and first-mention notice"
        );

        // Check 11: Internal helpers and private mention history have no browser execution or table grants
        for signature in [
            "private.bump_chat_content_version()",
            "private.record_chat_content_version()",
            "private.chat_mention_member(uuid,uuid)",
            "private.prepare_chat_mentions(uuid,uuid[])",
            "private.record_chat_mentions(uuid,integer,uuid[])",
        ] {
            assert_eq!(
                db.sql(&format!(
                    "select has_function_privilege('authenticated',{},'EXECUTE')",
                    q(signature)
                ))
                .await?,
                "f"
            );
        }
        let err = db
            .actor(&author, "select * from private.chat_mention_versions")
            .await
            .expect_err("direct read of private.chat_mention_versions must fail");
        assert!(err.matches("permission denied"), "{err}");
        assert_eq!(
            db.sql(
                "select has_function_privilege('anon','public.send_message_with_mentions(uuid,text,uuid,uuid,uuid[])','EXECUTE')"
            )
            .await?,
            "f"
        );
        checks += 1;
        println!(
            "PASS Internal helpers and private mention history have no browser execution or table grants"
        );

        Ok::<usize, QaError>(checks)
    })
    .await
    .expect("db_chat_mentions failed");

    println!("{checks} structured mention PostgreSQL groups passed.");
}
