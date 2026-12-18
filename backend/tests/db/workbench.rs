//! Real disposable PostgreSQL/RLS checks for the lecturer workbench.
//!
//! Ported from `scripts/workbench-db-tests.mjs`.

use std::collections::BTreeSet;

use serde_json::{Map, Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

fn j(v: &Value) -> String {
    format!("{}::jsonb", q(&v.to_string()))
}

async fn rpc(
    db: &TestDatabase,
    id: &str,
    name: &str,
    args: &[String],
    aal: &str,
) -> Result<Value, QaError> {
    let raw = db
        .actor_with_aal(
            id,
            aal,
            &format!(
                "select coalesce(to_jsonb(public.{name}({})),'null'::jsonb)",
                args.join(",")
            ),
        )
        .await?;
    Ok(serde_json::from_str(&raw)?)
}

fn task_payload(owner: &str, extra: Value) -> Value {
    let mut map = Map::new();
    map.insert("title".to_owned(), json!("Fictional task"));
    map.insert(
        "description".to_owned(),
        json!("Authored private description"),
    );
    map.insert("state".to_owned(), json!("open"));
    map.insert("due_at".to_owned(), Value::Null);
    map.insert("time_zone".to_owned(), json!("Europe/Berlin"));
    map.insert("scope".to_owned(), json!("private"));
    map.insert("assignee_id".to_owned(), json!(owner));
    map.insert("source_message_id".to_owned(), Value::Null);
    if let Value::Object(extra_map) = extra {
        for (k, v) in extra_map {
            map.insert(k, v);
        }
    }
    Value::Object(map)
}

#[tokio::test]
async fn db_workbench() {
    if !qa::require_portal_test_mode("db_workbench") {
        return;
    }

    with_default_test_database("workbench_test", |db| async move {
        let owner = random_uuid();
        let peer = random_uuid();
        let admin = random_uuid();

        db.sql(&format!(
            "insert into auth.users(id,email) values({},'work-owner@example.invalid'),({},'work-peer@example.invalid'),({},'work-admin@example.invalid');\
             insert into public.user_roles(user_id,role) values({},'lecturer'),({},'lecturer'),({},'admin')",
            q(&owner),
            q(&peer),
            q(&admin),
            q(&owner),
            q(&peer),
            q(&admin),
        ))
        .await?;

        let create = |id: &str, p: Value, request: &str| {
            let db = db.clone();
            let id = id.to_owned();
            let request = request.to_owned();
            async move {
                rpc(
                    &db,
                    &id,
                    "save_work_task",
                    &[
                        "null".to_owned(),
                        j(&p),
                        "0".to_owned(),
                        q(&request),
                    ],
                    "aal1",
                )
                .await
            }
        };

        let mut checks = 0_usize;

        // Check 1: Private tasks stay hidden from peers and administrator; identity is server-owned
        let first = create(&owner, task_payload(&owner, json!({})), &random_uuid()).await?;
        let first_id = first["id"]
            .as_str()
            .ok_or_else(|| QaError::new("first task missing id"))?
            .to_owned();
        let first_version = first["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("first task missing version"))?;

        assert_eq!(
            rpc(&db, &owner, "work_tasks", &[], "aal1").await?["items"]
                .as_array()
                .ok_or_else(|| QaError::new("items must be array"))?
                .len(),
            1
        );
        assert_eq!(
            rpc(&db, &peer, "work_tasks", &[], "aal1").await?["items"],
            json!([])
        );
        assert_eq!(
            rpc(&db, &admin, "work_tasks", &[], "aal1").await?["items"],
            json!([])
        );

        let err = db
            .actor_with_aal(&admin, "aal1", "select * from private.work_tasks")
            .await
            .expect_err("expected permission denied");
        assert!(err.matches("permission denied"), "{err}");

        let err = create(
            &owner,
            task_payload(&owner, json!({ "assignee_id": peer })),
            &random_uuid(),
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        let err = create(
            &owner,
            task_payload(&owner, json!({ "creator_id": admin })),
            &random_uuid(),
        )
        .await
        .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");

        println!("PASS Private tasks stay hidden from peers and administrator; identity is server-owned");
        checks += 1;

        // Check 2: Create retries are idempotent; changed payload with same request is rejected
        {
            let key = random_uuid();
            let a = create(
                &owner,
                task_payload(&owner, json!({ "title": "Retry task" })),
                &key,
            )
            .await?;
            let b = create(
                &owner,
                task_payload(&owner, json!({ "title": "Retry task" })),
                &key,
            )
            .await?;
            assert_eq!(a["id"], b["id"]);
            let err = create(
                &owner,
                task_payload(&owner, json!({ "title": "Changed retry" })),
                &key,
            )
            .await
            .expect_err("expected 22023");
            assert!(err.matches("22023"), "{err}");
        }
        println!("PASS Create retries are idempotent; changed payload with same request is rejected");
        checks += 1;

        // Check 3: Concurrent task revisions choose one committed winner and preserve history
        {
            let args_doing = [
                q(&first_id),
                j(&task_payload(&owner, json!({ "state": "doing" }))),
                first_version.to_string(),
                "null".to_owned(),
            ];
            let args_done = [
                q(&first_id),
                j(&task_payload(&owner, json!({ "state": "done" }))),
                first_version.to_string(),
                "null".to_owned(),
            ];
            let (r_doing, r_done) = tokio::join!(
                rpc(&db, &owner, "save_work_task", &args_doing, "aal1"),
                rpc(&db, &owner, "save_work_task", &args_done, "aal1"),
            );
            let results = [r_doing, r_done];
            let fulfilled = results.iter().filter(|r| r.is_ok()).count();
            assert_eq!(fulfilled, 1);
            let rejected = results
                .iter()
                .find_map(|r| r.as_ref().err())
                .ok_or_else(|| QaError::new("expected one rejected concurrent revision"))?;
            assert!(rejected.matches("40001"), "{rejected}");
            assert_eq!(
                rpc(&db, &owner, "work_task_history", &[q(&first_id)], "aal1")
                    .await?
                    .as_array()
                    .ok_or_else(|| QaError::new("history must be array"))?
                    .len(),
                2
            );
            let err = rpc(&db, &peer, "work_task_history", &[q(&first_id)], "aal1")
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
        }
        println!("PASS Concurrent task revisions choose one committed winner and preserve history");
        checks += 1;

        // Check 4: Atomic bulk update rolls back earlier items on a stale later revision
        {
            let a = create(
                &owner,
                task_payload(&owner, json!({ "title": "Bulk A" })),
                &random_uuid(),
            )
            .await?;
            let b = create(
                &owner,
                task_payload(&owner, json!({ "title": "Bulk B" })),
                &random_uuid(),
            )
            .await?;
            let err = rpc(
                &db,
                &owner,
                "bulk_work_task_state",
                &[
                    j(&json!([
                        { "id": a["id"], "version": a["version"] },
                        { "id": b["id"], "version": 999 },
                    ])),
                    q("done"),
                ],
                "aal1",
            )
            .await
            .expect_err("expected 40001");
            assert!(err.matches("40001"), "{err}");

            let list = rpc(&db, &owner, "work_tasks", &[], "aal1").await?;
            let items = list["items"]
                .as_array()
                .ok_or_else(|| QaError::new("items must be array"))?;
            let item_a = items
                .iter()
                .find(|t| t["id"] == a["id"])
                .ok_or_else(|| QaError::new("missing task a"))?;
            let item_b = items
                .iter()
                .find(|t| t["id"] == b["id"])
                .ok_or_else(|| QaError::new("missing task b"))?;
            assert_eq!(item_a["state"], "open");
            assert_eq!(item_b["state"], "open");

            assert_eq!(
                rpc(
                    &db,
                    &owner,
                    "bulk_work_task_state",
                    &[
                        j(&json!([
                            { "id": a["id"], "version": a["version"] },
                            { "id": b["id"], "version": b["version"] },
                        ])),
                        q("done"),
                    ],
                    "aal1",
                )
                .await?,
                json!(2)
            );
        }
        println!("PASS Atomic bulk update rolls back earlier items on a stale later revision");
        checks += 1;

        // Check 5: Operations delegation needs current management permission; assignee can change status only
        {
            let err = create(
                &owner,
                task_payload(&owner, json!({ "scope": "operations", "assignee_id": peer })),
                &random_uuid(),
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            let operation = create(
                &admin,
                task_payload(&owner, json!({ "scope": "operations", "assignee_id": peer })),
                &random_uuid(),
            )
            .await?;
            let operation_id = operation["id"]
                .as_str()
                .ok_or_else(|| QaError::new("operation missing id"))?;
            let operation_version = operation["version"]
                .as_i64()
                .ok_or_else(|| QaError::new("operation missing version"))?;

            assert_eq!(
                rpc(&db, &peer, "work_tasks", &[], "aal1").await?["items"][0]["id"],
                operation["id"]
            );

            let err = rpc(
                &db,
                &peer,
                "save_work_task",
                &[
                    q(operation_id),
                    j(&task_payload(
                        &owner,
                        json!({
                            "title": "Forged title",
                            "scope": "operations",
                            "assignee_id": peer,
                        }),
                    )),
                    operation_version.to_string(),
                    "null".to_owned(),
                ],
                "aal1",
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            let updated = rpc(
                &db,
                &peer,
                "save_work_task",
                &[
                    q(operation_id),
                    j(&task_payload(
                        &owner,
                        json!({
                            "state": "doing",
                            "scope": "operations",
                            "assignee_id": peer,
                        }),
                    )),
                    operation_version.to_string(),
                    "null".to_owned(),
                ],
                "aal1",
            )
            .await?;
            assert_eq!(updated["state"], "doing");
        }
        println!("PASS Operations delegation needs current management permission; assignee can change status only");
        checks += 1;

        // Check 6: Linked message task is own/private and hidden after room revocation
        {
            let room = rpc(&db, &owner, "create_dm", &[q(&peer)], "aal1").await?;
            let room_id = room
                .as_str()
                .ok_or_else(|| QaError::new("create_dm must return uuid string"))?;
            let message = rpc(
                &db,
                &owner,
                "send_message",
                &[q(room_id), q("PRIVATE CHAT BODY"), q(&random_uuid())],
                "aal1",
            )
            .await?;
            let message_id = if let Some(s) = message.as_str() {
                s.to_owned()
            } else {
                message["id"]
                    .as_str()
                    .ok_or_else(|| QaError::new("message missing id"))?
                    .to_owned()
            };
            let linked = create(
                &owner,
                task_payload(
                    &owner,
                    json!({ "title": "Follow up", "source_message_id": message_id }),
                ),
                &random_uuid(),
            )
            .await?;
            assert_eq!(linked["source_room_id"], room);
            assert_eq!(linked["source_message_id"], json!(message_id));
            assert!(!linked.to_string().contains("PRIVATE CHAT BODY"));

            let err = rpc(
                &db,
                &admin,
                "save_work_task",
                &[
                    "null".to_owned(),
                    j(&task_payload(
                        &owner,
                        json!({ "assignee_id": admin, "source_message_id": message_id }),
                    )),
                    "0".to_owned(),
                    q(&random_uuid()),
                ],
                "aal1",
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            db.sql(&format!(
                "update public.chat_members set removed_at=now() where room_id={} and user_id={}",
                q(room_id),
                q(&owner)
            ))
            .await?;

            let tasks = rpc(&db, &owner, "work_tasks", &[], "aal1").await?;
            assert!(
                !tasks["items"]
                    .as_array()
                    .ok_or_else(|| QaError::new("items must be array"))?
                    .iter()
                    .any(|t| t["id"] == linked["id"])
            );
            let linked_id = linked["id"]
                .as_str()
                .ok_or_else(|| QaError::new("linked task missing id"))?;
            let err = rpc(&db, &owner, "work_task_history", &[q(linked_id)], "aal1")
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
        }
        println!("PASS Linked message task is own/private and hidden after room revocation");
        checks += 1;

        // Check 7: Workflow applies an immutable revision exactly once per request
        {
            let template = rpc(
                &db,
                &owner,
                "save_work_template",
                &[
                    "null".to_owned(),
                    j(&json!({
                        "title": "Fictional preparation",
                        "shared": false,
                        "archived": false,
                        "items": [
                            { "title": "Check files", "days": 0 },
                            { "title": "Contact customer", "days": 2 },
                        ],
                    })),
                    "0".to_owned(),
                ],
                "aal1",
            )
            .await?;
            let template_id = template["id"]
                .as_str()
                .ok_or_else(|| QaError::new("template missing id"))?;
            let template_version = template["version"]
                .as_i64()
                .ok_or_else(|| QaError::new("template missing version"))?;
            let request = random_uuid();
            let a = rpc(
                &db,
                &owner,
                "apply_work_template",
                &[
                    q(template_id),
                    template_version.to_string(),
                    q(&request),
                ],
                "aal1",
            )
            .await?;
            let b = rpc(
                &db,
                &owner,
                "apply_work_template",
                &[
                    q(template_id),
                    template_version.to_string(),
                    q(&request),
                ],
                "aal1",
            )
            .await?;
            assert_eq!(a, b);
            assert_eq!(
                a.as_array()
                    .ok_or_else(|| QaError::new("apply_work_template must return array"))?
                    .len(),
                2
            );
            let err = rpc(
                &db,
                &peer,
                "apply_work_template",
                &[
                    q(template_id),
                    template_version.to_string(),
                    q(&random_uuid()),
                ],
                "aal1",
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            let err = rpc(
                &db,
                &owner,
                "save_work_template",
                &[
                    q(template_id),
                    j(&json!({
                        "title": "Stale",
                        "shared": false,
                        "archived": false,
                        "items": [{ "title": "x", "days": 0 }],
                    })),
                    "0".to_owned(),
                ],
                "aal1",
            )
            .await
            .expect_err("expected 40001");
            assert!(err.matches("40001"), "{err}");
        }
        println!("PASS Workflow applies an immutable revision exactly once per request");
        checks += 1;

        // Check 8: Topic favourites stay private, reject inaccessible customers and revoked resources
        {
            let topic = random_uuid();
            let organisation = random_uuid();
            db.sql(&format!(
                "insert into public.topics(id,label_de,label_en,kind) values({},'Fictional favourite','Fictional favourite','topic');\
                 insert into public.organisations(id,name) values({},'PRIVATE CUSTOMER')",
                q(&topic),
                q(&organisation)
            ))
            .await?;
            assert_eq!(
                rpc(
                    &db,
                    &owner,
                    "set_favourite",
                    &[q("topic"), q(&topic), "true".to_owned()],
                    "aal1",
                )
                .await?,
                json!(true)
            );
            assert_eq!(
                rpc(&db, &owner, "my_favourites", &[], "aal1").await?["items"]
                    .as_array()
                    .ok_or_else(|| QaError::new("items must be array"))?
                    .len(),
                1
            );
            assert_eq!(
                rpc(&db, &peer, "my_favourites", &[], "aal1").await?["items"],
                json!([])
            );
            let err = rpc(
                &db,
                &owner,
                "set_favourite",
                &[q("organisation"), q(&organisation), "true".to_owned()],
                "aal1",
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            db.sql(&format!(
                "update public.topics set archived_at=now() where id={}",
                q(&topic)
            ))
            .await?;
            assert_eq!(
                rpc(&db, &owner, "my_favourites", &[], "aal1").await?["items"],
                json!([])
            );
            assert_eq!(
                rpc(
                    &db,
                    &owner,
                    "set_favourite",
                    &[q("topic"), q(&topic), "false".to_owned()],
                    "aal1",
                )
                .await?,
                json!(false)
            );
        }
        println!("PASS Topic favourites stay private, reject inaccessible customers and revoked resources");
        checks += 1;

        // Check 9: Organisation suggestions keep course, customer and management scope and exclude archives
        {
            let client = random_uuid();
            let visible = random_uuid();
            let customer = random_uuid();
            let hidden = random_uuid();
            let archived = random_uuid();
            let template = random_uuid();
            let run = random_uuid();
            let job = random_uuid();
            let claim = random_uuid();

            db.sql(&format!(
                "insert into auth.users(id,email) values({},'work-client@example.invalid');\
                 insert into public.user_roles(user_id,role) values({},'client');\
                 insert into public.organisations(id,name,archived_at) values\
                     ({},'Workbench suggestion A',null),\
                     ({},'Workbench suggestion B',null),\
                     ({},'Workbench suggestion C',null),\
                     ({},'Workbench suggestion D',now());\
                 insert into public.client_organisation_memberships(user_id,organisation_id) values({},{});\
                 insert into public.course_templates(id,title) values({},'Fictional workbench catalogue');\
                 insert into public.course_runs(id,template_id,organisation_id)\
                     values({},{},{});\
                 insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms)\
                     values({},{},'Fictional teaching offer','Workbench suggestion A','online','published',100,'EUR','fixed_total',100,'Fictional teaching terms');",
                q(&client),
                q(&client),
                q(&visible),
                q(&customer),
                q(&hidden),
                q(&archived),
                q(&client),
                q(&customer),
                q(&template),
                q(&run),
                q(&template),
                q(&visible),
                q(&job),
                q(&run),
            ))
            .await?;

            let suggestions = |id: &str, search: &str| {
                let db = db.clone();
                let id = id.to_owned();
                let search = search.to_owned();
                async move {
                    let res = rpc(&db, &id, "my_favourites", &[q(&search)], "aal1").await?;
                    let ids = res["organisations"]
                        .as_array()
                        .ok_or_else(|| QaError::new("organisations must be array"))?
                        .iter()
                        .map(|row| {
                            row["id"]
                                .as_str()
                                .map(str::to_owned)
                                .ok_or_else(|| QaError::new("organisation row missing id"))
                        })
                        .collect::<Result<Vec<_>, _>>()?;
                    Ok::<Vec<String>, QaError>(ids)
                }
            };

            assert_eq!(
                suggestions(&owner, "WORKBENCH SUGGESTION").await?,
                Vec::<String>::new()
            );
            assert_eq!(
                suggestions(&client, "WORKBENCH SUGGESTION").await?,
                vec![customer.clone()]
            );
            assert_eq!(
                suggestions(&admin, "WORKBENCH SUGGESTION").await?,
                vec![visible.clone(), customer.clone(), hidden.clone()]
            );

            db.sql(&format!(
                "insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,status,amount,currency,rate_unit,total_amount,terms,terms_version)\
                 values({},{},{},{},'confirmed',100,'EUR','fixed_total',100,'Fictional teaching terms',1);\
                 insert into public.assignment_sessions(claim_id,lecturer_id,starts_at,ends_at)\
                 values({},{},now()+interval '3 days',now()+interval '3 days 1 hour')",
                q(&claim),
                q(&job),
                q(&owner),
                q(&random_uuid()),
                q(&claim),
                q(&owner),
            ))
            .await?;

            assert_eq!(
                suggestions(&owner, "WORKBENCH SUGGESTION").await?,
                vec![visible.clone()]
            );
            assert_eq!(
                suggestions(&owner, "suggestion B").await?,
                Vec::<String>::new()
            );

            db.sql(&format!(
                "update public.job_claims set status='cancelled' where id={}",
                q(&claim)
            ))
            .await?;
            assert_eq!(
                suggestions(&owner, "WORKBENCH SUGGESTION").await?,
                Vec::<String>::new()
            );
        }
        println!("PASS Organisation suggestions keep course, customer and management scope and exclude archives");
        checks += 1;

        // Check 10: Recommendations rank self-selected subject area and recheck scheduling conflicts
        {
            let topic = random_uuid();
            let preferred = random_uuid();
            let general = random_uuid();
            db.sql(&format!(
                "insert into public.topics(id,label_de,label_en,kind) values({},'Recommendation test','Recommendation test','topic');\
                 insert into public.lecturer_topics(user_id,topic_id,verified) values({},{},true);\
                 insert into public.jobs(id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms) values({},'Preferred recommendation','Fictional academy','online','published',100,'EUR','fixed_total',100,'Fictional immutable terms'),({},'General recommendation','Fictional academy','online','published',100,'EUR','fixed_total',100,'Fictional immutable terms');\
                 insert into public.job_sessions(job_id,starts_at,ends_at) values({},now()+interval '2 days',now()+interval '2 days 1 hour'),({},now()+interval '4 days',now()+interval '4 days 1 hour');\
                 insert into public.job_requirements(job_id,topic_id) values({},{});",
                q(&topic),
                q(&owner),
                q(&topic),
                q(&preferred),
                q(&general),
                q(&preferred),
                q(&general),
                q(&preferred),
                q(&topic),
            ))
            .await?;

            rpc(
                &db,
                &owner,
                "set_favourite",
                &[q("topic"), q(&topic), "true".to_owned()],
                "aal1",
            )
            .await?;
            let rows = rpc(&db, &owner, "recommended_jobs", &[], "aal1").await?;
            assert_eq!(rows[0]["id"], json!(preferred));
            assert_eq!(rows[0]["topic_matches"], json!(1));
            assert_eq!(rows[0]["favourite_topic"], json!(true));

            db.sql(&format!(
                "update public.lecturer_topics\n\
                 set valid_until=now() + interval '1 day'\n\
                 where user_id={}\n\
                   and topic_id={}",
                q(&owner),
                q(&topic)
            ))
            .await?;
            let after_expiry = rpc(&db, &owner, "recommended_jobs", &[], "aal1").await?;
            assert!(
                after_expiry
                    .as_array()
                    .ok_or_else(|| QaError::new("recommended_jobs must be array"))?
                    .iter()
                    .any(|row| row["id"] == preferred),
                "self-selected subject areas do not depend on verification expiry"
            );

            db.sql(&format!(
                "update public.lecturer_topics\n\
                 set valid_until=null\n\
                 where user_id = {}\n\
                   and topic_id = {};\n\
                insert into public.personal_events(user_id, title, starts_at, ends_at)\n\
                select {}, 'Private conflict', starts_at, ends_at\n\
                from public.job_sessions\n\
                where job_id = {}",
                q(&owner),
                q(&topic),
                q(&owner),
                q(&preferred)
            ))
            .await?;

            let after_conflict = rpc(&db, &owner, "recommended_jobs", &[], "aal1").await?;
            let conflict_arr = after_conflict
                .as_array()
                .ok_or_else(|| QaError::new("recommended_jobs must be array"))?;
            assert!(!conflict_arr.iter().any(|row| row["id"] == preferred));
            assert!(conflict_arr.iter().any(|row| row["id"] == general));
        }
        println!("PASS Recommendations rank self-selected subject area and recheck scheduling conflicts");
        checks += 1;

        // Check 11: Finite cursors and filters reject invalid pairing and return stable pages
        {
            let page = rpc(
                &db,
                &owner,
                "work_tasks",
                &[
                    "null".to_owned(),
                    "null".to_owned(),
                    "2".to_owned(),
                    q(""),
                ],
                "aal1",
            )
            .await?;
            let page_items = page["items"]
                .as_array()
                .ok_or_else(|| QaError::new("items must be array"))?;
            assert_eq!(page_items.len(), 2);
            let last = page_items
                .last()
                .ok_or_else(|| QaError::new("missing last item"))?;
            let last_created_at = last["created_at"]
                .as_str()
                .ok_or_else(|| QaError::new("last missing created_at"))?;
            let last_id = last["id"]
                .as_str()
                .ok_or_else(|| QaError::new("last missing id"))?;
            let next = rpc(
                &db,
                &owner,
                "work_tasks",
                &[
                    q(last_created_at),
                    q(last_id),
                    "2".to_owned(),
                    q(""),
                ],
                "aal1",
            )
            .await?;
            let next_items = next["items"]
                .as_array()
                .ok_or_else(|| QaError::new("next items must be array"))?;
            let ids: BTreeSet<String> = page_items
                .iter()
                .chain(next_items.iter())
                .map(|t| {
                    t["id"]
                        .as_str()
                        .map(str::to_owned)
                        .ok_or_else(|| QaError::new("task missing id"))
                })
                .collect::<Result<_, _>>()?;
            assert_eq!(ids.len(), 4);

            let err = rpc(
                &db,
                &owner,
                "work_tasks",
                &[
                    q(last_created_at),
                    "null".to_owned(),
                    "50".to_owned(),
                    q(""),
                ],
                "aal1",
            )
            .await
            .expect_err("expected 22023");
            assert!(err.matches("22023"), "{err}");
        }
        println!("PASS Finite cursors and filters reject invalid pairing and return stable pages");
        checks += 1;

        // Check 12: Direct task lookup reaches beyond the first50 and preserves foreign/source revocation
        {
            db.sql(&format!(
                "insert into private.work_tasks(creator_id,assignee_id,scope,title,description,client_id,request_payload,created_at) \
                 select {},{},'private','Fictional page padding '||n,'',gen_random_uuid(),'{{}}'::jsonb,now()+make_interval(secs=>n) \
                 from generate_series(1,55) n",
                q(&owner),
                q(&owner)
            ))
            .await?;
            let page = rpc(&db, &owner, "work_tasks", &[], "aal1").await?;
            let page_items = page["items"]
                .as_array()
                .ok_or_else(|| QaError::new("items must be array"))?;
            assert_eq!(page_items.len(), 50);
            assert!(!page_items.iter().any(|item| item["id"] == first["id"]));
            assert_eq!(
                rpc(&db, &owner, "work_task_detail", &[q(&first_id)], "aal1").await?["id"],
                first["id"]
            );
            assert_eq!(
                rpc(&db, &peer, "work_task_detail", &[q(&first_id)], "aal1").await?,
                Value::Null
            );
            assert_eq!(
                rpc(&db, &admin, "work_task_detail", &[q(&first_id)], "aal1").await?,
                Value::Null
            );
            assert_eq!(
                rpc(&db, &owner, "work_task_detail", &[q(&random_uuid())], "aal1").await?,
                Value::Null
            );
            let hidden = db
                .sql(&format!(
                    "select id from private.work_tasks where creator_id={} and source_message_id is not null limit 1",
                    q(&owner)
                ))
                .await?;
            assert_eq!(
                rpc(&db, &owner, "work_task_detail", &[q(&hidden)], "aal1").await?,
                Value::Null
            );
        }
        println!("PASS Direct task lookup reaches beyond the first50 and preserves foreign/source revocation");
        checks += 1;

        println!("{checks} workbench PostgreSQL groups passed");
        Ok(())
    })
    .await
    .expect("db_workbench failed");
}
