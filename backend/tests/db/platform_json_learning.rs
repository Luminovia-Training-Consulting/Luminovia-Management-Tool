//! Ported from `scripts/platform-json-learning-db-tests.mjs`.
//! Validate platform JSON through the native class, contact and programme writers.

use serde_json::{Map, Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

async fn execute_plan(
    db: &TestDatabase,
    admin: &str,
    operations: Vec<Value>,
    request_id: &str,
    apply: bool,
) -> Result<Vec<Value>, QaError> {
    let document = json!({
        "format": "luminovia.platform.plan",
        "version": 1,
        "operations": operations,
    });
    let raw = db
        .actor_with_aal(
            admin,
            "aal2",
            &format!(
                "select public.platform_json_plan({}::jsonb,{},{apply});",
                q(&document.to_string()),
                q(request_id),
            ),
        )
        .await?;
    let result: Value = serde_json::from_str(&raw)?;
    assert_eq!(result["format"], "luminovia.platform.result");
    assert_eq!(result["applied"], apply);
    Ok(result["results"]
        .as_array()
        .expect("platform_json_plan results array")
        .clone())
}

fn target(resource: &Value) -> Map<String, Value> {
    let mut map = Map::new();
    map.insert("key".to_owned(), resource["key"].clone());
    map.insert("kind".to_owned(), resource["kind"].clone());
    map.insert("id".to_owned(), resource["id"].clone());
    map
}

fn edit(resource: &Value, action: &str, changes: Option<Value>) -> Value {
    let mut map = target(resource);
    map.insert("action".to_owned(), json!(action));
    map.insert("revision".to_owned(), resource["revision"].clone());
    if let Some(values) = changes {
        map.insert("values".to_owned(), values);
    }
    Value::Object(map)
}

async fn read_resources(
    db: &TestDatabase,
    admin: &str,
    resources: &[&Value],
) -> Result<Vec<Value>, QaError> {
    let ops = resources
        .iter()
        .map(|resource| {
            let mut map = target(resource);
            map.insert("action".to_owned(), json!("read"));
            Value::Object(map)
        })
        .collect();
    execute_plan(db, admin, ops, &random_uuid(), true).await
}

#[tokio::test]
async fn db_platform_json_learning() {
    if !qa::require_portal_test_mode("db_platform_json_learning") {
        return;
    }

    with_default_test_database("platform_json_learning", |db| async move {
        let admin = random_uuid();
        let organisation = random_uuid();
        let template = random_uuid();
        let first_course = random_uuid();
        let second_course = random_uuid();

        db.sql(&format!(
            "\n    insert into auth.users (id,email,email_confirmed_at) values ({},'json-learning@example.invalid',now());\n    insert into public.user_roles (user_id,role) values ({},'admin');\n    insert into public.organisations (id,name) values ({},'Fictional JSON school');\n    insert into public.course_templates (id,title) values ({},'Fictional JSON lesson');\n    insert into public.course_runs (id,template_id,organisation_id,published,time_zone) values\n      ({},{},{},true,'UTC'),\n      ({},{},{},true,'UTC');\n  ",
            q(&admin),
            q(&admin),
            q(&organisation),
            q(&template),
            q(&first_course),
            q(&template),
            q(&organisation),
            q(&second_course),
            q(&template),
            q(&organisation),
        ))
        .await?;

        let curriculum = json!({
            "overview": "Fictional outcomes",
            "elective_count": 1,
            "steps": [
                { "objectives": "Practice one", "remediation": "Review one", "required": true },
                {
                    "objectives": "Practice two",
                    "remediation": "Review two",
                    "required": false,
                },
            ],
        });
        let prerequisites = json!([{ "position": 2, "mode": "all", "requires": [1] }]);
        let creates = vec![
            json!({
                "key": "group",
                "kind": "company_class",
                "action": "create",
                "values": {
                    "organisation_id": organisation,
                    "name": "Fictional class",
                },
            }),
            json!({
                "key": "contact",
                "kind": "company_contact",
                "action": "create",
                "values": {
                    "organisation_id": organisation,
                    "name": "Fictional contact",
                    "email": "office@example.invalid",
                },
            }),
            json!({
                "key": "programme",
                "kind": "learning_program",
                "action": "create",
                "values": {
                    "organisation_id": organisation,
                    "title": "Fictional programme",
                    "sequential": true,
                    "course_ids": [first_course, second_course],
                    "curriculum": curriculum,
                    "path_rules": prerequisites,
                },
            }),
        ];

        let request_id = random_uuid();
        let rehearsal = execute_plan(&db, &admin, creates.clone(), &request_id, false).await?;
        let rehearsal_orgs: Vec<&str> = rehearsal
            .iter()
            .map(|resource| {
                resource["values"]["organisation_id"]
                    .as_str()
                    .expect("organisation_id")
            })
            .collect();
        assert_eq!(rehearsal_orgs, vec![organisation.as_str(); creates.len()]);
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.course_classes where organisation_id={}",
                q(&organisation)
            ))
            .await?,
            "0"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.organisation_contacts where organisation_id={}",
                q(&organisation)
            ))
            .await?,
            "0"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.learning_programs where organisation_id={}",
                q(&organisation)
            ))
            .await?,
            "0"
        );

        let created = execute_plan(&db, &admin, creates.clone(), &request_id, true).await?;
        assert_eq!(
            execute_plan(&db, &admin, creates, &request_id, true).await?,
            created
        );

        // Existing sensitive notes and meeting links belong to native screens.
        let group = &created[0];
        let contact = &created[1];
        let programme = &created[2];
        let group_id = group["id"].as_str().expect("group id");
        let contact_id = contact["id"].as_str().expect("contact id");
        let programme_id = programme["id"].as_str().expect("programme id");
        db.sql(&format!(
            "\n    update private.course_classes set meeting_url='https://classroom.example.invalid/room' where id={};\n    update public.organisation_contacts set notes='Fictional private note' where id={};\n  ",
            q(group_id),
            q(contact_id),
        ))
        .await?;

        let stored = read_resources(&db, &admin, &[group, contact, programme]).await?;
        let (stored_group, stored_contact, stored_programme) =
            (&stored[0], &stored[1], &stored[2]);
        assert_eq!(
            stored_group["values"],
            json!({
                "organisation_id": organisation,
                "name": "Fictional class",
            })
        );
        assert_eq!(
            stored_contact["values"],
            json!({
                "organisation_id": organisation,
                "name": "Fictional contact",
                "position": "",
                "phone": "",
                "email": "office@example.invalid",
                "archived": false,
            })
        );
        assert_eq!(
            stored_programme["values"]["course_ids"],
            json!([first_course, second_course])
        );
        assert_eq!(stored_programme["values"]["curriculum"], curriculum);
        assert_eq!(stored_programme["values"]["path_rules"], prerequisites);

        let mut revised_curriculum = curriculum.clone();
        revised_curriculum["overview"] = json!("Revised outcomes");
        let updated = execute_plan(
            &db,
            &admin,
            vec![
                edit(
                    stored_group,
                    "update",
                    Some(json!({ "name": "Renamed fictional class" })),
                ),
                edit(
                    stored_contact,
                    "update",
                    Some(json!({ "position": "Course coordinator" })),
                ),
                edit(
                    stored_programme,
                    "update",
                    Some(json!({ "curriculum": revised_curriculum })),
                ),
            ],
            &random_uuid(),
            true,
        )
        .await?;
        let (renamed, repositioned, revised) = (&updated[0], &updated[1], &updated[2]);
        assert_ne!(renamed["revision"], stored_group["revision"]);
        assert_ne!(repositioned["revision"], stored_contact["revision"]);
        assert_ne!(revised["revision"], stored_programme["revision"]);
        assert_eq!(
            db.sql(&format!(
                "select meeting_url from private.course_classes where id={}",
                q(group_id)
            ))
            .await?,
            "https://classroom.example.invalid/room"
        );
        assert_eq!(
            db.sql(&format!(
                "select notes from public.organisation_contacts where id={}",
                q(contact_id)
            ))
            .await?,
            "Fictional private note"
        );
        assert_eq!(
            db.sql(&format!(
                "select private.learning_program_curriculum({})->'steps'->{}->>'required'",
                q(programme_id),
                q(&second_course),
            ))
            .await?,
            "false"
        );
        assert_eq!(
            read_resources(&db, &admin, &[revised]).await?[0]["values"]["path_rules"],
            prerequisites
        );

        let stale_err = execute_plan(
            &db,
            &admin,
            vec![
                edit(renamed, "update", Some(json!({ "name": "Must roll back" }))),
                edit(
                    stored_contact,
                    "update",
                    Some(json!({ "position": "Outdated edit" })),
                ),
            ],
            &random_uuid(),
            true,
        )
        .await
        .expect_err("expected PT409 on stale revision");
        assert!(
            stale_err.matches("PT409"),
            "expected PT409, got: {stale_err}"
        );
        assert_eq!(
            read_resources(&db, &admin, &[renamed]).await?[0]["values"]["name"],
            "Renamed fictional class"
        );

        let cleared_res = execute_plan(
            &db,
            &admin,
            vec![edit(revised, "update", Some(json!({ "path_rules": [] })))],
            &random_uuid(),
            true,
        )
        .await?;
        let cleared = &cleared_res[0];
        assert_eq!(
            read_resources(&db, &admin, &[cleared]).await?[0]["values"]["path_rules"],
            json!([])
        );
        execute_plan(
            &db,
            &admin,
            vec![
                edit(repositioned, "archive", None),
                edit(cleared, "archive", None),
            ],
            &random_uuid(),
            true,
        )
        .await?;
        let archived = read_resources(&db, &admin, &[repositioned, cleared]).await?;
        let (archived_contact, archived_programme) = (&archived[0], &archived[1]);
        assert_eq!(archived_contact["values"]["archived"], true);
        assert_eq!(archived_programme["values"]["archived"], true);
        assert_eq!(
            archived_programme["values"]["curriculum"]["overview"],
            "Revised outcomes"
        );

        println!("Platform JSON class, contact and learning programme database tests passed.");
        Ok(())
    })
    .await
    .expect("db_platform_json_learning failed");
}
