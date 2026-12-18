//! Ported from `scripts/platform-json-plan-db-tests.mjs`.
//! Exercise the real plan gateway and native catalogue writes in an isolated database.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

fn document(operations: Vec<Value>) -> Value {
    json!({
        "format": "luminovia.platform.plan",
        "version": 1,
        "operations": operations,
    })
}

fn read_company(id: &str, key: &str) -> Value {
    json!({
        "key": key,
        "kind": "company",
        "action": "read",
        "id": id,
    })
}

fn create_company(name: &str, key: &str) -> Value {
    json!({
        "key": key,
        "kind": "company",
        "action": "create",
        "values": { "name": name },
    })
}

async fn plan_call(
    db: &TestDatabase,
    who: &str,
    input: &Value,
    apply: bool,
    request: &str,
) -> Result<Value, QaError> {
    let raw = db
        .actor_with_aal(
            who,
            "aal2",
            &format!(
                "set local request.path='/rpc/platform_json_plan';
         set local request.method='POST';
         select public.require_portal_access();
         select public.platform_json_plan(
      {}::jsonb,{},{apply}
    )",
                q(&input.to_string()),
                q(request),
            ),
        )
        .await?;
    Ok(serde_json::from_str(&raw)?)
}

async fn company_count(db: &TestDatabase, name: &str) -> Result<String, QaError> {
    db.sql(&format!(
        "select count(*) from public.organisations where name={}",
        q(name)
    ))
    .await
}

fn assert_err_matches<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching {pattern}"));
    assert!(err.matches(pattern), "expected {pattern}, got {err}");
}

