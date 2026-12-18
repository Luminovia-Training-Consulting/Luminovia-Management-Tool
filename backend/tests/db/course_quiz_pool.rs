//! Ported from `scripts/course-quiz-pool-db-tests.mjs`.
//! Verifies candidate isolation, real randomized forms, draft recovery, and canonical attempt scoring.

use std::collections::BTreeSet;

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

#[tokio::test]
async fn db_course_quiz_pool() {
    if !qa::require_portal_test_mode("db_course_quiz_pool") {
        return;
    }

    with_default_test_database("course_quiz_pools", |db| async move {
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

        let users_values = [&admin, &teacher, &other_teacher, &learner]
            .iter()
            .map(|id| format!("({},{},now())", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "
    insert into auth.users(id,email,email_confirmed_at) values
    {users_values};
    insert into public.user_roles(user_id,role) values
      ({},'admin'), ({},'lecturer'), ({},'lecturer'), ({},'participant');
    insert into public.organisations(id,name) values
      ({},'Fictional teaching company'), ({},'Other fictional company');
    insert into public.course_templates(id,title) values ({},'Fictional course template');
    insert into public.course_runs(id,template_id,organisation_id,published) values
      ({},{},{},true), ({},{},{},true),
      ({},{},{},true);
    insert into public.course_sessions(course_run_id,starts_at,ends_at)
      values ({},now()-interval '2 hours',now()-interval '1 hour');
    insert into private.company_participant_link_requests(
      id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at
    ) values ({},{},{},{},
      (select luminovia_user_id from public.profiles where id={}),{},'accepted',now()+interval '1 day');
    insert into private.company_participant_memberships(
      organisation_id,user_id,status,link_request_id,invited_by,joined_at,version
    ) values ({},{},'active',{},{},now(),1);
    insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)
      values ({},{},'enrolled',{});
  ",
            q(&admin),
            q(&teacher),
            q(&other_teacher),
            q(&learner),
            q(&company),
            q(&other_company),
            q(&template),
            q(&run),
            q(&template),
            q(&company),
            q(&sibling),
            q(&template),
            q(&company),
            q(&foreign),
            q(&template),
            q(&other_company),
            q(&run),
            q(&request),
            q(&company),
            q(&admin),
            q(&random_uuid()),
            q(&learner),
            q(&learner),
            q(&company),
            q(&learner),
            q(&request),
            q(&admin),
            q(&run),
            q(&learner),
            q(&admin),
        ))
        .await?;

        for instructor in [&teacher, &other_teacher] {
            let job = random_uuid();
            db.sql(&format!(
                "
      insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms)
      values ({},{},'Fictional teaching job','Fictional company','online','filled',100,'EUR','fixed_total',100,'Training');
      insert into public.job_claims(job_id,lecturer_id,idempotency_key,amount,currency,rate_unit,total_amount,terms,terms_version)
      values ({},{},{},100,'EUR','fixed_total',100,'Training',1);
    ",
                q(&job),
                q(&run),
                q(&job),
                q(instructor),
                q(&random_uuid()),
            ))
            .await?;
        }

        for org in [&company, &other_company] {
            rpc(
                &db,
                &admin,
                "set_company_premium",
                &[q(org), "true".to_owned(), "0".to_owned(), q(&random_uuid())],
            )
            .await?;
        }

        let second_learner = random_uuid();
        let second_request = random_uuid();
        db.sql(&format!(
            "
    insert into auth.users(id,email,email_confirmed_at)
      values ({},{},now());
    insert into public.user_roles(user_id,role) values ({},'participant');
    insert into private.company_participant_link_requests(
      id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at
    ) select {},{},{},{},luminovia_user_id,id,'accepted',now()+interval '1 day'
      from public.profiles where id={};
    insert into private.company_participant_memberships(organisation_id,user_id,status,link_request_id,invited_by,joined_at)
      values ({},{},'active',{},{},now());
    insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)
      values ({},{},'enrolled',{});
  ",
            q(&second_learner),
            q(&format!("{second_learner}@example.invalid")),
            q(&second_learner),
            q(&second_request),
            q(&company),
            q(&admin),
            q(&random_uuid()),
            q(&second_learner),
            q(&company),
            q(&second_learner),
            q(&second_request),
            q(&admin),
            q(&run),
            q(&second_learner),
            q(&admin),
        ))
        .await?;

        let questions = [
            json!({
                "prompt": "Show the current directory",
                "options": ["pwd", "ls"],
                "correct": 0,
            }),
            json!({
                "prompt": "List directory entries",
                "options": ["pwd", "ls"],
                "correct": 1,
            }),
            json!({
                "prompt": "Print the beginning of a file",
                "options": ["head", "tail"],
                "correct": 0,
            }),
        ];
        let ids: Vec<String> = (0..questions.len()).map(|_| random_uuid()).collect();

        let bank_action = |who: &str, action: &str, payload: Value, version: i64, course: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let action = action.to_owned();
            let course = course.to_owned();
            async move {
                rpc(
                    &db,
                    &who,
                    "course_question_bank_action",
                    &[
                        q(&course),
                        q(&action),
                        q(&payload.to_string()),
                        version.to_string(),
                    ],
                )
                .await
            }
        };

        for (index, content) in questions.iter().enumerate() {
            bank_action(
                &teacher,
                "save",
                json!({
                    "id": ids[index],
                    "content": content,
                    "topic": "File systems",
                    "difficulty": "introductory",
                }),
                0,
                &run,
            )
            .await?;
        }

        let entries: Vec<Value> = ids
            .iter()
            .map(|question_id| json!({ "question_id": question_id, "revision": 1 }))
            .collect();
        let setup = json!({
            "entries": entries,
            "pass_percent": 80,
            "max_attempts": 2,
            "published": true,
            "shuffle": false,
            "draw_count": 2,
        });

        let read = |who: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let run = run.clone();
            async move { rpc(&db, &who, "course_workspace", &[q(&run)]).await }
        };
        let start = |who: &str, version: i64, course: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let course = course.to_owned();
            async move {
                rpc(
                    &db,
                    &who,
                    "start_course_quiz_pool",
                    &[q(&course), version.to_string()],
                )
                .await
            }
        };
        let submit = |request_id: &str, answers: Value, version: i64| {
            let db = db.clone();
            let learner = learner.clone();
            let run = run.clone();
            let request_id = request_id.to_owned();
            async move {
                rpc(
                    &db,
                    &learner,
                    "course_workspace_action",
                    &[
                        q(&run),
                        q("quiz_attempt"),
                        q(&json!({ "answers": answers, "request_id": request_id }).to_string()),
                        version.to_string(),
                    ],
                )
                .await
            }
        };
        let save_draft = |request_id: &str, answers: Value, revision: i64| {
            let db = db.clone();
            let learner = learner.clone();
            let run = run.clone();
            let request_id = request_id.to_owned();
            async move {
                rpc(
                    &db,
                    &learner,
                    "save_course_quiz_draft",
                    &[
                        q(&run),
                        "1".to_owned(),
                        "1".to_owned(),
                        q(&request_id),
                        revision.to_string(),
                        q(&answers.to_string()),
                    ],
                )
                .await
            }
        };

        let mut bad_draw_count = setup.clone();
        bad_draw_count["draw_count"] = json!(3);
        let err = bank_action(&teacher, "configure", bad_draw_count, 0, &run)
            .await
            .expect_err("expected 22023 for draw_count=3");
        assert!(err.matches("22023"), "expected 22023, got {err}");

        let mut bad_entries = setup.clone();
        let mut extra_entries = entries.clone();
        extra_entries.push(questions[0].clone());
        bad_entries["entries"] = Value::Array(extra_entries);
        let err = bank_action(&teacher, "configure", bad_entries, 0, &run)
            .await
            .expect_err("expected 22023 for malformed entry");
        assert!(err.matches("22023"), "expected 22023, got {err}");

        let mut bad_shuffle = setup.clone();
        bad_shuffle["shuffle"] = json!(true);
        let err = bank_action(&teacher, "configure", bad_shuffle, 0, &run)
            .await
            .expect_err("expected 22023 for shuffle=true with pool");
        assert!(err.matches("22023"), "expected 22023, got {err}");

        assert_eq!(
            bank_action(&teacher, "configure", setup.clone(), 0, &run).await?["version"],
            1
        );

        let staff = read(&teacher).await?["quiz"].clone();
        assert_eq!(
            staff["questions"].as_array().expect("staff questions").len(),
            3
        );
        assert_eq!(staff["questions"][0]["source"]["question_id"], ids[0]);
        assert_eq!(
            staff["pool"],
            json!({ "draw_count": 2, "request_id": null })
        );

        let unopened = read(&learner).await?["quiz"].clone();
        assert_eq!(unopened["questions"], json!([]));
        assert_eq!(
            unopened["pool"],
            json!({ "draw_count": 2, "request_id": null })
        );

        let err = start(&admin, 1, &run)
            .await
            .expect_err("expected 42501 for admin start_course_quiz_pool");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        let err = start(&learner, 2, &run)
            .await
            .expect_err("expected PT409 for version mismatch");
        assert!(err.matches("PT409"), "expected PT409, got {err}");

        let err = submit(&random_uuid(), json!([0, 0]), 1)
            .await
            .expect_err("expected PT409 for unopened attempt submit");
        assert!(err.matches("PT409"), "expected PT409, got {err}");

        let err = save_draft(&random_uuid(), json!([0, null]), 0)
            .await
            .expect_err("expected PT409 for unopened draft save");
        assert!(err.matches("PT409"), "expected PT409, got {err}");

        let (left_res, right_res) = tokio::join!(start(&learner, 1, &run), start(&learner, 1, &run));
        let left = left_res?;
        let right = right_res?;
        assert_eq!(left, right);
        assert_eq!(left["attempt_number"], 1);
        let left_req_id = left["request_id"].as_str().expect("left request_id");

        let opened = read(&learner).await?["quiz"].clone();
        assert_eq!(opened["pool"]["request_id"], left["request_id"]);
        let opened_questions = opened["questions"].as_array().expect("opened questions");
        assert_eq!(opened_questions.len(), 2);
        let prompts: BTreeSet<&str> = opened_questions
            .iter()
            .map(|q| q["prompt"].as_str().expect("prompt str"))
            .collect();
        assert_eq!(prompts.len(), 2);
        for question in opened_questions {
            let mut keys: Vec<&str> = question
                .as_object()
                .expect("question object")
                .keys()
                .map(String::as_str)
                .collect();
            keys.sort_unstable();
            assert_eq!(keys, vec!["options", "prompt"]);
        }
        assert_eq!(read(&learner).await?["quiz"]["questions"], opened["questions"]);
        assert_eq!(
            read(&teacher).await?["quiz"]["pool"]["request_id"],
            Value::Null
        );
        assert_eq!(read(&second_learner).await?["quiz"]["questions"], json!([]));

        let err = rpc(
            &db,
            &second_learner,
            "course_workspace_action",
            &[
                q(&run),
                q("quiz_attempt"),
                q(&json!({ "answers": [0, 0], "request_id": left_req_id }).to_string()),
                "1".to_owned(),
            ],
        )
        .await
        .expect_err("expected PT409 for second_learner using first learner's request_id");
        assert!(err.matches("PT409"), "expected PT409, got {err}");

        let independent = start(&second_learner, 1, &run).await?;
        assert_ne!(independent["request_id"], left["request_id"]);
        assert_eq!(
            read(&second_learner).await?["quiz"]["questions"]
                .as_array()
                .expect("second learner questions")
                .len(),
            2
        );

        db.sql(&format!(
            "update public.course_enrolments set status='removed' where course_run_id={} and user_id={}",
            q(&run),
            q(&second_learner),
        ))
        .await?;
        let err = read(&second_learner)
            .await
            .expect_err("expected 42501 reading removed learner workspace");
        assert!(err.matches("42501"), "expected 42501, got {err}");
        let err = start(&second_learner, 1, &run)
            .await
            .expect_err("expected 42501 starting removed learner pool");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        let correct = |items: &[Value]| -> Vec<i64> {
            items
                .iter()
                .map(|item| {
                    let prompt = item["prompt"].as_str().expect("item prompt");
                    questions
                        .iter()
                        .find(|q| q["prompt"].as_str() == Some(prompt))
                        .expect("matching question")["correct"]
                        .as_i64()
                        .expect("correct index")
                })
                .collect()
        };

        let wrong: Vec<i64> = correct(opened_questions).into_iter().map(|i| 1 - i).collect();
        let mut wrong_plus_null: Vec<Value> = wrong.iter().map(|&i| json!(i)).collect();
        wrong_plus_null.push(Value::Null);
        let err = save_draft(left_req_id, Value::Array(wrong_plus_null), 0)
            .await
            .expect_err("expected 22023 for oversized draft answers");
        assert!(err.matches("22023"), "expected 22023, got {err}");

        assert_eq!(
            save_draft(left_req_id, json!([wrong[0], null]), 0).await?,
            1
        );
        assert_eq!(
            read(&learner).await?["quiz"]["draft"]["answers"],
            json!([wrong[0], null])
        );
        assert_eq!(start(&learner, 1, &run).await?, left);
        assert_eq!(save_draft(left_req_id, json!(wrong), 1).await?, 2);

        let score = submit(left_req_id, json!(wrong), 1).await?;
        assert_eq!(score["score"], 0);
        assert_eq!(score["passed"], false);

        let used = read(&learner).await?["quiz"].clone();
        assert_eq!(used["attempts"], 1);
        assert_eq!(used["questions"], json!([]));
        assert_eq!(used["draft"], Value::Null);

        let next = start(&learner, 1, &run).await?;
        assert_eq!(next["attempt_number"], 2);
        assert_ne!(next["request_id"], left["request_id"]);
        let next_req_id = next["request_id"].as_str().expect("next request_id");

        let second = read(&learner).await?["quiz"].clone();
        assert_eq!(submit(left_req_id, json!(wrong), 1).await?, score);
        let second_questions = second["questions"].as_array().expect("second questions");
        assert_eq!(
            submit(next_req_id, json!(correct(second_questions)), 1).await?["score"],
            100
        );

        let err = start(&learner, 1, &run)
            .await
            .expect_err("expected PT409 after max_attempts exhausted");
        assert!(err.matches("PT409"), "expected PT409, got {err}");
        assert_eq!(read(&learner).await?["quiz"]["passed"], true);
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.course_quiz_pool_draws where run_id={} and user_id={}",
                q(&run),
                q(&learner),
            ))
            .await?,
            "2"
        );

        let err = db
            .sql("update private.course_quiz_pool_draws set positions=array[0,1]")
            .await
            .expect_err("expected 55000 on immutable draw update");
        assert!(err.matches("55000"), "expected 55000, got {err}");

        let err = db
            .actor(&learner, "select * from private.course_quiz_pool_draws")
            .await
            .expect_err("expected 42501 reading private.course_quiz_pool_draws");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        // Fixed quizzes and the old attempt shape continue to work without starting a draw.
        assert_eq!(
            bank_action(
                &teacher,
                "configure",
                json!({
                    "entries": entries,
                    "pass_percent": 80,
                    "max_attempts": 1,
                    "published": true,
                    "shuffle": false,
                }),
                1,
                &run,
            )
            .await?["version"],
            2
        );
        let fixed = read(&learner).await?["quiz"].clone();
        assert_eq!(fixed["pool"], Value::Null);
        let fixed_questions = fixed["questions"].as_array().expect("fixed questions");
        assert_eq!(fixed_questions.len(), 3);
        assert_eq!(
            submit(&random_uuid(), json!(correct(fixed_questions)), 2).await?["score"],
            100
        );
        let err = start(&learner, 1, &run)
            .await
            .expect_err("expected PT409 starting pool on fixed quiz");
        assert!(err.matches("PT409"), "expected PT409, got {err}");

        println!(
            "PASS immutable per-attempt draws, access boundaries, draft recovery, retry and fixed-quiz compatibility"
        );
        Ok(())
    })
    .await
    .expect("db_course_quiz_pool failed");
}
