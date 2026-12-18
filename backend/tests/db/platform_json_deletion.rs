//! Verify platform deletion and calendar adapters with the native PostgreSQL dispatcher.
//!
//! Ported from `scripts/platform-json-deletion-db-tests.mjs`.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabaseOptions, q, with_test_database};
use crate::qa::util::random_uuid;

fn removal(kind: &str, id: &str) -> Value {
    json!({
        "key": "permanent",
        "kind": kind,
        "action": "delete",
        "id": id,
    })
}

fn authorize(operation: &Value, revision: &str) -> Value {
    let mut op = operation.clone();
    op["revision"] = json!(revision);
    op["values"] = json!({ "confirmation": "DELETE" });
    op
}

fn assert_rejects_match<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err("expected SQL/RPC rejection");
    assert!(
        err.matches(pattern),
        "expected error matching '{pattern}', got {err}"
    );
}

#[tokio::test]
async fn db_platform_json_deletion() {
    if !qa::require_portal_test_mode("db_platform_json_deletion") {
        return;
    }

    with_test_database(
        "platform_json_deletion",
        TestDatabaseOptions::default().verbose(true),
        |db| async move {
            let admin = random_uuid();
            let manager = random_uuid();
            let lecturer = random_uuid();
            let job = random_uuid();
            let document = random_uuid();
            let version = random_uuid();
            let company = random_uuid();
            let contact = random_uuid();

            let roles = [
                (&admin, "admin"),
                (&manager, "management"),
                (&lecturer, "lecturer"),
            ];
            let path = format!("{admin}/{document}/{version}");

            let users_values = roles
                .iter()
                .map(|(id, _)| format!("({},{},now())", q(id), q(&format!("{id}@example.invalid"))))
                .collect::<Vec<_>>()
                .join(",");
            let roles_values = roles
                .iter()
                .map(|(id, role)| format!("({},{})", q(id), q(role)))
                .collect::<Vec<_>>()
                .join(",");

            db.sql(&format!(
                "\n    insert into auth.users(id,email,email_confirmed_at) values\n      {users_values};\n    insert into public.user_roles(user_id,role) values\n      {roles_values};\n    insert into public.organisations(id,name) values ({},'Fictional JSON company');\n    insert into public.organisation_contacts(id,organisation_id,name)\n      values ({},{},'Fictional assigned contact');\n    insert into private.company_dispatch_settings(organisation_id,contact_id)\n      values ({},{});\n    insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms)\n      values ({},'Fictional JSON job','Fictional JSON company','online','draft',100,100,'EUR','fixed_total','Fictional terms');\n    insert into public.documents(id,owner_id,uploaded_by,scope,kind,job_id,original_name,mime_type,size_bytes,status,client_id)\n      values ({},{},{},'job_before','material',{},'Fictional attachment.txt',\n        'text/plain',100,'clean',{});\n    insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,sha256,status)\n      values ({},{},{},{},1,{},'Fictional attachment.txt',\n        'text/plain',100,repeat('c',64),'clean');\n    update public.documents set current_version_id={} where id={};\n    create schema storage;\n    create table storage.objects(bucket_id text,name text,primary key(bucket_id,name));\n    create trigger permanent_deletion_storage_fence before insert or update on storage.objects\n      for each row execute function private.guard_deleted_storage_path();\n    insert into storage.objects values ('portal-clean',{}),('portal-quarantine',{});\n  ",
                q(&company),
                q(&contact),
                q(&company),
                q(&company),
                q(&contact),
                q(&job),
                q(&document),
                q(&admin),
                q(&admin),
                q(&job),
                q(&random_uuid()),
                q(&version),
                q(&document),
                q(&admin),
                q(&random_uuid()),
                q(&path),
                q(&version),
                q(&document),
                q(&path),
                q(&path),
            ))
            .await?;

            // Use only the real authenticated dispatcher for planning and confirmation.
            let plan = |who: &str, operations: Vec<Value>, apply: bool, request: String| {
                let db = db.clone();
                let who = who.to_owned();
                let data = json!({
                    "format": "luminovia.platform.plan",
                    "version": 1,
                    "operations": operations,
                });
                async move {
                    let data_str = serde_json::to_string(&data)?;
                    db.actor_json(
                        &who,
                        &format!(
                            "select public.platform_json_plan({},{},{apply})",
                            q(&data_str),
                            q(&request),
                        ),
                    )
                    .await
                }
            };

            let run = |who: &str, operation: Value, apply: bool, request: String| {
                let fut = plan(who, vec![operation], apply, request);
                async move {
                    let mut res = fut.await?;
                    let first = res["results"]
                        .as_array_mut()
                        .and_then(|arr| (!arr.is_empty()).then(|| arr.remove(0)))
                        .ok_or_else(|| QaError::new("platform_json_plan missing results[0]"))?;
                    Ok::<Value, QaError>(first)
                }
            };

            let pending_count = || {
                let db = db.clone();
                async move { db.sql("select count(*) from private.deletion_operations").await }
            };
            let scope_row_count = || {
                let db = db.clone();
                async move { db.sql("select count(*) from private.deletion_plans").await }
            };

            let remove_job = removal("job", &job);
            assert_rejects_match(
                run(&lecturer, remove_job.clone(), false, random_uuid()).await,
                "42501",
            );
            assert_rejects_match(
                run(&manager, remove_job.clone(), false, random_uuid()).await,
                "42501",
            );
            assert_rejects_match(
                run(&admin, removal("lecturer", &lecturer), false, random_uuid()).await,
                "22023",
            );

            let blocked_contact = run(
                &manager,
                removal("company_contact", &contact),
                false,
                random_uuid(),
            )
            .await?;
            assert_eq!(blocked_contact["values"]["kind"], "organisation_contact");
            assert_eq!(blocked_contact["values"]["can_confirm"], false);
            assert!(
                !blocked_contact["values"]["blockers"]
                    .as_array()
                    .ok_or_else(|| QaError::new("blockers must be array"))?
                    .is_empty()
            );
            let blocked_rev = blocked_contact["revision"]
                .as_str()
                .ok_or_else(|| QaError::new("missing blocked_contact.revision"))?;
            assert_rejects_match(
                run(
                    &manager,
                    authorize(&removal("company_contact", &contact), blocked_rev),
                    true,
                    random_uuid(),
                )
                .await,
                "23503",
            );

            let preview = run(&admin, remove_job.clone(), false, random_uuid()).await?;
            let preview_rev = preview["revision"]
                .as_str()
                .ok_or_else(|| QaError::new("missing preview.revision"))?;
            assert!(
                preview_rev.len() == 64
                    && preview_rev
                        .bytes()
                        .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
                "expected 64-char hex revision, got {preview_rev}"
            );
            assert_eq!(preview["values"]["counts"]["public.document_versions"], 1);
            assert_eq!(preview["values"]["requires_confirmation"], true);
            assert_eq!(preview["values"]["can_confirm"], true);
            assert!(preview["values"].get("plan_id").is_none());
            assert!(preview["values"].get("operation_id").is_none());
            assert!(!serde_json::to_string(&preview)?.contains(&path));
            assert_eq!(scope_row_count().await?, "0");
            assert_eq!(pending_count().await?, "0");
            assert_eq!(
                db.sql("select count(*) from private.deletion_storage_fences")
                    .await?,
                "0"
            );

            assert_rejects_match(
                run(
                    &admin,
                    authorize(&remove_job, preview_rev),
                    false,
                    random_uuid(),
                )
                .await,
                "22023",
            );
            let mut unconfirmed_apply = remove_job.clone();
            unconfirmed_apply["revision"] = json!(preview_rev);
            assert_rejects_match(
                run(&admin, unconfirmed_apply, true, random_uuid()).await,
                "22023",
            );
            assert_rejects_match(
                plan(
                    &admin,
                    vec![
                        authorize(&remove_job, preview_rev),
                        json!({ "key": "other", "kind": "job", "action": "read", "id": job }),
                    ],
                    true,
                    random_uuid(),
                )
                .await,
                "22023",
            );

            // A dependent row change invalidates the old fingerprint even with the same counts.
            db.sql(&format!(
                "update public.documents set original_name='Reviewed attachment.txt' where id={}",
                q(&document)
            ))
            .await?;
            assert_rejects_match(
                run(
                    &admin,
                    authorize(&remove_job, preview_rev),
                    true,
                    random_uuid(),
                )
                .await,
                "PT409",
            );
            assert_eq!(pending_count().await?, "0");
            assert_eq!(scope_row_count().await?, "0");

            let updated = run(&admin, remove_job.clone(), false, random_uuid()).await?;
            let updated_rev = updated["revision"]
                .as_str()
                .ok_or_else(|| QaError::new("missing updated.revision"))?;
            assert_ne!(updated_rev, preview_rev);
            assert_eq!(updated["values"]["counts"], preview["values"]["counts"]);

            let confirmed_plan = authorize(&remove_job, updated_rev);
            let request = random_uuid();
            let (queued_res, replay_res) = tokio::join!(
                run(&admin, confirmed_plan.clone(), true, request.clone()),
                run(&admin, confirmed_plan.clone(), true, request.clone()),
            );
            let queued = queued_res?;
            let replay = replay_res?;
            assert_eq!(replay, queued);

            let operation = &queued["values"];
            let mut op_keys: Vec<&str> = operation
                .as_object()
                .ok_or_else(|| QaError::new("operation must be object"))?
                .keys()
                .map(String::as_str)
                .collect();
            op_keys.sort();
            assert_eq!(op_keys, vec!["id", "kind", "operation_id", "status"]);
            assert_eq!(operation["id"], job);
            assert_eq!(operation["kind"], "job");
            assert_eq!(operation["status"], "pending");
            assert_eq!(pending_count().await?, "1");
            assert_eq!(
                db.sql("select count(*) from private.deletion_storage_fences")
                    .await?,
                "2"
            );
            assert_eq!(
                db.sql(&format!("select count(*) from public.jobs where id={}", q(&job)))
                    .await?,
                "1"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.documents where id={} and deleted_at is not null",
                    q(&document)
                ))
                .await?,
                "1"
            );
            assert_eq!(
                run(&admin, confirmed_plan.clone(), true, request.clone()).await?,
                queued
            );
            assert_rejects_match(
                run(&manager, confirmed_plan.clone(), true, request.clone()).await,
                "42501",
            );
            assert_eq!(pending_count().await?, "1");

            // Resume with the ordinary authenticated operation and separate service-role
            // worker. The test owns its storage metadata; no provider credentials are used.
            let operation_id = operation["operation_id"]
                .as_str()
                .ok_or_else(|| QaError::new("missing operation_id"))?;
            let permit = db
                .actor_json(
                    &admin,
                    &format!("select public.deletion_execution({})", q(operation_id)),
                )
                .await?;
            let permit_id = permit["permit_id"]
                .as_str()
                .ok_or_else(|| QaError::new("missing permit_id"))?;
            let task = format!("{},{}", q(operation_id), q(permit_id));
            let work = |name: &str, args: &str| {
                let db = db.clone();
                let stmt = format!(
                    "begin;set local role service_role;\n    set local request.jwt.claims='{{\"role\":\"service_role\"}}';select public._deletion_{name}({args});commit;"
                );
                async move { db.sql(&stmt).await }
            };

            let work_out = work("work", &task).await?;
            assert!(
                work_out.contains(&path),
                "expected work output to contain '{path}', got {work_out}"
            );
            work("apply", &task).await?;
            db.sql(&format!("delete from storage.objects where name={}", q(&path)))
                .await?;
            let complete_raw = work("complete", &format!("{task},true,true")).await?;
            let complete_val: Value = serde_json::from_str(&complete_raw)?;
            assert_eq!(complete_val["status"], "completed");
            assert_eq!(
                run(&admin, confirmed_plan, true, request).await?["values"]["status"],
                "completed"
            );
            assert_eq!(pending_count().await?, "1");
            assert_eq!(
                db.sql(&format!("select count(*) from public.jobs where id={}", q(&job)))
                    .await?,
                "0"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.document_versions where id={}",
                    q(&version)
                ))
                .await?,
                "0"
            );
            assert_rejects_match(
                db.sql(&format!(
                    "insert into storage.objects values ('portal-clean',{})",
                    q(&path)
                ))
                .await,
                "Permanently deleted object path",
            );
            println!(
                "PASS native deletion preview, protected scope, replay, and authenticated worker handoff"
            );

            let items = vec![
                json!({
                    "key": "appointment",
                    "kind": "calendar_personal",
                    "action": "create",
                    "values": {
                        "starts_at": "2064-03-30T01:30:00+01:00",
                        "ends_at": "2064-03-30T04:30:00+02:00",
                        "time_zone": "Europe/Berlin",
                        "title": "Fictional private appointment",
                    },
                }),
                json!({
                    "key": "availability",
                    "kind": "calendar_availability",
                    "action": "create",
                    "values": {
                        "starts_at": "2064-03-30T01:30:00+01:00",
                        "ends_at": "2064-03-30T04:30:00+02:00",
                        "time_zone": "Europe/Berlin",
                        "kind": "available",
                    },
                }),
                json!({
                    "key": "global",
                    "kind": "calendar_global",
                    "action": "create",
                    "values": {
                        "starts_at": "2064-03-30T01:30:00+01:00",
                        "ends_at": "2064-03-30T04:30:00+02:00",
                        "time_zone": "Europe/Berlin",
                        "title": "Fictional global appointment",
                    },
                }),
            ];

            assert_eq!(
                plan(&admin, items.clone(), false, random_uuid()).await?["applied"],
                false
            );
            for table in ["personal_events", "lecturer_availability", "global_events"] {
                assert_eq!(
                    db.sql(&format!("select count(*) from public.{table}"))
                        .await?,
                    "0"
                );
            }
            let calendar_request = random_uuid();
            let created = plan(&admin, items.clone(), true, calendar_request.clone()).await?;
            assert_eq!(
                plan(&admin, items, true, calendar_request).await?,
                created
            );

            let created_results = created["results"]
                .as_array()
                .ok_or_else(|| QaError::new("created.results must be array"))?;
            let personal = &created_results[0];
            let availability = &created_results[1];
            let global = &created_results[2];

            let read_op = |event: &Value| {
                json!({
                    "key": "lookup",
                    "kind": event["kind"],
                    "id": event["id"],
                    "action": "read",
                })
            };
            let range_op = |event: &Value| {
                json!({
                    "key": "range",
                    "kind": event["kind"],
                    "action": "read",
                    "values": { "from": "2064-03-20T00:00:00Z", "to": "2064-04-04T00:00:00Z" },
                })
            };

            for event in [personal, availability, global] {
                let entry = run(&admin, read_op(event), false, random_uuid()).await?;
                let list = run(&admin, range_op(event), false, random_uuid()).await?;
                assert_eq!(list["values"]["items"][0]["id"], event["id"]);
                assert_eq!(entry["revision"], event["revision"]);
                assert_eq!(list["values"]["items"][0]["values"], entry["values"]);
                assert!(entry["values"].get("user_id").is_none());
            }

            assert_eq!(
                run(&manager, range_op(personal), false, random_uuid()).await?["values"]["items"],
                json!([])
            );
            assert_rejects_match(
                run(&manager, read_op(personal), false, random_uuid()).await,
                "42501",
            );
            assert_eq!(
                run(&manager, range_op(availability), false, random_uuid()).await?["values"]
                    ["items"],
                json!([])
            );
            let mut long_range = range_op(global);
            long_range["values"] =
                json!({ "from": "2064-01-01T00:00:00Z", "to": "2064-12-01T00:00:00Z" });
            assert_rejects_match(
                run(&admin, long_range, false, random_uuid()).await,
                "22023",
            );

            let update = json!({
                "key": "edit",
                "kind": personal["kind"],
                "action": "update",
                "id": personal["id"],
                "revision": personal["revision"],
                "values": { "title": "Fictional revised appointment" },
            });
            assert_ne!(
                run(&admin, update.clone(), true, random_uuid()).await?["revision"],
                personal["revision"]
            );
            assert_rejects_match(
                run(&admin, update, true, random_uuid()).await,
                "40001",
            );

            run(
                &admin,
                json!({
                    "key": "archive",
                    "kind": global["kind"],
                    "action": "archive",
                    "id": global["id"],
                    "revision": global["revision"],
                }),
                true,
                random_uuid(),
            )
            .await?;
            assert_eq!(
                run(&admin, read_op(global), false, random_uuid()).await?["values"]["archived"],
                true
            );
            println!(
                "PASS scoped calendar ranges, rollback rehearsal, atomic creation, optimistic edits and global archive"
            );

            Ok(())
        },
    )
    .await
    .expect("db_platform_json_deletion failed");
}
