//! Real isolated PostgreSQL support lifecycle, privacy, file and race checks.
//!
//! Ported from `scripts/support-db-tests.mjs`.

use std::collections::BTreeSet;

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::contracts::assert_lms_response;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

fn assert_err_matches(err: &QaError, pattern: &str) {
    assert!(
        err.matches(pattern),
        "expected error matching {pattern:?}, got: {err}"
    );
}

async fn success_json(name: &str, result: Result<String, QaError>) -> Result<Value, QaError> {
    let raw = result?;
    let body: Value = serde_json::from_str(&raw)?;
    assert_lms_response(name, &body)?;
    Ok(body)
}

async fn success_text(name: &str, result: Result<String, QaError>) -> Result<String, QaError> {
    let raw = result?;
    assert_lms_response(name, &Value::String(raw.clone()))?;
    Ok(raw)
}

async fn create_ticket(
    db: &TestDatabase,
    who: &str,
    body: &Value,
    key: &str,
    aal: &str,
) -> Result<String, QaError> {
    let body_str = body.to_string();
    success_text(
        "create_support_ticket",
        db.actor_with_aal(
            who,
            aal,
            &format!(
                "select public.create_support_ticket({}::jsonb,'{key}')",
                q(&body_str)
            ),
        )
        .await,
    )
    .await
}

async fn get_ticket(db: &TestDatabase, who: &str, id: &str, aal: &str) -> Result<Value, QaError> {
    success_json(
        "support_ticket",
        db.actor_with_aal(who, aal, &format!("select public.support_ticket('{id}')"))
            .await,
    )
    .await
}

