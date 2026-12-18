//! Ported from `scripts/academy-question-bank-db-tests.mjs`.
//! Check both dedicated editions through the real request gate and the direct RPC.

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
    assert!(
        err.matches(pattern),
        "expected error matching '{pattern}', got: {err}"
    );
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

async fn read_bank(
    db: &TestDatabase,
    who: &str,
    run: &str,
    method: &str,
) -> Result<Value, QaError> {
    db.actor_json(
        who,
        &format!(
            "{}select public.course_question_bank({})",
            gate("course_question_bank", method),
            q(run),
        ),
    )
    .await
}

fn bank_command(run: &str, action: &str, payload: &Value, version: i64) -> String {
    format!(
        "select public.course_question_bank_action({},{},{},{version})",
        q(run),
        q(action),
        q(&payload.to_string()),
    )
}

async fn write_bank(
    db: &TestDatabase,
    admin: &str,
    run: &str,
    action: &str,
    payload: &Value,
    version: i64,
) -> Result<Value, QaError> {
    db.actor_json(
        admin,
        &format!(
            "{}{}",
            gate("course_question_bank_action", "POST"),
            bank_command(run, action, payload, version),
        ),
    )
    .await
}

fn quiz_draft_sql(run: &str, attempt_id: &str, version: i64, answers: &Value) -> String {
    format!(
        "select public.save_course_quiz_draft({},1,1,{},{version},{})",
        q(run),
        q(attempt_id),
        q(&answers.to_string()),
    )
}

async fn read_draft(db: &TestDatabase, learner: &str, run: &str) -> Result<Value, QaError> {
    let workspace = db
        .actor_json(
            learner,
            &format!(
                "{}select public.course_workspace({})",
                gate("course_workspace", "GET"),
                q(run),
            ),
        )
        .await?;
    Ok(workspace["quiz"]["draft"].clone())
}

async fn run_edition(edition: &str) -> Result<(), QaError> {
    let edition_owned = edition.to_owned();
    with_default_test_database("academy_question_bank", move |db| async move {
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

        let question = json!({
            "id": id,
            "topic": "Fictional topic",
            "difficulty": "intermediate",
            "content": { "prompt": "Select option B", "options": ["A", "B"], "correct": 1 },
        });

        assert_rejects(read_bank(&db, &absent_teacher, &run, "POST").await, "42501");
        assert_eq!(read_bank(&db, &admin, &run, "GET").await?["items"], json!([]));
        assert_eq!(
            write_bank(&db, &admin, &run, "save", &question, 0).await?["version"],
            1
        );
        assert_eq!(
            read_bank(&db, &admin, &run, "POST").await?["items"][0]["can_edit"],
            true
        );

        let policy = json!({
            "entries": [{ "question_id": id, "revision": 1 }],
            "pass_percent": 80,
            "max_attempts": 3,
            "published": true,
            "shuffle": false,
        });
        assert_eq!(
            write_bank(&db, &admin, &run, "configure", &policy, 0).await?["version"],
            1
        );
        assert_eq!(
            db.sql(&format!(
                "select questions->0->>'prompt' from private.course_quiz_versions where run_id={}",
                q(&run),
            ))
            .await?,
            "Select option B"
        );

        let attempt_id = random_uuid();
        assert_eq!(
            db.actor(
                &learner,
                &format!(
                    "{}{}",
                    gate("save_course_quiz_draft", "POST"),
                    quiz_draft_sql(&run, &attempt_id, 0, &json!([1])),
                ),
            )
            .await?
            .trim(),
            "1"
        );
        assert_eq!(
            read_draft(&db, &learner, &run).await?,
            json!({
                "request_id": attempt_id,
                "revision": 1,
                "answers": [1],
            })
        );

        db.sql(&format!(
            "update private.installation_verified_licence set expires_at=now()-interval '1 second'
      where installation_id={}",
            q(&installation),
        ))
        .await?;
        assert_eq!(
            read_bank(&db, &admin, &run, "POST").await?["items"][0]["can_edit"],
            false
        );
        assert_rejects(
            write_bank(&db, &admin, &run, "save", &question, 1).await,
            "42501",
        );
        assert_rejects(
            db.actor(&admin, &bank_command(&run, "configure", &policy, 1))
                .await,
            "42501",
        );
        assert_eq!(read_draft(&db, &learner, &run).await?["revision"], 1);
        assert_rejects(
            db.actor(
                &learner,
                &format!(
                    "{}{}",
                    gate("save_course_quiz_draft", "POST"),
                    quiz_draft_sql(&run, &attempt_id, 1, &json!([0])),
                ),
            )
            .await,
            "42501",
        );
        assert_rejects(
            db.actor(&learner, &quiz_draft_sql(&run, &attempt_id, 1, &json!([0])))
                .await,
            "42501",
        );

        db.sql(&format!(
            "update private.installation_verified_licence set grace_until=now()-interval '1 second'
      where installation_id={}",
            q(&installation),
        ))
        .await?;
        assert_rejects(read_bank(&db, &admin, &run, "POST").await, "42501");
        assert_rejects(
            db.actor(&admin, &format!("select public.course_question_bank({})", q(&run)))
                .await,
            "42501",
        );

        println!(
            "PASS {edition} question-bank and answer draft active, grace and expired rights"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn db_academy_question_bank() {
    if !qa::require_portal_test_mode("db_academy_question_bank") {
        return;
    }

    for edition in ["customer-self-hosted", "customer-managed"] {
        run_edition(edition)
            .await
            .unwrap_or_else(|err| panic!("db_academy_question_bank ({edition}) failed: {err}"));
    }
}
