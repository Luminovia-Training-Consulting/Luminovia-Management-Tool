//! Ported from `scripts/platform-json-operations-db-tests.mjs`.
//! Exercises native permission, revision, and privacy boundaries of platform operations JSON.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

fn literal(value: Option<&str>) -> String {
    match value {
        None => "null".to_owned(),
        Some(v) => q(v),
    }
}

fn jsonb(value: &Value) -> String {
    format!("{}::jsonb", q(&value.to_string()))
}

fn call_sql(
    action: &str,
    kind: &str,
    id: Option<&str>,
    revision: Option<&str>,
    values: &Value,
) -> String {
    format!(
        "select private.platform_json_operations({},{},{},{},{},{})",
        q(action),
        q(kind),
        literal(id),
        literal(revision),
        jsonb(values),
        q(&random_uuid()),
    )
}

async fn call_op(
    db: &TestDatabase,
    who: &str,
    action: &str,
    kind: &str,
    id: Option<&str>,
    revision: Option<&str>,
    values: &Value,
) -> Result<Value, QaError> {
    let claims = json!({
        "sub": who,
        "role": "authenticated",
        "aal": "aal2",
    })
    .to_string();
    let stmt = format!(
        "begin;set local request.jwt.claims={};\n      {};commit;",
        q(&claims),
        call_sql(action, kind, id, revision, values),
    );
    db.sql_json(&stmt).await
}

async fn read_op(db: &TestDatabase, who: &str, kind: &str, id: &str) -> Result<Value, QaError> {
    call_op(db, who, "read", kind, Some(id), None, &json!({})).await
}

async fn create_op(
    db: &TestDatabase,
    who: &str,
    kind: &str,
    values: &Value,
) -> Result<Value, QaError> {
    call_op(db, who, "create", kind, None, None, values).await
}

async fn update_op(
    db: &TestDatabase,
    who: &str,
    kind: &str,
    current: &Value,
    values: &Value,
) -> Result<Value, QaError> {
    let id = current["id"].as_str().expect("current id");
    let revision = current["revision"].as_str().expect("current revision");
    call_op(db, who, "update", kind, Some(id), Some(revision), values).await
}

async fn archive_op(
    db: &TestDatabase,
    who: &str,
    kind: &str,
    current: &Value,
) -> Result<Value, QaError> {
    let id = current["id"].as_str().expect("current id");
    let revision = current["revision"].as_str().expect("current revision");
    call_op(
        db,
        who,
        "archive",
        kind,
        Some(id),
        Some(revision),
        &json!({}),
    )
    .await
}

async fn native(db: &TestDatabase, who: &str, statement: &str) -> Result<String, QaError> {
    db.actor_with_aal(who, "aal2", &format!("select {statement}"))
        .await
}

