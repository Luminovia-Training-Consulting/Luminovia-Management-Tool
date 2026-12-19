//! Ported from `scripts/platform-json-coverage-db-tests.mjs`.
//! Checks the extended public plan and safe record picker on an isolated PostgreSQL installation.

use std::fs;

use luminovia_backend::hex::is_lower_hex;
use serde_json::{Value, json};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::{random_uuid, repo_root};

fn literal(value: Option<&str>) -> String {
    match value {
        Some(v) => q(v),
        None => "null".to_owned(),
    }
}

fn opt_i64(value: Option<i64>) -> String {
    match value {
        Some(v) => v.to_string(),
        None => "null".to_owned(),
    }
}

fn parse_session_instants(sessions: &[Value]) -> Result<Vec<[i128; 2]>, QaError> {
    sessions
        .iter()
        .map(|s| {
            let starts = s["starts_at"]
                .as_str()
                .ok_or_else(|| QaError::new("missing starts_at"))?;
            let ends = s["ends_at"]
                .as_str()
                .ok_or_else(|| QaError::new("missing ends_at"))?;
            let s_ts = OffsetDateTime::parse(starts, &Rfc3339)
                .map_err(|e| QaError::new(format!("invalid starts_at {starts}: {e}")))?
                .unix_timestamp_nanos();
            let e_ts = OffsetDateTime::parse(ends, &Rfc3339)
                .map_err(|e| QaError::new(format!("invalid ends_at {ends}: {e}")))?
                .unix_timestamp_nanos();
            Ok([s_ts, e_ts])
        })
        .collect()
}

async fn rpc(db: &TestDatabase, who: &str, name: &str, args: &str) -> Result<Value, QaError> {
    let raw = db
        .actor_with_aal(
            who,
            "aal2",
            &format!(
                "set local request.path={};\n      set local request.method='POST'; select public.require_portal_access();\n      select public.{name}({args})",
                q(&format!("/rpc/{name}")),
            ),
        )
        .await?;
    Ok(serde_json::from_str(&raw)?)
}

async fn targets(
    db: &TestDatabase,
    kind: &str,
    query: Option<&str>,
    after: Option<&str>,
    limit: Option<i64>,
    who: &str,
) -> Result<Value, QaError> {
    let args = format!(
        "{},{},{},{}",
        q(kind),
        literal(query),
        literal(after),
        opt_i64(limit),
    );
    rpc(db, who, "platform_json_targets", &args).await
}

async fn plan(
    db: &TestDatabase,
    operations: Value,
    apply: bool,
    request: &str,
    who: &str,
) -> Result<Value, QaError> {
    let envelope = json!({
        "format": "luminovia.platform.plan",
        "version": 1,
        "operations": operations,
    })
    .to_string();
    let args = format!("{},{},{}", q(&envelope), q(request), apply);
    rpc(db, who, "platform_json_plan", &args).await
}

