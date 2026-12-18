//! Ported from `scripts/academy-course-quiz-pool-db-tests.mjs`.
//! Verifies that Academy pool starts require an active licence and private scopes.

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

fn gate(path: &str, method: &str) -> String {
    format!(
        "set local request.path={};\n       set local request.method={};\n       set local request.headers='{{\"accept-profile\":\"public\",\"content-profile\":\"public\"}}';\n       select public.require_portal_access();",
        q(&format!("/rpc/{path}")),
        q(method),
    )
}

fn assert_rejects_code<T: std::fmt::Debug>(res: Result<T, QaError>, code: &str) {
    let err = res.expect_err("expected SQL/RPC rejection");
    assert!(
        err.matches(code),
        "expected error matching '{code}', got {err}"
    );
}

async fn run_edition(edition: &str) -> Result<(), QaError> {
    let edition_owned = edition.to_owned();
    with_default_test_database("academy_quiz_pool", move |db| async move {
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
        let date = |offset: i64| -> Result<String, QaError> {
            format_utc_millis(now + offset * 86_400_000)
        };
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
            "
      insert into auth.users(id,email,email_confirmed_at) values
        ({},'manager@example.invalid',now()), ({},'lecturer@example.invalid',now()),
        ({},'participant@example.invalid',now());
      insert into public.user_roles(user_id,role) values
        ({},'admin'), ({},'lecturer'), ({},'participant');
      insert into public.organisations(id,name) values ({},'Fictional Academy');
      insert into public.course_templates(id,title) values ({},'Fictional Academy course');
      insert into public.course_runs(id,template_id,organisation_id,published)
        values ({},{},{},true);
      insert into public.course_sessions(course_run_id,starts_at,ends_at)
        values ({},now()-interval '2 hours',now()-interval '1 hour');
      insert into private.company_participant_link_requests
        (id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at)
        select {},{},{},{},luminovia_user_id,id,'accepted',now()+interval '1 day'
        from public.profiles where id={};
      insert into private.company_participant_memberships(organisation_id,user_id,status,link_request_id,invited_by,joined_at)
        values ({},{},'active',{},{},now());
      insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)
        values ({},{},'enrolled',{});
    ",
            q(&admin),
            q(&absent_teacher),
            q(&learner),
            q(&admin),
            q(&absent_teacher),
            q(&learner),
            q(&company),
            q(&template),
            q(&run),
            q(&template),
            q(&company),
            q(&run),
            q(&link_request),
            q(&company),
            q(&admin),
            q(&random_uuid()),
            q(&learner),
            q(&company),
            q(&learner),
            q(&link_request),
            q(&admin),
            q(&run),
            q(&learner),
            q(&admin),
        ))
        .await?;

        let bank = |action: &str, payload: Value| {
            let db = db.clone();
            let admin = admin.clone();
            let run = run.clone();
            let action = action.to_owned();
            async move {
                let stmt = format!(
                    "{}select public.course_question_bank_action({},{},{},0)",
                    gate("course_question_bank_action", "POST"),
                    q(&run),
                    q(&action),
                    q(&payload.to_string()),
                );
                let raw = db.actor(&admin, &stmt).await?;
                Ok::<Value, QaError>(serde_json::from_str(raw.trim())?)
            }
        };

        let ids = [random_uuid(), random_uuid()];
        for (index, id) in ids.iter().enumerate() {
            bank(
                "save",
                json!({
                    "id": id,
                    "topic": "Fictional Quiz Pool",
                    "difficulty": "introductory",
                    "content": {
                        "prompt": format!("Fictional question {}", index + 1),
                        "options": ["A", "B"],
                        "correct": index,
                    },
                }),
            )
            .await?;
        }
        let entries: Vec<Value> = ids
            .iter()
            .map(|question_id| json!({ "question_id": question_id, "revision": 1 }))
            .collect();
        bank(
            "configure",
            json!({
                "entries": entries,
                "draw_count": 1,
                "pass_percent": 80,
                "max_attempts": 2,
                "published": true,
                "shuffle": false,
            }),
        )
        .await?;

        let read = |who: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let run = run.clone();
            async move {
                let stmt = format!(
                    "{}select public.course_workspace({})",
                    gate("course_workspace", "GET"),
                    q(&run),
                );
                let raw = db.actor(&who, &stmt).await?;
                let workspace: Value = serde_json::from_str(raw.trim())?;
                Ok::<Value, QaError>(workspace["quiz"].clone())
            }
        };

        let start = format!("select public.start_course_quiz_pool({},1)", q(&run));
        let start_through_gate = |who: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let stmt = format!("{}{start}", gate("start_course_quiz_pool", "POST"));
            async move { db.actor(&who, &stmt).await }
        };

        assert_rejects_code(start_through_gate(&admin).await, "42501");
        assert_rejects_code(start_through_gate(&absent_teacher).await, "42501");
        assert_eq!(read(&learner).await?["questions"], json!([]));
        let opened: Value = serde_json::from_str(start_through_gate(&learner).await?.trim())?;
        assert_eq!(opened["attempt_number"], 1);
        let drawn = read(&learner).await?;
        assert_eq!(
            drawn["questions"].as_array().expect("drawn questions").len(),
            1
        );
        assert_eq!(drawn["pool"]["request_id"], opened["request_id"]);
        assert_eq!(read(&admin).await?["pool"]["request_id"], Value::Null);

        db.sql(&format!(
            "update private.installation_verified_licence set expires_at=now()-interval '1 second'\n      where installation_id={}",
            q(&installation),
        ))
        .await?;
        assert_eq!(read(&learner).await?["questions"], drawn["questions"]);
        assert_rejects_code(start_through_gate(&learner).await, "42501");
        assert_rejects_code(db.actor(&learner, &start).await, "42501");

        db.sql(&format!(
            "update private.installation_verified_licence set grace_until=now()-interval '1 second'\n      where installation_id={}",
            q(&installation),
        ))
        .await?;
        assert_rejects_code(read(&learner).await, "42501");

        println!(
            "PASS {edition} current pool draw access, read-only grace and expired licence"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn db_academy_course_quiz_pool() {
    if !qa::require_portal_test_mode("db_academy_course_quiz_pool") {
        return;
    }

    for edition in ["customer-self-hosted", "customer-managed"] {
        run_edition(edition)
            .await
            .expect("db_academy_course_quiz_pool failed");
    }
}
