//! Ported from `scripts/readiness-api-check.mjs`.
//! Actual Auth, password-only authentication, REST, Edge scanning and Storage for preparation.
//! This harness refuses normal, hosted or user-owned business databases.

use std::sync::{Arc, Mutex};

use reqwest::Method;
use reqwest::header::{CONTENT_TYPE, HeaderValue};
use serde_json::{Value, json};

use crate::qa;
use crate::qa::api::{
    ApiFixture, TestActor, checked, multipart_body, test_actor_headers, with_api_fixture,
};
use crate::qa::util::{QaError, random_uuid};

#[derive(Clone, Default)]
struct CleanupState {
    job: Option<String>,
    run: Option<String>,
    organisation: Option<String>,
    template: Option<String>,
    uploaded_documents: Vec<String>,
}

fn resolve_origin(fixture: &ApiFixture) -> String {
    if let Ok(raw) = std::env::var("E2E_BASE_URL")
        && let Ok(parsed) = url::Url::parse(&raw)
    {
        return parsed.origin().ascii_serialization();
    }
    fixture.recovery_endpoints.app_origin.clone()
}

fn find_check<'a>(state: &'a Value, code: &str) -> Option<&'a Value> {
    state["checks"]
        .as_array()?
        .iter()
        .find(|item| item["code"].as_str() == Some(code))
}

