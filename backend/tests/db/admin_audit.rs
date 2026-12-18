//! Ported from `scripts/admin-audit-db-tests.mjs`.
//! Real isolated PostgreSQL checks for the reduced operational activity projection.

use std::collections::{BTreeMap, HashSet};
use std::time::Duration;

use serde_json::{Value, json};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::qa::QaError;
use crate::qa::contracts::rpc_response;
use crate::qa::db::{q, with_default_test_database};
use crate::qa::util::random_uuid;

fn parse_pg_timestamptz(raw: &str) -> Result<OffsetDateTime, QaError> {
    OffsetDateTime::parse(raw, &Rfc3339)
        .or_else(|_| {
            let normalized = if let Some(utc) = raw.strip_suffix("+00") {
                format!("{}Z", utc.replace(' ', "T"))
            } else {
                raw.replace(' ', "T")
            };
            OffsetDateTime::parse(&normalized, &Rfc3339)
        })
        .map_err(|err| QaError::new(format!("Failed to parse timestamp '{raw}': {err}")))
}

fn sorted_keys(obj: &Value) -> Vec<String> {
    let mut keys: Vec<String> = obj
        .as_object()
        .expect("expected JSON object")
        .keys()
        .cloned()
        .collect();
    keys.sort();
    keys
}

