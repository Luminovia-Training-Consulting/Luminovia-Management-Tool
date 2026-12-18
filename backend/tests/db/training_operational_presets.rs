//! Ported from `scripts/training-operational-presets-db-tests.mjs`.
//! Verify organisation scoping, revision checks and atomic adoption on real PostgreSQL.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

fn json_arg(value: &Value) -> String {
    format!("{}::jsonb", q(&value.to_string()))
}

fn assert_err_matches<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching {pattern}"));
    assert!(err.matches(pattern), "expected {pattern}, got {err}");
}

async fn save_preset(
    db: &TestDatabase,
    who: &str,
    org: &str,
    preset_id: Option<&str>,
    revision: i64,
    payload: &Value,
) -> Result<Value, QaError> {
    let preset_sql = preset_id.map(q).unwrap_or_else(|| "null".to_owned());
    db.actor_json(
        who,
        &format!(
            "select public.save_training_operational_preset({},{preset_sql},{revision},{})",
            q(org),
            json_arg(payload),
        ),
    )
    .await
}

async fn list_presets(db: &TestDatabase, who: &str, org: &str) -> Result<Value, QaError> {
    db.actor_json(
        who,
        &format!("select public.training_operational_presets({})", q(org)),
    )
    .await
}

async fn draft_action(
    db: &TestDatabase,
    manager: &str,
    draft: &str,
    p_action: &str,
    revision: i64,
    payload: &Value,
) -> Result<Value, QaError> {
    db.actor_json(
        manager,
        &format!(
            "select public.course_creator_draft_action({},{},{revision},{})",
            q(p_action),
            q(draft),
            json_arg(payload),
        ),
    )
    .await
}

async fn plan_series(
    db: &TestDatabase,
    manager: &str,
    customer: &str,
    template: &str,
    runs: &Value,
    request: Option<&str>,
) -> Result<Value, QaError> {
    let req_sql = request.map(q).unwrap_or_else(|| "null".to_owned());
    db.actor_json(
        manager,
        &format!(
            "select public.plan_course_series({},{},'Europe/Berlin',{},{req_sql})",
            q(customer),
            q(template),
            json_arg(runs),
        ),
    )
    .await
}

