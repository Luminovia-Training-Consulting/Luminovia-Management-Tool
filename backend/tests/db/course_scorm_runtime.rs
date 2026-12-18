//! Ported from `scripts/course-scorm-runtime-db-tests.mjs`.
//! Verify the exact active SCORM lesson scope and state writes in Internal and both Academy editions.

use luminovia_backend::hex::is_lower_hex;
use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::academy::{
    AcademyCourseAccessOptions, AcademyExpected, AcademyKeyPair, AcademyLimits, AcademyTerms,
    PrepareAcademyOptions, configure_academy_course_access, format_utc_millis, now_ms,
    prepare_academy_installation, sign_academy_licence,
};
use crate::qa::db::{q, with_default_test_database};
use crate::qa::util::random_uuid;

fn assert_err_matches(res: Result<impl std::fmt::Debug, QaError>, code: &str) {
    let err = res.expect_err(&format!("expected error matching {code}"));
    assert!(err.matches(code), "expected {code}, got: {err}");
}

fn gate(path: &str, method: &str) -> String {
    format!(
        "set local request.path={};\n       set local request.method={};\n       set local request.headers='{{\"accept-profile\":\"public\",\"content-profile\":\"public\"}}';\n       select public.require_portal_access();",
        q(&format!("/rpc/{path}")),
        q(method),
    )
}

fn with_field(base: &Value, key: &str, val: Value) -> Value {
    let mut obj = base.as_object().expect("JSON object").clone();
    obj.insert(key.to_owned(), val);
    Value::Object(obj)
}

