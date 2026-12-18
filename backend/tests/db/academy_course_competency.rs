//! Ported from `scripts/academy-course-competency-db-tests.mjs`.
//! Check competency decisions through the dedicated Academy role and licence gates.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::academy::{
    AcademyCourseAccessOptions, AcademyExpected, AcademyKeyPair, AcademyLimits, AcademyTerms,
    PrepareAcademyOptions, configure_academy_course_access, format_utc_millis, now_ms,
    prepare_academy_installation, sign_academy_licence,
};
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

fn assert_rejects<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching {pattern}"));
    assert!(err.matches(pattern), "expected {pattern}, got: {err}");
}

fn gate(path: &str, method: &str) -> String {
    format!(
        "set local request.path={};
       set local request.method={};
       set local request.headers='{{\"accept-profile\":\"public\",\"content-profile\":\"public\"}}';
       select public.require_portal_access();",
        q(&format!("/rpc/{path}")),
        q(method),
    )
}

async fn read_competencies(
    db: &TestDatabase,
    who: &str,
    run: &str,
    with_gate: bool,
) -> Result<Value, QaError> {
    let prefix = if with_gate {
        gate("course_competencies", "GET")
    } else {
        String::new()
    };
    db.actor_json(
        who,
        &format!("{prefix}select public.course_competencies({})", q(run)),
    )
    .await
}

fn competency_command(run: &str, action: &str, payload: &Value, revision: i64) -> String {
    format!(
        "select public.course_competency_action({},{},{},{revision})",
        q(run),
        q(action),
        q(&payload.to_string()),
    )
}

async fn write_competency(
    db: &TestDatabase,
    admin: &str,
    run: &str,
    action: &str,
    payload: &Value,
    revision: i64,
) -> Result<Value, QaError> {
    db.actor_json(
        admin,
        &format!(
            "{}{}",
            gate("course_competency_action", "POST"),
            competency_command(run, action, payload, revision),
        ),
    )
    .await
}

async fn read_completion_policy(
    db: &TestDatabase,
    who: &str,
    run: &str,
    with_gate: bool,
) -> Result<Value, QaError> {
    let prefix = if with_gate {
        gate("course_completion_policy", "GET")
    } else {
        String::new()
    };
    db.actor_json(
        who,
        &format!("{prefix}select public.course_completion_policy({})", q(run)),
    )
    .await
}

async fn publish_completion_policy(
    db: &TestDatabase,
    admin: &str,
    run: &str,
    policy_payload: &Value,
    revision: i64,
    with_gate: bool,
) -> Result<String, QaError> {
    let prefix = if with_gate {
        gate("course_completion_policy_action", "POST")
    } else {
        String::new()
    };
    db.actor(
        admin,
        &format!(
            "{prefix}select public.course_completion_policy_action({},'publish',{},{revision})",
            q(run),
            q(&policy_payload.to_string()),
        ),
    )
    .await
}

