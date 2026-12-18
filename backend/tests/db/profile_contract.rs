//! Ported from `scripts/profile-contract-db-tests.mjs`.
//! Validates profile and people OpenAPI schemas with committed PostgreSQL results.

use std::collections::HashSet;
use std::sync::Arc;

use serde_json::{Value, json};

use crate::qa::{
    self, QaError,
    contracts::ContractValidator,
    db::{TestDatabase, q, with_default_test_database},
    util::random_uuid,
};

fn sql_parameter(value: &Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::Object(_) | Value::Array(_) => format!("{}::jsonb", q(&value.to_string())),
        Value::String(s) => q(s),
        other => other.to_string(),
    }
}

fn assert_rejects_with(res: Result<impl std::fmt::Debug, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching {pattern}"));
    assert!(
        err.matches(pattern),
        "expected error matching '{pattern}', got: {err}"
    );
}

async fn call_contract_rpc(
    db: &TestDatabase,
    names: &mut HashSet<String>,
    who: &str,
    name: &str,
    input: Value,
) -> Result<Value, QaError> {
    let portal = ContractValidator::portal();
    portal.validate_rpc_request(name, &input)?;
    let input_obj = input
        .as_object()
        .ok_or_else(|| QaError::new(format!("{name}: input must be object")))?;
    let args = input_obj
        .iter()
        .map(|(k, v)| format!("{k} => {}", sql_parameter(v)))
        .collect::<Vec<_>>()
        .join(",");
    let raw = db
        .actor(who, &format!("select public.{name}({args})"))
        .await?;
    names.insert(name.to_owned());

    let path = format!("/rest/v1/rpc/{name}");
    if portal.response_schema(&path, "post", 200).is_err() {
        assert!(
            portal.has_empty_response(&path, "post", 204),
            "{name}: expected documented 204 response"
        );
        assert_eq!(raw, "", "{name}: expected empty raw response for 204");
        return Ok(Value::Null);
    }

    let actual: Value = serde_json::from_str(if raw.is_empty() { "null" } else { &raw })?;
    portal.validate_rpc_response(name, 200, &actual)?;
    Ok(actual)
}