async fn run_scorm_runtime_edition(edition: &str) -> Result<(), QaError> {
    let edition_owned = edition.to_owned();
    with_default_test_database("course_scorm_runtime", move |db| async move {
        let edition = edition_owned.as_str();
        let installation = random_uuid();
        let admin = random_uuid();
        let absent_teacher = random_uuid();
        let learner = random_uuid();
        let company = random_uuid();
        let template = random_uuid();
        let run = random_uuid();
        let link_request = random_uuid();

        let now = now_ms();
        let date = |offset: i64| format_utc_millis(now + offset * 86_400_000);

        if edition != "internal" {
            let terms = AcademyTerms {
                installation_id: installation.clone(),
                edition: edition.to_owned(),
                release_commit: "bb".repeat(20),
                issued_at: date(-3)?,
                starts_at: date(-2)?,
                expires_at: date(2)?,
                grace_until: date(5)?,
                modules: ["lms".to_owned()],
                limits: AcademyLimits {
                    seat_count: 10,
                    storage_bytes: 10_000_000,
                    api_requests_per_minute: 60,
                },
            };
            let keypair = AcademyKeyPair::generate()?;
            let envelope = sign_academy_licence(&terms, &keypair.signing_key)?;
            let expected = AcademyExpected::from(&terms);
            prepare_academy_installation(
                &db,
                &PrepareAcademyOptions {
                    envelope: envelope.clone(),
                    public_key: keypair.verifying_key,
                    expected: expected.clone(),
                    now_ms: Some(now),
                    first_administrator: None,
                    release_pdf_brand: None,
                },
            )
            .await?;
            configure_academy_course_access(
                &db,
                &AcademyCourseAccessOptions {
                    envelope,
                    public_key: keypair.verifying_key,
                    expected,
                    now_ms: Some(now),
                    enabled: true,
                    release_pdf_brand: None,
                },
            )
            .await?;
        }

        db.sql(&format!(
            "
            insert into auth.users(id,email,email_confirmed_at) values
              ({admin},'manager@example.invalid',now()), ({absent_teacher},'lecturer@example.invalid',now()),
              ({learner},'participant@example.invalid',now());
            insert into public.user_roles(user_id,role) values
              ({admin},'admin'), ({absent_teacher},'lecturer'), ({learner},'participant');
            insert into public.organisations(id,name) values ({company},'Fictional Academy');
            insert into public.course_templates(id,title) values ({template},'Fictional Academy course');
            insert into public.course_runs(id,template_id,organisation_id,published)
              values ({run},{template},{company},true);
            insert into public.course_sessions(course_run_id,starts_at,ends_at)
              values ({run},now()-interval '2 hours',now()-interval '1 hour');
            insert into private.company_participant_link_requests
              (id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at)
              select {link_request},{company},{admin},{req_id},luminovia_user_id,id,'accepted',now()+interval '1 day'
              from public.profiles where id={learner};
            insert into private.company_participant_memberships(organisation_id,user_id,status,link_request_id,invited_by,joined_at)
              values ({company},{learner},'active',{link_request},{admin},now());
            insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)
              values ({run},{learner},'enrolled',{admin});
            ",
            admin = q(&admin),
            absent_teacher = q(&absent_teacher),
            learner = q(&learner),
            company = q(&company),
            template = q(&template),
            run = q(&run),
            link_request = q(&link_request),
            req_id = q(&random_uuid()),
        ))
        .await?;

        if edition == "internal" {
            db.actor(
                &admin,
                &format!(
                    "select public.set_company_premium({},true,0,{})",
                    q(&company),
                    q(&random_uuid()),
                ),
            )
            .await?;
        }

        let digest = "ab".repeat(32);
        let reserved = db
            .actor_json(
                &admin,
                &format!(
                    "{}select public.reserve_course_scorm_package({},'fixture-active.zip',420,{},{})",
                    gate("reserve_course_scorm_package", "POST"),
                    q(&run),
                    q(&random_uuid()),
                    q(&digest),
                ),
            )
            .await?;
        let version = reserved["version_id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing version_id"))?
            .to_owned();

        let scanner_version = if edition == "internal" {
            "Luminovia file format validation v1"
        } else {
            "Academy file validation v1 (no malware scan)"
        };
        db.sql(&format!(
            "
            update public.document_versions set status='clean', sha256={}, scanner_version={}
              where id={};
            update public.documents set status='clean', current_version_id={}
              where id=(select document_id from public.document_versions where id={});
            ",
            q(&digest),
            q(scanner_version),
            q(&version),
            q(&version),
            q(&version),
        ))
        .await?;

        let command = |who: &str, action: &str, payload: &Value| {
            let db = db.clone();
            let who = who.to_owned();
            let run = run.clone();
            let version = version.clone();
            let action = action.to_owned();
            let payload_str = payload.to_string();
            async move {
                db.actor(
                    &who,
                    &format!(
                        "{}select public.course_scorm_action({},{},{},{})",
                        gate("course_scorm_action", "POST"),
                        q(&run),
                        q(&version),
                        q(&action),
                        q(&payload_str),
                    ),
                )
                .await
            }
        };
        let read = |who: &str, item: &str, selected_run: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let version = version.clone();
            let item = item.to_owned();
            let selected_run = selected_run.to_owned();
            async move {
                db.actor_json(
                    &who,
                    &format!(
                        "{}select public.read_course_scorm_runtime({},{},{})",
                        gate("read_course_scorm_runtime", "GET"),
                        q(&selected_run),
                        q(&version),
                        q(&item),
                    ),
                )
                .await
            }
        };
        let save = |who: &str, session: &str, revision: i64, values: &Value| {
            let db = db.clone();
            let who = who.to_owned();
            let run = run.clone();
            let version = version.clone();
            let session = session.to_owned();
            let values_str = values.to_string();
            async move {
                let raw = db
                    .actor(
                        &who,
                        &format!(
                            "{}select public.save_course_scorm_runtime({},{},'first',{},{revision},{})",
                            gate("save_course_scorm_runtime", "POST"),
                            q(&run),
                            q(&version),
                            q(&session),
                            q(&values_str),
                        ),
                    )
                    .await?;
                raw.trim()
                    .parse::<i64>()
                    .map_err(|err| QaError::new(format!("parse save revision '{raw}': {err}")))
            }
        };

        assert_err_matches(read(&learner, "first", &run).await, "42501");

        command(
            &admin,
            "publish",
            &json!({
                "playback": "runtime",
                "sha256": digest,
                "title": "Fixture active",
                "lessons": [
                    { "id": "first", "title": "First lesson" },
                    { "id": "second", "title": "Second lesson" },
                ],
            }),
        )
        .await?;

        let cmi = json!({
            "cmi.core.lesson_location": "Page 2",
            "cmi.core.lesson_status": "incomplete",
            "cmi.suspend_data": "fictional resumable answers",
            "cmi.core.exit": "suspend",
            "cmi.core.score.raw": "",
            "cmi.core.score.min": "0",
            "cmi.core.score.max": "100",
            "cmi.core.session_time": "0000:08:05.30",
        });
        let session = random_uuid();
        let baseline = read(&learner, "first", &run).await?;
        assert_eq!(baseline["revision"], 0);
        let baseline_student_id = baseline["student_id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing baseline.student_id"))?;
        assert!(
            is_lower_hex(baseline_student_id, 64),
            "expected 64-char hex student_id, got {baseline_student_id}"
        );
        assert_eq!(baseline["can_write"], true);
        assert_eq!(
            read(&admin, "first", &run).await?,
            json!({
                "cmi": {},
                "can_write": false,
                "revision": 0,
                "student_id": "preview",
                "total_elapsed_cs": 0,
            })
        );

        assert_err_matches(read(&absent_teacher, "first", &run).await, "42501");
        assert_err_matches(read(&learner, "foreign", &run).await, "42501");
        assert_err_matches(read(&learner, "first", &random_uuid()).await, "42501");
        assert_err_matches(save(&admin, &session, 0, &cmi).await, "42501");
        assert_err_matches(
            command(&learner, "complete", &json!({ "item_id": "first" })).await,
            "22023",
        );
        assert_err_matches(
            save(
                &learner,
                &session,
                0,
                &with_field(&cmi, "extraneous", json!("unsupported")),
            )
            .await,
            "22023",
        );

        assert_eq!(save(&learner, &session, 0, &cmi).await?, 1);
        let stored = read(&learner, "first", &run).await?;
        assert_eq!(stored["cmi"]["cmi.core.lesson_location"], "Page 2");
        assert_eq!(stored["total_elapsed_cs"], 48530);
        assert_eq!(stored["student_id"], baseline["student_id"]);
        assert_eq!(read(&learner, "second", &run).await?["revision"], 0);
        assert_err_matches(save(&learner, &session, 0, &cmi).await, "PT409");
        assert_eq!(
            save(
                &learner,
                &session,
                1,
                &with_field(&cmi, "cmi.core.lesson_status", json!("completed")),
            )
            .await?,
            2
        );
        assert_eq!(read(&learner, "first", &run).await?["total_elapsed_cs"], 48530);

        let projection = db
            .actor_json(
                &learner,
                &format!(
                    "{}select public.course_scorm_packages({})",
                    gate("course_scorm_packages", "GET"),
                    q(&run),
                ),
            )
            .await?;
        assert_eq!(projection["packages"][0]["completed"], json!(["first"]));
        assert_eq!(projection["packages"][0]["playback"], "runtime");

        let export_completion = |who: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let run = run.clone();
            async move {
                db.actor_json(
                    &who,
                    &format!(
                        "{}select public.course_xapi_statements({}, now()-interval '1 hour', now()+interval '1 hour')",
                        gate("course_xapi_statements", "GET"),
                        q(&run),
                    ),
                )
                .await
            }
        };

        assert_err_matches(export_completion(&learner).await, "42501");
        let completion: Vec<Value> = export_completion(&admin).await?["statements"]
            .as_array()
            .expect("statements array")
            .iter()
            .filter(|entry| {
                entry["object"]["id"]
                    .as_str()
                    .is_some_and(|id| id.contains("/scorm/"))
            })
            .cloned()
            .collect();
        assert_eq!(completion.len(), 1);
        assert_eq!(
            completion[0]["verb"]["id"],
            "http://adlnet.gov/expapi/verbs/completed"
        );
        assert_eq!(completion[0]["result"], json!({ "completion": true }));
        let completion_json = serde_json::to_string(&completion)?;
        assert!(!completion_json.contains(&learner));
        assert!(!completion_json.contains(&version));
        let re_exported = export_completion(&admin).await?;
        let found = re_exported["statements"]
            .as_array()
            .expect("statements array")
            .iter()
            .find(|entry| entry["id"] == completion[0]["id"])
            .cloned();
        assert_eq!(found, Some(completion[0].clone()));

        if edition != "internal" {
            db.sql(&format!(
                "update private.installation_verified_licence set expires_at=now()-interval '1 second'\n        where installation_id={}",
                q(&installation),
            ))
            .await?;
            assert_eq!(read(&learner, "first", &run).await?["can_write"], false);
            assert_err_matches(save(&learner, &session, 2, &cmi).await, "42501");
            db.sql(&format!(
                "update private.installation_verified_licence set grace_until=now()-interval '1 second'\n        where installation_id={}",
                q(&installation),
            ))
            .await?;
        } else {
            let toggle = |enabled: bool, expected: i64| {
                let db = db.clone();
                let admin = admin.clone();
                let company = company.clone();
                async move {
                    db.actor(
                        &admin,
                        &format!(
                            "select public.set_company_premium({},{enabled},{expected},{})",
                            q(&company),
                            q(&random_uuid()),
                        ),
                    )
                    .await
                }
            };
            let catalogue = |who: &str| {
                let db = db.clone();
                let who = who.to_owned();
                let run = run.clone();
                async move {
                    db.actor_json(
                        &who,
                        &format!(
                            "{}select public.course_scorm_packages({})",
                            gate("course_scorm_packages", "GET"),
                            q(&run),
                        ),
                    )
                    .await
                }
            };
            let download = |who: &str, target: &str| {
                let db = db.clone();
                let who = who.to_owned();
                let run = run.clone();
                let target = target.to_owned();
                async move {
                    db.actor_json(
                        &who,
                        &format!(
                            "{}select public.course_scorm_download({},{})",
                            gate("course_scorm_download", "GET"),
                            q(&run),
                            q(&target),
                        ),
                    )
                    .await
                }
            };

            toggle(false, 1).await?;
            assert_err_matches(read(&learner, "first", &run).await, "42501");
            assert_err_matches(save(&learner, &session, 2, &cmi).await, "42501");
            assert_err_matches(export_completion(&admin).await, "42501");
            assert_err_matches(download(&learner, &version).await, "42501");
            assert_err_matches(command(&admin, "withdraw", &json!({})).await, "42501");
            assert_eq!(catalogue(&learner).await?["packages"], json!([]));

            let static_reserved = db
                .actor_json(
                    &admin,
                    &format!(
                        "{}select public.reserve_course_scorm_package({},'fixture-static.zip',418,{},{})",
                        gate("reserve_course_scorm_package", "POST"),
                        q(&run),
                        q(&random_uuid()),
                        q(&digest),
                    ),
                )
                .await?;
            let static_version = static_reserved["version_id"]
                .as_str()
                .ok_or_else(|| QaError::new("missing static version_id"))?
                .to_owned();

            db.sql(&format!(
                "
                update public.document_versions set status='clean', sha256={}, scanner_version='Luminovia file format validation v1'
                  where id={};
                update public.documents set status='clean', current_version_id={}
                  where id=(select document_id from public.document_versions where id={});
                ",
                q(&digest),
                q(&static_version),
                q(&static_version),
                q(&static_version),
            ))
            .await?;

            let static_command = |who: &str, action: &str, payload: &Value| {
                let db = db.clone();
                let who = who.to_owned();
                let run = run.clone();
                let static_version = static_version.clone();
                let action = action.to_owned();
                let payload_str = payload.to_string();
                async move {
                    db.actor(
                        &who,
                        &format!(
                            "{}select public.course_scorm_action({},{},{},{})",
                            gate("course_scorm_action", "POST"),
                            q(&run),
                            q(&static_version),
                            q(&action),
                            q(&payload_str),
                        ),
                    )
                    .await
                }
            };

            let publication = json!({
                "sha256": digest,
                "title": "Fixture static",
                "lessons": [{ "id": "reading", "title": "Fictional reading" }],
            });
            assert_err_matches(
                static_command(
                    &admin,
                    "publish",
                    &with_field(&publication, "playback", json!("runtime")),
                )
                .await,
                "42501",
            );
            assert_err_matches(
                static_command(&absent_teacher, "publish", &publication).await,
                "42501",
            );
            static_command(&admin, "publish", &publication).await?;
            assert_err_matches(download(&absent_teacher, &static_version).await, "42501");
            assert_eq!(
                download(&learner, &static_version).await?["version_id"],
                static_version
            );
            static_command(&learner, "complete", &json!({ "item_id": "reading" })).await?;
            static_command(&learner, "complete", &json!({ "item_id": "reading" })).await?;

            let cat_items: Vec<Value> = catalogue(&learner).await?["packages"]
                .as_array()
                .expect("packages array")
                .iter()
                .map(|p| json!({ "id": p["id"], "completed": p["completed"] }))
                .collect();
            assert_eq!(
                cat_items,
                vec![json!({ "id": static_version, "completed": ["reading"] })]
            );

            toggle(true, 2).await?;
            assert_eq!(read(&learner, "first", &run).await?["revision"], 2);
            let restored_completion: Vec<Value> = export_completion(&admin).await?["statements"]
                .as_array()
                .expect("statements array")
                .iter()
                .filter(|entry| {
                    entry["object"]["id"]
                        .as_str()
                        .is_some_and(|id| id.contains("/scorm/"))
                })
                .cloned()
                .collect();
            assert_eq!(restored_completion, completion);
            command(&admin, "withdraw", &json!({})).await?;
            println!(
                "PASS internal Standard SCORM static reservation, publication, exact playback and ungraded progress with Premium off."
            );
        }

        assert_err_matches(read(&learner, "first", &run).await, "42501");
        println!("PASS {edition} SCORM active state, revision, scope and progress.");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn db_course_scorm_runtime_internal() {
    if !qa::require_portal_test_mode("db_course_scorm_runtime_internal") {
        return;
    }
    run_scorm_runtime_edition("internal")
        .await
        .expect("db_course_scorm_runtime_internal failed");
}

#[tokio::test]
async fn db_course_scorm_runtime_customer_self_hosted() {
    if !qa::require_portal_test_mode("db_course_scorm_runtime_customer_self_hosted") {
        return;
    }
    run_scorm_runtime_edition("customer-self-hosted")
        .await
        .expect("db_course_scorm_runtime_customer_self_hosted failed");
}

#[tokio::test]
async fn db_course_scorm_runtime_customer_managed() {
    if !qa::require_portal_test_mode("db_course_scorm_runtime_customer_managed") {
        return;
    }
    run_scorm_runtime_edition("customer-managed")
        .await
        .expect("db_course_scorm_runtime_customer_managed failed");
}