#[tokio::test]
async fn db_training_operational_presets() {
    if !qa::require_portal_test_mode("db_training_operational_presets") {
        return;
    }

    with_default_test_database("operational_presets", |db| async move {
        let manager = random_uuid();
        let stranger = random_uuid();
        let customer = random_uuid();
        let foreign_customer = random_uuid();
        let contact = random_uuid();
        let venue = random_uuid();
        let draft = random_uuid();

        db.sql(&format!(
            "
    insert into auth.users(id,email,email_confirmed_at) values
      ({},{},now()),
      ({},{},now());
    insert into public.user_roles(user_id,role) values ({},'admin'),({},'participant');
    insert into public.organisations(id,name) values
      ({},'Fictional operational customer'),({},'Fictional unrelated customer');
    insert into public.organisation_contacts(id,organisation_id,name) values
      ({},{},'Fictional course contact');
    insert into private.training_venues(id,organisation_id,details) values
      ({},{},'{{\"name\":\"Fictional studio\",\"city\":\"Hamburg\",\"country\":\"DE\",\"time_zone\":\"Europe/Berlin\"}}');
  ",
            q(&manager),
            q(&format!("{manager}@example.invalid")),
            q(&stranger),
            q(&format!("{stranger}@example.invalid")),
            q(&manager),
            q(&stranger),
            q(&customer),
            q(&foreign_customer),
            q(&contact),
            q(&customer),
            q(&venue),
            q(&customer),
        ))
        .await?;

        let input = json!({
            "name": "Fictional hybrid delivery",
            "config": {
                "time_zone": "Europe/Berlin",
                "starts_at": "10:00",
                "ends_at": "16:00",
                "contact_id": contact,
                "delivery": {
                    "mode": "hybrid",
                    "venue_id": venue,
                    "meeting_platform": "teams",
                    "teaching_instructions": "Open the training room 30 minutes early.",
                },
            },
            "archived": false,
        });

        assert_err_matches(list_presets(&db, &stranger, &customer).await, "42501");
        assert_err_matches(
            save_preset(&db, &manager, &foreign_customer, None, 0, &input).await,
            "42501",
        );

        let mut with_meeting_url = input.clone();
        with_meeting_url["config"]["delivery"]["meeting_url"] = json!("https://example.invalid");
        assert_err_matches(
            save_preset(&db, &manager, &customer, None, 0, &with_meeting_url).await,
            "22023",
        );

        let first = save_preset(&db, &manager, &customer, None, 0, &input).await?;
        assert_eq!(first["revision"], 1);
        let first_id = first["id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing first.id"))?;
        assert_eq!(
            list_presets(&db, &manager, &foreign_customer).await?,
            json!([])
        );
        assert_err_matches(
            save_preset(&db, &manager, &foreign_customer, Some(first_id), 1, &input).await,
            "42501",
        );

        let course = json!({
            "template_id": "",
            "organisation_id": customer,
            "time_zone": "Europe/Berlin",
            "delivery_type": "online",
            "venue": "",
            "sessions": [
                { "starts_at": "2040-10-01T08:00:00Z", "ends_at": "2040-10-01T14:00:00Z" },
            ],
        });
        let content = json!({
            "title": "Fictional operational preset training",
            "description": "",
            "syllabus": "",
            "prerequisites": "",
            "topic_ids": [],
        });
        let confirm = |revision: i64| {
            let mut run = course.clone();
            run["operational_preset"] = json!({
                "id": first_id,
                "revision": revision,
                "apply_delivery": true,
            });
            json!({
                "run": run,
                "content": content,
                "next_action": "offer",
            })
        };

        let mut save_run = course.clone();
        save_run["archived"] = json!(false);
        let mut save_content = content.clone();
        save_content["archived"] = json!(false);
        let saved = draft_action(
            &db,
            &manager,
            &draft,
            "save",
            0,
            &json!({ "run": save_run, "content": save_content }),
        )
        .await?;
        let saved_rev = saved["revision"]
            .as_i64()
            .ok_or_else(|| QaError::new("missing saved.revision"))?;

        let mut updated_input = input.clone();
        updated_input["name"] = json!("Fictional updated name");
        let revised =
            save_preset(&db, &manager, &customer, Some(first_id), 1, &updated_input).await?;
        assert_eq!(revised["revision"], 2);

        assert_err_matches(
            draft_action(&db, &manager, &draft, "create_course", saved_rev, &confirm(1)).await,
            "PT409",
        );
        let title = content["title"]
            .as_str()
            .ok_or_else(|| QaError::new("missing content.title"))?;
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.course_templates where title={}",
                q(title)
            ))
            .await?,
            "0"
        );

        let created =
            draft_action(&db, &manager, &draft, "create_course", saved_rev, &confirm(2)).await?;
        let retry =
            draft_action(&db, &manager, &draft, "create_course", saved_rev, &confirm(2)).await?;
        assert_eq!(created["course_run_id"], retry["course_run_id"]);
        assert_eq!(created["next_action"], "offer");

        let created_run_id = created["course_run_id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing created.course_run_id"))?;
        assert_eq!(
            db.sql(&format!(
                "select contact_id from private.course_workspace_settings where run_id={}",
                q(created_run_id)
            ))
            .await?,
            contact
        );
        let defaults = db
            .sql_json(&format!(
                "select defaults from private.training_course_delivery where course_run_id={}",
                q(created_run_id)
            ))
            .await?;
        assert_eq!(defaults["mode"], "hybrid");
        assert_eq!(defaults["venue"]["name"], "Fictional studio");
        assert_eq!(defaults["meeting_platform"], "teams");
        assert!(
            defaults
                .as_object()
                .is_some_and(|obj| !obj.contains_key("meeting_url"))
        );

        let template = db
            .sql(&format!(
                "select template_id from public.course_runs where id={}",
                q(created_run_id)
            ))
            .await?;

        let series_run = |date: &str, apply_delivery: bool| {
            json!({
                "delivery_type": "online",
                "venue": "",
                "class_id": Value::Null,
                "operational_preset": {
                    "id": first_id,
                    "revision": 2,
                    "apply_delivery": apply_delivery,
                },
                "sessions": [
                    {
                        "starts_at": format!("{date}T08:00:00Z"),
                        "ends_at": format!("{date}T14:00:00Z"),
                    },
                ],
            })
        };

        let room_conflict = plan_series(
            &db,
            &manager,
            &customer,
            &template,
            &json!([series_run("2040-10-01", true), series_run("2040-10-02", true)]),
            None,
        )
        .await?;
        assert_eq!(
            room_conflict["conflicts"],
            json!([{ "run_no": 1, "session_no": 1, "reason": "room" }])
        );

        let same_room = plan_series(
            &db,
            &manager,
            &customer,
            &template,
            &json!([series_run("2040-10-03", true), series_run("2040-10-03", true)]),
            None,
        )
        .await?;
        let room_conflict_count = same_room["conflicts"]
            .as_array()
            .ok_or_else(|| QaError::new("missing same_room.conflicts"))?
            .iter()
            .filter(|item| item["reason"] == "room")
            .count();
        assert_eq!(room_conflict_count, 2);

        let scheduled = json!([series_run("2040-10-03", true), series_run("2040-10-04", false)]);
        let preview = plan_series(&db, &manager, &customer, &template, &scheduled, None).await?;
        assert_eq!(preview, json!({ "run_ids": [], "conflicts": [] }));

        let request = random_uuid();
        let confirmed = plan_series(
            &db,
            &manager,
            &customer,
            &template,
            &scheduled,
            Some(&request),
        )
        .await?;
        let run_ids = confirmed["run_ids"]
            .as_array()
            .ok_or_else(|| QaError::new("missing confirmed.run_ids"))?;
        assert_eq!(run_ids.len(), 2);
        let hybrid = run_ids[0]
            .as_str()
            .ok_or_else(|| QaError::new("missing hybrid run id"))?;
        let custom = run_ids[1]
            .as_str()
            .ok_or_else(|| QaError::new("missing custom run id"))?;

        assert_eq!(
            db.sql(&format!(
                "select defaults->>'mode' from private.training_course_delivery where course_run_id={}",
                q(hybrid)
            ))
            .await?,
            "hybrid"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.training_course_delivery where course_run_id={}",
                q(custom)
            ))
            .await?,
            "0"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.course_workspace_settings where contact_id={} and run_id in ({},{})",
                q(&contact),
                q(hybrid),
                q(custom)
            ))
            .await?,
            "2"
        );
        assert_eq!(
            plan_series(
                &db,
                &manager,
                &customer,
                &template,
                &scheduled,
                Some(&request)
            )
            .await?,
            confirmed
        );

        let mut archived_input = input.clone();
        archived_input["archived"] = json!(true);
        save_preset(&db, &manager, &customer, Some(first_id), 2, &archived_input).await?;
        assert_eq!(list_presets(&db, &manager, &customer).await?, json!([]));
        assert_err_matches(
            plan_series(&db, &manager, &customer, &template, &scheduled, None).await,
            "PT409",
        );
        assert_eq!(
            plan_series(
                &db,
                &manager,
                &customer,
                &template,
                &scheduled,
                Some(&request)
            )
            .await?,
            confirmed
        );
        assert_eq!(
            db.sql(&format!(
                "select defaults->>'mode' from private.training_course_delivery where course_run_id={}",
                q(created_run_id)
            ))
            .await?,
            "hybrid"
        );

        println!(
            "PASS company operational preset scope, stale rollback, durable draft adoption, retained series retries and structured room conflicts"
        );
        Ok(())
    })
    .await
    .expect("db_training_operational_presets failed");
}
