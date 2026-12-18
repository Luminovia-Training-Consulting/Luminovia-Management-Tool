//! Ported from `scripts/academy-course-text-exam-db-tests.mjs`.
//! Verifies current Academy exam access and the read-only licence grace boundary.

use crate::qa::QaError;
use crate::qa::academy::{
    AcademyCourseAccessOptions, AcademyExpected, AcademyKeyPair, AcademyLimits, AcademyTerms,
    PrepareAcademyOptions, configure_academy_course_access, format_utc_millis, now_ms,
    prepare_academy_installation, sign_academy_licence,
};
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;
use serde_json::{Value, json};
use std::str::FromStr;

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

fn command(run: &str, name: &str, revision: &str, expected: i64, payload: &Value) -> String {
    format!(
        "select public.course_text_exam_action({},{},{revision},{expected},{})",
        q(run),
        q(name),
        q(&payload.to_string()),
    )
}

fn parse_ms(iso: &str) -> Result<i64, QaError> {
    let ts = jiff::Timestamp::from_str(iso)
        .map_err(|e| QaError::new(format!("Invalid timestamp {iso}: {e}")))?;
    Ok(ts.as_millisecond())
}

async fn read_exam(db: &TestDatabase, who: &str, run: &str) -> Result<Value, QaError> {
    let sql_text = format!(
        "{}select public.course_text_exam({})",
        gate("course_text_exam", "GET"),
        q(run),
    );
    db.actor_json(who, &sql_text).await
}

async fn exam_action(db: &TestDatabase, who: &str, sql_cmd: &str) -> Result<String, QaError> {
    let sql_text = format!("{}{sql_cmd}", gate("course_text_exam_action", "POST"));
    db.actor(who, &sql_text).await
}

async fn grade_export_rpc(
    db: &TestDatabase,
    who: &str,
    run: &str,
    revision: i64,
) -> Result<Value, QaError> {
    let sql_text = format!(
        "{}select public.course_text_exam_grade_export({},{revision})",
        gate("course_text_exam_grade_export", "GET"),
        q(run),
    );
    db.actor_json(who, &sql_text).await
}

async fn grade_notices_rpc(db: &TestDatabase, who: &str) -> Result<Vec<Value>, QaError> {
    let sql_text = format!(
        "{}select public.notification_inbox()",
        gate("notification_inbox", "GET"),
    );
    let val = db.actor_json(who, &sql_text).await?;
    let items = val["items"]
        .as_array()
        .ok_or_else(|| QaError::new("Missing items in notification_inbox()"))?;
    Ok(items
        .iter()
        .filter(|item| item["kind"] == "course_text_exam_graded")
        .cloned()
        .collect())
}