#[tokio::test]
async fn db_admin_audit() {
    if !crate::qa::require_portal_test_mode("db_admin_audit") {
        return;
    }

    with_default_test_database("admin_audit", |db| async move {
        let roles = [
            "admin",
            "peerAdmin",
            "management",
            "senior_lecturer",
            "lecturer",
            "client",
            "participant",
        ];
        let users: BTreeMap<&str, String> =
            roles.iter().map(|&role| (role, random_uuid())).collect();

        let users_values = roles
            .iter()
            .map(|&role| {
                let email = format!("audit-{role}@example.invalid");
                format!("({},{})", q(&users[role]), q(&email))
            })
            .collect::<Vec<_>>()
            .join(",");
        let role_values = roles
            .iter()
            .map(|&role| {
                let mapped = if role == "peerAdmin" { "admin" } else { role };
                format!("({},{})", q(&users[role]), q(mapped))
            })
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "insert into auth.users(id, email)\n\
             values {users_values};\n\
            insert into public.user_roles(user_id, role)\n\
            values {role_values};\n\
            update public.profiles\n\
            set display_name='Fictional audit actor <script>literal</script>'\n\
            where id = {lecturer_id}",
            lecturer_id = q(&users["lecturer"]),
        ))
        .await?;

        let mut checks: usize = 0;

        let read = {
            let db = db.clone();
            move |who: &str, args: &str, aal: &str| {
                let db = db.clone();
                let who = who.to_owned();
                let args = args.to_owned();
                let aal = aal.to_owned();
                async move {
                    let raw = db
                        .actor_with_aal(&who, &aal, &format!("select public.admin_audit_events({args})"))
                        .await?;
                    let parsed: Value = serde_json::from_str(&raw)?;
                    rpc_response("admin_audit_events", 200, &parsed)?;
                    Ok::<Value, QaError>(parsed)
                }
            }
        };

        // 1. Current administrators and management can read in AAL1; other roles and anonymous access are denied
        for role in ["admin", "peerAdmin"] {
            assert_eq!(read(&users[role], "", "aal1").await?["can_clear"], true);
        }
        assert_eq!(
            read(&users["management"], "", "aal1").await?["can_clear"],
            false
        );
        for &role in &roles[3..] {
            let err = read(&users[role], "", "aal1").await.expect_err("expected 42501");
            assert!(err.matches("42501"), "expected 42501, got {err}");
        }
        assert_eq!(
            db.sql(
                "select has_function_privilege('anon','public.admin_audit_events(timestamptz,timestamptz,text,text,timestamptz,uuid,integer)','execute')",
            )
            .await?,
            "f"
        );
        assert_eq!(
            db.sql(
                "select has_function_privilege('authenticated','private.admin_audit_actions()','execute')",
            )
            .await?,
            "f"
        );
        checks += 1;
        println!(
            "PASS Current administrators and management can read in AAL1; other roles and anonymous access are denied"
        );

        // The fixture's account and role creation can now generate activity itself.
        db.sql("delete from private.administration_activity").await?;
        let safe = random_uuid();
        let resource = random_uuid();
        let secret = "PRIVATE-CALENDAR-DM-CONTRACT-INVOICE-PAYLOAD-DO-NOT-EXPOSE";

        // 2. Exact reviewed actions project only safe metadata; private and unknown actions fail closed
        {
            let safe_details = json!({
                "private_note": secret,
                "gross_amount": 1000,
                "user_metadata": { "role": "owner" },
            })
            .to_string();
            let secret_body = json!({ "body": secret }).to_string();
            db.sql(&format!(
                "insert into public.audit_events(id, actor_id, action, resource_id, details)\n\
                 values ({safe_q}, {lecturer_q}, 'job.lifecycle.published', {resource_q}, {safe_details_q}::jsonb);\n\
                insert into public.audit_events(actor_id, action, resource_id, details)\n\
                select {lecturer_q}, action, gen_random_uuid(), {secret_body_q}::jsonb\n\
                from unnest(array['availability.created', 'profile.details.saved', 'profile.avatar_selected', 'chat.member_added', 'document.quarantined', 'contract.executed_version_registered', 'invoice.private_draft_saved', 'course.review.saved', 'calendar.created', 'job.lifecycle.private_future_action']) action",
                safe_q = q(&safe),
                lecturer_q = q(&users["lecturer"]),
                resource_q = q(&resource),
                safe_details_q = q(&safe_details),
                secret_body_q = q(&secret_body),
            ))
            .await?;

            let result = read(&users["admin"], "", "aal1").await?;
            let items = result["items"].as_array().expect("items array");
            assert_eq!(items.len(), 1);
            assert_eq!(items[0]["id"], safe);
            assert_eq!(
                sorted_keys(&items[0]),
                vec![
                    "action",
                    "actor_name",
                    "created_at",
                    "id",
                    "resource_id",
                ]
            );
            assert_eq!(items[0]["resource_id"], resource);
            assert_eq!(
                items[0]["actor_name"],
                "Fictional audit actor <script>literal</script>"
            );
            let result_json = serde_json::to_string(&result)?;
            assert!(!result_json.contains(secret));
            assert!(!result_json.contains("user_metadata"));
            let actions = result["actions"].as_array().expect("actions array");
            assert!(!actions.iter().any(|v| v == "invoice.private_draft_saved"));
            assert!(
                !actions
                    .iter()
                    .any(|v| v == "job.lifecycle.private_future_action")
            );
        }
        checks += 1;
        println!(
            "PASS Exact reviewed actions project only safe metadata; private and unknown actions fail closed"
        );

        // 3. Literal metadata search and exact action filters never search private details
        {
            assert_eq!(
                read(&users["admin"], &format!("null,null,'',{}", q(secret)), "aal1")
                    .await?["items"]
                    .as_array()
                    .expect("items")
                    .len(),
                0
            );
            assert_eq!(
                read(&users["admin"], &format!("null,null,'',{}", q("%_")), "aal1")
                    .await?["items"]
                    .as_array()
                    .expect("items")
                    .len(),
                0
            );
            assert_eq!(
                read(
                    &users["admin"],
                    &format!("null,null,'',{}", q(&resource.to_uppercase())),
                    "aal1"
                )
                .await?["items"][0]["id"],
                safe
            );
            assert_eq!(
                read(
                    &users["admin"],
                    "null,null,'job.lifecycle.published','AUDIT ACTOR'",
                    "aal1"
                )
                .await?["items"][0]["id"],
                safe
            );
            assert_eq!(
                read(&users["admin"], "null,null,'taxonomy.archived'", "aal1").await?["items"],
                json!([])
            );
            let err1 = read(
                &users["admin"],
                "null,null,'invoice.private_draft_saved'",
                "aal1",
            )
            .await
            .expect_err("expected 22023");
            assert!(err1.matches("22023"), "expected 22023, got {err1}");
            let err2 = read(&users["admin"], "null,null,'job.lifecycle'", "aal1")
                .await
                .expect_err("expected 22023");
            assert!(err2.matches("22023"), "expected 22023, got {err2}");
        }
        checks += 1;
        println!("PASS Literal metadata search and exact action filters never search private details");

        // 4. Administrative export keeps the current-role projection and enforces a complete 1000-record limit
        {
            let export_log = {
                let db = db.clone();
                move |who: &str, action: &str, search: &str| {
                    let db = db.clone();
                    let who = who.to_owned();
                    let action = action.to_owned();
                    let search = search.to_owned();
                    async move {
                        db.actor_json(
                            &who,
                            &format!(
                                "\n                select public.export_admin_audit_events(now()-interval '30 days',now(),{},{})\n            ",
                                q(&action),
                                q(&search),
                            ),
                        )
                        .await
                    }
                }
            };

            let projection =
                export_log(&users["management"], "job.lifecycle.published", &resource).await?;
            assert_eq!(
                sorted_keys(&projection),
                vec!["format", "from", "items", "to", "version"]
            );
            assert_eq!(projection["format"], "luminovia.audit.export");
            assert_eq!(projection["version"], 1);
            let proj_from = projection["from"].as_str().expect("from");
            let proj_to = projection["to"].as_str().expect("to");
            assert_eq!(
                projection["items"],
                read(
                    &users["management"],
                    &format!(
                        "{},{},'job.lifecycle.published',{}",
                        q(proj_from),
                        q(proj_to),
                        q(&resource)
                    ),
                    "aal1"
                )
                .await?["items"]
            );
            assert_eq!(
                projection["items"].as_array().expect("items").len(),
                1
            );
            assert!(!serde_json::to_string(&projection)?.contains(secret));
            assert_eq!(
                export_log(&users["admin"], "job.lifecycle.published", secret).await?["items"],
                json!([])
            );
            for &role in &roles[3..] {
                let err = export_log(&users[role], "job.lifecycle.published", "")
                    .await
                    .expect_err("expected 42501");
                assert!(err.matches("42501"), "expected 42501, got {err}");
            }
            assert_eq!(
                db.sql(
                    "select has_function_privilege('anon',\n                'public.export_admin_audit_events(timestamptz,timestamptz,text,text)','execute')",
                )
                .await?,
                "f"
            );
            let ids: Vec<String> = serde_json::from_str(
                &db.sql(&format!(
                    "with inserted as (\n                insert into public.audit_events(actor_id,action,created_at)\n                select {},'taxonomy.updated',now()-interval '1 hour' from generate_series(1,1000)\n                returning id\n            ) select jsonb_agg(id order by id desc) from inserted",
                    q(&users["lecturer"])
                ))
                .await?,
            )?;
            let exact = export_log(&users["peerAdmin"], "taxonomy.updated", "").await?;
            let exact_ids: Vec<String> = exact["items"]
                .as_array()
                .expect("items")
                .iter()
                .map(|item| item["id"].as_str().expect("id").to_owned())
                .collect();
            assert_eq!(exact_ids, ids);
            db.sql(&format!(
                "insert into public.audit_events(actor_id,action) values ({},'taxonomy.updated')",
                q(&users["lecturer"])
            ))
            .await?;
            let err = export_log(&users["peerAdmin"], "taxonomy.updated", "")
                .await
                .expect_err("expected 54000");
            assert!(err.matches("54000"), "expected 54000, got {err}");
            db.sql("delete from private.administration_activity where action='taxonomy.updated'")
                .await?;
        }
        checks += 1;
        println!(
            "PASS Administrative export keeps the current-role projection and enforces a complete 1000-record limit"
        );

        // 5. Default last 30 days and validated finite 93-day windows bound all pages and cursors
        {
            let result = read(&users["admin"], "", "aal1").await?;
            let from_dt = parse_pg_timestamptz(result["from"].as_str().expect("from"))?;
            let to_dt = parse_pg_timestamptz(result["to"].as_str().expect("to"))?;
            assert_eq!((to_dt - from_dt).whole_milliseconds(), 30 * 86_400_000);
            db.sql(&format!(
                "insert into public.audit_events(actor_id, action, created_at)\n                 values ({}, 'taxonomy.created', now() - interval '31 days')",
                q(&users["admin"])
            ))
            .await?;
            assert_eq!(
                read(&users["admin"], "", "aal1").await?["items"]
                    .as_array()
                    .expect("items")
                    .len(),
                1
            );
            let too_long = format!("null,null,'',{}", q(&"a".repeat(161)));
            let bad_cursor_1 = format!("null,null,'','',null,{}", q(&safe));
            let bad_cursor_2 = format!("null,null,'','',now()-interval '40 days',{}", q(&safe));
            let bad_cursor_3 = format!("null,null,'','',now()+interval '1 day',{}", q(&safe));
            for args in [
                "'infinity',now()",
                "now(),'infinity'",
                "now(),now()",
                "now()-interval '94 days',now()",
                "null,null,null",
                "null,null,'',null",
                too_long.as_str(),
                "null,null,'','',null,null,0",
                "null,null,'','',null,null,101",
                "null,null,'','',now(),null",
                bad_cursor_1.as_str(),
                bad_cursor_2.as_str(),
                bad_cursor_3.as_str(),
            ] {
                let err = read(&users["admin"], args, "aal1")
                    .await
                    .expect_err("expected 22023");
                assert!(err.matches("22023"), "expected 22023 for {args}, got {err}");
            }
            assert!(
                read(
                    &users["admin"],
                    "now()-interval '93 days 1 hour',now()",
                    "aal1"
                )
                .await?["items"]
                    .is_array()
            );
        }
        checks += 1;
        println!(
            "PASS Default last 30 days and validated finite 93-day windows bound all pages and cursors"
        );

        // 6. The operational projection expires after exactly 30 days while source receipts are preserved
        {
            let expired = random_uuid();
            let recent = random_uuid();
            let target = random_uuid();
            db.sql(&format!(
                "\n                insert into private.administration_activity(id,actor_id,action,resource_id,created_at)\n                values ({expired_q},{admin_q},'document.file_downloaded',{target_q}, now()-interval '720 hours'),\n                       ({recent_q},{admin_q},'document.uploaded',{target_q},now()-interval '719 hours');\n            ",
                expired_q = q(&expired),
                recent_q = q(&recent),
                admin_q = q(&users["admin"]),
                target_q = q(&target),
            ))
            .await?;
            let range = "now()-interval '31 days',now()";
            let before = read(&users["admin"], range, "aal1").await?;
            let before_items = before["items"].as_array().expect("items");
            assert!(!before_items.iter().any(|item| item["id"] == expired));
            assert!(before_items.iter().any(|item| item["id"] == recent));
            assert_eq!(
                db.sql("select private.prune_administration_activity()")
                    .await?,
                "1"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.administration_activity where id={}",
                    q(&expired)
                ))
                .await?,
                "0"
            );
            assert_eq!(
                db.sql("select count(*) from public.audit_events where action='taxonomy.created'")
                    .await?,
                "1"
            );
            assert_eq!(
                db.sql(
                    "select has_function_privilege('authenticated','private.prune_administration_activity()','execute')",
                )
                .await?,
                "f"
            );
            let err = db
                .actor(
                    &users["admin"],
                    "select private.write_admin_activity(auth.uid(),'document.uploaded',gen_random_uuid(),'{}')",
                )
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "expected 42501, got {err}");
            db.sql(&format!(
                "delete from private.administration_activity where id={}",
                q(&recent)
            ))
            .await?;
        }
        checks += 1;
        println!(
            "PASS The operational projection expires after exactly 30 days while source receipts are preserved"
        );

        // 7. White Label audit entries publish only reviewed field names, never submitted values
        {
            let id = random_uuid();
            let details = json!({
                "fields": ["name", "short_name", secret],
                "new_name": secret,
            })
            .to_string();
            db.sql(&format!(
                "\n                insert into public.audit_events(id,actor_id,action,details)\n                values ({id_q},{admin_q},'academy.white_label.changed',\n                        {details_q}::jsonb);\n            ",
                id_q = q(&id),
                admin_q = q(&users["admin"]),
                details_q = q(&details),
            ))
            .await?;
            let record = &read(
                &users["admin"],
                "null,null,'academy.white_label.changed'",
                "aal1",
            )
            .await?["items"][0];
            assert_eq!(record["id"], id);
            assert_eq!(record["changed_fields"], json!(["name", "short_name"]));
            assert!(!serde_json::to_string(record)?.contains(secret));
            db.sql(&format!(
                "delete from private.administration_activity where id={}",
                q(&id)
            ))
            .await?;
        }
        checks += 1;
        println!(
            "PASS White Label audit entries publish only reviewed field names, never submitted values"
        );

        // 8. Concurrent equal-timestamp events page by timestamp plus UUID without duplicates or gaps
        {
            let at = db.sql("select now()-interval '1 hour'").await?;
            let ids: Vec<String> = (0..45).map(|_| random_uuid()).collect();
            let part1 = ids[..22]
                .iter()
                .map(|id| format!("({},{},'taxonomy.created',{})", q(id), q(&users["admin"]), q(&at)))
                .collect::<Vec<_>>()
                .join(",");
            let part2 = ids[22..]
                .iter()
                .map(|id| format!("({},{},'taxonomy.created',{})", q(id), q(&users["admin"]), q(&at)))
                .collect::<Vec<_>>()
                .join(",");
            let sql1 = format!(
                "insert into public.audit_events(id, actor_id, action, created_at)\n                         values {part1}"
            );
            let sql2 = format!(
                "insert into public.audit_events(id, actor_id, action, created_at)\n                         values {part2}"
            );
            let (r1, r2) = tokio::join!(db.sql(&sql1), db.sql(&sql2));
            r1?;
            r2?;

            let mut page = read(
                &users["admin"],
                "null,null,'taxonomy.created','',null,null,20",
                "aal1",
            )
            .await?;
            let mut seen: Vec<String> = page["items"]
                .as_array()
                .expect("items")
                .iter()
                .map(|item| item["id"].as_str().expect("id").to_owned())
                .collect();
            let from = page["from"].as_str().expect("from").to_owned();
            let to = page["to"].as_str().expect("to").to_owned();
            assert_eq!(page["has_more"], true);

            // A genuinely later transaction is beyond the frozen first-page upper bound.
            let late = random_uuid();
            db.sql(&format!(
                "insert into public.audit_events(id, actor_id, action)\n                 values ({}, {}, 'taxonomy.created')",
                q(&late),
                q(&users["admin"])
            ))
            .await?;
            while page["has_more"] == true {
                let cursor_at = page["next_cursor"]["at"].as_str().expect("cursor at");
                let cursor_id = page["next_cursor"]["id"].as_str().expect("cursor id");
                page = read(
                    &users["admin"],
                    &format!(
                        "{},{},'taxonomy.created','',{},{},20",
                        q(&from),
                        q(&to),
                        q(cursor_at),
                        q(cursor_id)
                    ),
                    "aal1",
                )
                .await?;
                for item in page["items"].as_array().expect("items") {
                    seen.push(item["id"].as_str().expect("id").to_owned());
                }
            }
            let mut expected = ids.clone();
            expected.sort();
            expected.reverse();
            assert_eq!(seen, expected);
            assert_eq!(seen.iter().collect::<HashSet<_>>().len(), 45);
            assert!(!seen.contains(&late));
            assert_eq!(page["next_cursor"], Value::Null);
        }
        checks += 1;
        println!(
            "PASS Concurrent equal-timestamp events page by timestamp plus UUID without duplicates or gaps"
        );

        // 9. The raw audit receipt table is outside browser access and remains immutable to users
        {
            for statement in [
                format!("select details from public.audit_events where id={}", q(&safe)),
                format!(
                    "insert into public.audit_events(actor_id, action)\n                 values ({}, 'taxonomy.created')",
                    q(&users["admin"])
                ),
                format!(
                    "update public.audit_events\n                 set action='taxonomy.archived'\n                 where id = {}",
                    q(&safe)
                ),
                format!(
                    "delete\n                 from public.audit_events\n                 where id = {}",
                    q(&safe)
                ),
            ] {
                let err = db
                    .actor_with_aal(&users["admin"], "aal1", &statement)
                    .await
                    .expect_err("expected permission denied");
                assert!(err.matches("permission denied"), "expected permission denied, got {err}");
            }
            assert_eq!(
                db.sql(&format!(
                    "select action\n                           from public.audit_events\n                           where id={}",
                    q(&safe)
                ))
                .await?,
                "job.lifecycle.published"
            );
            assert_eq!(
                db.sql(
                    "select prosecdef from pg_proc where oid='public.admin_audit_events(timestamptz,timestamptz,text,text,timestamptz,uuid,integer)'::regprocedure",
                )
                .await?,
                "f"
            );
        }
        checks += 1;
        println!(
            "PASS The raw audit receipt table is outside browser access and remains immutable to users"
        );

        // 10. Committed customer and course writes appear for management without copying customer values
        {
            let payload = json!({
                "name": "Fictional audit organisation",
                "private_notes": secret,
            });
            let organisation = db
                .actor(
                    &users["admin"],
                    &format!(
                        "select public.save_organisation(null,{}::jsonb)",
                        q(&payload.to_string())
                    ),
                )
                .await?;
            let updated_payload = json!({
                "name": "Fictional audit organisation",
                "private_notes": secret,
                "city": "Fictional city",
            });
            db.actor(
                &users["admin"],
                &format!(
                    "select public.save_organisation({},{}::jsonb)",
                    q(&organisation),
                    q(&updated_payload.to_string())
                ),
            )
            .await?;
            db.sql(&format!(
                "update public.organisations set city=city where id={}",
                q(&organisation)
            ))
            .await?;
            let template_payload = json!({
                "title": "Fictional audit course",
                "description": secret,
            });
            let template = db
                .actor(
                    &users["admin"],
                    &format!(
                        "select public.save_course_template(null,{}::jsonb)",
                        q(&template_payload.to_string())
                    ),
                )
                .await?;
            let run_payload = json!({
                "template_id": template,
                "organisation_id": organisation,
                "venue": secret,
                "sessions": [{
                    "starts_at": "2030-09-02T09:00:00Z",
                    "ends_at": "2030-09-02T10:00:00Z",
                }],
            });
            let run = db
                .actor(
                    &users["admin"],
                    &format!(
                        "select public.save_course_run(null,{}::jsonb)",
                        q(&run_payload.to_string())
                    ),
                )
                .await?;
            for (action, id) in [
                ("activity.organisations.created", organisation.as_str()),
                ("activity.organisations.updated", organisation.as_str()),
                ("activity.course_runs.created", run.as_str()),
            ] {
                let result = read(
                    &users["management"],
                    &format!("null,null,{},{}", q(action), q(id)),
                    "aal1",
                )
                .await?;
                let items = result["items"].as_array().expect("items");
                assert_eq!(items.len(), 1, "{action}");
                assert_eq!(items[0]["resource_id"], id);
                assert!(!serde_json::to_string(&result)?.contains(secret));
            }
            let rolled_back = random_uuid();
            db.sql(&format!(
                "begin;\n                insert into public.organisations(id,name) values ({},'Fictional rollback');\n                rollback;",
                q(&rolled_back)
            ))
            .await?;
            assert_eq!(
                read(
                    &users["management"],
                    &format!("null,null,'activity.organisations.created',{}", q(&rolled_back)),
                    "aal1"
                )
                .await?["items"],
                json!([])
            );
            let removed = random_uuid();
            db.sql(&format!(
                "\n                insert into public.organisations(id,name) values ({rem_q},'Fictional removed');\n                delete from public.organisations where id={rem_q};\n            ",
                rem_q = q(&removed)
            ))
            .await?;
            let result = read(
                &users["management"],
                &format!("null,null,'activity.organisations.deleted',{}", q(&removed)),
                "aal1",
            )
            .await?;
            let items = result["items"].as_array().expect("items");
            assert_eq!(items.len(), 1);
            assert_eq!(items[0]["resource_id"], removed);
        }
        checks += 1;
        println!(
            "PASS Committed customer and course writes appear for management without copying customer values"
        );

        // 11. Native Auth receipts retain status and safe account attribution without sensitive payloads
        {
            db.sql(&format!(
                "insert into auth.audit_log_entries(id,payload,created_at,ip_address)\n                select gen_random_uuid(), json_build_object('action', event, 'actor_id', {},\n                    'actor_username', 'audit-lecturer@example.invalid', 'traits', json_build_object('secret',{})),\n                    now(),'192.0.2.10'\n                from unnest(array['user_recovery_requested','user_updated_password','login']) event;",
                q(&users["lecturer"]),
                q(secret)
            ))
            .await?;
            let recovery = read(
                &users["management"],
                "null,null,'mail.auth.recovery_requested'",
                "aal1",
            )
            .await?["items"]
                .as_array()
                .expect("recovery items")
                .clone();
            let password = read(
                &users["management"],
                "null,null,'account.auth.password_updated'",
                "aal1",
            )
            .await?["items"]
                .as_array()
                .expect("password items")
                .clone();
            assert_eq!(recovery.len(), 1);
            assert_eq!(recovery[0]["actor_name"], "");
            assert_eq!(password.len(), 1);
            assert!(
                password[0]["actor_name"]
                    .as_str()
                    .expect("actor_name")
                    .contains("Fictional audit actor")
            );
            let combined: Vec<Value> = recovery.into_iter().chain(password).collect();
            let combined_str = serde_json::to_string(&combined)?;
            for value in [secret, "192.0.2.10", "audit-lecturer@example.invalid"] {
                assert!(!combined_str.contains(value));
            }
            assert_eq!(
                db.sql(
                    "select count(*) from private.administration_activity where action in ('account.auth.login','login')",
                )
                .await?,
                "0"
            );
        }
        checks += 1;
        println!(
            "PASS Native Auth receipts retain status and safe account attribution without sensitive payloads"
        );

        // 12. Invoice submissions are visible as workflow metadata without copying their values
        {
            let invoice_id = random_uuid();
            db.sql(&format!(
                "insert into public.audit_events(actor_id,action,resource_id,details)\n                values ({}, 'invoice.submitted', {},\n                jsonb_build_object('gross_amount',9001,'note',{}));",
                q(&users["admin"]),
                q(&invoice_id),
                q(secret)
            ))
            .await?;
            let items = read(
                &users["management"],
                &format!("null,null,'invoice.submitted',{}", q(&invoice_id)),
                "aal1",
            )
            .await?["items"]
                .as_array()
                .expect("items")
                .clone();
            assert_eq!(items.len(), 1);
            assert_eq!(items[0]["resource_id"], invoice_id);
            assert!(!items[0].as_object().expect("item").contains_key("payment"));
            let items_str = serde_json::to_string(&items)?;
            assert!(!items_str.contains(secret));
            assert!(!items_str.contains("gross_amount"));
        }
        checks += 1;
        println!(
            "PASS Invoice submissions are visible as workflow metadata without copying their values"
        );

        // 13. Terminal mail states are recorded once without exposing recipients or diagnostic values
        {
            let notification = random_uuid();
            let outbox = random_uuid();
            db.sql(&format!(
                "\n                insert into public.notifications(id,user_id,kind)\n                values ({notif_q},{lecturer_q},'claim_confirmed');\n                insert into private.notification_email_outbox(id,notification_id,occurrence_at)\n                values ({outbox_q},{notif_q},clock_timestamp());\n                update private.notification_email_outbox set state='sending' where id={outbox_q};\n                update private.notification_email_outbox set state='accepted',last_outcome={secret_q},finished_at=clock_timestamp() where id={outbox_q};\n                update private.notification_email_outbox set state='accepted' where id={outbox_q};\n            ",
                notif_q = q(&notification),
                lecturer_q = q(&users["lecturer"]),
                outbox_q = q(&outbox),
                secret_q = q(secret),
            ))
            .await?;
            let accepted = read(
                &users["management"],
                &format!("null,null,'mail.delivery_accepted',{}", q(&outbox)),
                "aal1",
            )
            .await?;
            let accepted_items = accepted["items"].as_array().expect("items");
            assert_eq!(accepted_items.len(), 1);
            assert_eq!(accepted_items[0]["resource_id"], outbox);
            let accepted_str = serde_json::to_string(&accepted)?;
            assert!(!accepted_str.contains(secret));
            assert!(!accepted_str.contains("example.invalid"));
            let all = read(
                &users["management"],
                &format!("null,null,'',{}", q(&outbox)),
                "aal1",
            )
            .await?;
            let all_actions: Vec<&str> = all["items"]
                .as_array()
                .expect("items")
                .iter()
                .map(|entry| entry["action"].as_str().expect("action"))
                .collect();
            assert_eq!(all_actions, vec!["mail.delivery_accepted"]);
        }
        checks += 1;
        println!(
            "PASS Terminal mail states are recorded once without exposing recipients or diagnostic values"
        );

        // 14. A permission withdrawn while an administrator waits to clear leaves existing activity intact
        {
            let holder = format!("activity_gate_{}", &random_uuid()[..8]);
            let waiter = format!("activity_clear_{}", &random_uuid()[..8]);
            let before = db
                .sql("select count(*) from private.administration_activity")
                .await?;
            let observe = {
                let db = db.clone();
                move |name: &str, query: &str| {
                    let db = db.clone();
                    let name = name.to_owned();
                    let query = query.to_owned();
                    async move {
                        let deadline = tokio::time::Instant::now() + Duration::from_millis(2500);
                        while tokio::time::Instant::now() < deadline {
                            if db
                                .sql(&format!(
                                    "select exists(select 1 from pg_stat_activity\n                        where application_name={} and {query})",
                                    q(&name)
                                ))
                                .await?
                                == "t"
                            {
                                return Ok(());
                            }
                            tokio::time::sleep(Duration::from_millis(20)).await;
                        }
                        Err(QaError::new(format!(
                            "PostgreSQL did not reach the expected {name} wait"
                        )))
                    }
                }
            };

            let revoke_task = tokio::spawn({
                let db = db.clone();
                let holder = holder.clone();
                async move {
                    db.sql(&format!(
                        "begin; set local application_name={};\n                lock table private.administration_activity in share row exclusive mode;\n                select pg_sleep(3);\n                delete from public.role_permissions where role='admin' and permission='audit.clear';\n                commit;",
                        q(&holder)
                    ))
                    .await
                }
            });

            let mut denied_task: Option<tokio::task::JoinHandle<Result<String, QaError>>> = None;
            let body_res: Result<(), QaError> = async {
                observe(&holder, "wait_event = 'PgSleep'").await?;
                let waiter_handle = tokio::spawn({
                    let db = db.clone();
                    let admin_id = users["admin"].clone();
                    let waiter = waiter.clone();
                    async move {
                        db.actor(
                            &admin_id,
                            &format!(
                                "set local application_name={};\n                    select public.clear_administration_activity(true)",
                                q(&waiter)
                            ),
                        )
                        .await
                    }
                });
                denied_task = Some(waiter_handle);
                observe(&waiter, "wait_event_type = 'Lock'").await?;
                let revoke_res = revoke_task
                    .await
                    .map_err(|err| QaError::new(format!("revoke task panicked: {err}")))?;
                revoke_res?;
                let denied_res = denied_task
                    .take()
                    .expect("denied task present")
                    .await
                    .map_err(|err| QaError::new(format!("denied task panicked: {err}")))?;
                let err = denied_res.expect_err("expected 42501");
                assert!(err.matches("42501"), "expected 42501, got {err}");
                assert_eq!(
                    db.sql("select count(*) from private.administration_activity")
                        .await?,
                    before
                );
                Ok(())
            }
            .await;

            if let Some(handle) = denied_task {
                let _ = handle.await;
            }
            let restore_res = db
                .sql("insert into public.role_permissions(role, permission) values ('admin','audit.clear') on conflict do nothing")
                .await;
            body_res?;
            restore_res?;
        }
        checks += 1;
        println!(
            "PASS A permission withdrawn while an administrator waits to clear leaves existing activity intact"
        );

        // 15. Additional course, financial and failed-account events retain safe operational metadata
        {
            let target = random_uuid();
            let request = random_uuid();
            db.sql(&format!(
                "\n            insert into public.audit_events(actor_id,action,resource_id,details)\n            values ({admin_q},'course.meeting_link.updated',{target_q},jsonb_build_object('private_url',{secret_q})),\n                   ({admin_q},'invoice.submitted',{target_q},jsonb_build_object('recipient',{secret_q}));\n            insert into private.account_creation_requests(id,actor_id,request_id,email,display_name,requested_role)\n            values ({request_q},{admin_q},gen_random_uuid(),'fictional@example.invalid','Fictional account','lecturer');\n            update private.account_creation_requests set status='failed' where id={request_q};\n        ",
                admin_q = q(&users["admin"]),
                target_q = q(&target),
                secret_q = q(secret),
                request_q = q(&request),
            ))
            .await?;
            let page = read(&users["management"], "", "aal1").await?;
            let items = page["items"].as_array().expect("items");
            for action in [
                "course.meeting_link.updated",
                "invoice.submitted",
                "account.creation_failed",
            ] {
                assert!(items.iter().any(|entry| entry["action"] == action));
            }
            let page_str = serde_json::to_string(&page)?;
            assert!(!page_str.contains(secret));
            assert!(!page_str.contains("fictional@example.invalid"));

            let receipt = random_uuid();
            db.sql(&format!(
                "insert into private.account_creation_requests\n          (id,actor_id,request_id,email,display_name,requested_role,status,auth_user_id)\n          values ({},{},gen_random_uuid(),'test@example.invalid','Test','lecturer','created',{})",
                q(&receipt),
                q(&users["admin"]),
                q(&users["lecturer"]),
            ))
            .await?;
            let mail_functions = db
                .sql_json(
                    "\n          select json_agg(\n            json_build_object('schema', n.nspname, 'definer', p.prosecdef,\n              'returns_void', p.prorettype = 'void'::regtype,\n              'service', has_function_privilege('service_role', p.oid, 'execute'),\n              'authenticated', has_function_privilege('authenticated', p.oid, 'execute'),\n              'anonymous', has_function_privilege('anon', p.oid, 'execute'))\n            order by n.nspname)\n          from pg_proc p join pg_namespace n on p.pronamespace = n.oid\n          where p.oid in (to_regprocedure('private._record_account_access_mail(uuid,boolean)'),\n                         to_regprocedure('public._record_account_access_mail(uuid,boolean)'))",
                )
                .await?;
            assert_eq!(
                mail_functions,
                json!([
                    {
                        "schema": "private",
                        "definer": true,
                        "returns_void": true,
                        "service": true,
                        "authenticated": false,
                        "anonymous": false,
                    },
                    {
                        "schema": "public",
                        "definer": false,
                        "returns_void": true,
                        "service": true,
                        "authenticated": false,
                        "anonymous": false,
                    },
                ])
            );
            let err = db
                .actor(
                    &users["admin"],
                    &format!("select public._record_account_access_mail({}, true)", q(&receipt)),
                )
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "expected 42501, got {err}");
            db.sql(&format!(
                "begin;set local role service_role;\n          set local request.jwt.claims='{{\"role\":\"service_role\"}}';\n          select public._record_account_access_mail({}, false);commit;",
                q(&receipt)
            ))
            .await?;
            assert_eq!(
                read(
                    &users["management"],
                    "null,null,'account.access_mail_failed'",
                    "aal1"
                )
                .await?["items"][0]["resource_id"],
                users["lecturer"]
            );
        }
        checks += 1;
        println!(
            "PASS Additional course, financial and failed-account events retain safe operational metadata"
        );

        // 16. Committed imports appear once; denied and rolled-back rows leave no operational entry
        {
            let key = random_uuid();
            let invalid = random_uuid();
            let submit = {
                let db = db.clone();
                move |who: &str, id: &str, payload: &str| {
                    let db = db.clone();
                    let who = who.to_owned();
                    let id = id.to_owned();
                    let payload = payload.to_owned();
                    async move {
                        db.actor(
                            &who,
                            &format!(
                                "select public.import_table_row({},'course-template',null,{}::jsonb)",
                                q(&id),
                                q(&payload)
                            ),
                        )
                        .await
                    }
                }
            };
            let payload = json!({ "title": secret }).to_string();
            let (s1, s2) = tokio::join!(
                submit(&users["admin"], &key, &payload),
                submit(&users["admin"], &key, &payload),
            );
            s1?;
            s2?;
            let err1 = submit(&users["admin"], &invalid, "{}")
                .await
                .expect_err("expected 22023");
            assert!(err1.matches("22023"), "expected 22023, got {err1}");
            let err2 = submit(&users["lecturer"], &random_uuid(), &payload)
                .await
                .expect_err("expected 42501");
            assert!(err2.matches("42501"), "expected 42501, got {err2}");
            let page = read(&users["management"], "null,null,'import.row_applied'", "aal1").await?;
            let resource_ids: Vec<&str> = page["items"]
                .as_array()
                .expect("items")
                .iter()
                .map(|entry| entry["resource_id"].as_str().expect("resource_id"))
                .collect();
            assert_eq!(resource_ids, vec![key.as_str()]);
            assert!(!serde_json::to_string(&page)?.contains(secret));
        }
        checks += 1;
        println!(
            "PASS Committed imports appear once; denied and rolled-back rows leave no operational entry"
        );

        // 17. Attendance receipts, ticket changes and terminal push/webhook outcomes expose only safe metadata
        {
            let org = random_uuid();
            let key = random_uuid();
            let webhook = random_uuid();
            let delivery = random_uuid();
            let device = random_uuid();
            let notification = random_uuid();
            let push = random_uuid();
            let template = random_uuid();
            let run = random_uuid();
            let session = random_uuid();
            let support = random_uuid();

            db.sql(&format!(
                "\n            insert into public.organisations(id,name) values ({org_q},'Fictional organisation');\n            insert into public.course_templates(id,title) values ({template_q},'Fictional course');\n            insert into public.course_runs(id,template_id,organisation_id) values ({run_q},{template_q},{org_q});\n            insert into public.course_sessions(id,course_run_id,starts_at,ends_at)\n              values ({session_q},{run_q},now(),now()+interval '1 hour');\n            insert into private.course_attendance_audit(session_id,user_id,actor_id,new_state,reason)\n              values ({session_q},{participant_q},{admin_q},jsonb_build_object('staff_note',{secret_q}),{secret_q});\n            insert into public.audit_events(actor_id,action,resource_id,details)\n              values ({admin_q},'support.status',{support_q},jsonb_build_object('body',{secret_q})),\n                     ({admin_q},'support.internal_note',{support_q},jsonb_build_object('body',{secret_q}));\n            insert into private.push_subscriptions(id,user_id,endpoint,p256dh,auth_secret,device_token,label)\n              values ({device_q},{participant_q},{secret_q},'fictional',{secret_q},gen_random_uuid(),'Fictional');\n            insert into public.notifications(id,user_id,kind) values ({notification_q},{participant_q},'audit_test');\n            insert into private.notification_push_outbox(id,notification_id,subscription_id,occurrence_at)\n              values ({push_q},{notification_q},{device_q},now());\n            insert into private.company_integration_keys(id,organisation_id,label,secret_hash,expires_at)\n              values ({key_q},{org_q},'Fictional key',sha256(convert_to({secret_q},'UTF8')),now()+interval '1 day');\n            insert into private.company_course_webhooks(id,integration_id,integration_version,destination,signing_secret)\n              values ({webhook_q},{key_q},1,'fictional',repeat('0',64));\n            insert into private.company_course_webhook_deliveries(id,event_id,subscription_id,course_id,event_type)\n              values ({delivery_q},gen_random_uuid(),{webhook_q},{run_q},'course.published');\n            update private.notification_push_outbox set state='leased' where id={push_q};\n            update private.notification_push_outbox set state='failed' where id={push_q};\n            update private.notification_push_outbox set state='failed' where id={push_q};\n            update private.company_course_webhook_deliveries set state='pending', attempts=1 where id={delivery_q};\n            update private.company_course_webhook_deliveries set state='delivered' where id={delivery_q};\n        ",
                org_q = q(&org),
                template_q = q(&template),
                run_q = q(&run),
                session_q = q(&session),
                participant_q = q(&users["participant"]),
                admin_q = q(&users["admin"]),
                secret_q = q(secret),
                support_q = q(&support),
                device_q = q(&device),
                notification_q = q(&notification),
                push_q = q(&push),
                key_q = q(&key),
                webhook_q = q(&webhook),
                delivery_q = q(&delivery),
            ))
            .await?;

            for (action, target) in [
                ("course.attendance_recorded", session.as_str()),
                ("support.status", support.as_str()),
                ("push.delivery_failed", push.as_str()),
                ("webhook.delivery_delivered", delivery.as_str()),
            ] {
                let page = read(
                    &users["management"],
                    &format!("null,null,{}", q(action)),
                    "aal1",
                )
                .await?;
                let resource_ids: Vec<String> = page["items"]
                    .as_array()
                    .expect("items")
                    .iter()
                    .map(|entry| q(entry["resource_id"].as_str().expect("resource_id")))
                    .collect();
                assert_eq!(resource_ids, vec![q(target)]);
                assert!(!serde_json::to_string(&page)?.contains(secret));
            }
            assert!(
                !read(&users["management"], "", "aal1").await?["items"]
                    .as_array()
                    .expect("items")
                    .iter()
                    .any(|entry| entry["action"] == "support.internal_note")
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.administration_activity\n            where resource_id in ({},{})",
                    q(&push),
                    q(&delivery)
                ))
                .await?,
                "2"
            );
        }
        checks += 1;
        println!(
            "PASS Attendance receipts, ticket changes and terminal push/webhook outcomes expose only safe metadata"
        );

        // 18. Only an active administrator can clear the activity journal; business receipts survive
        {
            let clear = {
                let db = db.clone();
                move |who: &str| {
                    let db = db.clone();
                    let who = who.to_owned();
                    async move {
                        let parsed = db
                            .actor_json(&who, "select public.clear_administration_activity(true)")
                            .await?;
                        rpc_response("clear_administration_activity", 200, &parsed)?;
                        Ok::<Value, QaError>(parsed)
                    }
                }
            };
            assert_eq!(
                db.sql(
                    "select has_function_privilege('anon','public.clear_administration_activity(boolean)','execute')",
                )
                .await?,
                "f"
            );
            for who in [
                users["management"].as_str(),
                users["lecturer"].as_str(),
                users["participant"].as_str(),
            ] {
                let err = clear(who).await.expect_err("expected 42501");
                assert!(err.matches("42501"), "expected 42501, got {err}");
            }
            let err = db
                .actor(
                    &users["admin"],
                    "select public.clear_administration_activity(false)",
                )
                .await
                .expect_err("expected 22023");
            assert!(err.matches("22023"), "expected 22023, got {err}");
            let expected: i64 = db
                .sql("select count(*) from private.administration_activity")
                .await?
                .parse()
                .map_err(|err| QaError::new(format!("Invalid count: {err}")))?;
            assert!(expected > 0);
            let (c1, c2) = tokio::join!(clear(&users["admin"]), clear(&users["peerAdmin"]));
            let mut removed_counts = [
                c1?["removed"].as_i64().expect("removed"),
                c2?["removed"].as_i64().expect("removed"),
            ];
            removed_counts.sort_unstable();
            assert_eq!(removed_counts, [0, expected]);
            assert_eq!(
                read(&users["management"], "", "aal1").await?["items"],
                json!([])
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.audit_events where id={}",
                    q(&safe)
                ))
                .await?,
                "1"
            );
            assert_eq!(
                clear(&users["peerAdmin"]).await?,
                json!({ "removed": 0 })
            );
            db.sql(&format!(
                "insert into public.audit_events(actor_id, action)\n                values ({}, 'taxonomy.created')",
                q(&users["admin"])
            ))
            .await?;
            assert_eq!(
                read(&users["management"], "", "aal1").await?["items"][0]["action"],
                "taxonomy.created"
            );
        }
        checks += 1;
        println!(
            "PASS Only an active administrator can clear the activity journal; business receipts survive"
        );

        // 19. Revoking current permissions and suspending an account blocks existing sessions
        {
            assert!(
                !read(&users["management"], "", "aal1").await?["items"]
                    .as_array()
                    .expect("items")
                    .is_empty()
            );
            db.sql(
                "delete from public.role_permissions where role='management' and permission='audit.activity.read'",
            )
            .await?;
            let err1 = read(&users["management"], "", "aal1")
                .await
                .expect_err("expected 42501");
            assert!(err1.matches("42501"), "expected 42501, got {err1}");
            db.sql(&format!(
                "delete\n                 from public.user_roles\n                 where user_id = {}",
                q(&users["peerAdmin"])
            ))
            .await?;
            let err2 = read(&users["peerAdmin"], "", "aal1")
                .await
                .expect_err("expected 42501");
            assert!(err2.matches("42501"), "expected 42501, got {err2}");
            let err3 = db
                .actor(
                    &users["peerAdmin"],
                    "select public.clear_administration_activity(true)",
                )
                .await
                .expect_err("expected 42501");
            assert!(err3.matches("42501"), "expected 42501, got {err3}");
            db.sql(&format!(
                "update public.profiles\n                 set active= false\n                 where id = {}",
                q(&users["admin"])
            ))
            .await?;
            let err4 = read(&users["admin"], "", "aal1")
                .await
                .expect_err("expected 42501");
            assert!(err4.matches("42501"), "expected 42501, got {err4}");
            let err5 = db
                .actor(
                    &users["admin"],
                    "select public.clear_administration_activity(true)",
                )
                .await
                .expect_err("expected 42501");
            assert!(err5.matches("42501"), "expected 42501, got {err5}");
        }
        checks += 1;
        println!(
            "PASS Revoking current permissions and suspending an account blocks existing sessions"
        );

        println!("{checks} admin audit PostgreSQL checks passed.");
        Ok(())
    })
    .await
    .expect("db_admin_audit failed");
}
