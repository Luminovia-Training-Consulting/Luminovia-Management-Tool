//! Ported from `scripts/academy-lms-packages-db-tests.mjs`.
//! Exercise signed package changes on both dedicated editions using isolated fixtures.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::academy::{
    AcademyExpected, AcademyKeyPair, AcademyLimits, AcademyTerms, PrepareAcademyOptions,
    format_utc_millis, now_ms, prepare_academy_installation, sign_academy_licence,
};
use crate::qa::contracts::ContractValidator;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

fn instant_offset(base_ms: i64, days: f64) -> Result<String, QaError> {
    let delta_ms = (days * 86_400_000.0).round() as i64;
    format_utc_millis(base_ms + delta_ms)
}

fn json_sql(value: &Value) -> Result<String, QaError> {
    Ok(q(&serde_json::to_string(value)?))
}

fn assert_err_code(res: Result<impl std::fmt::Debug, QaError>, code: &str) {
    let err = res.expect_err(&format!("expected error matching {code}"));
    assert!(err.matches(code), "expected {code}, got {err}");
}

async fn run_academy_lms_packages_edition(edition: &str) -> Result<(), QaError> {
    let edition_owned = edition.to_owned();
    with_default_test_database("academy_lms_packages", move |db: std::sync::Arc<TestDatabase>| async move {
        let edition = edition_owned.as_str();
        let installation = random_uuid();
        let manager = random_uuid();
        let learner = random_uuid();
        let outsider = random_uuid();
        let contact = random_uuid();
        let course_company_contact = random_uuid();
        let org = random_uuid();
        let other = random_uuid();
        let template = random_uuid();
        let course = random_uuid();
        let session = random_uuid();
        let link = random_uuid();

        let base_ms = now_ms();
        let terms = AcademyTerms {
            installation_id: installation.clone(),
            release_commit: "bb".repeat(20),
            edition: edition.to_owned(),
            issued_at: instant_offset(base_ms, -10.0)?,
            starts_at: instant_offset(base_ms, -9.0)?,
            expires_at: instant_offset(base_ms, 30.0)?,
            grace_until: instant_offset(base_ms, 40.0)?,
            modules: ["lms-standard".to_owned()],
            limits: AcademyLimits {
                seat_count: 30,
                storage_bytes: 5_000_000,
                api_requests_per_minute: 60,
            },
        };
        let keys = AcademyKeyPair::generate()?;

        let apply = |issued_at: String, starts_at: String, modules: Option<&str>| {
            let db = db.clone();
            let mut current = terms.clone();
            current.issued_at = issued_at;
            current.starts_at = starts_at;
            if let Some(m) = modules {
                current.modules = [m.to_owned()];
            }
            let keys = keys.clone();
            async move {
                let envelope = sign_academy_licence(&current, &keys.signing_key)?;
                let expected = AcademyExpected::from(&current);
                prepare_academy_installation(
                    &db,
                    &PrepareAcademyOptions {
                        envelope,
                        public_key: keys.verifying_key,
                        expected,
                        now_ms: Some(base_ms),
                        first_administrator: None,
                        release_pdf_brand: None,
                    },
                )
                .await
            }
        };

        apply(terms.issued_at.clone(), terms.starts_at.clone(), None).await?;
        db.sql(&format!(
            "select private.configure_academy_course_access({},{},true);",
            q(&installation),
            q(&terms.release_commit),
        ))
        .await?;

        let user_values = [&manager, &learner, &outsider, &contact, &course_company_contact]
            .iter()
            .map(|id| format!("({},{},now())", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at) values
      {user_values};
      insert into public.user_roles(user_id,role) values
        ({mgr},'admin'),({lrn},'participant'),({out},'participant'),({cnt},'client'),({ccc},'client');
      insert into public.organisations(id,name) values ({org},'Example training'),({oth},'Other fictional company');
      insert into public.client_organisation_memberships(user_id, organisation_id) values ({cnt},{oth}),({ccc},{org});
      insert into public.course_templates(id,title,owner_organisation_id) values ({tpl},'Fictional practical course',{org});
      insert into public.course_runs(id,template_id,organisation_id,published) values ({crs},{tpl},{org},true);
      insert into public.course_sessions(id,course_run_id,starts_at,ends_at)
        values ({ses},{crs},now()-interval '2 days',now()-interval '47 hours');
      insert into private.company_participant_link_requests
        (id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at)
        select {lnk},{org},{mgr},{req},luminovia_user_id,id,'accepted',now()+interval '2 days'
        from public.profiles where id={lrn};
      insert into private.company_participant_memberships
        (organisation_id,user_id,status,link_request_id,invited_by,joined_at)
        values ({org},{lrn},'active',{lnk},{mgr},now());",
            mgr = q(&manager),
            lrn = q(&learner),
            out = q(&outsider),
            cnt = q(&contact),
            ccc = q(&course_company_contact),
            org = q(&org),
            oth = q(&other),
            tpl = q(&template),
            crs = q(&course),
            ses = q(&session),
            lnk = q(&link),
            req = q(&random_uuid()),
        ))
        .await?;

        let academy_validator = ContractValidator::academy();
        let capabilities_validator = if edition == "customer-self-hosted" {
            None
        } else {
            let mut doc = academy_validator.document().clone();
            let edition_schema = &mut doc["paths"]["/rest/v1/rpc/installation_capabilities"]["get"]
                ["responses"]["200"]["content"]["application/json"]["schema"]["properties"]
                ["edition"];
            if edition_schema["const"] == "customer-self-hosted" {
                edition_schema["const"] = json!(edition);
            }
            Some(ContractValidator::from_value(doc))
        };

        let capabilities = || {
            let db = db.clone();
            let validator = capabilities_validator.as_ref().unwrap_or(academy_validator);
            async move {
                let raw = db
                    .sql("begin;set local role anon;select public.installation_capabilities();commit;")
                    .await?;
                let val: Value = serde_json::from_str(&raw)?;
                validator.validate_path_response(
                    "/rest/v1/rpc/installation_capabilities",
                    "get",
                    200,
                    &val,
                )?;
                Ok::<Value, QaError>(val)
            }
        };

        let invoke = |who: &str, operation: &str, args: &str, request: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let stmt = format!(
                "set local request.path={};set local request.method={};\n       select public.require_portal_access();select public.{operation}({args});",
                q(&format!("/rpc/{operation}")),
                q(request),
            );
            async move { db.actor(&who, &stmt).await }
        };

        let workspace = |who: &str, course_id: &str| {
            let fut = invoke(who, "course_workspace", &q(course_id), "GET");
            async move {
                let raw = fut.await?;
                let val: Value = serde_json::from_str(&raw)?;
                academy_validator.validate_rpc_response("course_workspace", 200, &val)?;
                Ok::<Value, QaError>(val)
            }
        };

        let browser_workspace = |who: &str| {
            let args = format!("{},'browser'", q(&course));
            let fut = invoke(who, "course_workspace", &args, "POST");
            async move {
                let raw = fut.await?;
                let val: Value = serde_json::from_str(&raw)?;
                academy_validator.validate_rpc_response("course_workspace", 200, &val)?;
                Ok::<Value, QaError>(val)
            }
        };

        let catalogue = |who: &str| {
            let fut = invoke(who, "my_course_workspaces", "", "POST");
            async move {
                let raw = fut.await?;
                let val: Value = serde_json::from_str(&raw)?;
                academy_validator.validate_rpc_response("my_course_workspaces", 200, &val)?;
                Ok::<Value, QaError>(val)
            }
        };

        let expect_course_in_catalogue = |who: &str, premium: bool| {
            let course = course.clone();
            let fut = catalogue(who);
            async move {
                let entries = fut.await?;
                let arr = entries
                    .as_array()
                    .ok_or_else(|| QaError::new("expected array from my_course_workspaces"))?;
                let projected: Vec<Value> = arr
                    .iter()
                    .map(|e| json!({ "id": e["id"], "lms_enabled": e["lms_enabled"] }))
                    .collect();
                assert_eq!(projected, vec![json!({ "id": course, "lms_enabled": premium })]);
                Ok::<(), QaError>(())
            }
        };

        let catalogue_page = |who: &str, method: &str| {
            let fut = invoke(who, "my_course_workspaces", "null,null,null", method);
            async move {
                let raw = fut.await?;
                Ok::<Value, QaError>(serde_json::from_str(&raw)?)
            }
        };

        let set_exam = |expected: i64| {
            let args = format!("{},true,{expected}", q(&course));
            let fut = invoke(&manager, "set_course_exam_required", &args, "POST");
            async move {
                let raw = fut.await?;
                Ok::<Value, QaError>(serde_json::from_str(&raw)?)
            }
        };

        let action = |who: &str, name: &str, payload: Value, expected: i64| {
            let db = db.clone();
            let who = who.to_owned();
            let name = name.to_owned();
            let course = course.clone();
            async move {
                let payload_q = json_sql(&payload)?;
                let args = format!("{},{},{payload_q},{expected}", q(&course), q(&name));
                let stmt = format!(
                    "set local request.path={};set local request.method='POST';\n       select public.require_portal_access();select public.academy_learning_action({args});",
                    q("/rpc/academy_learning_action"),
                );
                let raw = db.actor(&who, &stmt).await?;
                Ok::<Value, QaError>(serde_json::from_str(&raw)?)
            }
        };

        let quiz = json!({
            "questions": [
                { "prompt": "Fictional quiz", "options": ["First", "Second"], "correct": 0 },
            ],
            "published": true,
            "pass_percent": 80,
            "max_attempts": 2,
        });

        assert_eq!(capabilities().await?["academy_standard_only"], json!(true));
        assert_eq!(workspace(&manager, &course).await?["lms_enabled"], json!(false));
        invoke(
            &manager,
            "manage_course_enrolment",
            &format!("{},{},'enrolled'", q(&course), q(&learner)),
            "POST",
        )
        .await?;

        let standard = workspace(&learner, &course).await?;
        assert_eq!(standard["access"]["learner"], json!(true));
        assert_eq!(standard["lms_enabled"], json!(false));
        assert_eq!(standard["sessions"][0]["id"], json!(session));
        assert_eq!(standard["learner_status"], json!("enrolled"));
        assert_eq!(browser_workspace(&learner).await?, standard);

        for who in [&manager, &course_company_contact, &learner] {
            expect_course_in_catalogue(who, false).await?;
        }
        assert_eq!(catalogue(&outsider).await?, json!([]));
        assert_eq!(catalogue(&contact).await?, json!([]));

        for who in [&manager, &course_company_contact, &learner] {
            let page = catalogue_page(who, "POST").await?;
            let ids: Vec<&Value> = page["items"]
                .as_array()
                .ok_or_else(|| QaError::new("expected items array"))?
                .iter()
                .map(|item| &item["id"])
                .collect();
            assert_eq!(ids, vec![&json!(course)]);
            assert_eq!(page["items"][0]["lms_enabled"], json!(false));
            assert_eq!(page["next_cursor"], Value::Null);
        }
        assert_eq!(catalogue_page(&outsider, "POST").await?["items"], json!([]));
        assert_eq!(catalogue_page(&contact, "POST").await?["items"], json!([]));

        let document = random_uuid();
        let version = random_uuid();
        let target = random_uuid();
        let sha = "d".repeat(64);
        db.sql(&format!(
            "insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)
       values ({doc},{mgr},{mgr},'personal','material','Example.pdf','application/pdf',10,'clean',{cid1});
      insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256,scanner_version)
       values ({ver},{doc},{mgr},{cid2},1,'fixtures/example.pdf','Example.pdf','application/pdf',10,'clean',{sha},'fictional scanner');
      update public.documents set current_version_id={ver} where id={doc};
      insert into private.academy_course_material_intake(version_id,run_id,release_commit,expected_sha256)
       values ({ver},{crs},{rel},{sha});
      insert into public.course_runs(id,template_id,organisation_id) values ({tgt},{tpl},{org});",
            doc = q(&document),
            mgr = q(&manager),
            cid1 = q(&random_uuid()),
            ver = q(&version),
            cid2 = q(&random_uuid()),
            sha = q(&sha),
            crs = q(&course),
            rel = q(&terms.release_commit),
            tgt = q(&target),
            tpl = q(&template),
            org = q(&org),
        ))
        .await?;

        let material_raw = invoke(
            &manager,
            "academy_course_material_action",
            &format!("{},'resource_share',{},'participants','material'", q(&course), q(&version)),
            "POST",
        )
        .await?;
        let material: Value = serde_json::from_str(&material_raw)?;
        let resource = material["id"]
            .as_str()
            .ok_or_else(|| QaError::new("material missing id"))?
            .to_owned();
        assert_eq!(
            workspace(&learner, &course).await?["resources"][0]["version_id"],
            json!(version)
        );
        let access_doc = db
            .actor_json(
                &learner,
                &format!("select public.course_document_access('resource',{})", q(&resource)),
            )
            .await?;
        assert_eq!(access_doc["id"], json!(version));
        assert_err_code(
            db.actor(
                &outsider,
                &format!("select public.course_document_access('resource',{})", q(&resource)),
            )
            .await,
            "42501",
        );

        let title = "Example Standard material";
        let meta_json = json_sql(&json!({
            "title": title,
            "description": "",
            "subject": "",
            "licence": "",
            "language": "",
            "tags": [],
        }))?;
        assert_eq!(
            invoke(
                &manager,
                "set_course_material_metadata",
                &format!("{},0,{meta_json}", q(&resource)),
                "POST",
            )
            .await?,
            "1"
        );
        let copied = invoke(
            &manager,
            "reuse_course_material",
            &format!("{},{},true", q(&resource), q(&target)),
            "POST",
        )
        .await?;
        assert_eq!(
            workspace(&manager, &target).await?["resources"][0]["id"],
            json!(copied)
        );

        assert_err_code(workspace(&outsider, &course).await, "42501");
        assert_err_code(workspace(&contact, &course).await, "42501");
        assert_err_code(set_exam(0).await, "42501");
        assert_err_code(
            db.actor(
                &manager,
                &format!("select public.set_course_exam_required({},true,0)", q(&course)),
            )
            .await,
            "42501",
        );
        assert_err_code(action(&manager, "quiz_config", quiz.clone(), 0).await, "42501");
        assert_err_code(action(&learner, "completion_issue", json!({}), 0).await, "42501");
        assert_err_code(
            invoke(&manager, "course_gradebook", &q(&course), "GET").await,
            "42501",
        );
        assert_err_code(
            db.actor(
                &manager,
                &format!("select public.course_gradebook({})", q(&course)),
            )
            .await,
            "42501",
        );

        apply(
            instant_offset(base_ms, -8.0)?,
            instant_offset(base_ms, -7.0)?,
            Some("lms"),
        )
        .await?;
        assert!(capabilities().await?.get("academy_standard_only").is_none());
        assert_eq!(workspace(&learner, &course).await?["lms_enabled"], json!(true));
        expect_course_in_catalogue(&learner, true).await?;

        let premium_manager = workspace(&manager, &course).await?;
        assert_eq!(
            premium_manager["roster"][0]["sessions"]
                .as_array()
                .ok_or_else(|| QaError::new("expected roster[0].sessions array"))?
                .len(),
            1
        );
        let mut expected_browser = premium_manager.clone();
        expected_browser["attendance_history"] = json!([]);
        if let Some(roster) = expected_browser["roster"].as_array_mut() {
            for person in roster {
                person["sessions"] = json!([]);
            }
        }
        assert_eq!(browser_workspace(&manager).await?, expected_browser);

        assert_eq!(set_exam(0).await?, json!({ "required": true, "version": 1 }));
        action(&manager, "quiz_config", quiz, 0).await?;
        let attempt = action(
            &learner,
            "quiz_attempt",
            json!({ "answers": [0], "request_id": random_uuid() }),
            1,
        )
        .await?;
        assert_eq!(attempt["score"], json!(100));
        assert_eq!(attempt["passed"], json!(true));

        db.sql(&format!(
            "update public.course_enrolments set status='completed' where course_run_id={crs} and user_id={lrn};
      insert into private.course_attendance(session_id,user_id,state,minutes)
       values ({ses},{lrn},'attended',60);",
            crs = q(&course),
            lrn = q(&learner),
            ses = q(&session),
        ))
        .await?;
        let completion = action(&learner, "completion_issue", json!({}), 0).await?;
        let completion_id = completion["id"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| QaError::new("expected completion.id"))?;

        apply(
            instant_offset(base_ms, -6.0)?,
            instant_offset(base_ms, -5.0)?,
            None,
        )
        .await?;
        assert_eq!(
            workspace(&learner, &course).await?["learner_status"],
            json!("completed")
        );
        assert_err_code(set_exam(1).await, "42501");
        assert_err_code(action(&learner, "completion_issue", json!({}), 0).await, "42501");
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.course_completion_records where id={} and revoked_at is null",
                q(completion_id)
            ))
            .await?,
            "1"
        );
        let attempt_id = attempt["id"]
            .as_str()
            .ok_or_else(|| QaError::new("expected attempt.id"))?;
        assert_eq!(
            db.sql(&format!(
                "select score from private.course_quiz_attempts where id={}",
                q(attempt_id)
            ))
            .await?,
            "100"
        );

        // Exercise verified renewal through the same ingestion path and leave the
        // exact release and approved roles unchanged.
        apply(
            instant_offset(base_ms, -4.0)?,
            instant_offset(base_ms, -3.0)?,
            Some("lms"),
        )
        .await?;
        assert_eq!(
            action(&learner, "completion_issue", json!({}), 0).await?,
            completion
        );
        assert_eq!(workspace(&learner, &course).await?["lms_enabled"], json!(true));

        let grace_terms = AcademyTerms {
            issued_at: instant_offset(base_ms, -2.0)?,
            starts_at: instant_offset(base_ms, -2.0)?,
            expires_at: instant_offset(base_ms, -1.0)?,
            grace_until: instant_offset(base_ms, 1.0)?,
            ..terms.clone()
        };
        let grace_json = json_sql(&serde_json::to_value(&grace_terms)?)?;
        db.sql(&format!(
            "select private.apply_verified_installation_licence({grace_json});"
        ))
        .await?;
        assert_eq!(capabilities().await?["licence_status"], json!("grace"));
        assert_eq!(
            catalogue_page(&learner, "GET").await?["items"][0]["id"],
            json!(course)
        );
        expect_course_in_catalogue(&learner, false).await?;
        assert_eq!(
            workspace(&learner, &course).await?["learner_status"],
            json!("completed")
        );
        assert_eq!(
            browser_workspace(&learner).await?,
            workspace(&learner, &course).await?
        );
        assert_err_code(
            invoke(
                &manager,
                "manage_course_enrolment",
                &format!("{},{},'removed'", q(&course), q(&learner)),
                "POST",
            )
            .await,
            "42501",
        );

        let expired_terms = AcademyTerms {
            issued_at: instant_offset(base_ms, -1.8)?,
            starts_at: instant_offset(base_ms, -1.7)?,
            expires_at: instant_offset(base_ms, -1.6)?,
            grace_until: instant_offset(base_ms, -1.5)?,
            ..terms.clone()
        };
        let expired_json = json_sql(&serde_json::to_value(&expired_terms)?)?;
        db.sql(&format!(
            "select private.apply_verified_installation_licence({expired_json});"
        ))
        .await?;
        assert_eq!(capabilities().await?["licence_status"], json!("expired"));
        assert_err_code(workspace(&learner, &course).await, "42501");
        assert_err_code(browser_workspace(&learner).await, "42501");
        assert_err_code(catalogue(&learner).await, "42501");
        assert_err_code(catalogue_page(&learner, "POST").await, "42501");

        println!(
            "PASS {edition} signed LMS packages, assessed attempts, retained evidence, reactivation, grace and expiry"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn db_academy_lms_packages() {
    if !qa::require_portal_test_mode("db_academy_lms_packages") {
        return;
    }

    for edition in ["customer-self-hosted", "customer-managed"] {
        run_academy_lms_packages_edition(edition)
            .await
            .expect("db_academy_lms_packages failed");
    }
}
