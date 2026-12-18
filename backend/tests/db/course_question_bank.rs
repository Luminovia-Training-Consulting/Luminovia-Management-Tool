//! Ported from `scripts/course-question-bank-db-tests.mjs`.
//! Replays the real quiz and bank migrations with fictional organizations and current role scopes.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

async fn rpc(
    db: &TestDatabase,
    who: &str,
    name: &str,
    parameters: &[String],
) -> Result<Value, QaError> {
    db.actor_json(
        who,
        &format!("select to_jsonb(public.{name}({}))", parameters.join(",")),
    )
    .await
}

async fn bank(
    db: &TestDatabase,
    who: &str,
    course: &str,
    search: &str,
    archived: bool,
) -> Result<Value, QaError> {
    rpc(
        db,
        who,
        "course_question_bank",
        &[q(course), q(search), archived.to_string(), "0".to_owned()],
    )
    .await
}

async fn bank_action(
    db: &TestDatabase,
    who: &str,
    action: &str,
    payload: &Value,
    version: i64,
    course: &str,
) -> Result<Value, QaError> {
    rpc(
        db,
        who,
        "course_question_bank_action",
        &[
            q(course),
            q(action),
            q(&payload.to_string()),
            version.to_string(),
        ],
    )
    .await
}

async fn workspace(db: &TestDatabase, who: &str, run: &str) -> Result<Value, QaError> {
    rpc(db, who, "course_workspace", &[q(run)]).await
}

async fn attempt(
    db: &TestDatabase,
    learner: &str,
    run: &str,
    answers: &[Value],
    request_id: &str,
) -> Result<Value, QaError> {
    let payload = json!({ "answers": answers, "request_id": request_id }).to_string();
    rpc(
        db,
        learner,
        "course_workspace_action",
        &[q(run), q("quiz_attempt"), q(&payload), "1".to_owned()],
    )
    .await
}

async fn draft(
    db: &TestDatabase,
    who: &str,
    run: &str,
    request_id: &str,
    revision: i64,
    values: &Value,
    number: i64,
) -> Result<Value, QaError> {
    rpc(
        db,
        who,
        "save_course_quiz_draft",
        &[
            q(run),
            "1".to_owned(),
            number.to_string(),
            q(request_id),
            revision.to_string(),
            q(&values.to_string()),
        ],
    )
    .await
}