#[tokio::test]
async fn db_platform_json_coverage() {
    if !qa::require_portal_test_mode("db_platform_json_coverage") {
        return;
    }

    with_default_test_database("platform_json_coverage", |db| async move {
        let admin = random_uuid();
        let manager = random_uuid();
        let lecturer = random_uuid();
        let template = random_uuid();
        let run = random_uuid();
        let course_class = random_uuid();
        let contact = random_uuid();
        let venue = random_uuid();
        let hidden_venue = random_uuid();
        let own_template = random_uuid();
        let other_template = random_uuid();
        let companies = [
            "d3ab9a8f-0b41-4a64-a43d-000000000001",
            "d3ab9a8f-0b41-4a64-a43d-000000000002",
            "d3ab9a8f-0b41-4a64-a43d-000000000003",
        ];

        db.sql(&format!(
            "
    insert into auth.users(id) values ({}),({}),({});
    insert into public.user_roles(user_id,role) values
      ({},'admin'),({},'management'),({},'lecturer');
    insert into public.organisations(id,name,archived_at) values
      ({},'Fictional 100% Acme',null),({},'Fictional 100% Studio',null),
      ({},'Fictional 100X Archive',now());
    insert into public.course_templates(id,title) values ({},'Fictional picker course');
    insert into public.course_runs(id,template_id,organisation_id)
      values ({},{},{});
    insert into public.course_sessions(course_run_id,starts_at,ends_at)
      values ({},'2043-06-07T10:00:00Z','2043-06-07T12:00:00Z');
    insert into private.course_classes(id,organisation_id,name,meeting_url)
      values ({},{},'Fictional picker class','https://example.invalid/private-meeting');
    insert into public.organisation_contacts(id,organisation_id,name,email,phone,notes)
      values ({},{},'Fictional picker contact','secret@example.invalid','555-0123','private note');
    insert into private.training_venues(id,organisation_id,details) values
      ({},{},'{{\"name\":\"Fictional picker room\",\"notes\":\"private access notes\"}}'),
      ({},{},'{{\"name\":\"Fictional picker hidden room\"}}');
    insert into private.work_task_templates(id,creator_id,title,shared,items) values
      ({},{},'Fictional picker own workflow',false,'[]'),
      ({},{},'Fictional picker other workflow',true,'[]');
  ",
            q(&admin),
            q(&manager),
            q(&lecturer),
            q(&admin),
            q(&manager),
            q(&lecturer),
            q(companies[0]),
            q(companies[1]),
            q(companies[2]),
            q(&template),
            q(&run),
            q(&template),
            q(companies[0]),
            q(&run),
            q(&course_class),
            q(companies[0]),
            q(&contact),
            q(companies[0]),
            q(&venue),
            q(companies[0]),
            q(&hidden_venue),
            q(companies[2]),
            q(&own_template),
            q(&admin),
            q(&other_template),
            q(&manager),
        ))
        .await?;

        // UUID pagination never repeats the last item. A literal percent is part of
        // the search string, and labels never expose the rest of the source record.
        let first = targets(&db, "company", Some("  100% "), None, Some(1), &manager).await?;
        assert_eq!(
            first,
            json!({
                "items": [{ "id": companies[0], "label": "Fictional 100% Acme" }],
                "next_cursor": companies[0],
            })
        );
        let second = targets(
            &db,
            "company",
            Some("100%"),
            first["next_cursor"].as_str(),
            Some(1),
            &manager,
        )
        .await?;
        assert_eq!(
            second,
            json!({
                "items": [{ "id": companies[1], "label": "Fictional 100% Studio" }],
                "next_cursor": null,
            })
        );
        let default_page = db
            .actor_json(
                &manager,
                "
    set local request.path='/rpc/platform_json_targets';
    set local request.method='GET'; select public.require_portal_access();
    select public.platform_json_targets(p_kind => 'company')
  ",
            )
            .await?;
        let default_items = default_page["items"]
            .as_array()
            .ok_or_else(|| QaError::new("expected items array in default_page"))?;
        assert!(default_items.iter().any(|item| item["id"] == companies[0]));
        assert!(default_items.len() <= 20);
        assert_eq!(
            targets(
                &db,
                "company",
                Some(&companies[2].to_ascii_uppercase()),
                None,
                None,
                &admin,
            )
            .await?["items"],
            json!([{ "id": companies[2], "label": "Fictional 100X Archive" }])
        );

        let err = targets(&db, "company", None, None, None, &lecturer)
            .await
            .expect_err("expected 42501 for lecturer");
        assert!(err.matches("42501"), "{err}");

        let err = targets(
            &db,
            "organisation_private_details",
            None,
            None,
            None,
            &admin,
        )
        .await
        .expect_err("expected 22023 for invalid target kind");
        assert!(err.matches("22023"), "{err}");

        let err = targets(&db, "company", Some(&"x".repeat(121)), None, None, &admin)
            .await
            .expect_err("expected 22023 for oversized query");
        assert!(err.matches("22023"), "{err}");

        let err = targets(&db, "company", None, None, Some(51), &admin)
            .await
            .expect_err("expected 22023 for oversized limit");
        assert!(err.matches("22023"), "{err}");

        assert_eq!(
            targets(&db, "course_run", Some("PICKER COURSE"), None, None, &admin).await?["items"],
            json!([{ "id": run, "label": "Fictional picker course · 2043-06-07" }])
        );
        assert_eq!(
            targets(
                &db,
                "company_class",
                Some("picker class"),
                None,
                None,
                &admin,
            )
            .await?["items"],
            json!([{ "id": course_class, "label": "Fictional picker class" }])
        );
        assert_eq!(
            targets(
                &db,
                "company_contact",
                Some("picker contact"),
                None,
                None,
                &admin,
            )
            .await?["items"],
            json!([{ "id": contact, "label": "Fictional picker contact" }])
        );
        assert_eq!(
            targets(&db, "training_venue", Some("picker"), None, None, &admin).await?["items"],
            json!([{ "id": venue, "label": "Fictional picker room" }])
        );
        assert_eq!(
            targets(&db, "work_template", Some("picker"), None, None, &admin).await?["items"],
            json!([{ "id": own_template, "label": "Fictional picker own workflow" }])
        );
        assert_eq!(
            targets(&db, "work_template", Some("picker"), None, None, &manager).await?["items"],
            json!([{ "id": other_template, "label": "Fictional picker other workflow" }])
        );
        println!(
            "PASS Target lookup applies literal search, UUID pagination and native visibility to projected names"
        );

        // Exercise the shipped example against the public plan, then export its
        // native marketplace snapshot and verify exact retry keeps one assignment.
        let example_path =
            repo_root().join("scripts/examples/platform-json/publish-assignment.example.json");
        let publication_example: Value = serde_json::from_str(&fs::read_to_string(example_path)?)?;
        let mut publish_command = publication_example["operations"][0].clone();
        publish_command["values"]["organisation_id"] = json!(companies[0]);
        let publication_request = random_uuid();
        plan(
            &db,
            json!([publish_command]),
            false,
            &publication_request,
            &admin,
        )
        .await?;
        let job_title = publish_command["values"]["package"]["offer"]["title"]
            .as_str()
            .ok_or_else(|| QaError::new("missing offer.title"))?;
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.jobs where title={}",
                q(job_title)
            ))
            .await?,
            "0"
        );
        let publication = plan(
            &db,
            json!([publish_command]),
            true,
            &publication_request,
            &admin,
        )
        .await?;
        let published_job = publication["results"][0]["id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing published job id"))?
            .to_owned();
        assert_eq!(
            db.sql(&format!(
                "select status from public.jobs where id={}",
                q(&published_job)
            ))
            .await?,
            "published"
        );
        let exported_assignment = rpc(
            &db,
            &admin,
            "course_json_export",
            &format!("null,null,{},true,false,false", q(&published_job)),
        )
        .await?;
        assert_eq!(exported_assignment["offer"]["publication"], "published");
        assert_eq!(
            exported_assignment["offer"]["pricing"]["amount"].as_f64(),
            publish_command["values"]["package"]["offer"]["pricing"]["amount"].as_f64()
        );
        let exported_sessions = exported_assignment["run"]["sessions"]
            .as_array()
            .ok_or_else(|| QaError::new("missing exported sessions"))?;
        let expected_sessions = publish_command["values"]["package"]["run"]["sessions"]
            .as_array()
            .ok_or_else(|| QaError::new("missing expected sessions"))?;
        assert_eq!(
            parse_session_instants(exported_sessions)?,
            parse_session_instants(expected_sessions)?
        );
        assert_eq!(
            plan(
                &db,
                json!([publish_command]),
                true,
                &publication_request,
                &admin,
            )
            .await?,
            publication
        );
        println!(
            "PASS The shipped assignment example publishes and exports its price and dates exactly once"
        );

        let preference = json!({
            "key": "interface",
            "kind": "ui_preferences",
            "action": "read",
        });
        let before = plan(&db, json!([preference]), true, &random_uuid(), &admin).await?["results"]
            [0]
        .clone();
        let next_theme = if before["values"]["theme"] == "dark" {
            "light"
        } else {
            "dark"
        };
        let readiness = json!({
            "key": "readiness",
            "kind": "course_readiness",
            "action": "read",
            "id": run,
        });
        let current_readiness =
            plan(&db, json!([readiness]), true, &random_uuid(), &admin).await?["results"][0]
                .clone();
        let next_required = !current_readiness["values"]["materials_required"]
            .as_bool()
            .ok_or_else(|| QaError::new("missing materials_required"))?;
        let mixed = json!([
            {
                "key": "owner-company",
                "kind": "company",
                "action": "create",
                "values": { "name": "Fictional mixed company" },
            },
            {
                "key": "owner-venue",
                "kind": "training_venue",
                "action": "create",
                "values": {
                    "organisation_id": { "$ref": "owner-company" },
                    "details": {
                        "name": "Fictional linked venue",
                        "city": "Fictional City",
                        "country": "AU",
                        "time_zone": "Australia/Brisbane",
                    },
                },
            },
            {
                "key": "interface",
                "kind": "ui_preferences",
                "action": "update",
                "revision": before["revision"],
                "values": { "theme": next_theme },
            },
            {
                "key": "readiness",
                "kind": "course_readiness",
                "action": "update",
                "id": run,
                "revision": current_readiness["revision"],
                "values": { "materials_required": next_required },
            },
        ]);
        let request = random_uuid();
        let rehearsal = plan(&db, mixed.clone(), false, &request, &admin).await?;
        assert_eq!(
            rehearsal["results"][1]["values"]["organisation_id"],
            rehearsal["results"][0]["id"]
        );
        assert_eq!(rehearsal["results"][2]["values"]["theme"], next_theme);
        assert_eq!(
            rehearsal["results"][3]["values"]["materials_required"],
            next_required
        );
        assert_eq!(
            targets(
                &db,
                "company",
                Some("Fictional mixed company"),
                None,
                None,
                &admin,
            )
            .await?["items"]
                .as_array()
                .ok_or_else(|| QaError::new("missing items"))?
                .len(),
            0
        );
        assert_eq!(
            targets(
                &db,
                "training_venue",
                Some("Fictional linked venue"),
                None,
                None,
                &admin,
            )
            .await?["items"]
                .as_array()
                .ok_or_else(|| QaError::new("missing items"))?
                .len(),
            0
        );
        assert_eq!(
            plan(&db, json!([preference]), true, &random_uuid(), &admin).await?["results"][0],
            before
        );
        assert_eq!(
            plan(&db, json!([readiness]), true, &random_uuid(), &admin).await?["results"][0],
            current_readiness
        );

        let applied = plan(&db, mixed.clone(), true, &request, &admin).await?;
        assert_eq!(
            plan(&db, mixed, true, &request, &admin).await?,
            applied
        );
        assert_eq!(
            targets(
                &db,
                "training_venue",
                Some("Fictional linked venue"),
                None,
                None,
                &admin,
            )
            .await?["items"],
            json!([{ "id": applied["results"][1]["id"], "label": "Fictional linked venue" }])
        );
        assert_eq!(
            plan(&db, json!([preference]), true, &random_uuid(), &admin).await?["results"][0]
                ["values"]["theme"],
            next_theme
        );
        assert_eq!(
            plan(&db, json!([readiness]), true, &random_uuid(), &admin).await?["results"][0]
                ["values"]["materials_required"],
            next_required
        );
        let err = plan(
            &db,
            json!([{
                "key": "interface",
                "kind": "ui_preferences",
                "action": "read",
                "id": run,
            }]),
            true,
            &random_uuid(),
            &admin,
        )
        .await
        .expect_err("expected 22023 for ui_preferences with id");
        assert!(err.matches("22023"), "{err}");
        println!(
            "PASS A mixed course, company, operations and preference plan rolls back and commits together"
        );

        let new_records = plan(
            &db,
            json!([
                {
                    "key": "topic",
                    "kind": "taxonomy_topic",
                    "action": "create",
                    "values": {
                        "label_de": "Fiktives Löschthema",
                        "label_en": "Fictional removable topic",
                        "kind": "topic",
                    },
                },
                {
                    "key": "announcement",
                    "kind": "announcement_draft",
                    "action": "create",
                    "values": {
                        "title_de": "Fiktive Löschvorschau",
                        "title_en": "Fictional removable draft",
                        "body_de": "Fiktiver Hinweis",
                        "body_en": "Fictional message",
                        "starts_at": "2064-05-01T10:00:00Z",
                        "ends_at": "2064-05-02T10:00:00Z",
                    },
                },
            ]),
            true,
            &random_uuid(),
            &admin,
        )
        .await?;
        let new_results = new_records["results"]
            .as_array()
            .ok_or_else(|| QaError::new("missing new_records results"))?;
        for (result, kind) in new_results.iter().zip(["topic", "announcement"]) {
            let result_id = result["id"]
                .as_str()
                .ok_or_else(|| QaError::new("missing result id"))?;
            let operation = json!({
                "key": "remove",
                "kind": result["kind"],
                "action": "delete",
                "id": result_id,
            });
            let err = plan(&db, json!([operation]), false, &random_uuid(), &manager)
                .await
                .expect_err("expected 42501 for manager delete preview");
            assert!(err.matches("42501"), "{err}");

            let preview = plan(&db, json!([operation]), false, &random_uuid(), &admin).await?
                ["results"][0]
                .clone();
            assert_eq!(preview["values"]["kind"], kind);
            assert_eq!(preview["values"]["can_confirm"], true);
            let rev = preview["revision"]
                .as_str()
                .ok_or_else(|| QaError::new("missing preview revision"))?;
            assert!(is_lower_hex(rev, 64), "expected 64-hex revision, got {rev}");
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.deletion_plans where target_id={}",
                    q(result_id)
                ))
                .await?,
                "0"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.deletion_operations where target_id={}",
                    q(result_id)
                ))
                .await?,
                "0"
            );
            let confirmed = json!({
                "key": "remove",
                "kind": result["kind"],
                "action": "delete",
                "id": result_id,
                "revision": rev,
                "values": { "confirmation": "DELETE" },
            });
            let req = random_uuid();
            let queued = plan(&db, json!([confirmed]), true, &req, &admin).await?["results"][0]
                .clone();
            assert_eq!(queued["values"]["kind"], kind);
            assert_eq!(queued["values"]["status"], "pending");
            assert_eq!(
                plan(&db, json!([confirmed]), true, &req, &admin).await?["results"][0],
                queued
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.deletion_operations where target_id={}",
                    q(result_id)
                ))
                .await?,
                "1"
            );
        }
        println!(
            "PASS Topic and announcement deletion aliases use native preview, authorization and exact queued receipts"
        );
        Ok(())
    })
    .await
    .expect("db_platform_json_coverage failed");
}
