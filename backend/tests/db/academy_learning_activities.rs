//! Ported from `scripts/academy-learning-activities-db-tests.mjs`.
//! Exercise quiz privacy, graded retries and completion facts in both dedicated editions.

use serde_json::{Value, json};

use crate::qa::QaError;
use crate::qa::academy::{
    AcademyBrand, AcademyExpected, AcademyKeyPair, AcademyLimits, AcademyTerms,
    PrepareAcademyOptions, format_utc_millis, now_ms, prepare_academy_installation,
    sign_academy_licence,
};
use crate::qa::contracts::ContractValidator;
use crate::qa::db::{q, with_default_test_database};
use crate::qa::require_portal_test_mode;
use crate::qa::util::random_uuid;

fn assert_rejects<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err("expected SQL/RPC rejection");
    assert!(err.matches(pattern), "expected {pattern}, got {err}");
}

async fn run_academy_learning_activities_edition(edition: &str) -> Result<(), QaError> {
    let edition = edition.to_owned();
    with_default_test_database("academy_activities", move |db| async move {
        let installation = random_uuid();
        let org = random_uuid();
        let template = random_uuid();
        let course = random_uuid();
        let session = random_uuid();
        let manager = random_uuid();
        let teacher = random_uuid();
        let learner = random_uuid();
        let peer = random_uuid();

        let keys = AcademyKeyPair::generate()?;
        let now = now_ms();
        let date = |days: i64| format_utc_millis(now + days * 86_400_000);
        let terms = AcademyTerms {
            installation_id: installation.clone(),
            edition: edition.clone(),
            release_commit: "ab".repeat(20),
            issued_at: date(-7)?,
            starts_at: date(-6)?,
            expires_at: date(3)?,
            grace_until: date(4)?,
            modules: ["lms".to_owned()],
            limits: AcademyLimits {
                seat_count: 20,
                storage_bytes: 2_000_000,
                api_requests_per_minute: 60,
            },
        };
        let release_pdf_brand = AcademyBrand {
            name: "Fictional Practice Academy".to_owned(),
            short_name: "Practice Academy".to_owned(),
            theme_color: "#21436a".to_owned(),
        };

        prepare_academy_installation(
            &db,
            &PrepareAcademyOptions {
                envelope: sign_academy_licence(&terms, &keys.signing_key)?,
                public_key: keys.verifying_key,
                expected: AcademyExpected::from(&terms),
                now_ms: Some(now),
                first_administrator: None,
                release_pdf_brand: Some(release_pdf_brand.clone()),
            },
        )
        .await?;

        let configure = |active: bool| {
            let db = db.clone();
            let stmt = format!(
                "select private.configure_academy_course_access({},{},{active})",
                q(&installation),
                q(&terms.release_commit),
            );
            async move { db.sql(&stmt).await }
        };

        let accounts = [
            (&manager, "admin"),
            (&teacher, "lecturer"),
            (&learner, "participant"),
            (&peer, "participant"),
        ];
        let users_values = accounts
            .iter()
            .map(|(id, _)| format!("({},{},now())", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        let roles_values = accounts
            .iter()
            .map(|(id, role)| format!("({},{})", q(id), q(role)))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at) values {users_values};
      insert into public.user_roles(user_id,role) values {roles_values};
      insert into public.organisations(id,name) values({},'Fictional Academy');
      insert into public.course_templates(id,title) values({},'Fictional assessed workshop');
      insert into public.course_runs(id,template_id,organisation_id) values({},{},{});
      insert into public.course_sessions(id,course_run_id,starts_at,ends_at) values({},{},now()+interval '1 day',now()+interval '25 hours');",
            q(&org),
            q(&template),
            q(&course),
            q(&template),
            q(&org),
            q(&session),
            q(&course),
        ))
        .await?;

        for candidate in [&learner, &peer] {
            let link = random_uuid();
            db.sql(&format!(
                "insert into private.company_participant_link_requests(id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at)
        select {},{},{},{},luminovia_user_id,id,'accepted',now()+interval '1 day' from public.profiles where id={};
        insert into private.company_participant_memberships(organisation_id,user_id,status,link_request_id,invited_by,joined_at)
        values({},{},'active',{},{},now());",
                q(&link),
                q(&org),
                q(&manager),
                q(&random_uuid()),
                q(candidate),
                q(&org),
                q(candidate),
                q(&link),
                q(&manager),
            ))
            .await?;
        }

        let legacy_record = random_uuid();
        db.sql(&format!(
            "insert into private.course_completion_records(id,run_id,user_id,snapshot)
      values ({},{},{},
        '{{\"course\":\"Retained course\",\"participant\":\"Fictional learner\",\"verified_minutes\":42}}');",
            q(&legacy_record),
            q(&course),
            q(&peer),
        ))
        .await?;

        configure(true).await?;
        assert_rejects(
            db.actor(
                &peer,
                &format!(
                    "select private.pin_academy_pdf_release_brand(
        {},{},'Other academy','Other','#090909')",
                    q(&installation),
                    q(&terms.release_commit),
                ),
            )
            .await,
            "42501",
        );

        let rpc = |who: &str, endpoint: &str, args: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let path = format!("/rpc/{endpoint}");
            let stmt = format!(
                "set local request.path={}; set local request.method='POST';
       select public.require_portal_access(); select public.{endpoint}({args});",
                q(&path),
            );
            async move { db.actor(&who, &stmt).await }
        };

        let validator = ContractValidator::academy();
        let payload = |who: &str, action: &str, input: Value, version: i64| {
            let db = db.clone();
            let who = who.to_owned();
            let args = format!(
                "{},{},{},{version}",
                q(&course),
                q(action),
                q(&input.to_string()),
            );
            let stmt = format!(
                "set local request.path={}; set local request.method='POST';
       select public.require_portal_access(); select public.academy_learning_action({args});",
                q("/rpc/academy_learning_action"),
            );
            async move {
                let raw = db.actor(&who, &stmt).await?;
                let parsed: Value = serde_json::from_str(&raw)?;
                validator.validate_rpc_response("academy_learning_action", 200, &parsed)?;
                Ok::<Value, QaError>(parsed)
            }
        };
        let workspace = |who: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let stmt = format!(
                "set local request.path={}; set local request.method='POST';
       select public.require_portal_access(); select public.course_workspace({});",
                q("/rpc/course_workspace"),
                q(&course),
            );
            async move {
                let raw = db.actor(&who, &stmt).await?;
                Ok::<Value, QaError>(serde_json::from_str(&raw)?)
            }
        };
        let download = |who: &str, id: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let stmt = format!(
                "set local request.path={}; set local request.method='POST';
       select public.require_portal_access(); select public.course_document_access('completion',{});",
                q("/rpc/course_document_access"),
                q(id),
            );
            async move {
                let raw = db.actor(&who, &stmt).await?;
                Ok::<Value, QaError>(serde_json::from_str(&raw)?)
            }
        };

        rpc(
            &manager,
            "academy_assign_course_instructor",
            &format!("{},{},{}", q(&course), q(&teacher), q(&random_uuid())),
        )
        .await?;
        for candidate in [&learner, &peer] {
            rpc(
                &manager,
                "manage_course_enrolment",
                &format!("{},{},'enrolled'", q(&course), q(candidate)),
            )
            .await?;
        }

        let preparation = json!({
            "request_id": random_uuid(),
            "label": "Fictional staff checklist item",
            "client_visible": false,
        });
        assert_rejects(
            payload(&teacher, "preparation_create", preparation.clone(), 0).await,
            "42501",
        );
        let prepared = payload(&manager, "preparation_create", preparation.clone(), 0).await?;
        assert_eq!(
            payload(&manager, "preparation_create", preparation.clone(), 0).await?,
            prepared
        );
        let mut changed_preparation = preparation;
        changed_preparation["label"] = Value::String("Changed checklist item".to_owned());
        assert_rejects(
            payload(&manager, "preparation_create", changed_preparation, 0).await,
            "PT409",
        );
        assert_eq!(workspace(&learner).await?["preparation"], json!([]));
        let item = workspace(&teacher).await?["preparation"][0].clone();
        assert_eq!(item["id"], prepared["id"]);
        let item_id = item["id"]
            .as_str()
            .ok_or_else(|| QaError::new("item.id missing"))?
            .to_owned();
        let item_version = item["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("item.version missing"))?;

        assert_rejects(
            payload(
                &learner,
                "preparation_toggle",
                json!({ "id": item_id, "done": true }),
                item_version,
            )
            .await,
            "42501",
        );
        payload(
            &teacher,
            "preparation_toggle",
            json!({ "id": item_id, "done": true }),
            item_version,
        )
        .await?;
        assert_eq!(workspace(&manager).await?["preparation"][0]["done"], true);
        assert_rejects(
            payload(
                &teacher,
                "preparation_toggle",
                json!({ "id": item_id, "done": false }),
                item_version,
            )
            .await,
            "PT409",
        );

        payload(
            &learner,
            "notebook",
            json!({ "body": "Private fictional learning note" }),
            0,
        )
        .await?;
        assert_eq!(
            workspace(&learner).await?["notebook"]["body"],
            "Private fictional learning note"
        );
        assert_eq!(workspace(&peer).await?["notebook"]["body"], "");
        assert_eq!(workspace(&manager).await?["notebook"]["body"], "");
        assert_rejects(
            payload(&learner, "notebook", json!({ "body": "Stale text" }), 0).await,
            "PT409",
        );

        let settings = json!({
            "questions": [
                {
                    "prompt": "Which choice matches the fictional lesson?",
                    "options": ["Choice A", "Choice B"],
                    "correct": 1,
                }
            ],
            "published": true,
            "pass_percent": 80,
            "max_attempts": 2,
        });
        assert_rejects(
            payload(&learner, "quiz_config", settings.clone(), 0).await,
            "42501",
        );
        let mut settings_with_role = settings.clone();
        settings_with_role["installation_role"] = Value::String("admin".to_owned());
        assert_rejects(
            payload(&teacher, "quiz_config", settings_with_role, 0).await,
            "22023",
        );
        assert_rejects(
            payload(
                &manager,
                "contact_select",
                json!({ "contact_id": null }),
                0,
            )
            .await,
            "22023",
        );
        let mut unpublished_settings = settings.clone();
        unpublished_settings["published"] = Value::Bool(false);
        assert_eq!(
            payload(&teacher, "quiz_config", unpublished_settings, 0).await?,
            json!({ "id": null, "saved": true })
        );
        assert_eq!(workspace(&learner).await?["quiz"], Value::Null);
        assert_rejects(
            payload(&teacher, "quiz_config", settings.clone(), 0).await,
            "PT409",
        );
        payload(&teacher, "quiz_config", settings, 1).await?;
        assert_eq!(
            workspace(&teacher).await?["quiz"]["questions"][0]["correct"],
            1
        );
        assert!(
            workspace(&learner).await?["quiz"]["questions"][0]
                .get("correct")
                .is_none()
        );

        let attempt = json!({ "answers": [1], "request_id": random_uuid() });
        assert_rejects(
            payload(&learner, "quiz_attempt", attempt.clone(), 2).await,
            "22023",
        );
        assert_rejects(
            payload(
                &learner,
                "feedback",
                json!({ "rating": 5, "comment": "Private feedback" }),
                0,
            )
            .await,
            "42501",
        );
        db.sql(&format!(
            "update public.course_sessions set starts_at=now()-interval '2 hours',ends_at=now()-interval '1 hour' where id={};",
            q(&session),
        ))
        .await?;
        assert_eq!(
            payload(
                &learner,
                "feedback",
                json!({ "rating": 5, "comment": "Private feedback" }),
                0,
            )
            .await?,
            json!({ "id": null, "saved": true })
        );
        assert_eq!(
            workspace(&learner).await?["feedback"]["comment"],
            "Private feedback"
        );
        assert_eq!(workspace(&peer).await?["feedback"], Value::Null);
        assert_eq!(
            workspace(&teacher).await?["feedback_summary"]["average"],
            Value::Null
        );

        rpc(
            &manager,
            "manage_course_enrolment",
            &format!("{},{},'completed'", q(&course), q(&learner)),
        )
        .await?;
        assert_rejects(
            payload(&learner, "completion_issue", json!({}), 0).await,
            "22023",
        );
        rpc(
            &teacher,
            "save_course_session_attendance",
            &format!(
                "{},{},{},'present',null,null,'','',0",
                q(&course),
                q(&session),
                q(&learner),
            ),
        )
        .await?;
        assert_rejects(
            payload(&learner, "completion_issue", json!({}), 0).await,
            "22023",
        );

        let submitted = payload(&learner, "quiz_attempt", attempt.clone(), 2).await?;
        assert_eq!(submitted["score"], 100);
        assert_eq!(submitted["passed"], true);
        assert_eq!(
            payload(&learner, "quiz_attempt", attempt.clone(), 2).await?,
            submitted
        );
        let mut changed_attempt = attempt;
        changed_attempt["answers"] = json!([0]);
        assert_rejects(
            payload(&learner, "quiz_attempt", changed_attempt, 2).await,
            "22023",
        );

        let attendance = |who: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let stmt = format!(
                "set local request.path={}; set local request.method='POST';
       select public.require_portal_access(); select public.course_document_access('attendance',{});",
                q("/rpc/course_document_access"),
                q(&session),
            );
            async move {
                let raw = db.actor(&who, &stmt).await?;
                Ok::<Value, QaError>(serde_json::from_str(&raw)?)
            }
        };
        let rename_brand = |who: &str, version: i64, branding: &AcademyBrand| {
            let db = db.clone();
            let who = who.to_owned();
            let args = [
                q(&version.to_string()),
                q(&branding.name),
                q(&branding.short_name),
                q(&branding.theme_color),
            ]
            .join(",");
            let stmt = format!(
                "set local request.path={}; set local request.method='POST';
       select public.require_portal_access(); select public.save_academy_public_branding({args});",
                q("/rpc/save_academy_public_branding"),
            );
            async move {
                let raw = db.actor(&who, &stmt).await?;
                Ok::<Value, QaError>(serde_json::from_str(&raw)?)
            }
        };

        assert_eq!(
            attendance(&manager).await?["academy_pdf_brand"],
            serde_json::to_value(&release_pdf_brand)?
        );
        assert_rejects(attendance(&learner).await, "42501");

        let issue_brand = AcademyBrand {
            name: "Fiktive Fachakademie".to_owned(),
            short_name: "Fachakademie".to_owned(),
            theme_color: "#234b70".to_owned(),
        };
        assert_rejects(rename_brand(&learner, 0, &issue_brand).await, "42501");
        assert_eq!(rename_brand(&manager, 0, &issue_brand).await?["version"], 1);

        let renewal = AcademyBrand {
            name: "Renamed Fictional Academy".to_owned(),
            short_name: "Renamed Academy".to_owned(),
            theme_color: "#197360".to_owned(),
        };
        let record = payload(&learner, "completion_issue", json!({}), 0).await?;
        assert_eq!(
            payload(&learner, "completion_issue", json!({}), 0).await?,
            record
        );
        let record_id = record["id"]
            .as_str()
            .ok_or_else(|| QaError::new("record.id missing"))?
            .to_owned();
        let facts = download(&learner, &record_id).await?;
        assert_eq!(
            facts["academy_pdf_brand"],
            serde_json::to_value(&issue_brand)?
        );
        assert_eq!(rename_brand(&manager, 1, &renewal).await?["version"], 2);
        assert_eq!(
            attendance(&teacher).await?["academy_pdf_brand"],
            serde_json::to_value(&renewal)?
        );

        let legacy_pdf_facts = download(&peer, &legacy_record).await?;
        assert_eq!(legacy_pdf_facts["course"], "Retained course");
        assert_eq!(legacy_pdf_facts["verified_minutes"], 42);
        assert_eq!(
            legacy_pdf_facts["academy_pdf_brand"],
            serde_json::to_value(&renewal)?
        );
        assert_eq!(
            db.sql(&format!(
                "select (academy_pdf_brand is null)::int from private.course_completion_records
        where id={}",
                q(&legacy_record),
            ))
            .await?,
            "1"
        );
        assert_eq!(download(&learner, &record_id).await?, facts);
        assert_eq!(facts["verified_minutes"], 60);
        assert_eq!(facts["quiz_passed"], true);
        assert_eq!(facts["course"], "Fictional assessed workshop");
        assert!(facts.get("object_path").is_none());
        assert_rejects(download(&peer, &record_id).await, "42501");
        assert_rejects(
            payload(
                &peer,
                "completion_revoke",
                json!({ "id": record_id, "reason": "Fictional reason" }),
                0,
            )
            .await,
            "42501",
        );
        assert_eq!(download(&teacher, &record_id).await?, facts);

        let notices = |who: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let stmt = format!(
                "set local request.path={}; set local request.method='POST';
       select public.require_portal_access(); select public.notification_inbox();",
                q("/rpc/notification_inbox"),
            );
            async move {
                let raw = db.actor(&who, &stmt).await?;
                Ok::<Value, QaError>(serde_json::from_str(&raw)?)
            }
        };
        let learner_issued_href = notices(&learner).await?["items"]
            .as_array()
            .and_then(|items| {
                items
                    .iter()
                    .find(|item| item["kind"] == "course_completion_issued")
            })
            .and_then(|item| item["href"].as_str())
            .map(str::to_owned);
        assert_eq!(
            learner_issued_href.as_deref(),
            Some(format!("/courses/{course}/workspace#course-learning").as_str())
        );
        assert!(
            !notices(&peer).await?["items"]
                .as_array()
                .ok_or_else(|| QaError::new("peer notices missing"))?
                .iter()
                .any(|item| item["kind"] == "course_completion_issued")
        );

        let mut grace_terms = terms.clone();
        grace_terms.issued_at = date(-5)?;
        grace_terms.starts_at = date(-4)?;
        grace_terms.expires_at = date(-1)?;
        let grace_json = serde_json::to_string(&grace_terms)?;
        db.sql(&format!(
            "select private.apply_verified_installation_licence({})",
            q(&grace_json),
        ))
        .await?;
        assert_eq!(download(&learner, &record_id).await?, facts);
        assert_eq!(
            workspace(&learner).await?["notebook"]["body"],
            "Private fictional learning note"
        );
        assert_rejects(
            payload(
                &learner,
                "notebook",
                json!({ "body": "Denied grace note" }),
                1,
            )
            .await,
            "42501",
        );
        assert_rejects(
            payload(&learner, "completion_issue", json!({}), 0).await,
            "42501",
        );

        let mut renewed_terms = terms.clone();
        renewed_terms.issued_at = date(-3)?;
        renewed_terms.starts_at = date(-2)?;
        let renewed_json = serde_json::to_string(&renewed_terms)?;
        db.sql(&format!(
            "select private.apply_verified_installation_licence({})",
            q(&renewed_json),
        ))
        .await?;
        payload(
            &teacher,
            "completion_revoke",
            json!({ "id": record_id, "reason": "Fictional reason" }),
            0,
        )
        .await?;
        assert_rejects(download(&learner, &record_id).await, "42501");

        let learner_notices = notices(&learner).await?;
        let learner_items = learner_notices["items"]
            .as_array()
            .ok_or_else(|| QaError::new("learner notices missing"))?;
        assert!(
            learner_items
                .iter()
                .any(|item| item["kind"] == "course_completion_revoked")
        );
        assert!(
            !learner_items
                .iter()
                .any(|item| item["kind"] == "course_completion_issued")
        );
        assert_rejects(
            payload(&learner, "completion_issue", json!({}), 0).await,
            "22023",
        );

        configure(false).await?;
        assert_rejects(workspace(&learner).await, "42501");
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.course_completion_records where run_id={} and revoked_at is not null",
                q(&course),
            ))
            .await?,
            "1"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.course_quiz_attempts where run_id={}",
                q(&course),
            ))
            .await?,
            "1"
        );
        println!(
            "PASS {edition}: private quiz, exact retry, evidence-based completion, PDF scope, issued brand snapshots, live attendance branding, grace and revocation"
        );

        Ok(())
    })
    .await
}

#[tokio::test]
async fn db_academy_learning_activities() {
    if !require_portal_test_mode("db_academy_learning_activities") {
        return;
    }
    for edition in ["customer-managed", "customer-self-hosted"] {
        run_academy_learning_activities_edition(edition)
            .await
            .expect("db_academy_learning_activities failed");
    }
}