#[tokio::test]
async fn db_profile_contract() {
    if !qa::require_portal_test_mode("db_profile_contract") {
        return;
    }

    with_default_test_database("profile_contract", |db: Arc<TestDatabase>| async move {
        let teacher = random_uuid();
        let peer = random_uuid();
        let manager = random_uuid();
        let topic = random_uuid();

        db.sql(&format!(
            "insert into auth.users(id,email) values ({},'teacher@example.invalid'),({},null),({},'manager@example.invalid');\n        insert into public.user_roles(user_id,role)\n          values ({},'lecturer'),({},'lecturer'),({},'management');\n        insert into public.topics(id,label_de,label_en,kind) values ({},'Fiktives Thema','Fictional topic','topic');\n        insert into public.lecturer_topics(user_id,topic_id,verified) values ({},{},true);\n        update public.profiles set phone='+49 40 123456' where id={};",
            q(&teacher),
            q(&peer),
            q(&manager),
            q(&teacher),
            q(&peer),
            q(&manager),
            q(&topic),
            q(&teacher),
            q(&topic),
            q(&teacher),
        ))
        .await?;

        let mut names = HashSet::new();

        let default_details = json!({
            "country": "",
            "languages": [],
            "teaching_experience": "",
            "teaching_minutes": 0,
            "labels": [],
        });
        assert_eq!(
            call_contract_rpc(&db, &mut names, &teacher, "own_profile_details", json!({})).await?,
            default_details
        );
        call_contract_rpc(
            &db,
            &mut names,
            &teacher,
            "save_profile_details",
            json!({
                "p_payload": {
                    "country": " Germany ",
                    "labels": [" Python ", "python"],
                    "languages": ["Deutsch"],
                },
            }),
        )
        .await?;
        assert_eq!(
            call_contract_rpc(&db, &mut names, &teacher, "own_profile_details", json!({})).await?,
            json!({
                "country": "Germany",
                "languages": ["Deutsch"],
                "teaching_experience": "",
                "teaching_minutes": 0,
                "labels": ["Python"],
            })
        );
        call_contract_rpc(
            &db,
            &mut names,
            &teacher,
            "save_profile_details",
            json!({ "p_payload": { "country": null } }),
        )
        .await?;
        assert_eq!(
            call_contract_rpc(&db, &mut names, &teacher, "own_profile_details", json!({})).await?,
            default_details
        );

        let target = json!({ "p_user_id": teacher });
        assert_eq!(
            call_contract_rpc(&db, &mut names, &peer, "person_profile", target.clone()).await?
                ["topics"],
            json!([])
        );
        assert_eq!(
            call_contract_rpc(&db, &mut names, &manager, "person_profile", target.clone()).await?
                ["topics"][0]["verified"],
            json!(true)
        );
        assert_eq!(
            call_contract_rpc(&db, &mut names, &peer, "person_profile", target.clone()).await?
                ["can_moderate"],
            json!(false)
        );
        assert_eq!(
            call_contract_rpc(&db, &mut names, &manager, "own_profile_details", json!({})).await?
                ["teaching_minutes"],
            Value::Null
        );

        let work: &[(&str, &str, u8, i64, Option<&str>)] = &[
            (&teacher, "approved", 1, 15, None),
            (&teacher, "submitted", 2, 0, None),
            (&teacher, "rejected", 3, 0, None),
            (&peer, "approved", 4, 0, None),
            (&teacher, "approved", 5, 30, Some("cancelled")),
            (&teacher, "approved", 6, 20, Some("completed")),
            (&teacher, "submitted", 7, 0, Some("partial")),
        ];
        for &(lecturer, state, day, pause, outcome) in work {
            let job = random_uuid();
            let claim = random_uuid();
            let session = random_uuid();
            let start = q(&format!("2020-05-0{day} 09:00:00+00"));
            let end = q(&format!("2020-05-0{day} 11:00:00+00"));
            let mut stmt = format!(
                "insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms)\n          values ({},'Fictional completed assignment','Fictional academy','online','filled',100,100,'EUR','fixed_total','Fixture');\n          insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version)\n          values ({},{},{},{},100,100,'EUR','fixed_total','Fixture',1);\n          insert into public.assignment_sessions(id,claim_id,lecturer_id,starts_at,ends_at)\n          values ({},{},{},{start},{end});\n          insert into private.teaching_timesheets(id,session_id,lecturer_id,starts_at,ends_at,break_minutes,state)\n          values (gen_random_uuid(),{},{},{start},{end},{pause},{});",
                q(&job),
                q(&claim),
                q(&job),
                q(lecturer),
                q(&random_uuid()),
                q(&session),
                q(&claim),
                q(lecturer),
                q(&session),
                q(lecturer),
                q(state),
            );
            if let Some(outcome_val) = outcome {
                let revision = random_uuid();
                let (actual_start, actual_end) = if outcome_val == "cancelled" {
                    ("null", "null")
                } else {
                    (start.as_str(), end.as_str())
                };
                stmt.push_str(&format!(
                    "\n          insert into private.delivery_records(session_id,status)\n              values ({},'confirmed');\n              insert into private.delivery_submissions(id,session_id,revision,lecturer_id,outcome,\n                actual_start,actual_end,time_zone,notes,correction_reason,scheduled_start,scheduled_end)\n              values ({},{},1,{},{},\n                {actual_start},{actual_end},'UTC','','',{start},{end});\n              update private.delivery_records set latest_submission_id = {} where session_id = {};",
                    q(&session),
                    q(&revision),
                    q(&session),
                    q(lecturer),
                    q(outcome_val),
                    q(&revision),
                    q(&session),
                ));
            }
            db.sql(&stmt).await?;
        }

        assert_eq!(
            call_contract_rpc(&db, &mut names, &teacher, "own_profile_details", json!({})).await?
                ["teaching_minutes"],
            json!(325)
        );
        assert_eq!(
            call_contract_rpc(&db, &mut names, &peer, "person_profile", target.clone()).await?
                ["teaching_minutes"],
            json!(325)
        );
        assert_eq!(
            call_contract_rpc(&db, &mut names, &peer, "own_profile_details", json!({})).await?
                ["teaching_minutes"],
            json!(120)
        );
        assert_rejects_with(
            db.actor(
                &peer,
                &format!("select private.lecturer_delivery_minutes({})", q(&teacher)),
            )
            .await,
            "42501",
        );

        assert_eq!(
            call_contract_rpc(
                &db,
                &mut names,
                &peer,
                "people_directory",
                json!({ "p_topic_id": topic }),
            )
            .await?,
            json!([])
        );
        let dir_all = call_contract_rpc(&db, &mut names, &peer, "people_directory", json!({}))
            .await?;
        let listing = dir_all
            .as_array()
            .and_then(|arr| arr.iter().find(|item| item["id"].as_str() == Some(&teacher)))
            .ok_or_else(|| QaError::new("teacher not found in people_directory"))?;
        assert_eq!(listing["review_count"], json!(0));
        assert_eq!(listing["rating_average"], json!(0));
        assert_eq!(
            call_contract_rpc(
                &db,
                &mut names,
                &peer,
                "people_directory",
                json!({ "p_search": "missing-741c2" }),
            )
            .await?,
            json!([])
        );
        assert_eq!(
            call_contract_rpc(
                &db,
                &mut names,
                &teacher,
                "profile_topic_preferences",
                json!({}),
            )
            .await?,
            json!({
                "visible": true,
                "can_share": true,
                "version": 0,
            })
        );
        assert_eq!(
            call_contract_rpc(
                &db,
                &mut names,
                &teacher,
                "save_profile_topic_preferences",
                json!({
                    "p_visible": false,
                    "p_expected_version": 0,
                }),
            )
            .await?,
            json!({ "visible": false, "can_share": true, "version": 1 })
        );
        assert_eq!(
            call_contract_rpc(&db, &mut names, &peer, "person_profile", target.clone()).await?
                ["topics"],
            json!([])
        );
        assert_eq!(
            call_contract_rpc(&db, &mut names, &manager, "person_profile", target.clone()).await?
                ["topics"][0]["id"],
            json!(topic)
        );
        assert_eq!(
            call_contract_rpc(
                &db,
                &mut names,
                &peer,
                "people_directory",
                json!({ "p_topic_id": topic }),
            )
            .await?,
            json!([])
        );
        let dir_after =
            call_contract_rpc(&db, &mut names, &peer, "people_directory", json!({})).await?;
        assert!(
            dir_after
                .as_array()
                .is_some_and(|arr| arr.iter().any(|item| item["id"].as_str() == Some(&teacher)))
        );
        assert_rejects_with(
            call_contract_rpc(
                &db,
                &mut names,
                &teacher,
                "save_profile_topic_preferences",
                json!({
                    "p_visible": true,
                    "p_expected_version": 0,
                }),
            )
            .await,
            "40001",
        );

        assert_eq!(
            call_contract_rpc(&db, &mut names, &peer, "person_contact", target.clone()).await?,
            json!({ "email": null, "phone": null })
        );
        assert_eq!(
            call_contract_rpc(
                &db,
                &mut names,
                &peer,
                "person_contact",
                json!({ "p_user_id": null }),
            )
            .await?,
            json!({ "email": null, "phone": null })
        );
        assert_eq!(
            call_contract_rpc(
                &db,
                &mut names,
                &peer,
                "contact_visibility_preferences",
                json!({}),
            )
            .await?["email_address"],
            Value::Null
        );
        assert_eq!(
            call_contract_rpc(
                &db,
                &mut names,
                &teacher,
                "contact_visibility_preferences",
                json!({}),
            )
            .await?["version"],
            json!(0)
        );
        let enable_email = json!({
            "p_payload": { "email_visible": true, "phone_visible": false },
            "p_expected_version": 0,
        });
        assert_eq!(
            call_contract_rpc(
                &db,
                &mut names,
                &teacher,
                "save_contact_visibility_preferences",
                enable_email.clone(),
            )
            .await?["version"],
            json!(1)
        );
        assert_eq!(
            call_contract_rpc(&db, &mut names, &peer, "person_contact", target.clone()).await?,
            json!({ "email": "teacher@example.invalid", "phone": null })
        );
        assert_rejects_with(
            call_contract_rpc(
                &db,
                &mut names,
                &teacher,
                "save_contact_visibility_preferences",
                enable_email,
            )
            .await,
            "PT409",
        );

        let before =
            call_contract_rpc(&db, &mut names, &manager, "managed_profile", target.clone())
                .await?;
        let managed_payload = json!({
            "display_name": "Fictional teacher",
            "locale": "en",
            "time_zone": "Australia/Brisbane",
        });
        let update = json!({
            "p_user_id": teacher,
            "p_payload": managed_payload.clone(),
            "p_expected": before,
        });
        assert_eq!(
            call_contract_rpc(
                &db,
                &mut names,
                &manager,
                "save_managed_profile",
                update.clone(),
            )
            .await?,
            managed_payload
        );
        assert_rejects_with(
            call_contract_rpc(&db, &mut names, &manager, "save_managed_profile", update).await,
            "40001",
        );
        assert_rejects_with(
            call_contract_rpc(&db, &mut names, &peer, "managed_profile", target.clone()).await,
            "42501",
        );

        assert_eq!(
            call_contract_rpc(&db, &mut names, &peer, "profile_avatar", target.clone()).await?,
            Value::Null
        );
        let image = db
            .actor_json(
                &teacher,
                &format!(
                    "select public.reserve_document('avatar.png','image/png',200,'personal','avatar',null,null,{})",
                    q(&random_uuid())
                ),
            )
            .await?;
        let version_id = image["version_id"]
            .as_str()
            .ok_or_else(|| QaError::new("reserve_document missing version_id"))?;
        let document_id = image["document_id"]
            .as_str()
            .ok_or_else(|| QaError::new("reserve_document missing document_id"))?;
        db.sql(&format!(
            "update public.document_versions set status='clean',sha256=repeat('a', 64),scanner_version='Fictional fixture' where id={};\n        update public.documents set status='clean' where id={};",
            q(version_id),
            q(document_id),
        ))
        .await?;
        let selected = call_contract_rpc(
            &db,
            &mut names,
            &teacher,
            "set_profile_avatar",
            json!({ "p_version_id": version_id }),
        )
        .await?;
        assert_eq!(selected["version_id"], json!(version_id));
        assert_eq!(
            call_contract_rpc(&db, &mut names, &peer, "profile_avatar", target.clone()).await?,
            selected
        );
        assert_eq!(
            call_contract_rpc(&db, &mut names, &teacher, "set_profile_avatar", json!({})).await?,
            Value::Null
        );
        assert_eq!(
            call_contract_rpc(&db, &mut names, &peer, "profile_avatar", target).await?,
            Value::Null
        );

        assert_eq!(names.len(), 13);
        println!(
            "PASS {} profile and people OpenAPI operations match native PostgreSQL results, including protected and nullable projections",
            names.len()
        );
        Ok(())
    })
    .await
    .expect("db_profile_contract failed");
}