#[tokio::test]
async fn db_platform_json_operations() {
    if !qa::require_portal_test_mode("db_platform_json_operations") {
        return;
    }

    with_default_test_database("platform_json_operations", |db| async move {
        let admin = random_uuid();
        let management = random_uuid();
        let lecturer = random_uuid();
        let identities = [
            (&admin, "admin"),
            (&management, "management"),
            (&lecturer, "lecturer"),
        ];

        let company = random_uuid();
        let foreign = random_uuid();
        let contact = random_uuid();
        let foreign_contact = random_uuid();
        let template = random_uuid();
        let run = random_uuid();
        let today = random_uuid();
        let later = random_uuid();

        let title = "Fictional JSON training hall";
        let location = json!({
            "name": title,
            "country": "DE",
            "city": "Berlin",
            "time_zone": "Europe/Berlin",
        });
        let entry_code = "PRIVATE-VENUE-CODE";
        let meeting_access = "PRIVATE-MEETING-ACCESS";
        let preset_notes = "PRIVATE-TEACHING-NOTES";
        let meeting = "https://meet.example.invalid/class?token=fictional-private-token";

        let users_values = identities
            .iter()
            .map(|(id, _)| format!("({},{},now())", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        let roles_values = identities
            .iter()
            .map(|(id, role)| format!("({},{})", q(id), q(role)))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "
    insert into auth.users(id,email,email_confirmed_at) values
      {users_values};
    insert into public.user_roles(user_id,role) values
      {roles_values};
    insert into public.organisations(id,name) values
      ({},'Fictional local company'),({},'Fictional other company');
    insert into public.organisation_contacts(id,organisation_id,name,email)
      values({},{},'Fictional contact','contact@example.invalid'),
      ({},{},'Unrelated contact','other@example.invalid');
    insert into public.course_templates(id,title) values({},'Fictional platform operations');
    insert into public.course_runs(id,template_id,organisation_id) values({},{},{});
    insert into public.course_sessions(id,course_run_id,starts_at,ends_at) values
      ({},{},now()+interval '1 day',now()+interval '1 day 1 hour'),
      ({},{},now()+interval '2 days',now()+interval '2 days 1 hour');
  ",
            q(&company),
            q(&foreign),
            q(&contact),
            q(&company),
            q(&foreign_contact),
            q(&foreign),
            q(&template),
            q(&run),
            q(&template),
            q(&company),
            q(&today),
            q(&run),
            q(&later),
            q(&run),
        ))
        .await?;

        let err = create_op(
            &db,
            &lecturer,
            "training_venue",
            &json!({
                "organisation_id": company,
                "details": location,
            }),
        )
        .await
        .expect_err("expected 42501 for lecturer creating training_venue");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        let venue = create_op(
            &db,
            &management,
            "training_venue",
            &json!({
                "organisation_id": company,
                "details": location,
                "is_default": true,
            }),
        )
        .await?;
        let venue_id = venue["id"].as_str().expect("venue id").to_owned();
        assert_eq!(venue["values"]["is_default"], true);
        let venue_rev = venue["revision"].as_str().expect("venue revision");
        assert!(
            venue_rev.len() == 64
                && venue_rev
                    .bytes()
                    .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
            "expected 64-char hex revision, got {venue_rev}"
        );

        let err = db
            .actor_with_aal(
                &admin,
                "aal2",
                &call_sql("read", "training_venue", Some(&venue_id), None, &json!({})),
            )
            .await
            .expect_err("expected 42501 for admin executing ungranted platform_json_operations");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        let err = read_op(&db, &lecturer, "training_venue", &venue_id)
            .await
            .expect_err("expected 42501 for lecturer reading training_venue");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        let mut full_location = location.clone();
        full_location["access"] = json!(entry_code);
        full_location["contact_email"] = json!("private@example.invalid");
        native(
            &db,
            &management,
            &format!(
                "public.save_training_venue({},{},1,{})",
                q(&company),
                q(&venue_id),
                jsonb(&json!({
                    "details": full_location,
                    "is_default": true,
                    "archived": false,
                })),
            ),
        )
        .await?;

        let err = update_op(
            &db,
            &management,
            "training_venue",
            &venue,
            &json!({ "details": { "city": "Bremen" } }),
        )
        .await
        .expect_err("expected PT409 for stale venue revision");
        assert!(err.matches("PT409"), "expected PT409, got {err}");

        let protected_venue = read_op(&db, &management, "training_venue", &venue_id).await?;
        assert_eq!(protected_venue["values"]["details"], location);

        let err = update_op(
            &db,
            &management,
            "training_venue",
            &protected_venue,
            &json!({ "organisation_id": foreign }),
        )
        .await
        .expect_err("expected 22023 changing venue organisation_id");
        assert!(err.matches("22023"), "expected 22023, got {err}");

        let err = update_op(
            &db,
            &management,
            "training_venue",
            &protected_venue,
            &json!({ "details": { "access": "Skip normal editor" } }),
        )
        .await
        .expect_err("expected 22023 setting protected access field");
        assert!(err.matches("22023"), "expected 22023, got {err}");

        let moved = update_op(
            &db,
            &management,
            "training_venue",
            &protected_venue,
            &json!({ "details": { "room": "A24" } }),
        )
        .await?;
        assert_eq!(moved["values"]["details"]["room"], "A24");
        assert_eq!(
            db.sql(&format!(
                "select details->>'access' from private.training_venues where id={}",
                q(&venue_id)
            ))
            .await?,
            entry_code
        );

        let archived = archive_op(&db, &management, "training_venue", &moved).await?;
        assert_eq!(archived["values"]["archived"], true);
        assert_eq!(archived["values"]["is_default"], false);
        assert_eq!(
            update_op(
                &db,
                &management,
                "training_venue",
                &archived,
                &json!({ "archived": false }),
            )
            .await?["values"]["archived"],
            false
        );

        let delivery_defaults = json!({
            "mode": "hybrid",
            "venue_id": venue_id,
            "meeting_platform": "teams",
            "meeting_url": meeting,
            "meeting_access": meeting_access,
            "teaching_instructions": preset_notes,
        });
        native(
            &db,
            &management,
            &format!(
                "public.save_training_delivery({},0,{})",
                q(&run),
                jsonb(&json!({
                    "defaults": delivery_defaults,
                    "overrides_enabled": true,
                    "overrides": { later.clone(): { "mode": "online", "meeting_access": meeting_access } },
                })),
            ),
        )
        .await?;

        let delivery = read_op(&db, &management, "training_delivery", &run).await?;
        assert_eq!(
            delivery["values"]["defaults"],
            json!({
                "mode": "hybrid",
                "venue_id": venue_id,
                "meeting_platform": "teams",
            })
        );
        assert_eq!(
            delivery["values"]["overrides"],
            json!({ later.clone(): { "mode": "online" } })
        );
        let session_ids: Vec<&str> = delivery["values"]["sessions"]
            .as_array()
            .expect("sessions array")
            .iter()
            .map(|s| s["id"].as_str().expect("session id"))
            .collect();
        assert_eq!(session_ids, vec![today.as_str(), later.as_str()]);

        let delivery_serialized = delivery.to_string();
        for hidden in [meeting_access, preset_notes, meeting, entry_code] {
            assert!(
                !delivery_serialized.contains(hidden),
                "secret {hidden} leaked in delivery payload"
            );
        }

        let err = update_op(
            &db,
            &management,
            "training_delivery",
            &delivery,
            &json!({ "defaults": { "meeting_url": meeting } }),
        )
        .await
        .expect_err("expected 22023 setting protected meeting_url");
        assert!(err.matches("22023"), "expected 22023, got {err}");

        let err = update_op(
            &db,
            &management,
            "training_delivery",
            &delivery,
            &json!({ "overrides": { random_uuid(): { "mode": "online" } } }),
        )
        .await
        .expect_err("expected 42501 for unknown session override");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        let portable = update_op(
            &db,
            &management,
            "training_delivery",
            &delivery,
            &json!({
                "defaults": { "meeting_platform": "zoom" },
                "overrides": { later.clone(): null },
            }),
        )
        .await?;
        assert_eq!(portable["values"]["overrides"], json!({}));
        assert_eq!(portable["values"]["defaults"]["meeting_platform"], "zoom");
        assert_eq!(
            db.sql(&format!(
                "select defaults->>'meeting_url' from private.training_course_delivery where course_run_id={}",
                q(&run)
            ))
            .await?,
            meeting
        );
        assert_eq!(
            db.sql(&format!(
                "select config->>'meeting_access' from private.training_session_delivery where course_session_id={}",
                q(&later)
            ))
            .await?,
            meeting_access
        );

        let initial_dispatch =
            read_op(&db, &management, "company_dispatch_settings", &company).await?;
        assert_eq!(initial_dispatch["values"], json!({ "contact_id": null }));

        let err = update_op(
            &db,
            &management,
            "company_dispatch_settings",
            &initial_dispatch,
            &json!({ "contact_id": foreign_contact }),
        )
        .await
        .expect_err("expected 42501 for foreign contact_id");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        let err = read_op(&db, &lecturer, "company_dispatch_settings", &company)
            .await
            .expect_err("expected 42501 for lecturer reading company_dispatch_settings");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        let selected_contact = update_op(
            &db,
            &management,
            "company_dispatch_settings",
            &initial_dispatch,
            &json!({ "contact_id": contact }),
        )
        .await?;
        assert_eq!(
            selected_contact["values"],
            json!({ "contact_id": contact })
        );

        native(
            &db,
            &management,
            &format!("public.save_company_dispatch_settings({},null,null)", q(&company)),
        )
        .await?;
        let err = update_op(
            &db,
            &management,
            "company_dispatch_settings",
            &selected_contact,
            &json!({ "contact_id": contact }),
        )
        .await
        .expect_err("expected PT409 after native dispatch settings update");
        assert!(err.matches("PT409"), "expected PT409, got {err}");

        let workflow = create_op(
            &db,
            &management,
            "work_template",
            &json!({
                "title": "Fictional course workflow",
                "shared": true,
                "items": [{ "title": "Check materials", "days": 2 }],
            }),
        )
        .await?;
        let workflow_id = workflow["id"].as_str().expect("workflow id");
        assert_eq!(workflow["values"]["shared"], true);

        let err = read_op(&db, &admin, "work_template", workflow_id)
            .await
            .expect_err("expected 42501 for admin reading work_template");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        let err = create_op(
            &db,
            &lecturer,
            "work_template",
            &json!({
                "title": "Shared without permission",
                "shared": true,
                "items": [{ "title": "Check materials", "days": 2 }],
            }),
        )
        .await
        .expect_err("expected 42501 for lecturer creating shared work_template");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        assert_eq!(
            archive_op(&db, &management, "work_template", &workflow).await?["values"]["archived"],
            true
        );

        let preset = create_op(
            &db,
            &management,
            "training_operational_preset",
            &json!({
                "organisation_id": company,
                "name": "Fictional JSON operations preset",
                "config": {
                    "time_zone": "Europe/Berlin",
                    "starts_at": "09:00",
                    "ends_at": "15:00",
                },
            }),
        )
        .await?;
        let preset_id = preset["id"].as_str().expect("preset id").to_owned();

        let mut preset_config = preset["values"]["config"].clone();
        preset_config["contact_id"] = json!(contact);
        preset_config["delivery"] = json!({
            "mode": "hybrid",
            "venue_id": venue_id,
            "meeting_platform": null,
            "teaching_instructions": preset_notes,
        });
        native(
            &db,
            &management,
            &format!(
                "public.save_training_operational_preset({},{},1,{})",
                q(&company),
                q(&preset_id),
                jsonb(&json!({
                    "name": preset["values"]["name"],
                    "config": preset_config,
                    "archived": false,
                })),
            ),
        )
        .await?;

        let scoped_preset =
            read_op(&db, &management, "training_operational_preset", &preset_id).await?;
        assert!(
            scoped_preset["values"]["config"]["delivery"]
                .get("teaching_instructions")
                .is_none(),
            "teaching_instructions must not be disclosed"
        );

        let err = update_op(
            &db,
            &management,
            "training_operational_preset",
            &scoped_preset,
            &json!({ "config": { "delivery": null } }),
        )
        .await
        .expect_err("expected 22023 clearing preset delivery");
        assert!(err.matches("22023"), "expected 22023, got {err}");

        let revised_preset = update_op(
            &db,
            &management,
            "training_operational_preset",
            &scoped_preset,
            &json!({ "config": { "delivery": { "meeting_platform": "zoom" } } }),
        )
        .await?;
        assert_eq!(
            revised_preset["values"]["config"]["delivery"]["meeting_platform"],
            "zoom"
        );
        assert_eq!(
            db.sql(&format!(
                "select config->'delivery'->>'teaching_instructions' from private.training_operational_presets where id={}",
                q(&preset_id)
            ))
            .await?,
            preset_notes
        );
        assert_eq!(
            archive_op(&db, &management, "training_operational_preset", &revised_preset).await?
                ["values"]["archived"],
            true
        );

        println!(
            "Operations JSON validated native dispatch, locations, delivery, workflows and secret retention."
        );
        Ok(())
    })
    .await
    .expect("db_platform_json_operations failed");
}