async fn run_edition(edition: &str) -> Result<(), QaError> {
    let edition_owned = edition.to_owned();
    with_default_test_database("academy_text_exam", |db| async move {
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
        let terms = AcademyTerms {
            installation_id: installation.clone(),
            edition: edition_owned.clone(),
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
        ({admin},'manager@example.invalid',now()), ({absent},'lecturer@example.invalid',now()),
        ({learner},'participant@example.invalid',now());
      insert into public.user_roles(user_id,role) values
        ({admin},'admin'), ({absent},'lecturer'), ({learner},'participant');
      insert into public.organisations(id,name) values ({company},'Fictional Academy');
      insert into public.course_templates(id,title) values ({template},'Fictional Academy course');
      insert into public.course_runs(id,template_id,organisation_id,published)
        values ({run},{template},{company},true);
      insert into public.course_sessions(course_run_id,starts_at,ends_at)
        values ({run},now()-interval '2 hours',now()-interval '1 hour');
      insert into private.company_participant_link_requests
        (id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at)
        select {link_req},{company},{admin},{req_id},luminovia_user_id,id,'accepted',now()+interval '1 day'
        from public.profiles where id={learner};
      insert into private.company_participant_memberships(organisation_id,user_id,status,link_request_id,invited_by,joined_at)
        values ({company},{learner},'active',{link_req},{admin},now());
      insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)
        values ({run},{learner},'enrolled',{admin});",
            admin = q(&admin),
            absent = q(&absent_teacher),
            learner = q(&learner),
            company = q(&company),
            template = q(&template),
            run = q(&run),
            link_req = q(&link_request),
            req_id = q(&random_uuid()),
        ))
        .await?;

        let read = |who: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let run = run.clone();
            async move { read_exam(&db, &who, &run).await }
        };
        let action = |who: &str, sql_cmd: String| {
            let db = db.clone();
            let who = who.to_owned();
            async move { exam_action(&db, &who, &sql_cmd).await }
        };

        let closes_at = format_utc_millis(now + 3_600_000)?;
        let paper = json!({
            "title": "Fictional Academy exam",
            "opens_at": format_utc_millis(now + 1_800_000)?,
            "closes_at": closes_at,
            "pass_percent": 70,
            "questions": [{ "prompt": "Explain a default route.", "max_points": 10 }],
        });

        action(&admin, command(&run, "save_exam", "null", 0, &paper)).await?;
        action(&admin, command(&run, "publish", "null", 1, &json!({}))).await?;

        let err = read(&absent_teacher)
            .await
            .expect_err("expected 42501 for absentTeacher");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        let assigned_teacher = random_uuid();
        let job = random_uuid();
        let claim = random_uuid();
        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at)
        values ({assigned},'assigned-lecturer@example.invalid',now());
      insert into public.user_roles(user_id,role) values ({assigned},'lecturer');
      insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms)
        values ({job},{run},'Fictional teaching job','Fictional Academy','online','filled',0,'EUR','fixed_total',0,'Teaching');
      insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,currency,rate_unit,total_amount,terms,terms_version)
        values ({claim},{job},{assigned},{idem},0,'EUR','fixed_total',0,'Teaching',1);
      insert into private.academy_course_instructors(course_id,instructor_id,claim_id,assigned_by,request_id)
        values ({run},{assigned},{claim},{admin},{req_id});",
            assigned = q(&assigned_teacher),
            job = q(&job),
            run = q(&run),
            claim = q(&claim),
            idem = q(&random_uuid()),
            admin = q(&admin),
            req_id = q(&random_uuid()),
        ))
        .await?;

        let assigned_view = read(&assigned_teacher).await?;
        assert_eq!(assigned_view["staff"], true);
        assert_eq!(assigned_view["can_author"], false);

        let err = action(
            &assigned_teacher,
            command(&run, "save_exam", "null", 1, &paper),
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        let err = action(
            &assigned_teacher,
            command(&run, "publish", "null", 1, &json!({})),
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        let extra_time = |expected: i64, extra_minutes: i64| {
            command(
                &run,
                "set_extra_time",
                "1",
                expected,
                &json!({
                    "learner_id": learner,
                    "extra_minutes": extra_minutes,
                }),
            )
        };

        assert_eq!(read(&learner).await?["time_allowances"], Value::Null);
        assert_eq!(
            read(&admin).await?["time_allowances"]["rows"][0]["revision"],
            0
        );

        for who in [&learner, &absent_teacher] {
            let err = action(who, extra_time(0, 30))
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "expected 42501, got {err}");
        }

        assert_eq!(action(&admin, extra_time(0, 30)).await?.trim(), "1");
        let learner_deadline = read(&learner).await?["exam"]["deadline"]
            .as_str()
            .ok_or_else(|| QaError::new("Missing exam.deadline"))?
            .to_owned();
        assert_eq!(
            parse_ms(&learner_deadline)?,
            parse_ms(&closes_at)? + 30 * 60_000
        );

        db.sql(&format!(
            "update private.installation_verified_licence set expires_at=now()-interval '1 second'
      where installation_id={}",
            q(&installation),
        ))
        .await?;

        assert_eq!(read(&admin).await?["time_allowances"], Value::Null);
        let err = action(&admin, extra_time(1, 40))
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "expected 42501, got {err}");
        let err = db
            .actor(&admin, &extra_time(1, 40))
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        db.sql(&format!(
            "update private.installation_verified_licence set expires_at={}
      where installation_id={};
      update private.course_text_exam_versions set opens_at=clock_timestamp()-interval '1 minute'
      where run_id={} and revision=1",
            q(&date(2)?),
            q(&installation),
            q(&run),
        ))
        .await?;

        let err = action(&admin, extra_time(1, 40))
            .await
            .expect_err("expected PT409");
        assert!(err.matches("PT409"), "expected PT409, got {err}");

        assert_eq!(
            read(&learner).await?["exam"]["questions"][0]["prompt"],
            paper["questions"][0]["prompt"]
        );

        let save = command(
            &run,
            "save_answers",
            "1",
            0,
            &json!({ "answers": ["It forwards otherwise unmatched traffic."] }),
        );
        assert_eq!(action(&learner, save.clone()).await?.trim(), "1");
        action(
            &learner,
            command(
                &run,
                "submit",
                "1",
                1,
                &json!({ "answers": ["It forwards otherwise unmatched traffic."] }),
            ),
        )
        .await?;

        db.sql(&format!(
            "update private.course_text_exam_versions set opens_at=now()-interval '32 minutes', closes_at=now()-interval '31 minutes'
      where run_id={} and revision=1",
            q(&run),
        ))
        .await?;

        let reviewed = |revision: i64, points: i64| {
            command(
                &run,
                "import_reviews",
                "1",
                0,
                &json!({
                    "rows": [{
                        "learner_id": learner,
                        "expected_revision": revision,
                        "points": [points],
                    }],
                }),
            )
        };

        assert_eq!(
            read(&admin).await?["submissions"][0]["import_draft"],
            json!({ "revision": 0, "points": null })
        );
        assert_eq!(action(&admin, reviewed(0, 8)).await?.trim(), "1");
        assert_eq!(read(&learner).await?["review"], Value::Null);
        assert_eq!(
            read(&admin).await?["submissions"][0]["import_draft"],
            json!({ "revision": 1, "points": [8] })
        );

        let grade_export = |who: &str, revision: i64| {
            let db = db.clone();
            let who = who.to_owned();
            let run = run.clone();
            async move { grade_export_rpc(&db, &who, &run, revision).await }
        };

        assert_eq!(grade_export(&admin, 1).await?["rows"], json!([]));
        for who in [&learner, &absent_teacher] {
            let err = grade_export(who, 1).await.expect_err("expected 42501");
            assert!(err.matches("42501"), "expected 42501, got {err}");
        }

        let grade_notices = |who: &str| {
            let db = db.clone();
            let who = who.to_owned();
            async move { grade_notices_rpc(&db, &who).await }
        };

        assert_eq!(grade_notices(&learner).await?, Vec::<Value>::new());
        action(
            &admin,
            command(&run, "release", "1", 1, &json!({ "learner_id": learner })),
        )
        .await?;

        let learner_hrefs: Vec<String> = grade_notices(&learner)
            .await?
            .iter()
            .filter_map(|item| item["href"].as_str().map(str::to_owned))
            .collect();
        assert_eq!(
            learner_hrefs,
            vec![format!("/courses/{run}/workspace?textExamRevision=1#course-learning")]
        );
        assert_eq!(grade_notices(&admin).await?, Vec::<Value>::new());

        let released = grade_export(&admin, 1).await?;
        assert_eq!(released["rows"][0]["score"], 8);
        assert_eq!(released["rows"][0]["learner_id"], learner);
        assert!(!released.to_string().contains("unmatched traffic"));

        let err = grade_export(&admin, 2).await.expect_err("expected 42501");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        db.sql(&format!(
            "update private.installation_verified_licence set expires_at=now()-interval '1 second'
      where installation_id={}",
            q(&installation),
        ))
        .await?;

        assert_eq!(read(&learner).await?["can_write"], false);
        assert_eq!(read(&admin).await?["can_author"], false);
        assert_eq!(read(&learner).await?["attempt"]["revision"], 2);
        assert_eq!(
            read(&admin).await?["submissions"][0]["import_draft"],
            Value::Null
        );
        assert_eq!(grade_export(&admin, 1).await?["rows"], released["rows"]);

        let err = action(&admin, reviewed(1, 9))
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "expected 42501, got {err}");
        let err = db
            .actor(&admin, &reviewed(1, 9))
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "expected 42501, got {err}");
        let err = action(&learner, save.clone())
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "expected 42501, got {err}");
        let err = db
            .actor(&learner, &save)
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        db.sql(&format!(
            "update private.installation_verified_licence set grace_until=now()-interval '1 second'
      where installation_id={}",
            q(&installation),
        ))
        .await?;

        let err = read(&learner).await.expect_err("expected 42501");
        assert!(err.matches("42501"), "expected 42501, got {err}");
        let err = grade_export(&admin, 1).await.expect_err("expected 42501");
        assert!(err.matches("42501"), "expected 42501, got {err}");
        let err = db
            .actor(&learner, &format!("select public.course_text_exam({})", q(&run)))
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        println!("PASS {edition_owned} current text exam access, read-only grace and expired licence");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn db_academy_course_text_exam() {
    if !crate::qa::require_portal_test_mode("db_academy_course_text_exam") {
        return;
    }

    for edition in ["customer-self-hosted", "customer-managed"] {
        run_edition(edition)
            .await
            .expect("db_academy_course_text_exam failed");
    }
}