#[tokio::test]
async fn db_academy_course_competency() {
    if !qa::require_portal_test_mode("db_academy_course_competency") {
        return;
    }

    for edition in ["customer-self-hosted", "customer-managed"] {
        let edition_owned = edition.to_owned();
        with_default_test_database("academy_competencies", move |db| async move {
            let edition = edition_owned.as_str();
            let installation = random_uuid();
            let admin = random_uuid();
            let absent_teacher = random_uuid();
            let learner = random_uuid();
            let company = random_uuid();
            let template = random_uuid();
            let run = random_uuid();
            let id = random_uuid();
            let link_request = random_uuid();

            let now = now_ms();
            let date = |offset: i64| format_utc_millis(now + offset * 86_400_000);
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
            let key = AcademyKeyPair::generate()?;
            let envelope = sign_academy_licence(&terms, &key.signing_key)?;
            let expected = AcademyExpected::from(&terms);

            prepare_academy_installation(
                &db,
                &PrepareAcademyOptions {
                    envelope: envelope.clone(),
                    public_key: key.verifying_key,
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
                    public_key: key.verifying_key,
                    expected,
                    now_ms: Some(now),
                    enabled: true,
                    release_pdf_brand: None,
                },
            )
            .await?;

            db.sql(&format!(
                "insert into auth.users(id,email,email_confirmed_at) values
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
                  values ({run},{learner},'enrolled',{admin});",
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

            let policy_payload = json!({
                "attendance_percent": 65,
                "assignment_id": null,
                "competency_pin": null,
                "competency_id": null,
                "minimum_level_id": null,
                "lecturer_verification": true,
                "target_at": null,
            });
            let training = random_uuid();
            let independent = random_uuid();
            let item = random_uuid();
            let frame = json!({
                "id": id,
                "content": {
                    "title": "Fictional framework",
                    "levels": [
                        { "id": training, "title": "Training" },
                        { "id": independent, "title": "Independent" },
                    ],
                    "competencies": [{ "id": item, "code": "NET", "title": "Read a subnet chart" }],
                },
            });
            let decision = json!({
                "pin_revision": 1,
                "user_id": learner,
                "competency_id": item,
                "level_id": training,
                "evidence_note": "Reviewed the network chart with guidance",
                "include_quiz": false,
            });

            assert_eq!(read_competencies(&db, &admin, &run, true).await?["can_manage"], true);
            assert_rejects(read_competencies(&db, &absent_teacher, &run, true).await, "42501");
            assert_eq!(
                read_completion_policy(&db, &admin, &run, true).await?["can_manage"],
                true
            );
            assert_rejects(
                read_completion_policy(&db, &absent_teacher, &run, true).await,
                "42501",
            );
            assert_rejects(
                read_completion_policy(&db, &learner, &run, true).await,
                "42501",
            );
            assert_eq!(
                publish_completion_policy(&db, &admin, &run, &policy_payload, 0, true).await?,
                "1"
            );
            assert_eq!(
                write_competency(&db, &admin, &run, "save_framework", &frame, 0).await?["revision"],
                1
            );
            assert_eq!(
                write_competency(
                    &db,
                    &admin,
                    &run,
                    "pin",
                    &json!({ "framework_id": id, "framework_revision": 1 }),
                    0,
                )
                .await?["revision"],
                1
            );
            assert_eq!(
                write_competency(&db, &admin, &run, "assess", &decision, 0).await?["revision"],
                1
            );
            let own = read_competencies(&db, &learner, &run, true).await?;
            assert_eq!(own["decisions"][0]["evidence_note"], decision["evidence_note"]);
            assert_eq!(own["frameworks"], json!([]));
            assert_eq!(own["can_assess"], false);

            db.sql(&format!(
                "update private.installation_verified_licence set expires_at=now()-interval '1 second'
                 where installation_id={}",
                q(&installation),
            ))
            .await?;
            assert_eq!(
                read_competencies(&db, &admin, &run, true).await?["can_manage"],
                false
            );
            assert_eq!(
                read_completion_policy(&db, &admin, &run, true).await?["can_manage"],
                false
            );
            assert_eq!(
                read_completion_policy(&db, &admin, &run, true).await?["head"]["attendance_percent"],
                65
            );
            assert_rejects(
                publish_completion_policy(&db, &admin, &run, &policy_payload, 1, true).await,
                "42501",
            );
            assert_rejects(
                publish_completion_policy(&db, &admin, &run, &policy_payload, 1, false).await,
                "42501",
            );
            assert_eq!(
                read_competencies(&db, &learner, &run, true).await?["decisions"],
                own["decisions"]
            );
            let mut next_decision = decision.clone();
            next_decision["level_id"] = json!(independent);
            assert_rejects(
                write_competency(&db, &admin, &run, "assess", &next_decision, 1).await,
                "42501",
            );
            assert_rejects(
                db.actor(&admin, &competency_command(&run, "save_framework", &frame, 1))
                    .await,
                "42501",
            );

            db.sql(&format!(
                "update private.installation_verified_licence set grace_until=now()-interval '1 second'
                 where installation_id={}",
                q(&installation),
            ))
            .await?;
            assert_rejects(read_competencies(&db, &admin, &run, true).await, "42501");
            assert_rejects(read_competencies(&db, &learner, &run, false).await, "42501");
            assert_rejects(
                read_completion_policy(&db, &admin, &run, true).await,
                "42501",
            );
            assert_rejects(
                read_completion_policy(&db, &admin, &run, false).await,
                "42501",
            );
            println!(
                "PASS {edition} competency mapping and own decisions across active, grace and expired licence"
            );
            Ok(())
        })
        .await
        .expect("db_academy_course_competency failed");
    }
}
