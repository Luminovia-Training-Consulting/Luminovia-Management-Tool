//! Ported from `scripts/deletion-review-db-tests.mjs`.
//! Disposable PostgreSQL review, contact pagination, and separate case-link acceptance.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{q, with_default_test_database};
use crate::qa::util::random_uuid;

#[tokio::test]
async fn db_deletion_review() {
    if !qa::require_portal_test_mode("db_deletion_review") {
        return;
    }

    with_default_test_database("deletion_review", |db| async move {
        let admin = random_uuid();
        let manager = random_uuid();
        let lecturer = random_uuid();
        let company = random_uuid();
        let other_company = random_uuid();
        let template = random_uuid();
        let run = random_uuid();
        let ticket = random_uuid();
        let enquiry = random_uuid();
        let source = random_uuid();
        let replacement = random_uuid();
        let unavailable = random_uuid();
        let foreign = random_uuid();

        let original_json = json!({
            "topic": "Fictional training",
            "message": "Preserve this submission",
        });
        let original = original_json.to_string();

        let user_values = [&admin, &manager, &lecturer]
            .iter()
            .map(|id| format!("({},{})", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "\n      insert into auth.users(id,email) values\n        {user_values};\n      insert into public.user_roles(user_id,role) values\n        ({adm},'admin'),({mgr},'management'),({lec},'lecturer');\n      insert into public.organisations(id,name) values\n        ({comp},'Fictional company'),({other},'Other company');\n      insert into public.course_templates(id,title) values({tpl},'Reusable template');\n      insert into public.course_runs(id,template_id,organisation_id,published) values\n        ({run},{tpl},{comp},false);\n      insert into public.course_sessions(course_run_id,starts_at,ends_at)\n        values({run},'2090-03-10T09:00:00Z','2090-03-10T17:00:00Z');\n      insert into public.organisation_contacts(id,organisation_id,name,archived_at) values\n        ({src},{comp},'Replacing this contact',null),\n        ({rep},{comp},'Z %_ Replacement',null),\n        ({unavail},{comp},'Z %_ Archived',now()),\n        ({forn},{other},'Z %_ Other company',null);\n      insert into public.organisation_contacts(organisation_id,name)\n        select {comp},'Contact ' || lpad(i::text,3,'0') from generate_series(1,105) i;\n      insert into private.course_workspace_settings(run_id,contact_id) values({run},{src});\n      insert into private.company_dispatch_settings(organisation_id,contact_id) values({comp},{src});\n      insert into private.support_tickets(id,requester_id,category,title,description,course_run_id)\n        values({tkt},{adm},'scheduling','Independent ticket','Fictional notes',{run});\n      insert into private.website_enquiries(id,sender_hash,submission_id,payload,status,organisation_id,course_run_id)\n        values({enq},repeat('f',64),gen_random_uuid(),{orig},'converted',{comp},{run});\n    ",
            adm = q(&admin),
            mgr = q(&manager),
            lec = q(&lecturer),
            comp = q(&company),
            other = q(&other_company),
            tpl = q(&template),
            run = q(&run),
            src = q(&source),
            rep = q(&replacement),
            unavail = q(&unavailable),
            forn = q(&foreign),
            tkt = q(&ticket),
            enq = q(&enquiry),
            orig = q(&original),
        ))
        .await?;

        let call = |who: &str, name: &str, args: Vec<String>| {
            let db = db.clone();
            let who = who.to_owned();
            let stmt = format!("select public.{name}({})", args.join(","));
            async move { db.actor(&who, &stmt).await }
        };
        let rpc = |who: &str, name: &str, args: Vec<String>| {
            let db = db.clone();
            let who = who.to_owned();
            let stmt = format!("select public.{name}({})", args.join(","));
            async move { db.actor_json(&who, &stmt).await }
        };
        let preview = |kind: &str, id: &str, who: &str| {
            rpc(who, "deletion_preview", vec![q(kind), q(id)])
        };

        let contact = preview("organisation_contact", &source, &manager).await?;
        let plan_id = contact["plan_id"]
            .as_str()
            .ok_or_else(|| QaError::new("contact preview missing plan_id"))?
            .to_owned();

        let choices = |who: &str, search: &str, cursor: Option<&str>| {
            let cursor_sql = match cursor {
                Some(c) => q(c),
                None => "null".to_owned(),
            };
            rpc(
                who,
                "deletion_contact_choices",
                vec![q(&plan_id), q(search), cursor_sql],
            )
        };

        assert_eq!(contact["contact_reassignment"]["has_more"], true);
        let first = choices(&manager, "", None).await?;
        assert_eq!(first["items"], contact["contact_reassignment"]["replacements"]);
        let next_cursor = first["next_cursor"]
            .as_str()
            .ok_or_else(|| QaError::new("first page missing next_cursor"))?
            .to_owned();
        let second = choices(&manager, "", Some(&next_cursor)).await?;
        let second_items = second["items"].as_array().expect("second items array");
        assert_eq!(second_items.len(), 6);
        assert_eq!(second["next_cursor"], Value::Null);
        assert_eq!(
            second_items.last().expect("last item")["id"],
            replacement
        );
        assert_eq!(
            choices(&manager, "%_", None).await?,
            json!({
                "items": [{ "id": replacement, "name": "Z %_ Replacement" }],
                "next_cursor": null,
            })
        );

        let err = choices(&manager, "", Some(&foreign))
            .await
            .expect_err("foreign cursor should fail 40001");
        assert!(err.matches("40001"), "{err}");
        let err = choices(&admin, "", None)
            .await
            .expect_err("wrong actor choices should fail 22023");
        assert!(err.matches("22023"), "{err}");

        db.sql(&format!(
            "delete from public.user_roles where user_id={} and role='management'",
            q(&manager)
        ))
        .await?;
        let err = choices(&manager, "", None)
            .await
            .expect_err("revoked management choices should fail 42501");
        assert!(err.matches("42501"), "{err}");
        db.sql(&format!(
            "insert into public.user_roles(user_id,role) values ({},'management')",
            q(&manager)
        ))
        .await?;

        assert_eq!(
            rpc(
                &manager,
                "reassign_organisation_contact",
                vec![q(&plan_id), q(&replacement)],
            )
            .await?,
            json!({ "course_count": 1, "company_default_count": 1 })
        );
        let err = choices(&manager, "", None)
            .await
            .expect_err("completed reassignment plan choices should fail 22023");
        assert!(err.matches("22023"), "{err}");
        assert_eq!(
            preview("organisation_contact", &source, &manager).await?["can_confirm"],
            true
        );

        let blocked = preview("course_run", &run, &admin).await?;
        assert_eq!(blocked["can_confirm"], false);
        assert_eq!(
            blocked["course_reference_links"],
            json!({ "support_ticket_ids": [ticket], "enquiry_id": enquiry })
        );
        let company_plan = preview("organisation", &company, &admin).await?;
        assert_eq!(company_plan["can_confirm"], false);
        let company_blockers = company_plan["blockers"]
            .as_array()
            .expect("company_plan blockers array");
        for relation in ["private.website_enquiries", "private.support_tickets"] {
            assert_eq!(
                company_plan["counts"]
                    .get(relation)
                    .and_then(Value::as_i64)
                    .unwrap_or(0),
                0
            );
            assert!(
                company_blockers
                    .iter()
                    .any(|b| b["kind"] == relation && b["count"] == 1)
            );
        }

        let unlink = |who: &str, run_id: &str, version: i64, request: &str| {
            let payload = json!({
                "run_id": run_id,
                "reason": "Remove the reviewed draft link",
            })
            .to_string();
            call(
                who,
                "manage_enquiry",
                vec![
                    q(&enquiry),
                    q("unlink_course"),
                    q(&payload),
                    version.to_string(),
                    q(request),
                ],
            )
        };
        let detail = || rpc(&admin, "enquiry_detail", vec![q(&enquiry)]);

        let err = unlink(&lecturer, &run, 1, &random_uuid())
            .await
            .expect_err("lecturer unlink should fail");
        assert!(err.matches("42501"), "{err}");
        let err = unlink(&admin, &random_uuid(), 1, &random_uuid())
            .await
            .expect_err("wrong run_id unlink should fail PT409");
        assert!(err.matches("PT409"), "{err}");
        assert_eq!(detail().await?["can_unlink_course"], true);
        db.sql(&format!(
            "update public.course_runs set published=true where id={}",
            q(&run)
        ))
        .await?;
        assert_eq!(detail().await?["can_unlink_course"], false);
        let err = unlink(&admin, &run, 1, &random_uuid())
            .await
            .expect_err("published course unlink should fail PT409");
        assert!(err.matches("PT409"), "{err}");
        db.sql(&format!(
            "update public.course_runs set published=false where id={}",
            q(&run)
        ))
        .await?;

        let request = random_uuid();
        assert_eq!(unlink(&admin, &run, 1, &request).await?, enquiry);
        assert_eq!(unlink(&admin, &run, 1, &request).await?, enquiry);
        let d = detail().await?;
        assert_eq!(d["payload"], original_json);
        assert_eq!(d["organisation_id"], company);
        assert_eq!(d["status"], "reviewing");
        assert_eq!(d["course_run_id"], Value::Null);
        let actions: Vec<&str> = d["history"]
            .as_array()
            .expect("history array")
            .iter()
            .filter_map(|h| h["action"].as_str())
            .collect();
        assert_eq!(actions, vec!["unlink_course"]);

        call(
            &admin,
            "update_support_ticket",
            vec![
                q(&ticket),
                q("links"),
                q(&json!({ "partial": true, "course_run_id": null }).to_string()),
                "1".to_owned(),
                q(&random_uuid()),
            ],
        )
        .await?;
        let ready = preview("course_run", &run, &admin).await?;
        assert_eq!(ready["can_confirm"], true);
        assert!(ready.get("course_reference_links").is_none());

        let ready_plan_id = ready["plan_id"]
            .as_str()
            .ok_or_else(|| QaError::new("ready preview missing plan_id"))?;
        let operation = rpc(
            &admin,
            "deletion_confirm",
            vec![q(ready_plan_id), q(&random_uuid()), q("DELETE")],
        )
        .await?;
        let op_id = operation["operation_id"]
            .as_str()
            .ok_or_else(|| QaError::new("operation missing operation_id"))?;
        let permit = rpc(&admin, "deletion_execution", vec![q(op_id)]).await?;
        let permit_id = permit["permit_id"]
            .as_str()
            .ok_or_else(|| QaError::new("permit missing permit_id"))?;
        let args = format!("{},{}", q(op_id), q(permit_id));
        let service = |body: &str| {
            let db = db.clone();
            let stmt = format!(
                "begin;set local role service_role;\n      set local request.jwt.claims='{{\"role\":\"service_role\"}}';{body};commit;"
            );
            async move { db.sql(&stmt).await }
        };
        service(&format!("select public._deletion_apply({args})")).await?;
        let completed: Value = serde_json::from_str(
            &service(&format!("select public._deletion_complete({args},true,true)")).await?,
        )?;
        assert_eq!(completed["status"], "completed");
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.support_tickets where id={}",
                q(&ticket)
            ))
            .await?,
            "1"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.website_enquiries where id={}",
                q(&enquiry)
            ))
            .await?,
            "1"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.course_templates where id={}",
                q(&template)
            ))
            .await?,
            "1"
        );
        println!(
            "PASS full replacement selection, retained evidence, reviewed unlink and confirmed course deletion"
        );
        Ok(())
    })
    .await
    .expect("db_deletion_review failed");
}
