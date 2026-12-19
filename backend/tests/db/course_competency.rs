//! Ported from `scripts/course-competency-db-tests.mjs`.
//! Verify retained competency revisions, evidence lineage and real role checks with fictional actors.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

fn assert_rejects<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected error matching {pattern}"));
    assert!(err.matches(pattern), "expected {pattern}, got: {err}");
}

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

async fn read(
    db: &TestDatabase,
    who: &str,
    course: &str,
    target: Option<&str>,
) -> Result<Value, QaError> {
    rpc(
        db,
        who,
        "course_competencies",
        &[
            q(course),
            target.map(q).unwrap_or_else(|| "null".to_owned()),
            "0".to_owned(),
        ],
    )
    .await
}

async fn action(
    db: &TestDatabase,
    who: &str,
    course: &str,
    command: &str,
    payload: &Value,
    revision: i64,
) -> Result<Value, QaError> {
    rpc(
        db,
        who,
        "course_competency_action",
        &[
            q(course),
            q(command),
            q(&payload.to_string()),
            revision.to_string(),
        ],
    )
    .await
}

#[tokio::test]
async fn db_course_competencies() {
    if !qa::require_portal_test_mode("db_course_competencies") {
        return;
    }

    with_default_test_database("course_competencies", |db| async move {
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
            .into_iter()
            .map(|id| {
                let email = format!("{id}@example.invalid");
                format!("({},{},now())", q(id), q(&email))
            })
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "\n    insert into auth.users(id,email,email_confirmed_at) values\n    {users_values};\n    \
             insert into public.user_roles(user_id,role) values\n      \
             ({},'admin'), ({},'lecturer'), ({},'lecturer'), ({},'participant');\n    \
             insert into public.organisations(id,name) values\n      \
             ({},'Fictional teaching company'), ({},'Other fictional company');\n    \
             insert into public.course_templates(id,title) values ({},'Fictional course template');\n    \
             insert into public.course_runs(id,template_id,organisation_id,published) values\n      \
             ({},{},{},true), ({},{},{},true),\n      \
             ({},{},{},true);\n    \
             insert into public.course_sessions(course_run_id,starts_at,ends_at)\n      \
             values ({},now()-interval '2 hours',now()-interval '1 hour');\n    \
             insert into private.company_participant_link_requests(\n      \
             id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at\n    \
             ) values ({},{},{},{},\n      \
             (select luminovia_user_id from public.profiles where id={}),{},'accepted',now()+interval '1 day');\n    \
             insert into private.company_participant_memberships(\n      \
             organisation_id,user_id,status,link_request_id,invited_by,joined_at,version\n    \
             ) values ({},{},'active',{},{},now(),1);\n    \
             insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)\n      \
             values ({},{},'enrolled',{});\n  ",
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
                "\n      insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms)\n      \
                 values ({},{},'Fictional teaching job','Fictional company','online','filled',100,'EUR','fixed_total',100,'Training');\n      \
                 insert into public.job_claims(job_id,lecturer_id,idempotency_key,amount,currency,rate_unit,total_amount,terms,terms_version)\n      \
                 values ({},{},{},100,'EUR','fixed_total',100,'Training',1);\n    ",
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
        let beginner = random_uuid();
        let experienced = random_uuid();
        let competency_id = random_uuid();

        let framework = json!({
            "id": id,
            "content": {
                "title": "Command-line competency",
                "levels": [
                    { "id": beginner, "title": "Guided" },
                    { "id": experienced, "title": "Independent" },
                ],
                "competencies": [
                    { "id": competency_id, "code": "CLI", "title": "Navigate directories" },
                ],
            },
        });
        let pin = json!({ "framework_id": id, "framework_revision": 1 });
        let assessment = json!({
            "pin_revision": 1,
            "user_id": learner,
            "competency_id": competency_id,
            "level_id": beginner,
            "evidence_note": "Practised resolving directories with assistance",
            "include_quiz": true,
        });

        assert_eq!(
            read(&db, &learner, &run, None).await?["pinned_framework"],
            Value::Null
        );
        assert_rejects(read(&db, &teacher, &sibling, None).await, "42501");
        assert_rejects(read(&db, &learner, &run, Some(&admin)).await, "42501");
        assert_rejects(
            action(&db, &teacher, &run, "save_framework", &framework, 0).await,
            "42501",
        );
        assert_rejects(
            action(
                &db,
                &admin,
                &run,
                "save_framework",
                &json!({
                    "id": id,
                    "content": {
                        "title": framework["content"]["title"],
                        "levels": [framework["content"]["levels"][0]],
                        "competencies": framework["content"]["competencies"],
                    },
                }),
                0,
            )
            .await,
            "22023",
        );

        assert_eq!(
            action(&db, &admin, &run, "save_framework", &framework, 0).await?,
            json!({ "id": id, "revision": 1 })
        );
        assert_eq!(
            action(&db, &admin, &run, "save_framework", &framework, 0).await?,
            json!({ "id": id, "revision": 1 })
        );
        assert_eq!(
            read(&db, &admin, &sibling, None).await?["frameworks"][0]["id"],
            id
        );
        assert_eq!(
            read(&db, &admin, &foreign, None).await?["frameworks"],
            json!([])
        );
        assert_rejects(
            action(&db, &admin, &foreign, "pin", &pin, 0).await,
            "42501",
        );
        assert_eq!(
            action(&db, &admin, &run, "pin", &pin, 0).await?["revision"],
            1
        );
        assert_eq!(
            read(&db, &learner, &run, None).await?["pinned_framework"]["id"],
            id
        );
        assert_eq!(
            read(&db, &learner, &run, None).await?["frameworks"],
            json!([])
        );
        assert_eq!(
            read(&db, &learner, &run, None).await?["can_assess"],
            false
        );
        assert_rejects(
            action(
                &db,
                &learner,
                &run,
                "assess",
                &json!({
                    "pin_revision": assessment["pin_revision"],
                    "user_id": assessment["user_id"],
                    "competency_id": assessment["competency_id"],
                    "level_id": assessment["level_id"],
                    "evidence_note": assessment["evidence_note"],
                    "include_quiz": false,
                }),
                0,
            )
            .await,
            "42501",
        );
        assert_rejects(
            action(
                &db,
                &teacher,
                &run,
                "assess",
                &json!({
                    "pin_revision": assessment["pin_revision"],
                    "user_id": assessment["user_id"],
                    "competency_id": assessment["competency_id"],
                    "level_id": random_uuid(),
                    "evidence_note": assessment["evidence_note"],
                    "include_quiz": assessment["include_quiz"],
                }),
                0,
            )
            .await,
            "22023",
        );
        assert_rejects(
            action(
                &db,
                &teacher,
                &run,
                "assess",
                &json!({
                    "pin_revision": assessment["pin_revision"],
                    "user_id": admin,
                    "competency_id": assessment["competency_id"],
                    "level_id": assessment["level_id"],
                    "evidence_note": assessment["evidence_note"],
                    "include_quiz": assessment["include_quiz"],
                }),
                0,
            )
            .await,
            "42501",
        );
        assert_rejects(
            action(&db, &teacher, &run, "assess", &assessment, 0).await,
            "22023",
        );

        let quiz = json!({
            "questions": [
                { "prompt": "Working directory?", "options": ["ls", "pwd"], "correct": 1 },
            ],
            "pass_percent": 80,
            "max_attempts": 3,
            "published": true,
        });
        rpc(
            &db,
            &teacher,
            "course_workspace_action",
            &[
                q(&run),
                q("quiz_config"),
                q(&quiz.to_string()),
                "0".to_owned(),
            ],
        )
        .await?;
        let learner_attempt = rpc(
            &db,
            &learner,
            "course_workspace_action",
            &[
                q(&run),
                q("quiz_attempt"),
                q(&json!({ "answers": [1], "request_id": random_uuid() }).to_string()),
                "1".to_owned(),
            ],
        )
        .await?;
        assert_eq!(
            action(&db, &teacher, &run, "assess", &assessment, 0).await?["revision"],
            1
        );
        assert_eq!(
            action(&db, &teacher, &run, "assess", &assessment, 0).await?["revision"],
            1
        );

        let assignment = random_uuid();
        let attempt = random_uuid();
        let rubric_levels: Vec<Value> = [0, 8, 10]
            .into_iter()
            .map(|points| json!({ "label": points.to_string(), "points": points }))
            .collect();
        let rubric = json!([
            {
                "label": "Accuracy",
                "levels": rubric_levels,
            }
        ])
        .to_string();

        db.sql(&format!(
            "\n    insert into private.course_assignments(id,run_id,current_version,published_version)\n      \
             values ({},{},1,1);\n    \
             insert into private.course_assignment_definitions(assignment_id,version,title,instructions,due_at,max_attempts,rubric)\n      \
             values ({},1,'Fictional lab write-up','Attach work',now(),2,{});\n    \
             insert into private.course_assignment_attempts(id,assignment_id,assignment_version,user_id,attempt_no,file_name)\n      \
             values ({},{},1,{},1,'evidence.txt');\n    \
             insert into private.course_assignment_reviews(attempt_id,version,state,scores,feedback,private_note)\n      \
             values ({},1,'draft','[8]','','Private draft');\n  ",
            q(&assignment),
            q(&run),
            q(&assignment),
            q(&rubric),
            q(&attempt),
            q(&assignment),
            q(&learner),
            q(&attempt),
        ))
        .await?;

        let assignment_evidence = json!({
            "assignment_id": assignment,
            "attempt_id": attempt,
            "review_version": 2,
        });
        assert_eq!(
            read(&db, &teacher, &run, Some(&learner)).await?["assignment_options"],
            json!([])
        );
        assert_rejects(
            action(
                &db,
                &other_teacher,
                &run,
                "assess",
                &json!({
                    "pin_revision": assessment["pin_revision"],
                    "user_id": assessment["user_id"],
                    "competency_id": assessment["competency_id"],
                    "level_id": assessment["level_id"],
                    "evidence_note": assessment["evidence_note"],
                    "include_quiz": assessment["include_quiz"],
                    "assignment_evidence": assignment_evidence,
                }),
                1,
            )
            .await,
            "PT409",
        );
        db.sql(&format!(
            "insert into private.course_assignment_reviews(attempt_id,version,state,scores,feedback,private_note)\n    \
             values ({},2,'released','[8]','','Private note')",
            q(&attempt),
        ))
        .await?;

        let supported_assessment = json!({
            "assignment_id": assignment,
            "attempt_id": attempt,
            "review_version": 2,
            "title": "Fictional lab write-up",
            "score": 80.0,
        });
        assert_eq!(
            read(&db, &teacher, &run, Some(&learner)).await?["assignment_options"],
            json!([supported_assessment])
        );
        assert_eq!(
            read(&db, &learner, &run, None).await?["assignment_options"],
            json!([])
        );
        assert_rejects(
            action(
                &db,
                &other_teacher,
                &run,
                "assess",
                &json!({
                    "pin_revision": assessment["pin_revision"],
                    "user_id": assessment["user_id"],
                    "competency_id": assessment["competency_id"],
                    "level_id": assessment["level_id"],
                    "evidence_note": assessment["evidence_note"],
                    "include_quiz": assessment["include_quiz"],
                    "assignment_evidence": {
                        "assignment_id": assignment,
                        "attempt_id": random_uuid(),
                        "review_version": 2,
                    },
                }),
                1,
            )
            .await,
            "PT409",
        );
        assert_rejects(
            action(
                &db,
                &other_teacher,
                &run,
                "assess",
                &json!({
                    "pin_revision": assessment["pin_revision"],
                    "user_id": assessment["user_id"],
                    "competency_id": assessment["competency_id"],
                    "level_id": experienced,
                    "evidence_note": assessment["evidence_note"],
                    "include_quiz": assessment["include_quiz"],
                }),
                0,
            )
            .await,
            "PT409",
        );
        assert_eq!(
            action(
                &db,
                &other_teacher,
                &run,
                "assess",
                &json!({
                    "pin_revision": assessment["pin_revision"],
                    "user_id": assessment["user_id"],
                    "competency_id": assessment["competency_id"],
                    "level_id": experienced,
                    "evidence_note": "Navigated independently after practice",
                    "include_quiz": assessment["include_quiz"],
                    "assignment_evidence": assignment_evidence,
                }),
                1,
            )
            .await?["revision"],
            2
        );

        let learner_view = read(&db, &learner, &run, None).await?;
        assert_eq!(learner_view["decisions"][0]["level_title"], "Independent");
        assert_eq!(
            learner_view["decisions"][0]["quiz_evidence"]["id"],
            learner_attempt["id"]
        );
        assert_eq!(learner_view["decisions"][0]["quiz_evidence"]["score"], 100);
        assert_eq!(
            learner_view["decisions"][0]["assignment_evidence"],
            supported_assessment
        );
        assert_eq!(
            learner_view["decisions"][1]["assignment_evidence"],
            Value::Null
        );
        assert_eq!(learner_view["decisions"][1]["level_title"], "Guided");
        assert_eq!(learner_view["current_revisions"][&competency_id], 2);
        assert_eq!(
            read(&db, &teacher, &run, Some(&learner)).await?["decisions"],
            learner_view["decisions"]
        );
        assert_eq!(
            read(&db, &teacher, &run, None).await?["decisions"],
            json!([])
        );
        db.sql(&format!(
            "insert into private.course_assignment_reviews(attempt_id,version,state,scores,feedback,private_note)\n    \
             values ({},3,'released','[10]','','Private correction')",
            q(&attempt),
        ))
        .await?;
        assert_eq!(
            read(&db, &learner, &run, None).await?["decisions"],
            learner_view["decisions"]
        );
        assert_eq!(
            read(&db, &teacher, &run, Some(&learner)).await?["assignment_options"][0]["score"].as_f64(),
            Some(100.0)
        );
        assert_rejects(
            db.actor(&learner, "select * from private.lms_competency_decisions")
                .await,
            "42501",
        );

        let updated_framework = json!({
            "id": id,
            "content": {
                "title": "Updated framework",
                "levels": [
                    framework["content"]["levels"][0],
                    { "id": experienced, "title": "Confident" },
                ],
                "competencies": framework["content"]["competencies"],
            },
        });
        assert_eq!(
            action(&db, &admin, &sibling, "save_framework", &updated_framework, 1).await?
                ["revision"],
            2
        );
        assert_eq!(
            read(&db, &learner, &run, None).await?["pinned_framework"]["revision"],
            1
        );
        assert_eq!(
            action(
                &db,
                &admin,
                &run,
                "pin",
                &json!({ "framework_id": id, "framework_revision": 2 }),
                1,
            )
            .await?["revision"],
            2
        );
        let remapped = read(&db, &learner, &run, None).await?;
        assert_eq!(remapped["pinned_framework"]["revision"], 2);
        assert_eq!(remapped["decisions"][0]["level_title"], "Independent");
        assert_eq!(remapped["current_revisions"], json!({}));
        assert_rejects(
            action(&db, &teacher, &run, "assess", &assessment, 2).await,
            "PT409",
        );

        let archive = json!({ "id": id, "archived": true });
        assert_rejects(
            action(&db, &teacher, &run, "archive_framework", &archive, 2).await,
            "42501",
        );
        assert_eq!(
            action(&db, &admin, &run, "archive_framework", &archive, 2).await?["revision"],
            3
        );
        assert_eq!(
            action(&db, &admin, &run, "archive_framework", &archive, 2).await?["revision"],
            3
        );
        assert_rejects(
            action(&db, &admin, &run, "save_framework", &updated_framework, 3).await,
            "42501",
        );
        assert_rejects(
            action(
                &db,
                &admin,
                &run,
                "pin",
                &json!({ "framework_id": id, "framework_revision": 3 }),
                2,
            )
            .await,
            "42501",
        );
        assert_eq!(
            read(&db, &admin, &run, None).await?["frameworks"][0]["archived"],
            true
        );
        assert_eq!(
            read(&db, &learner, &run, None).await?["pinned_framework"]["revision"],
            2
        );
        assert_eq!(
            action(
                &db,
                &admin,
                &run,
                "archive_framework",
                &json!({ "id": id, "archived": false }),
                3,
            )
            .await?["revision"],
            4
        );
        assert_eq!(
            read(&db, &admin, &run, None).await?["frameworks"][0]["archived"],
            false
        );

        let exam_questions = json!([{ "prompt": "Explain the route.", "max_points": 10 }]);
        db.sql(&format!(
            "insert into private.course_text_exam_versions (run_id,revision,title,opens_at,closes_at,questions,pass_percent,published_at)\n      \
             values ({},1,'Fictional text evidence',now()-interval '2 hours',now()-interval '1 hour',\n        \
             {},50,now()-interval '2 hours');\n    \
             insert into private.course_text_exam_attempts (run_id,exam_revision,learner_id,revision,answers,submitted_at)\n      \
             values ({},1,{},1,'[\"Private exam answer\"]',now()-interval '1 hour');\n    \
             insert into private.course_text_exam_reviews (run_id,exam_revision,learner_id,revision,points,feedback,released_at)\n      \
             values ({},1,{},1,'[7]','Private review feedback',null);",
            q(&run),
            q(&exam_questions.to_string()),
            q(&run),
            q(&learner),
            q(&run),
            q(&learner),
        ))
        .await?;

        let assess_exam = |revision: i64, expected: i64| {
            let db = db.clone();
            let teacher = teacher.clone();
            let run = run.clone();
            let payload = json!({
                "pin_revision": 2,
                "user_id": assessment["user_id"],
                "competency_id": assessment["competency_id"],
                "level_id": assessment["level_id"],
                "evidence_note": assessment["evidence_note"],
                "include_quiz": false,
                "text_exam_evidence": { "exam_revision": 1, "review_revision": revision },
            });
            async move { action(&db, &teacher, &run, "assess", &payload, expected).await }
        };

        assert_eq!(
            read(&db, &teacher, &run, Some(&learner)).await?["text_exam_option"],
            Value::Null
        );
        assert_rejects(assess_exam(1, 0).await, "PT409");
        db.sql(&format!(
            "update private.course_text_exam_reviews set released_at=now()\n    \
             where run_id={} and learner_id={} and revision=1",
            q(&run),
            q(&learner),
        ))
        .await?;
        let exam_evidence =
            read(&db, &teacher, &run, Some(&learner)).await?["text_exam_option"].clone();
        assert_eq!(
            exam_evidence,
            json!({
                "exam_revision": 1,
                "review_revision": 1,
                "title": "Fictional text evidence",
                "score": 7,
                "max_points": 10,
            })
        );
        assert_eq!(assess_exam(1, 0).await?["revision"], 1);
        let learner_evidence = read(&db, &learner, &run, None).await?;
        assert_eq!(learner_evidence["text_exam_option"], Value::Null);
        assert_eq!(
            learner_evidence["decisions"][0]["text_exam_evidence"],
            exam_evidence
        );
        assert!(!learner_evidence.to_string().contains("Private review"));

        let second_page = rpc(
            &db,
            &learner,
            "course_competencies",
            &[q(&run), "null".to_owned(), "50".to_owned()],
        )
        .await?;
        assert_eq!(second_page["decisions"], json!([]));
        assert_eq!(second_page["has_more"], false);
        assert_rejects(
            db.sql("update private.lms_competency_decisions set evidence_note='Force overwrite'")
                .await,
            "55000",
        );
        db.sql(&format!(
            "update public.course_enrolments set status='removed' where course_run_id={} and user_id={}",
            q(&run),
            q(&learner),
        ))
        .await?;
        assert_rejects(read(&db, &learner, &run, None).await, "42501");
        assert_rejects(read(&db, &teacher, &run, Some(&learner)).await, "42501");

        println!(
            "PASS competency authoring, scoped pins, learner evidence, idempotent corrections and retained revision history"
        );
        Ok(())
    })
    .await
    .expect("db_course_competencies failed");
}