#[tokio::test]
async fn db_course_question_bank() {
    if !qa::require_portal_test_mode("db_course_question_bank") {
        return;
    }

    with_default_test_database("course_question_bank", |db| async move {
        let admin = random_uuid();
        let teacher = random_uuid();
        let other_teacher = random_uuid();
        let learner = random_uuid();
        let company = random_uuid();
        let other_company = random_uuid();
        let template = random_uuid();
        let run = random_uuid();
        let sibling = random_uuid();
        let foreign = random_uuid();
        let request = random_uuid();

        let user_values = [&admin, &teacher, &other_teacher, &learner]
            .iter()
            .map(|id| format!("({},{},now())", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "\n    insert into auth.users(id,email,email_confirmed_at) values\n    {user_values};\n    insert into public.user_roles(user_id,role) values\n      ({admin},'admin'), ({teacher},'lecturer'), ({other_teacher},'lecturer'), ({learner},'participant');\n    insert into public.organisations(id,name) values\n      ({company},'Fictional teaching company'), ({other_company},'Other fictional company');\n    insert into public.course_templates(id,title) values ({template},'Fictional course template');\n    insert into public.course_runs(id,template_id,organisation_id,published) values\n      ({run},{template},{company},true), ({sibling},{template},{company},true),\n      ({foreign},{template},{other_company},true);\n    insert into public.course_sessions(course_run_id,starts_at,ends_at)\n      values ({run},now()-interval '2 hours',now()-interval '1 hour');\n    insert into private.company_participant_link_requests(\n      id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at\n    ) values ({request},{company},{admin},{req_id},\n      (select luminovia_user_id from public.profiles where id={learner}),{learner},'accepted',now()+interval '1 day');\n    insert into private.company_participant_memberships(\n      organisation_id,user_id,status,link_request_id,invited_by,joined_at,version\n    ) values ({company},{learner},'active',{request},{admin},now(),1);\n    insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)\n      values ({run},{learner},'enrolled',{admin});\n  ",
            admin = q(&admin),
            teacher = q(&teacher),
            other_teacher = q(&other_teacher),
            learner = q(&learner),
            company = q(&company),
            other_company = q(&other_company),
            template = q(&template),
            run = q(&run),
            sibling = q(&sibling),
            foreign = q(&foreign),
            request = q(&request),
            req_id = q(&random_uuid()),
        ))
        .await?;

        for instructor in [&teacher, &other_teacher] {
            let job = random_uuid();
            db.sql(&format!(
                "\n      insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms)\n      values ({job},{run},'Fictional teaching job','Fictional company','online','filled',100,'EUR','fixed_total',100,'Training');\n      insert into public.job_claims(job_id,lecturer_id,idempotency_key,amount,currency,rate_unit,total_amount,terms,terms_version)\n      values ({job},{instructor},{idem},100,'EUR','fixed_total',100,'Training',1);\n    ",
                job = q(&job),
                run = q(&run),
                instructor = q(instructor),
                idem = q(&random_uuid()),
            ))
            .await?;
        }

        for org in [&company, &other_company] {
            rpc(
                &db,
                &admin,
                "set_company_premium",
                &[
                    q(org),
                    "true".to_owned(),
                    "0".to_owned(),
                    q(&random_uuid()),
                ],
            )
            .await?;
        }

        let id = random_uuid();
        let item = json!({
            "id": id,
            "topic": "File systems",
            "difficulty": "introductory",
            "content": {
                "prompt": "List a directory?",
                "options": ["ls", "pwd"],
                "correct": 0,
            },
        });
        let settings = json!({
            "entries": [{ "question_id": id, "revision": 1 }],
            "pass_percent": 80,
            "max_attempts": 1,
            "published": true,
            "shuffle": true,
        });

        let err = bank(&db, &learner, &run, "", false).await.unwrap_err();
        assert!(err.matches("42501"), "{err}");
        let err = bank(&db, &teacher, &sibling, "", false).await.unwrap_err();
        assert!(err.matches("42501"), "{err}");
        let err = db
            .actor(&learner, "select from private.course_bank_question_revisions")
            .await
            .unwrap_err();
        assert!(err.matches("42501"), "{err}");
        let err = bank_action(&db, &learner, "save", &item, 0, &run)
            .await
            .unwrap_err();
        assert!(err.matches("42501"), "{err}");

        let mut bad_item = item.clone();
        bad_item["content"]["correct"] = json!(2);
        let err = bank_action(&db, &teacher, "save", &bad_item, 0, &run)
            .await
            .unwrap_err();
        assert!(err.matches("22023"), "{err}");

        assert_eq!(
            bank_action(&db, &teacher, "save", &item, 0, &run).await?,
            json!({ "id": id, "version": 1 })
        );
        assert_eq!(
            bank_action(&db, &teacher, "save", &item, 0, &run).await?,
            json!({ "id": id, "version": 1 })
        );
        assert_eq!(
            bank(&db, &teacher, &run, "FILE SYS", false).await?["items"][0]["can_edit"],
            true
        );
        assert_eq!(
            bank(&db, &other_teacher, &run, "", false).await?["items"][0]["can_edit"],
            false
        );
        let err = bank_action(&db, &other_teacher, "save", &item, 1, &run)
            .await
            .unwrap_err();
        assert!(err.matches("42501"), "{err}");
        assert_eq!(
            bank(&db, &admin, &sibling, "", false).await?["items"][0]["id"],
            id
        );
        assert_eq!(
            bank(&db, &admin, &foreign, "", false).await?["items"],
            json!([])
        );
        let err = bank_action(&db, &admin, "configure", &settings, 0, &foreign)
            .await
            .unwrap_err();
        assert!(err.matches("PT409"), "{err}");

        let mut dup_settings = settings.clone();
        dup_settings["entries"] = json!([
            { "question_id": id, "revision": 1 },
            { "question_id": id, "revision": 1 },
        ]);
        let err = bank_action(&db, &teacher, "configure", &dup_settings, 0, &run)
            .await
            .unwrap_err();
        assert!(err.matches("22023"), "{err}");

        let manual = json!({
            "prompt": "Show the current directory?",
            "options": ["ls", "pwd"],
            "correct": 1,
        });
        let mut mixed_settings = settings.clone();
        mixed_settings["entries"] = json!([
            { "question_id": id, "revision": 1 },
            manual,
        ]);
        assert_eq!(
            bank_action(&db, &teacher, "configure", &mixed_settings, 0, &run).await?["version"],
            1
        );

        let staff_quiz = workspace(&db, &teacher, &run).await?["quiz"].clone();
        let learner_quiz = workspace(&db, &learner, &run).await?["quiz"].clone();
        let staff_questions = staff_quiz["questions"]
            .as_array()
            .ok_or_else(|| QaError::new("staff quiz questions must be array"))?;
        let expected_learner_questions: Vec<Value> = staff_questions
            .iter()
            .map(|entry| {
                json!({
                    "prompt": entry["prompt"],
                    "options": entry["options"],
                })
            })
            .collect();
        assert_eq!(
            learner_quiz["questions"],
            Value::Array(expected_learner_questions.clone())
        );
        let pinned = staff_questions
            .iter()
            .find(|entry| !entry["source"].is_null())
            .ok_or_else(|| QaError::new("expected pinned question with source"))?;
        assert_eq!(
            pinned["source"],
            json!({ "question_id": id, "revision": 1 })
        );

        // Competing editors cannot overwrite one another or alter already selected content.
        let mut item_a = item.clone();
        item_a["topic"] = json!("Version A");
        let mut item_b = item.clone();
        item_b["topic"] = json!("Version B");
        let (left, right) = tokio::join!(
            bank_action(&db, &teacher, "save", &item_a, 1, &run),
            bank_action(&db, &admin, "save", &item_b, 1, &sibling),
        );
        let outcomes = [left, right];
        assert_eq!(outcomes.iter().filter(|entry| entry.is_ok()).count(), 1);
        let rejected = outcomes
            .iter()
            .find_map(|entry| entry.as_ref().err())
            .ok_or_else(|| QaError::new("expected one concurrent save to fail"))?;
        assert!(rejected.matches("PT409"), "{rejected}");
        assert_eq!(
            bank(&db, &teacher, &run, "", false).await?["items"][0]["revision"],
            2
        );
        assert_eq!(
            workspace(&db, &learner, &run).await?["quiz"]["questions"],
            Value::Array(expected_learner_questions)
        );
        let err = bank_action(&db, &admin, "configure", &settings, 0, &sibling)
            .await
            .unwrap_err();
        assert!(err.matches("PT409"), "{err}");

        let answers: Vec<Value> = staff_questions
            .iter()
            .map(|entry| entry["correct"].clone())
            .collect();

        let attempt_id = random_uuid();
        let partial = json!([answers[0], Value::Null]);
        let err = draft(&db, &teacher, &run, &attempt_id, 0, &partial, 1)
            .await
            .unwrap_err();
        assert!(err.matches("42501"), "{err}");
        let err = draft(&db, &learner, &run, &attempt_id, 0, &json!([answers[0], 5]), 1)
            .await
            .unwrap_err();
        assert!(err.matches("22023"), "{err}");
        assert_eq!(
            draft(&db, &learner, &run, &attempt_id, 0, &partial, 1).await?,
            1
        );
        assert_eq!(
            draft(&db, &learner, &run, &attempt_id, 0, &partial, 1).await?,
            1
        );
        assert_eq!(
            workspace(&db, &learner, &run).await?["quiz"]["attempts"],
            0
        );
        assert_eq!(
            workspace(&db, &learner, &run).await?["quiz"]["draft"],
            json!({
                "revision": 1,
                "request_id": attempt_id,
                "answers": partial,
            })
        );
        assert_eq!(
            workspace(&db, &teacher, &run).await?["quiz"]["draft"],
            Value::Null
        );
        let err = draft(&db, &learner, &run, &random_uuid(), 0, &partial, 1)
            .await
            .unwrap_err();
        assert!(err.matches("PT409"), "{err}");
        let answers_val = Value::Array(answers.clone());
        let err = draft(&db, &learner, &run, &attempt_id, 0, &answers_val, 1)
            .await
            .unwrap_err();
        assert!(err.matches("PT409"), "{err}");
        assert_eq!(
            draft(&db, &learner, &run, &attempt_id, 1, &answers_val, 1).await?,
            2
        );

        let accepted = attempt(&db, &learner, &run, &answers, &attempt_id).await?;
        assert_eq!(accepted["score"], 100);
        assert_eq!(
            attempt(&db, &learner, &run, &answers, &attempt_id).await?,
            accepted
        );
        let err = attempt(&db, &learner, &run, &answers, &random_uuid())
            .await
            .unwrap_err();
        assert!(err.matches("22023"), "{err}");
        assert_eq!(
            workspace(&db, &learner, &run).await?["quiz"]["draft"],
            Value::Null
        );
        let err = draft(&db, &learner, &run, &attempt_id, 2, &answers_val, 1)
            .await
            .unwrap_err();
        assert!(err.matches("PT409"), "{err}");
        assert_eq!(
            db.sql("select count(*) from private.course_quiz_answer_drafts")
                .await?,
            "0"
        );

        // A current quiz may retain its own snapshot even after the bank row is archived.
        assert_eq!(
            bank_action(
                &db,
                &teacher,
                "set_archived",
                &json!({ "id": id, "archived": true }),
                2,
                &run,
            )
            .await?["version"],
            3
        );
        assert_eq!(
            bank(&db, &teacher, &run, "", false).await?["items"],
            json!([])
        );
        assert_eq!(
            bank(&db, &teacher, &run, "", true).await?["items"][0]["archived"],
            true
        );
        assert_eq!(
            bank_action(&db, &teacher, "configure", &settings, 1, &run).await?["version"],
            2
        );
        assert_eq!(
            bank_action(
                &db,
                &teacher,
                "set_archived",
                &json!({ "id": id, "archived": false }),
                3,
                &run,
            )
            .await?["version"],
            4
        );
        assert_eq!(
            bank(&db, &teacher, &run, "", false).await?["items"][0]["revision"],
            4
        );
        let err = bank_action(&db, &teacher, "configure", &settings, 1, &run)
            .await
            .unwrap_err();
        assert!(err.matches("PT409"), "{err}");
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.course_bank_question_revisions where question_id={}",
                q(&id)
            ))
            .await?,
            "4"
        );

        let err = db
            .sql(&format!(
                "update private.course_bank_question_revisions set topic='Force overwrite' where question_id={} and revision=1",
                q(&id)
            ))
            .await
            .unwrap_err();
        assert!(err.matches("55000"), "{err}");

        db.sql(&format!(
            "delete from public.user_roles where user_id={} and role='lecturer'",
            q(&teacher)
        ))
        .await?;
        let err = bank(&db, &teacher, &run, "", false).await.unwrap_err();
        assert!(err.matches("42501"), "{err}");
        let err = bank_action(
            &db,
            &teacher,
            "set_archived",
            &json!({ "id": id, "archived": true }),
            4,
            &run,
        )
        .await
        .unwrap_err();
        assert!(err.matches("42501"), "{err}");

        println!(
            "PASS question bank scope, validation, immutable revisions, competing authors, archive/restore, recoverable drafts and canonical quiz attempts"
        );
        Ok(())
    })
    .await
    .expect("db_course_question_bank failed");
}