#[tokio::test]
async fn api_readiness() {
    if !qa::require_portal_test_mode("api_readiness") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let teacher = fixture.actor("readiness-teacher", "lecturer").await?;
        let peer = fixture.actor("readiness-peer", "lecturer").await?;
        let admin = fixture.actor("readiness-admin", "admin").await?;
        let participant = fixture.actor("readiness-participant", "participant").await?;

        fixture.seed_clean_cv(&teacher.id).await?;
        fixture.seed_active_contract(&teacher.id).await?;

        let cleanup = Arc::new(Mutex::new(CleanupState::default()));
        let people = [&teacher.id, &peer.id, &admin.id, &participant.id]
            .into_iter()
            .map(|id| format!("'{id}'"))
            .collect::<Vec<_>>()
            .join(",");

        {
            let service = fixture.service.clone();
            let fixture_ref = Arc::clone(&fixture);
            let cleanup = Arc::clone(&cleanup);
            let people = people.clone();
            fixture.defer(async move {
                let state = {
                    let guard = cleanup.lock().expect("cleanup mutex");
                    guard.clone()
                };
                if let Some(ref run) = state.run {
                    fixture_ref
                        .sql(&format!(
                            "delete from private.course_teaching_outlines where course_run_id='{run}'"
                        ))
                        .await?;
                }
                for doc_id in &state.uploaded_documents {
                    let versions = checked(
                        service
                            .from("document_versions")
                            .select("object_path")
                            .eq("document_id", doc_id)
                            .execute()
                            .await?,
                        "list uploaded document versions",
                    )?;
                    let paths: Vec<String> = versions
                        .as_array()
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|v| v["object_path"].as_str().map(str::to_owned))
                                .collect()
                        })
                        .unwrap_or_default();
                    let path_refs: Vec<&str> = paths.iter().map(String::as_str).collect();
                    if !path_refs.is_empty() {
                        for bucket in ["portal-clean", "portal-quarantine"] {
                            checked(
                                service.storage_remove(bucket, &path_refs).await?,
                                "remove readiness storage objects",
                            )?;
                        }
                    }
                    fixture_ref
                        .sql(&format!(
                            "update public.documents
                     set current_version_id=null
                     where id = '{doc_id}';
                    delete
                    from public.document_versions
                    where document_id = '{doc_id}';
                    delete
                    from public.documents
                    where id = '{doc_id}'"
                        ))
                        .await?;
                }
                if let Some(ref run) = state.run {
                    fixture_ref
                        .sql(&format!(
                            "delete
                     from private.course_readiness_events
                     where course_run_id = '{run}';
                    delete
                    from private.course_readiness_requests
                    where actor_id in ({people});
                    delete
                    from private.course_instruction_receipts
                    where course_run_id = '{run}';
                    delete
                    from private.course_readiness_tasks
                    where course_run_id = '{run}';
                    delete
                    from private.course_readiness_settings
                    where course_run_id = '{run}'"
                        ))
                        .await?;
                }
                if let Some(ref job) = state.job {
                    fixture_ref
                        .sql(&format!(
                            "delete
                     from public.notifications
                     where user_id in ({people});
                    delete
                    from public.chat_members
                    where room_id in (select id from public.chat_rooms where job_id = '{job}');
                    delete
                    from public.chat_rooms
                    where job_id = '{job}';
                    delete
                    from public.claim_events
                    where claim_id in (select id from public.job_claims where job_id = '{job}');
                    delete
                    from public.assignment_sessions
                    where claim_id in (select id from public.job_claims where job_id = '{job}');
                    delete
                    from private.claim_revenue_ledger
                    where job_id = '{job}';
                    delete
                    from public.job_claims
                    where job_id = '{job}';
                    delete
                    from public.job_requirements
                    where job_id = '{job}';
                    delete
                    from public.job_sessions
                    where job_id = '{job}';
                    delete
                    from public.jobs
                    where id = '{job}'"
                        ))
                        .await?;
                }
                if let Some(ref run) = state.run {
                    fixture_ref
                        .sql(&format!(
                            "delete
                     from public.course_sessions
                     where course_run_id = '{run}';
                    delete
                    from public.course_runs
                    where id = '{run}'"
                        ))
                        .await?;
                }
                if let Some(ref template) = state.template {
                    checked(
                        service
                            .from("course_templates")
                            .delete()
                            .eq("id", template)
                            .execute()
                            .await?,
                        "delete course_template",
                    )?;
                }
                if let Some(ref organisation) = state.organisation {
                    fixture_ref
                        .sql(&format!(
                            "delete
                     from public.organisation_contacts
                     where organisation_id = '{organisation}';
                    delete
                    from public.organisations
                    where id = '{organisation}'"
                        ))
                        .await?;
                }
                Ok(())
            });
        }

        let cfg = json!({
            "materials_required": true,
            "customer_required": true,
            "contact_required": true,
            "agreement_required": false,
            "instructions_required": true,
            "instructions": "Fictional course instructions; literal <script> text.",
            "meeting_url": "https://meeting.example.invalid/readiness",
            "preparation_deadline": Value::Null,
        });
        assert!(
            admin
                .client
                .rpc(
                    "save_readiness_settings",
                    json!({
                        "p_course_run_id": random_uuid(),
                        "p_payload": cfg,
                        "p_expected_version": 0,
                        "p_request_id": random_uuid(),
                    }),
                )
                .await?
                .error
                .is_some(),
            "password-only authentication is authoritative"
        );
        fixture.password_only(&admin.client).await?;

        let job = checked(
            admin
                .client
                .rpc(
                    "create_job",
                    json!({
                        "p_payload": {
                            "title": "Fictional readiness API course",
                            "customer_name": "Fictional readiness API organisation",
                            "delivery_type": "online",
                            "status": "published",
                            "amount": 100,
                            "total_amount": 100,
                            "currency": "AUD",
                            "rate_unit": "fixed_total",
                            "terms": "Fictional unchanged compensation",
                            "requires_contract": false,
                            "sessions": [
                                {
                                    "starts_at": "2064-01-01T08:00:00Z",
                                    "ends_at": "2064-01-01T09:00:00Z",
                                },
                                {
                                    "starts_at": "2064-01-02T08:00:00Z",
                                    "ends_at": "2064-01-02T09:00:00Z",
                                },
                            ],
                        },
                    }),
                )
                .await?,
            "create_job",
        )?
        .as_str()
        .ok_or_else(|| QaError::new("create_job must return job UUID"))?
        .to_owned();
        {
            cleanup.lock().expect("cleanup mutex").job = Some(job.clone());
        }

        let row = checked(
            fixture
                .service
                .from("jobs")
                .select("course_run_id,terms_version")
                .eq("id", &job)
                .single()
                .execute()
                .await?,
            "read created job",
        )?;
        let run = row["course_run_id"]
            .as_str()
            .ok_or_else(|| QaError::new("job missing course_run_id"))?
            .to_owned();
        {
            cleanup.lock().expect("cleanup mutex").run = Some(run.clone());
        }
        let run_row = checked(
            fixture
                .service
                .from("course_runs")
                .select("template_id,organisation_id")
                .eq("id", &run)
                .single()
                .execute()
                .await?,
            "read course_run",
        )?;
        let template = run_row["template_id"]
            .as_str()
            .ok_or_else(|| QaError::new("course_run missing template_id"))?
            .to_owned();
        let organisation = run_row["organisation_id"]
            .as_str()
            .ok_or_else(|| QaError::new("course_run missing organisation_id"))?
            .to_owned();
        {
            let mut guard = cleanup.lock().expect("cleanup mutex");
            guard.template = Some(template);
            guard.organisation = Some(organisation.clone());
        }

        checked(
            admin
                .client
                .rpc(
                    "save_organisation_contact",
                    json!({
                        "p_id": Value::Null,
                        "p_organisation_id": organisation,
                        "p_payload": {
                            "name": "Fictional private contact",
                            "email": "private-readiness@example.invalid",
                            "notes": "Restricted fictional contact notes",
                        },
                    }),
                )
                .await?,
            "save_organisation_contact",
        )?;

        let mut version = row["terms_version"].clone();
        if fixture
            .sql("select to_regprocedure('public.job_offers()') is not null")
            .await?
            == "t"
        {
            let offers = checked(teacher.client.rpc_empty("job_offers").await?, "job_offers")?;
            let found = offers
                .as_array()
                .and_then(|arr| arr.iter().find(|item| item["id"].as_str() == Some(job.as_str())))
                .ok_or_else(|| QaError::new("missing job in job_offers"))?;
            version = found["terms_version"].clone();
        }

        let claim = checked(
            teacher
                .client
                .rpc(
                    "claim_job",
                    json!({
                        "p_job_id": job,
                        "p_idempotency_key": random_uuid(),
                        "p_terms_version": version,
                    }),
                )
                .await?,
            "claim_job",
        )?;
        assert_eq!(claim["status"], "confirmed");

        let snapshot = |who: &TestActor| {
            let client = who.client.clone();
            let run = run.clone();
            async move {
                let res = checked(
                    client
                        .rpc("course_readiness", json!({ "p_course_run_id": run }))
                        .await?,
                    "course_readiness",
                )?;
                res.as_array()
                    .and_then(|arr| arr.first().cloned())
                    .ok_or_else(|| QaError::new("course_readiness returned empty array"))
            }
        };

        for outsider in [&peer, &participant] {
            assert_eq!(
                outsider
                    .client
                    .rpc("course_readiness", json!({ "p_course_run_id": run }))
                    .await?
                    .error_code(),
                Some("42501")
            );
        }
        assert_eq!(snapshot(&teacher).await?["can_manage"], json!(false));

        let settings_args = json!({
            "p_course_run_id": run,
            "p_payload": cfg,
            "p_expected_version": 0,
            "p_request_id": random_uuid(),
        });
        checked(
            admin
                .client
                .rpc("save_readiness_settings", settings_args.clone())
                .await?,
            "save_readiness_settings 1",
        )?;
        checked(
            admin
                .client
                .rpc("save_readiness_settings", settings_args.clone())
                .await?,
            "save_readiness_settings idempotent retry",
        )?;
        assert_eq!(snapshot(&admin).await?["settings"]["version"], json!(1));
        checked(
            admin
                .client
                .rpc(
                    "confirm_course_sessions",
                    json!({
                        "p_course_run_id": run,
                        "p_expected_version": 1,
                        "p_request_id": random_uuid(),
                    }),
                )
                .await?,
            "confirm_course_sessions",
        )?;

        let mut state = snapshot(&teacher).await?;
        assert!(find_check(&state, "materials").is_none());
        assert_eq!(state["documents"], json!([]));
        assert_eq!(
            find_check(&state, "instructions").map(|c| &c["complete"]),
            Some(&json!(false))
        );
        assert_ne!(state["status"], "ready");

        let origin = resolve_origin(&fixture);
        let upload_material = |who: &TestActor, scope: &str, name: &str| {
            let who = who.clone();
            let scope = scope.to_owned();
            let name = name.to_owned();
            let job = job.clone();
            let origin = origin.clone();
            let cleanup = Arc::clone(&cleanup);
            async move {
                let boundary = format!("----qa-readiness-{}", random_uuid());
                let client_id = random_uuid();
                let mut fields: Vec<(&str, &str)> = vec![
                    ("scope", &scope),
                    ("kind", "material"),
                    ("client_id", &client_id),
                ];
                if scope == "job_after" {
                    fields.push(("job_id", &job));
                }
                let body = multipart_body(
                    &boundary,
                    &fields,
                    &[(
                        "file",
                        &name,
                        "text/plain",
                        b"Fictional teaching material.",
                    )],
                );
                let mut headers = test_actor_headers(&who, &origin)?;
                headers.insert(
                    CONTENT_TYPE,
                    HeaderValue::from_str(&format!("multipart/form-data; boundary={boundary}"))
                        .map_err(|e| QaError::new(format!("Invalid content-type: {e}")))?,
                );
                let (status, _, resp_bytes) = who
                    .client
                    .request_raw(Method::POST, "/functions/v1/files", headers, Some(body))
                    .await?;
                let parsed: Value = serde_json::from_slice(&resp_bytes)?;
                if let Some(doc_id) = parsed["document"]["id"].as_str() {
                    cleanup
                        .lock()
                        .expect("cleanup mutex")
                        .uploaded_documents
                        .push(doc_id.to_owned());
                }
                assert_eq!(status, 200, "{parsed}");
                assert_eq!(parsed["document"]["status"], "clean");
                Ok::<Value, QaError>(parsed["document"].clone())
            }
        };

        let document = upload_material(&admin, "job_after", "Fictional course material.txt").await?;
        let outline = upload_material(&teacher, "personal", "Fictional teaching outline.txt").await?;
        let outline_id = outline["id"]
            .as_str()
            .ok_or_else(|| QaError::new("outline document missing id"))?;
        let exact_version = checked(
            fixture
                .service
                .from("documents")
                .select("current_version_id")
                .eq("id", outline_id)
                .single()
                .execute()
                .await?,
            "read outline current_version_id",
        )?;
        checked(
            teacher
                .client
                .rpc(
                    "save_course_teaching_outline",
                    json!({
                        "p_run_id": run,
                        "p_version_id": exact_version["current_version_id"],
                        "p_expected_revision": 0,
                    }),
                )
                .await?,
            "save_course_teaching_outline",
        )?;
        checked(
            teacher
                .client
                .rpc(
                    "confirm_course_without_exam",
                    json!({
                        "p_run_id": run,
                        "p_expected_version": state["exam_decision"]["version"],
                    }),
                )
                .await?,
            "confirm_course_without_exam",
        )?;
        state = snapshot(&teacher).await?;

        assert!(
            state["documents"]
                .as_array()
                .is_some_and(|docs| docs.iter().any(|d| d["id"] == document["id"]))
        );
        let task = checked(
            admin
                .client
                .rpc(
                    "save_readiness_task",
                    json!({
                        "p_course_run_id": run,
                        "p_task_id": Value::Null,
                        "p_payload": {
                            "title": "Fictional confirm preparation",
                            "responsible_user_id": teacher.id,
                            "required": true,
                            "due_at": Value::Null,
                            "archived": false,
                        },
                        "p_expected_version": 0,
                        "p_request_id": random_uuid(),
                    }),
                )
                .await?,
            "save_readiness_task",
        )?;
        assert_eq!(
            peer.client
                .rpc(
                    "complete_readiness_task",
                    json!({
                        "p_task_id": task,
                        "p_completed": true,
                        "p_expected_version": 1,
                        "p_request_id": random_uuid(),
                    }),
                )
                .await?
                .error_code(),
            Some("42501")
        );
        checked(
            teacher
                .client
                .rpc(
                    "complete_readiness_task",
                    json!({
                        "p_task_id": task,
                        "p_completed": true,
                        "p_expected_version": 1,
                        "p_request_id": random_uuid(),
                    }),
                )
                .await?,
            "complete_readiness_task",
        )?;
        checked(
            teacher
                .client
                .rpc(
                    "acknowledge_course_instructions",
                    json!({
                        "p_course_run_id": run,
                        "p_instruction_version": state["settings"]["instruction_version"],
                        "p_request_id": random_uuid(),
                    }),
                )
                .await?,
            "acknowledge_course_instructions",
        )?;

        state = snapshot(&teacher).await?;
        let prepared_days = state["prepared_days"]
            .as_array()
            .ok_or_else(|| QaError::new("prepared_days must be array"))?;
        assert_eq!(prepared_days.len(), 2);
        assert!(prepared_days.iter().all(|day| day["prepared"] == json!(false)));
        for day in prepared_days {
            checked(
                teacher
                    .client
                    .rpc(
                        "mark_course_day_prepared",
                        json!({
                            "p_run_id": run,
                            "p_day": day["day"],
                            "p_schedule_key": day["schedule_key"],
                        }),
                    )
                    .await?,
                "Confirm assigned lecturer preparation for the exact teaching day",
            )?;
        }

        state = snapshot(&teacher).await?;
        assert_eq!(
            find_check(&state, "access").map(|c| &c["complete"]),
            Some(&json!(false))
        );
        checked(
            teacher
                .client
                .rpc(
                    "set_course_access_prepared",
                    json!({
                        "p_run_id": run,
                        "p_access_key": state["access_checks"][0]["access_key"],
                        "p_prepared": true,
                    }),
                )
                .await?,
            "set_course_access_prepared",
        )?;

        state = snapshot(&teacher).await?;
        assert_eq!(state["status"], "ready");
        assert_eq!(state["percentage"], json!(100));
        let state_json = serde_json::to_string(&state)?;
        assert!(!state_json.contains("private-readiness@example.invalid"));
        assert!(!state_json.contains("Restricted fictional contact notes"));

        let old = state["settings"]["version"].clone();
        checked(
            admin
                .client
                .rpc(
                    "save_readiness_settings",
                    json!({
                        "p_course_run_id": run,
                        "p_payload": {
                            "materials_required": true,
                            "customer_required": true,
                            "contact_required": true,
                            "agreement_required": false,
                            "instructions_required": true,
                            "instructions": "Fictional revised instruction",
                            "meeting_url": "https://meeting.example.invalid/readiness",
                            "preparation_deadline": Value::Null,
                        },
                        "p_expected_version": old,
                        "p_request_id": random_uuid(),
                    }),
                )
                .await?,
            "revise readiness instructions",
        )?;

        let revised = snapshot(&teacher).await?;
        assert_eq!(
            find_check(&revised, "instructions").map(|c| &c["complete"]),
            Some(&json!(true)),
            "Teaching-day preparation remains valid when only the written instructions change"
        );
        let teacher_row = revised["lecturers"]
            .as_array()
            .and_then(|arr| {
                arr.iter()
                    .find(|person| person["id"].as_str() == Some(teacher.id.as_str()))
            })
            .ok_or_else(|| QaError::new("missing teacher row in revised.lecturers"))?;
        assert_eq!(
            teacher_row["acknowledged"],
            json!(false),
            "The separate versioned instruction receipt becomes stale"
        );

        let stale_acknowledgement = teacher
            .client
            .rpc(
                "acknowledge_course_instructions",
                json!({
                    "p_course_run_id": run,
                    "p_instruction_version": state["settings"]["instruction_version"],
                    "p_request_id": random_uuid(),
                }),
            )
            .await?;
        assert_eq!(stale_acknowledgement.status, 409);
        assert_eq!(stale_acknowledgement.error_code(), Some("PT409"));

        let stale_settings = admin
            .client
            .rpc(
                "save_readiness_settings",
                json!({
                    "p_course_run_id": run,
                    "p_payload": cfg,
                    "p_expected_version": old,
                    "p_request_id": random_uuid(),
                }),
            )
            .await?;
        assert_eq!(stale_settings.status, 409);
        assert_eq!(stale_settings.error_code(), Some("PT409"));

        checked(
            admin
                .client
                .rpc(
                    "set_user_active",
                    json!({
                        "p_user_id": teacher.id,
                        "p_active": false,
                    }),
                )
                .await?,
            "suspend teacher",
        )?;
        assert_eq!(
            teacher
                .client
                .rpc("course_readiness", json!({ "p_course_run_id": run }))
                .await?
                .error_code(),
            Some("42501")
        );
        assert_eq!(
            find_check(&snapshot(&admin).await?, "instructions").map(|c| &c["applicable"]),
            Some(&json!(false))
        );

        println!(
            "PASS Actual Auth/password-only authentication/REST/Edge/file format validation/Storage course readiness: assignment-only privacy, scoped clean documents, assigned-day confirmations, versioned instructions and tasks, 100% only after committed requirements, stale denial and immediate suspension."
        );
        Ok(())
    })
    .await
    .expect("api_readiness failed");
}