#[tokio::test]
async fn db_platform_json_plan() {
    if !qa::require_portal_test_mode("db_platform_json_plan") {
        return;
    }

    with_default_test_database("platform_json_plan", |db| async move {
        let admin = random_uuid();
        let manager = random_uuid();
        let lecturer = random_uuid();
        let existing = random_uuid();

        db.sql(&format!(
            "
    insert into auth.users(id) values ({}),({}),({});
    insert into public.user_roles(user_id,role) values
      ({},'admin'),({},'management'),({},'lecturer');
    insert into public.organisations(id,name,city) values
      ({},'Fictional JSON original','Fictional original city');
  ",
            q(&admin),
            q(&manager),
            q(&lecturer),
            q(&admin),
            q(&manager),
            q(&lecturer),
            q(&existing),
        ))
        .await?;

        let read_op = read_company(&existing, "current-company");
        let read = document(vec![read_op.clone()]);
        assert_err_matches(
            plan_call(&db, &lecturer, &read, true, &random_uuid()).await,
            "42501",
        );

        let pure_read_request = random_uuid();
        let pure_read = plan_call(&db, &manager, &read, true, &pure_read_request).await?;
        assert_eq!(pure_read["applied"], true);
        assert_eq!(
            pure_read["results"][0]["values"]["name"],
            "Fictional JSON original"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.platform_json_plan_receipts\n    where request_id={}",
                q(&pure_read_request)
            ))
            .await?,
            "0"
        );

        let mut unsupported_doc = read.clone();
        unsupported_doc["unsupported"] = json!(true);
        assert_err_matches(
            plan_call(&db, &admin, &unsupported_doc, true, &random_uuid()).await,
            "22023",
        );

        let mut bad_kind_op = read_op.clone();
        bad_kind_op["kind"] = json!("profiles");
        assert_err_matches(
            plan_call(&db, &admin, &document(vec![bad_kind_op]), true, &random_uuid()).await,
            "22023",
        );

        assert_err_matches(
            plan_call(
                &db,
                &admin,
                &document(vec![read_op.clone(), read_op.clone()]),
                true,
                &random_uuid(),
            )
            .await,
            "22023",
        );

        let mut unknown_id_op = read_op.clone();
        unknown_id_op["id"] = json!("unknown");
        assert_err_matches(
            plan_call(&db, &admin, &document(vec![unknown_id_op]), true, &random_uuid()).await,
            "22023",
        );

        let many_reads: Vec<Value> = (0..26)
            .map(|index| read_company(&existing, &format!("read-{index}")))
            .collect();
        assert_err_matches(
            plan_call(&db, &admin, &document(many_reads), true, &random_uuid()).await,
            "22023",
        );

        let mut too_large = read_op.clone();
        too_large["values"] = json!({ "context": "z".repeat(525_000) });
        assert_err_matches(
            plan_call(&db, &admin, &document(vec![too_large]), true, &random_uuid()).await,
            "22023",
        );

        assert_err_matches(
            plan_call(
                &db,
                &admin,
                &document(vec![
                    read_op,
                    json!({
                        "key": "delete-one",
                        "kind": "company",
                        "action": "delete",
                        "id": existing,
                    }),
                ]),
                false,
                &random_uuid(),
            )
            .await,
            "22023",
        );

        let rolled_back_name = "Fictional JSON failed atomic plan";
        let invalid_ref = document(vec![
            create_company(rolled_back_name, "new-company"),
            json!({
                "key": "failed-template",
                "kind": "course_template",
                "action": "create",
                "values": {
                    "title": "Fictional failed template",
                    "owner_organisation_id": { "$ref": "unknown-create" },
                },
            }),
        ]);
        let failed_request = random_uuid();
        let failed_err = plan_call(&db, &admin, &invalid_ref, true, &failed_request)
            .await
            .expect_err("expected 22023 for failed-template");
        assert!(
            failed_err.matches("22023")
                && failed_err
                    .message
                    .contains("platform-operation:failed-template"),
            "unexpected error: {failed_err}"
        );
        assert_eq!(company_count(&db, rolled_back_name).await?, "0");
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.platform_json_plan_receipts where request_id={}",
                q(&failed_request)
            ))
            .await?,
            "0"
        );
        println!(
            "PASS Plan structure, current staff authority and a failed later native operation are checked atomically"
        );

        let organisation_name = "Fictional JSON planned company";
        let template_title = "Fictional JSON planned template";
        let shared_request = random_uuid();
        let linked = document(vec![
            create_company(organisation_name, "new-company"),
            json!({
                "key": "new-template",
                "kind": "course_template",
                "action": "create",
                "values": {
                    "title": template_title,
                    "owner_organisation_id": { "$ref": "new-company" },
                },
            }),
            json!({
                "key": "new-course",
                "kind": "course_run",
                "action": "create",
                "values": {
                    "template_id": { "$ref": "new-template" },
                    "organisation_id": { "$ref": "new-company" },
                    "time_zone": "Australia/Brisbane",
                    "sessions": [
                        {
                            "starts_at": "2042-06-07T09:00:00+10:00",
                            "ends_at": "2042-06-07T12:00:00+10:00",
                        },
                    ],
                },
            }),
            json!({
                "key": "new-assignment",
                "kind": "job",
                "action": "create",
                "values": {
                    "organisation_id": { "$ref": "new-company" },
                    "run_id": { "$ref": "new-course" },
                    "offer": {
                        "linked_course": true,
                        "audience": "marketplace",
                        "terms": "Fictional linked assignment terms",
                        "pricing": {
                            "basis": "gross",
                            "amount": 600,
                            "total_amount": 600,
                            "currency": "EUR",
                            "rate_unit": "fixed_total",
                            "platform_percent": 50,
                        },
                    },
                },
            }),
        ]);

        let audit_count = db.sql("select count(*) from public.audit_events").await?;
        let preview = plan_call(&db, &admin, &linked, false, &shared_request).await?;
        assert_eq!(preview["format"], "luminovia.platform.result");
        assert_eq!(preview["version"], 1);
        assert_eq!(preview["applied"], false);
        assert_eq!(
            preview["results"][1]["values"]["owner_organisation_id"],
            preview["results"][0]["id"]
        );
        assert_eq!(preview["results"][3]["values"]["status"], "draft");
        assert_eq!(company_count(&db, organisation_name).await?, "0");
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.course_templates where title={}",
                q(template_title)
            ))
            .await?,
            "0"
        );
        assert_eq!(
            db.sql("select count(*) from public.audit_events").await?,
            audit_count
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.platform_json_plan_receipts where request_id={}",
                q(&shared_request)
            ))
            .await?,
            "0"
        );

        let (committed_res, retry_res) = tokio::join!(
            plan_call(&db, &admin, &linked, true, &shared_request),
            plan_call(&db, &admin, &linked, true, &shared_request),
        );
        let committed = committed_res?;
        let simultaneous_retry = retry_res?;
        assert_eq!(simultaneous_retry, committed);
        assert_eq!(committed["applied"], true);
        assert!(committed["results"][0].get("values").is_none());
        assert!(committed["results"][1].get("values").is_none());
        assert_eq!(company_count(&db, organisation_name).await?, "1");

        let res0_id = committed["results"][0]["id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing results[0].id"))?;
        let res1_id = committed["results"][1]["id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing results[1].id"))?;
        let res2_id = committed["results"][2]["id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing results[2].id"))?;
        let res3_id = committed["results"][3]["id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing results[3].id"))?;

        assert_eq!(
            db.sql(&format!(
                "select owner_organisation_id from public.course_templates where id={}",
                q(res1_id)
            ))
            .await?,
            res0_id
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.course_templates where title={}",
                q(template_title)
            ))
            .await?,
            "1"
        );
        assert_eq!(
            db.sql(&format!(
                "select course_run_id from public.jobs where id={}",
                q(res3_id)
            ))
            .await?,
            res2_id
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.jobs where course_run_id={}",
                q(res2_id)
            ))
            .await?,
            "1"
        );
        assert_eq!(
            db.sql(&format!(
                "select octet_length(request_digest) from private.platform_json_plan_receipts where request_id={}",
                q(&shared_request)
            ))
            .await?,
            "32"
        );

        assert_err_matches(
            plan_call(
                &db,
                &admin,
                &document(vec![create_company(
                    "Another fictional company",
                    "new-company",
                )]),
                true,
                &shared_request,
            )
            .await,
            "22023",
        );
        assert_eq!(company_count(&db, "Another fictional company").await?, "0");
        println!(
            "PASS Rehearsal rolls back derived IDs and audit writes; parallel exact requests commit one linked batch"
        );

        let mixed_name = "Fictional JSON mixed result";
        let mixed = document(vec![
            read_company(&existing, "current-company"),
            create_company(mixed_name, "new-company"),
        ]);
        let mixed_request = random_uuid();
        let first = plan_call(&db, &manager, &mixed, true, &mixed_request).await?;
        assert_eq!(
            first["results"][0]["values"]["city"],
            "Fictional original city"
        );

        plan_call(
            &db,
            &admin,
            &document(vec![json!({
                "key": "update-company",
                "kind": "company",
                "action": "update",
                "id": existing,
                "revision": first["results"][0]["revision"],
                "values": { "city": "Fictional changed city" },
            })]),
            true,
            &random_uuid(),
        )
        .await?;

        let again = plan_call(&db, &manager, &mixed, true, &mixed_request).await?;
        assert_eq!(
            again["results"][0]["values"]["city"],
            "Fictional changed city"
        );
        assert_eq!(again["results"][1], first["results"][1]);
        assert_eq!(company_count(&db, mixed_name).await?, "1");
        assert_eq!(
            db.sql(&format!(
                "select operation_receipts->0 from private.platform_json_plan_receipts\n    where request_id={}",
                q(&mixed_request)
            ))
            .await?,
            "null"
        );
        assert_eq!(
            db.sql(&format!(
                "select private.deletion_selector(private.deletion_scope('account',{}),\n    'private.platform_json_plan_receipts')",
                q(&manager)
            ))
            .await?,
            format!("(x.actor_id='{manager}'::uuid)")
        );

        db.sql(&format!(
            "delete from public.user_roles where user_id={} and role='management'",
            q(&manager)
        ))
        .await?;
        assert_err_matches(
            plan_call(&db, &manager, &mixed, true, &mixed_request).await,
            "42501",
        );
        println!(
            "PASS Exact replay returns current authorized reads without persisting private values"
        );
        Ok(())
    })
    .await
    .expect("db_platform_json_plan failed");
}