async fn list_tickets(
    db: &TestDatabase,
    who: &str,
    search: &str,
    aal: &str,
) -> Result<Value, QaError> {
    success_json(
        "support_tickets",
        db.actor_with_aal(
            who,
            aal,
            &format!("select public.support_tickets({})", q(search)),
        )
        .await,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn change_ticket(
    db: &TestDatabase,
    who: &str,
    id: &str,
    action: &str,
    body: &Value,
    version: i64,
    key: &str,
    aal: &str,
) -> Result<String, QaError> {
    let body_str = body.to_string();
    success_text(
        "update_support_ticket",
        db.actor_with_aal(
            who,
            aal,
            &format!(
                "select public.update_support_ticket('{id}',{},{}::jsonb,{version},'{key}')",
                q(action),
                q(&body_str),
            ),
        )
        .await,
    )
    .await
}

async fn make_file(
    db: &TestDatabase,
    who: &str,
    kind: &str,
    status: &str,
) -> Result<(String, String), QaError> {
    let document = random_uuid();
    let version = random_uuid();
    let c1 = random_uuid();
    let c2 = random_uuid();
    let obj_path = random_uuid();
    db.sql(&format!(
        "insert into public.documents(id, owner_id, uploaded_by, scope, kind, original_name, mime_type, size_bytes, status, client_id)\n                   values ('{document}', '{who}', '{who}', 'personal', {}, 'fictional.txt', 'text/plain', 10, {}, '{c1}');\n      insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256) values('{version}','{document}','{who}','{c2}',1,'{obj_path}','fictional.txt','text/plain',10,{},repeat('a',64));update public.documents set current_version_id='{version}' where id='{document}'",
        q(kind),
        q(status),
        q(status),
    ))
    .await?;
    Ok((document, version))
}

#[tokio::test]
async fn db_support() {
    if !qa::require_portal_test_mode("db_support") {
        return;
    }

    with_default_test_database("support_test", |db| async move {
        let owner = random_uuid();
        let peer = random_uuid();
        let admin = random_uuid();
        let support = random_uuid();
        let inactive = random_uuid();

        let users_values = [&owner, &peer, &admin, &support, &inactive]
            .iter()
            .map(|id| format!("('{id}','{id}@example.invalid')"))
            .collect::<Vec<_>>()
            .join(",");
        db.sql(&format!(
            "insert into auth.users(id,email) values {users_values};\n    insert into public.user_roles values('{owner}','senior_lecturer'),('{peer}','senior_lecturer'),('{admin}','admin'),('{support}','lecturer');\n    insert into public.role_permissions values('lecturer','support.manage');update public.profiles set active=false where id='{inactive}'",
        ))
        .await?;

        let payload = json!({
            "title": "Fictional support question %_",
            "category": "technical",
            "description": "Expected a readable fictional course page.",
        });

        let mut checks: usize = 0;

        // 1. Create is actor-owned, literal search is scoped, and concurrent retries create exactly one ticket
        let ticket = {
            let request = random_uuid();
            let (r0, r1) = tokio::join!(
                create_ticket(&db, &owner, &payload, &request, "aal1"),
                create_ticket(&db, &owner, &payload, &request, "aal1"),
            );
            let t0 = r0?;
            let t1 = r1?;
            assert_eq!(t0, t1);
            let ticket = t0;
            assert_eq!(
                db.sql(&format!(
                    "select count(*)\n                     from private.support_tickets\n                     where requester_id = '{owner}'"
                ))
                .await?,
                "1"
            );
            assert_eq!(
                list_tickets(&db, &owner, "%_", "aal1").await?["items"][0]["id"],
                ticket
            );
            assert_eq!(
                list_tickets(&db, &peer, "", "aal1").await?["items"]
                    .as_array()
                    .unwrap()
                    .len(),
                0
            );
            let mut changed_retry = payload.clone();
            changed_retry["title"] = json!("Changed retry");
            let err = create_ticket(&db, &owner, &changed_retry, &request, "aal1")
                .await
                .unwrap_err();
            assert_err_matches(&err, "retry conflict");
            checks += 1;
            println!(
                "PASS Create is actor-owned, literal search is scoped, and concurrent retries create exactly one ticket"
            );
            ticket
        };

        // 2. Peer/forged IDs and anonymous/inactive actors cannot access tickets or private ledgers
        {
            let err = get_ticket(&db, &peer, &ticket, "aal1").await.unwrap_err();
            assert_err_matches(&err, "Support access denied");
            let err = get_ticket(&db, &peer, &random_uuid(), "aal1")
                .await
                .unwrap_err();
            assert_err_matches(&err, "Support access denied");
            let err = get_ticket(&db, &inactive, &ticket, "aal1")
                .await
                .unwrap_err();
            assert_err_matches(&err, "Support access denied");
            let err = db
                .sql("set role anon;select public.support_context()")
                .await
                .unwrap_err();
            assert_err_matches(&err, "permission denied");
            let err = db
                .sql("set role authenticated;select public.support_context()")
                .await
                .unwrap_err();
            assert_err_matches(&err, "Support access denied");
            for who in [&owner, &admin, &support] {
                let err = db
                    .actor_with_aal(who, "aal1", "select * from private.support_tickets")
                    .await
                    .unwrap_err();
                assert_err_matches(&err, "permission denied");
            }
            checks += 1;
            println!(
                "PASS Peer/forged IDs and anonymous/inactive actors cannot access tickets or private ledgers"
            );
        }

        // 3. Support requires its explicit capability and permission, with no commercial or private-message bypass
        {
            assert_eq!(
                get_ticket(&db, &support, &ticket, "aal1").await?["can_manage"],
                true
            );
            assert_eq!(
                db.actor_with_aal(
                    &support,
                    "aal1",
                    "select private.has_permission('contracts.read') or private.has_permission('finance.manage')"
                )
                .await?,
                "f"
            );
            let owner_context = success_json(
                "support_context",
                db.actor(&owner, "select public.support_context()").await,
            )
            .await?;
            assert_eq!(owner_context["staff"], json!([]));
            assert_eq!(owner_context["report"], json!([]));
            let manager_context = success_json(
                "support_context",
                db.actor(&support, "select public.support_context()").await,
            )
            .await?;
            assert!(
                manager_context["staff"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|row| row["id"] == support)
            );
            assert!(
                manager_context["report"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|row| row["category"] == "technical" && row["total"] == 1)
            );
            assert_eq!(
                list_tickets(&db, &admin, "", "aal1").await?["items"]
                    .as_array()
                    .unwrap()
                    .len(),
                1
            );
            checks += 1;
            println!(
                "PASS Support requires its explicit capability and permission, with no commercial or private-message bypass"
            );
        }

        // 4. Malformed payloads, role-like fields and foreign resource references are rejected
        {
            let invalid_bodies = [
                json!({
                    "title": "",
                    "category": "technical",
                    "description": "Expected a readable fictional course page.",
                }),
                json!({
                    "title": "Fictional support question %_",
                    "category": "sql",
                    "description": "Expected a readable fictional course page.",
                }),
                json!({
                    "title": "Fictional support question %_",
                    "category": "technical",
                    "description": "Expected a readable fictional course page.",
                    "requester_id": peer,
                }),
                json!({
                    "title": [],
                    "category": "technical",
                    "description": "Expected a readable fictional course page.",
                }),
                json!({
                    "title": "Fictional support question %_",
                    "category": "technical",
                    "description": null,
                }),
            ];
            for body in &invalid_bodies {
                let err = create_ticket(&db, &owner, body, &random_uuid(), "aal1")
                    .await
                    .unwrap_err();
                assert_err_matches(&err, "Invalid support ticket");
            }
            let mut with_claim = payload.clone();
            with_claim["claim_id"] = json!(random_uuid());
            let err = create_ticket(&db, &owner, &with_claim, &random_uuid(), "aal1")
                .await
                .unwrap_err();
            assert_err_matches(&err, "Related resource access denied");

            let mut with_org = payload.clone();
            with_org["organisation_id"] = json!(random_uuid());
            let err = create_ticket(&db, &owner, &with_org, &random_uuid(), "aal1")
                .await
                .unwrap_err();
            assert_err_matches(&err, "Related resource access denied");

            let err = db
                .actor(&owner, "select public.support_tickets('', 'unknown')")
                .await
                .unwrap_err();
            assert_err_matches(&err, "Invalid support filter");
            checks += 1;
            println!(
                "PASS Malformed payloads, role-like fields and foreign resource references are rejected"
            );
        }

        // 5. Personal inbox remains self-only for managers and the staff inbox has independent access and grouped filters
        {
            let own = |who: &str| {
                let db = db.clone();
                let who = who.to_owned();
                async move {
                    success_json(
                        "support_inbox",
                        db.actor(&who, "select public.support_inbox('own')").await,
                    )
                    .await
                }
            };
            let staff = |who: &str, status: &str| {
                let db = db.clone();
                let who = who.to_owned();
                let status = status.to_owned();
                async move {
                    success_json(
                        "support_inbox",
                        db.actor(
                            &who,
                            &format!("select public.support_inbox('staff','',{})", q(&status)),
                        )
                        .await,
                    )
                    .await
                }
            };
            let mut staff_payload = payload.clone();
            staff_payload["title"] = json!("Fictional support staff requester");
            let staff_ticket =
                create_ticket(&db, &support, &staff_payload, &random_uuid(), "aal1").await?;
            let own_support_ids: Vec<String> = own(&support).await?["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v["id"].as_str().unwrap().to_owned())
                .collect();
            assert_eq!(own_support_ids, vec![staff_ticket.clone()]);

            let own_owner_ids: Vec<String> = own(&owner).await?["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v["id"].as_str().unwrap().to_owned())
                .collect();
            assert_eq!(own_owner_ids, vec![ticket.clone()]);

            let staff_active_ids: BTreeSet<String> = staff(&support, "active").await?["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v["id"].as_str().unwrap().to_owned())
                .collect();
            assert_eq!(
                staff_active_ids,
                BTreeSet::from([staff_ticket, ticket.clone()])
            );

            assert_eq!(staff(&support, "waiting_for_user").await?["items"], json!([]));
            assert_eq!(staff(&support, "finished").await?["items"], json!([]));

            let err = staff(&owner, "").await.unwrap_err();
            assert_err_matches(&err, "Support access denied");
            let err = db
                .actor(&inactive, "select public.support_inbox('own')")
                .await
                .unwrap_err();
            assert_err_matches(&err, "Support access denied");
            let err = db
                .sql("set role anon;select public.support_inbox('own')")
                .await
                .unwrap_err();
            assert_err_matches(&err, "permission denied");
            let err = db
                .actor(&support, "select public.support_tickets('','active')")
                .await
                .unwrap_err();
            assert_err_matches(&err, "Invalid support filter");
            checks += 1;
            println!(
                "PASS Personal inbox remains self-only for managers and the staff inbox has independent access and grouped filters"
            );
        }

        // 6. Public ticket activity notifies the current assignee or falls back to the current support team
        {
            let next_assignee = random_uuid();
            db.sql(&format!(
                "insert into auth.users(id,email) values ({},{});\n                insert into public.user_roles values ({},'lecturer')",
                q(&next_assignee),
                q(&format!("{next_assignee}@example.invalid")),
                q(&next_assignee),
            ))
            .await?;
            let mut focused_payload = payload.clone();
            focused_payload["title"] = json!("Fictional support recipient handoff");
            let focused =
                create_ticket(&db, &owner, &focused_payload, &random_uuid(), "aal1").await?;
            let clear = || {
                let db = db.clone();
                let focused = focused.clone();
                async move {
                    db.sql(&format!(
                        "update public.notifications set read_at=clock_timestamp()\n                where kind='support_update' and resource_id={}",
                        q(&focused)
                    ))
                    .await
                }
            };
            let unread = || {
                let db = db.clone();
                let focused = focused.clone();
                async move {
                    db.sql_json(&format!(
                        "select coalesce(jsonb_agg(user_id order by user_id),'[]')\n                from public.notifications where kind='support_update' and resource_id={} and read_at is null",
                        q(&focused)
                    ))
                    .await
                }
            };
            let assign = |user_id: Value, version: i64| {
                let db = db.clone();
                let admin = admin.clone();
                let focused = focused.clone();
                async move {
                    change_ticket(
                        &db,
                        &admin,
                        &focused,
                        "assign",
                        &json!({ "user_id": user_id }),
                        version,
                        &random_uuid(),
                        "aal1",
                    )
                    .await
                }
            };

            assign(json!(support), 1).await?;
            clear().await?;
            assign(json!(next_assignee), 2).await?;
            assert_eq!(
                get_ticket(&db, &admin, &focused, "aal1").await?["assigned_to"],
                next_assignee
            );
            let mut expected = vec![owner.clone(), next_assignee.clone()];
            expected.sort();
            assert_eq!(unread().await?, json!(expected));

            clear().await?;
            assign(Value::Null, 3).await?;
            assert_eq!(
                get_ticket(&db, &admin, &focused, "aal1").await?["assigned_to"],
                Value::Null
            );
            let mut expected = vec![owner.clone(), support.clone(), next_assignee.clone()];
            expected.sort();
            assert_eq!(unread().await?, json!(expected));

            assign(json!(next_assignee), 4).await?;
            clear().await?;
            db.sql(&format!(
                "delete from public.user_roles where user_id={}",
                q(&next_assignee)
            ))
            .await?;
            let err = get_ticket(&db, &next_assignee, &focused, "aal1")
                .await
                .unwrap_err();
            assert_err_matches(&err, "Support access denied");
            change_ticket(
                &db,
                &owner,
                &focused,
                "reply",
                &json!({ "body": "Fictional public follow-up" }),
                5,
                &random_uuid(),
                "aal1",
            )
            .await?;
            assert_eq!(
                get_ticket(&db, &admin, &focused, "aal1").await?["assigned_to"],
                next_assignee
            );
            let mut expected = vec![admin.clone(), support.clone()];
            expected.sort();
            assert_eq!(unread().await?, json!(expected));
            clear().await?;
            change_ticket(
                &db,
                &admin,
                &focused,
                "internal_note",
                &json!({ "body": "Fictional private note" }),
                6,
                &random_uuid(),
                "aal1",
            )
            .await?;
            assert_eq!(unread().await?, json!([]));
            checks += 1;
            println!(
                "PASS Public ticket activity notifies the current assignee or falls back to the current support team"
            );
        }

        // 7. Partial support links preserve hidden references and legacy updates retain full-replacement semantics
        {
            let editor = random_uuid();
            let organisation = random_uuid();
            let course_company = random_uuid();
            let template = random_uuid();
            let course = random_uuid();
            // The editor can access a course through their own company, but
            // support authority alone cannot reveal the separate linked company.
            db.sql(&format!(
                "insert into auth.users(id,email) values ({},{});\n                insert into public.user_roles values ({},'lecturer'),({},'client');\n                insert into public.organisations(id,name) values\n                    ({},'Fictional private support company'),\n                    ({},'Fictional support course company');\n                insert into public.client_organisation_memberships(user_id,organisation_id)\n                    values ({},{});\n                insert into public.course_templates(id,title) values ({},'Fictional support link course');\n                insert into public.course_runs(id,template_id,organisation_id,published)\n                    values ({},{},{},true)",
                q(&editor),
                q(&format!("{editor}@example.invalid")),
                q(&editor),
                q(&editor),
                q(&organisation),
                q(&course_company),
                q(&editor),
                q(&course_company),
                q(&template),
                q(&course),
                q(&template),
                q(&course_company),
            ))
            .await?;
            let mut linked_payload = payload.clone();
            linked_payload["title"] = json!("Fictional partially editable links");
            linked_payload["organisation_id"] = json!(organisation);
            let linked =
                create_ticket(&db, &admin, &linked_payload, &random_uuid(), "aal1").await?;
            assert_eq!(
                get_ticket(&db, &editor, &linked, "aal1").await?["organisation_id"],
                Value::Null
            );
            let err = change_ticket(
                &db,
                &editor,
                &linked,
                "links",
                &json!({ "partial": true, "organisation_id": null }),
                1,
                &random_uuid(),
                "aal1",
            )
            .await
            .unwrap_err();
            assert_err_matches(&err, "Related resource access denied");
            let err = change_ticket(
                &db,
                &editor,
                &linked,
                "links",
                &json!({ "course_run_id": course }),
                1,
                &random_uuid(),
                "aal1",
            )
            .await
            .unwrap_err();
            assert_err_matches(&err, "Related resource access denied");
            let err = change_ticket(
                &db,
                &editor,
                &linked,
                "links",
                &json!({ "partial": true, "course_run_id": "" }),
                1,
                &random_uuid(),
                "aal1",
            )
            .await
            .unwrap_err();
            assert_err_matches(&err, "Invalid support links");

            let addition = json!({ "partial": true, "course_run_id": course });
            let request = random_uuid();
            assert_eq!(
                change_ticket(&db, &editor, &linked, "links", &addition, 1, &request, "aal1")
                    .await?,
                linked
            );
            assert_eq!(
                change_ticket(&db, &editor, &linked, "links", &addition, 1, &request, "aal1")
                    .await?,
                linked
            );
            let mut current = get_ticket(&db, &admin, &linked, "aal1").await?;
            assert_eq!(current["version"], 2);
            assert_eq!(current["course_run_id"], course);
            assert_eq!(current["organisation_id"], organisation);

            let err = change_ticket(
                &db,
                &editor,
                &linked,
                "links",
                &json!({ "partial": true, "course_run_id": null }),
                1,
                &random_uuid(),
                "aal1",
            )
            .await
            .unwrap_err();
            assert_err_matches(&err, "Support ticket changed; reload");

            change_ticket(
                &db,
                &editor,
                &linked,
                "links",
                &json!({ "partial": true, "course_run_id": null }),
                2,
                &random_uuid(),
                "aal1",
            )
            .await?;
            current = get_ticket(&db, &admin, &linked, "aal1").await?;
            assert_eq!(current["version"], 3);
            assert_eq!(current["course_run_id"], Value::Null);
            assert_eq!(current["organisation_id"], organisation);

            let mut legacy_payload = payload.clone();
            legacy_payload["title"] = json!("Fictional legacy support links");
            legacy_payload["course_run_id"] = json!(course);
            legacy_payload["organisation_id"] = json!(organisation);
            let legacy =
                create_ticket(&db, &admin, &legacy_payload, &random_uuid(), "aal1").await?;
            change_ticket(
                &db,
                &admin,
                &legacy,
                "links",
                &json!({ "course_run_id": "" }),
                1,
                &random_uuid(),
                "aal1",
            )
            .await?;
            let replaced = get_ticket(&db, &admin, &legacy, "aal1").await?;
            assert_eq!(replaced["course_run_id"], Value::Null);
            assert_eq!(replaced["organisation_id"], Value::Null);
            checks += 1;
            println!(
                "PASS Partial support links preserve hidden references and legacy updates retain full-replacement semantics"
            );
        }

        // 8. Replies are append-only and retries do not duplicate messages, history or notifications
        {
            let key = random_uuid();
            let reply_body = json!({ "body": "A fictional update <script>safe text</script>" });
            change_ticket(&db, &owner, &ticket, "reply", &reply_body, 1, &key, "aal1").await?;
            change_ticket(&db, &owner, &ticket, "reply", &reply_body, 1, &key, "aal1").await?;
            assert_eq!(
                get_ticket(&db, &owner, &ticket, "aal1").await?["messages"]
                    .as_array()
                    .unwrap()
                    .len(),
                1
            );
            assert_eq!(
                get_ticket(&db, &owner, &ticket, "aal1").await?["version"],
                2
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*)\n                     from private.support_events\n                     where ticket_id = '{ticket}' and action ='reply'"
                ))
                .await?,
                "1"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*)\n                     from public.notifications\n                     where user_id = '{support}'\n                       and resource_id = '{ticket}'"
                ))
                .await?,
                "1"
            );
            let err = change_ticket(
                &db,
                &owner,
                &ticket,
                "reply",
                &json!({ "body": "Different retry" }),
                1,
                &key,
                "aal1",
            )
            .await
            .unwrap_err();
            assert_err_matches(&err, "retry conflict");
            let err = db
                .actor(
                    &owner,
                    "update private.support_messages set body='overwrite'",
                )
                .await
                .unwrap_err();
            assert_err_matches(&err, "permission denied");
            checks += 1;
            println!(
                "PASS Replies are append-only and retries do not duplicate messages, history or notifications"
            );
        }

        // 9. Internal messages and internal history never appear in requester projections or notifications
        {
            let before = db
                .sql(&format!(
                    "select coalesce(max(created_at)::text, '')\n                 from public.notifications\n                 where user_id = '{owner}'\n                   and resource_id = '{ticket}'"
                ))
                .await?;
            change_ticket(
                &db,
                &support,
                &ticket,
                "internal_note",
                &json!({ "body": "Restricted fictional internal note" }),
                2,
                &random_uuid(),
                "aal1",
            )
            .await?;
            let own = get_ticket(&db, &owner, &ticket, "aal1").await?;
            let staff = get_ticket(&db, &support, &ticket, "aal1").await?;
            assert_eq!(own["messages"].as_array().unwrap().len(), 1);
            assert_eq!(staff["messages"].as_array().unwrap().len(), 2);
            assert!(!own.to_string().contains("Restricted fictional"));
            assert!(
                !own["events"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|e| e["action"] == "internal_note")
            );
            assert_eq!(
                db.sql(&format!(
                    "select coalesce(max(created_at)::text, '')\n                     from public.notifications\n                     where user_id = '{owner}'\n                       and resource_id = '{ticket}'"
                ))
                .await?,
                before
            );
            let err = change_ticket(
                &db,
                &owner,
                &ticket,
                "internal_note",
                &json!({ "body": "Attempted internal note" }),
                3,
                &random_uuid(),
                "aal1",
            )
            .await
            .unwrap_err();
            assert_err_matches(&err, "Support management required");
            checks += 1;
            println!(
                "PASS Internal messages and internal history never appear in requester projections or notifications"
            );
        }

        // 10. Versioned status transitions preserve reasons; requester cannot approve or silently close
        {
            let err = change_ticket(
                &db,
                &owner,
                &ticket,
                "status",
                &json!({ "status": "in_progress", "reason": "Start" }),
                3,
                &random_uuid(),
                "aal1",
            )
            .await
            .unwrap_err();
            assert_err_matches(&err, "Support management required");

            let err = change_ticket(
                &db,
                &support,
                &ticket,
                "status",
                &json!({ "status": "closed", "reason": "Skip" }),
                3,
                &random_uuid(),
                "aal1",
            )
            .await
            .unwrap_err();
            assert_err_matches(&err, "Invalid support status transition");

            change_ticket(
                &db,
                &support,
                &ticket,
                "status",
                &json!({ "status": "in_progress", "reason": "Investigating fictional problem" }),
                3,
                &random_uuid(),
                "aal1",
            )
            .await?;
            change_ticket(
                &db,
                &support,
                &ticket,
                "status",
                &json!({ "status": "waiting_for_user", "reason": "Need a reproduction" }),
                4,
                &random_uuid(),
                "aal1",
            )
            .await?;
            change_ticket(
                &db,
                &owner,
                &ticket,
                "reply",
                &json!({ "body": "Reproduction supplied" }),
                5,
                &random_uuid(),
                "aal1",
            )
            .await?;
            change_ticket(
                &db,
                &support,
                &ticket,
                "status",
                &json!({ "status": "resolved", "reason": "Fictional fix verified" }),
                6,
                &random_uuid(),
                "aal1",
            )
            .await?;
            let err = change_ticket(
                &db,
                &owner,
                &ticket,
                "reply",
                &json!({ "body": "Cannot reply while resolved" }),
                7,
                &random_uuid(),
                "aal1",
            )
            .await
            .unwrap_err();
            assert_err_matches(&err, "Reopen ticket");

            change_ticket(
                &db,
                &support,
                &ticket,
                "status",
                &json!({ "status": "closed", "reason": "Resolution accepted" }),
                7,
                &random_uuid(),
                "aal1",
            )
            .await?;
            assert_eq!(
                get_ticket(&db, &owner, &ticket, "aal1").await?["status"],
                "closed"
            );
            change_ticket(
                &db,
                &owner,
                &ticket,
                "reopen",
                &json!({ "reason": "A fictional regression remains" }),
                8,
                &random_uuid(),
                "aal1",
            )
            .await?;
            let current = get_ticket(&db, &owner, &ticket, "aal1").await?;
            assert_eq!(current["status"], "open");
            assert_eq!(
                current["events"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|e| e["action"] == "status")
                    .count(),
                4
            );
            checks += 1;
            println!(
                "PASS Versioned status transitions preserve reasons; requester cannot approve or silently close"
            );
        }

        // 11. Two concurrent management changes cannot overwrite the same reviewed version
        {
            let body_high = json!({ "priority": "high" });
            let body_urgent = json!({ "priority": "urgent" });
            let key_support = random_uuid();
            let key_admin = random_uuid();
            let (r_support, r_admin) = tokio::join!(
                change_ticket(
                    &db,
                    &support,
                    &ticket,
                    "priority",
                    &body_high,
                    9,
                    &key_support,
                    "aal1",
                ),
                change_ticket(
                    &db,
                    &admin,
                    &ticket,
                    "priority",
                    &body_urgent,
                    9,
                    &key_admin,
                    "aal1",
                ),
            );
            let outcomes = [r_support, r_admin];
            let fulfilled = outcomes.iter().filter(|r| r.is_ok()).count();
            assert_eq!(fulfilled, 1);
            let conflict_rejected = outcomes
                .iter()
                .filter(|r| match r {
                    Err(err) => err
                        .message
                        .find("PT409")
                        .is_some_and(|pos| err.message[pos..].contains("Support ticket changed")),
                    Ok(_) => false,
                })
                .count();
            assert_eq!(conflict_rejected, 1);
            assert_eq!(
                get_ticket(&db, &owner, &ticket, "aal1").await?["version"],
                10
            );
            checks += 1;
            println!(
                "PASS Two concurrent management changes cannot overwrite the same reviewed version"
            );
        }

        // 12. Assignments validate current active support capability and preserve ordinary user isolation
        {
            let err = change_ticket(
                &db,
                &support,
                &ticket,
                "assign",
                &json!({ "user_id": peer }),
                10,
                &random_uuid(),
                "aal1",
            )
            .await
            .unwrap_err();
            assert_err_matches(&err, "assignee unavailable");

            change_ticket(
                &db,
                &support,
                &ticket,
                "assign",
                &json!({ "user_id": support }),
                10,
                &random_uuid(),
                "aal1",
            )
            .await?;
            assert_eq!(
                get_ticket(&db, &owner, &ticket, "aal1").await?["assigned_to"],
                support
            );
            let err = change_ticket(
                &db,
                &peer,
                &ticket,
                "reply",
                &json!({ "body": "Cross-user attempt" }),
                11,
                &random_uuid(),
                "aal1",
            )
            .await
            .unwrap_err();
            assert_err_matches(&err, "Support access denied");
            checks += 1;
            println!(
                "PASS Assignments validate current active support capability and preserve ordinary user isolation"
            );
        }

        // 13. Only dedicated own clean material uploads can be attached; contracts and foreign/quarantined files reject
        let attachment = {
            let invalid_files = [
                make_file(&db, &owner, "contract", "clean").await?,
                make_file(&db, &peer, "material", "clean").await?,
                make_file(&db, &owner, "material", "quarantined").await?,
            ];
            for (doc_id, _) in &invalid_files {
                let err = change_ticket(
                    &db,
                    &owner,
                    &ticket,
                    "attach",
                    &json!({ "document_id": doc_id, "internal": false }),
                    11,
                    &random_uuid(),
                    "aal1",
                )
                .await
                .unwrap_err();
                assert_err_matches(&err, "Dedicated clean attachment required");
            }
            let attachment = make_file(&db, &owner, "material", "clean").await?;
            change_ticket(
                &db,
                &owner,
                &ticket,
                "attach",
                &json!({ "document_id": attachment.0, "internal": false }),
                11,
                &random_uuid(),
                "aal1",
            )
            .await?;
            assert_eq!(
                get_ticket(&db, &owner, &ticket, "aal1").await?["attachments"]
                    .as_array()
                    .unwrap()
                    .len(),
                1
            );
            assert_eq!(
                db.actor_with_aal(
                    &support,
                    "aal1",
                    &format!("select private.can_access_document('{}')", attachment.0),
                )
                .await?,
                "t"
            );
            assert_eq!(
                db.actor(
                    &peer,
                    &format!("select private.can_access_document('{}')", attachment.0),
                )
                .await?,
                "f"
            );
            assert_eq!(
                db.actor(
                    &support,
                    &format!("select private.can_access_document('{}')", attachment.0),
                )
                .await?,
                "t"
            );
            let err = db
                .actor(
                    &owner,
                    &format!(
                        "select public.rename_document('{}','hide.txt',true)",
                        attachment.0
                    ),
                )
                .await
                .unwrap_err();
            assert_err_matches(&err, "immutable");
            let err = db
                .sql(&format!(
                    "update public.document_versions set sha256=repeat('b',64) where id='{}'",
                    attachment.1
                ))
                .await
                .unwrap_err();
            assert_err_matches(&err, "immutable");
            let unrelated = make_file(&db, &peer, "material", "clean").await?;
            let err = db
                .sql(&format!(
                    "update public.document_versions set document_id='{}',version=2 where id='{}'",
                    attachment.0, unrelated.1
                ))
                .await
                .unwrap_err();
            assert_err_matches(&err, "immutable");
            checks += 1;
            println!(
                "PASS Only dedicated own clean material uploads can be attached; contracts and foreign/quarantined files reject"
            );
            attachment
        };

        // 14. Restricted attachments remain hidden from requester and ordinary support tokens
        let internal_attachment = {
            let file = make_file(&db, &support, "material", "clean").await?;
            change_ticket(
                &db,
                &support,
                &ticket,
                "attach",
                &json!({ "document_id": file.0, "internal": true }),
                12,
                &random_uuid(),
                "aal1",
            )
            .await?;
            assert_eq!(
                get_ticket(&db, &owner, &ticket, "aal1").await?["attachments"]
                    .as_array()
                    .unwrap()
                    .len(),
                1
            );
            assert_eq!(
                get_ticket(&db, &support, &ticket, "aal1").await?["attachments"]
                    .as_array()
                    .unwrap()
                    .len(),
                2
            );
            assert_eq!(
                db.actor(
                    &owner,
                    &format!("select private.can_access_document('{}')", file.0),
                )
                .await?,
                "f"
            );
            assert_eq!(
                db.actor_with_aal(
                    &admin,
                    "aal1",
                    &format!("select private.can_access_document('{}')", file.0),
                )
                .await?,
                "t"
            );
            assert_eq!(
                db.actor(
                    &support,
                    &format!("select private.can_access_document('{}')", file.0),
                )
                .await?,
                "t",
                "Current support permission grants its explicitly attached evidence"
            );
            checks += 1;
            println!("PASS Restricted attachments remain hidden from requester and ordinary support tokens");
            file
        };

        // 15. Current permission revocation and suspended owners remove ticket and attachment reads
        {
            db.sql(
                "delete from public.role_permissions where role='lecturer' and permission='support.manage'",
            )
            .await?;
            let err = get_ticket(&db, &support, &ticket, "aal1")
                .await
                .unwrap_err();
            assert_err_matches(&err, "Support access denied");
            assert_eq!(
                db.actor_with_aal(
                    &support,
                    "aal1",
                    &format!("select private.can_access_document('{}')", attachment.0),
                )
                .await?,
                "f"
            );
            assert_eq!(
                db.actor_with_aal(
                    &support,
                    "aal1",
                    &format!(
                        "select private.can_access_document('{}')",
                        internal_attachment.0
                    ),
                )
                .await?,
                "f",
                "Former support uploader loses its own attached restricted evidence too"
            );
            db.sql(&format!(
                "update public.profiles set active=false where id='{owner}'"
            ))
            .await?;
            let err = get_ticket(&db, &owner, &ticket, "aal1").await.unwrap_err();
            assert_err_matches(&err, "Support access denied");
            assert_eq!(
                db.actor(
                    &owner,
                    &format!("select private.can_access_document('{}')", attachment.0),
                )
                .await?,
                "f"
            );
            checks += 1;
            println!(
                "PASS Current permission revocation and suspended owners remove ticket and attachment reads"
            );
        }

        println!("\n{checks} support-desk PostgreSQL groups passed.");
        Ok(())
    })
    .await
    .expect("db_support failed");
}
