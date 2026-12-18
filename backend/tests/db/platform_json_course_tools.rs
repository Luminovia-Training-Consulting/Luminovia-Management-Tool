//! Ported from `scripts/platform-json-course-tools-db-tests.mjs`.
//! Exercises course-tool plans through the real dispatcher and native staff transitions.

use serde_json::{Value, json};
use std::sync::Arc;

use crate::qa::{
    self, QaError,
    db::{TestDatabase, q, with_default_test_database},
    takeover::takeover_lecturer_fixtures,
    util::random_uuid,
};

fn assert_rejects_with(res: Result<impl std::fmt::Debug, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching {pattern}"));
    assert!(
        err.matches(pattern),
        "expected error matching '{pattern}', got: {err}"
    );
}

fn read_op(kind: &str, run: &str) -> Value {
    json!({ "key": kind, "action": "read", "kind": kind, "id": run })
}

fn update_op(kind: &str, run: &str, revision: &Value, values: Value) -> Value {
    json!({
        "key": kind,
        "action": "update",
        "kind": kind,
        "id": run,
        "revision": revision,
        "values": values,
    })
}

async fn run_plan(
    db: &TestDatabase,
    who: &str,
    operations: &[Value],
    apply: bool,
    request: &str,
) -> Result<Value, QaError> {
    let body = json!({
        "format": "luminovia.platform.plan",
        "version": 1,
        "operations": operations,
    });
    let stmt = format!(
        "\n      set local request.path='/rpc/platform_json_plan';\n      set local request.method='POST';\n      select public.require_portal_access();\n      select public.platform_json_plan({},{},{apply})\n    ",
        q(&body.to_string()),
        q(request),
    );
    db.actor_json(who, &stmt).await
}

#[tokio::test]
async fn db_platform_json_course_tools() {
    if !qa::require_portal_test_mode("db_platform_json_course_tools") {
        return;
    }

    with_default_test_database(
        "platform_json_course_tools",
        |db: Arc<TestDatabase>| async move {
            let admin = random_uuid();
            let teacher = random_uuid();
            let learner = random_uuid();
            let company = random_uuid();
            let outline = random_uuid();
            let version = random_uuid();
            let teacher_name = "Fictional instructor for course tools";

            db.sql(&format!(
                "\n    insert into auth.users(id) values ({}),({}),({});\n    insert into public.user_roles(user_id,role) values\n      ({},'admin'),({},'management'),({},'lecturer'),({},'participant');\n    update public.profiles set display_name={} where id={};\n    insert into public.organisations(id,name) values ({},'Fictional course tools company');\n  ",
                q(&admin),
                q(&teacher),
                q(&learner),
                q(&admin),
                q(&teacher),
                q(&teacher),
                q(&learner),
                q(teacher_name),
                q(&teacher),
                q(&company),
            ))
            .await?;

            takeover_lecturer_fixtures(&db, &[&teacher], true).await?;
            db.actor(
                &admin,
                &format!(
                    "select public.set_company_premium({},true,0,{})",
                    q(&company),
                    q(&random_uuid())
                ),
            )
            .await?;

            let start = "2064-05-01T10:00:00+02:00";
            let end = "2064-05-01T12:30:00+02:00";
            let course_package = json!({
                "format": "luminovia.course",
                "version": 1,
                "course": { "title": "Fictional course tools source" },
                "run": {
                    "time_zone": "Europe/Berlin",
                    "delivery_type": "online",
                    "sessions": [{ "starts_at": start, "ends_at": end }],
                },
                "offer": {
                    "linked_course": true,
                    "audience": "marketplace",
                    "terms": "Fictional assignment terms",
                    "requires_contract": false,
                    "pricing": {
                        "basis": "gross",
                        "amount": 350,
                        "total_amount": 350,
                        "currency": "EUR",
                        "rate_unit": "fixed_total",
                        "platform_percent": 50,
                    },
                    "assignee": { "display_name": teacher_name },
                },
            });
            let assigned = db
                .actor_json(
                    &admin,
                    &format!(
                        "select public.import_course_json({},{},{}::jsonb,true)",
                        q(&random_uuid()),
                        q(&company),
                        q(&course_package.to_string()),
                    ),
                )
                .await?;
            let run = assigned["course_run_id"]
                .as_str()
                .ok_or_else(|| QaError::new("import_course_json missing course_run_id"))?
                .to_owned();

            let sha = "a".repeat(64);
            let obj_path = format!("fixture/{version}");
            db.sql(&format!(
                "\n    insert into private.course_readiness_settings(course_run_id,meeting_url,instructions)\n      values ({},'https://meet.example.invalid/private-topic','Existing confidential course instructions');\n    insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)\n      values ({},{},{},'personal','material','Fictional plan.pdf','application/pdf',10,'clean',{});\n    insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256)\n      values ({},{},{},{},1,{},'Fictional plan.pdf','application/pdf',10,'clean',{});\n    update public.documents set current_version_id={} where id={};\n  ",
                q(&run),
                q(&outline),
                q(&teacher),
                q(&teacher),
                q(&random_uuid()),
                q(&version),
                q(&outline),
                q(&teacher),
                q(&random_uuid()),
                q(&obj_path),
                q(&sha),
                q(&version),
                q(&outline),
            ))
            .await?;

            let readiness = "course_readiness";
            let teaching_outline = "course_teaching_outline";
            let exam = "course_exam_configuration";
            let quiz = "course_quiz_draft";

            assert_rejects_with(
                run_plan(&db, &learner, &[read_op(readiness, &run)], true, &random_uuid()).await,
                "42501",
            );

            let initial_reads = [
                read_op(readiness, &run),
                read_op(teaching_outline, &run),
                read_op(exam, &run),
                read_op(quiz, &run),
            ];
            let initial = run_plan(&db, &admin, &initial_reads, true, &random_uuid()).await?;
            let results = initial["results"]
                .as_array()
                .ok_or_else(|| QaError::new("expected initial.results array"))?;
            let ready_before = &results[0];
            let outline_before = &results[1];
            let exam_before = &results[2];
            let quiz_before = &results[3];

            assert_eq!(ready_before["values"].get("meeting_url"), None);
            assert_eq!(ready_before["values"].get("instructions"), None);
            assert_eq!(outline_before["editable"], json!([]));
            assert_eq!(exam_before["values"].get("results"), None);
            assert_eq!(
                quiz_before["values"]["questions"]
                    .as_array()
                    .map(Vec::len),
                Some(0)
            );

            assert_rejects_with(
                run_plan(
                    &db,
                    &admin,
                    &[update_op(
                        teaching_outline,
                        &run,
                        &outline_before["revision"],
                        json!({ "version_id": version }),
                    )],
                    true,
                    &random_uuid(),
                )
                .await,
                "42501",
            );

            let messages = db.sql("select count(*) from public.notifications").await?;
            let quiz_values = json!({
                "questions": [
                    { "prompt": "Which number is even?", "options": ["3", "4"], "correct": 1 },
                ],
                "pass_percent": 65,
                "max_attempts": 2,
            });
            let edit = [
                update_op(
                    readiness,
                    &run,
                    &ready_before["revision"],
                    json!({
                        "materials_required": false,
                        "preparation_deadline": "2064-04-29T08:00:00Z",
                    }),
                ),
                update_op(
                    exam,
                    &run,
                    &exam_before["revision"],
                    json!({
                        "schedule": {
                            "title": "Fictional course exam",
                            "visible_from": start,
                            "starts_at": start,
                            "ends_at": end,
                            "pass_percent": 60,
                        },
                    }),
                ),
                update_op(quiz, &run, &quiz_before["revision"], quiz_values.clone()),
            ];
            let request = random_uuid();
            let preview = run_plan(&db, &admin, &edit, false, &request).await?;
            assert_eq!(preview["results"][0]["values"]["materials_required"], json!(false));
            assert_eq!(preview["results"][1]["values"]["required"], json!(true));
            assert_eq!(preview["results"][2]["values"]["published"], json!(false));
            assert_eq!(
                run_plan(&db, &admin, &initial_reads, true, &random_uuid()).await?,
                initial
            );
            assert_eq!(
                db.sql("select count(*) from public.notifications").await?,
                messages
            );

            let saved = run_plan(&db, &admin, &edit, true, &request).await?;
            assert_eq!(run_plan(&db, &admin, &edit, true, &request).await?, saved);
            assert_eq!(
                db.sql(&format!(
                    "select meeting_url from private.course_readiness_settings where course_run_id={}",
                    q(&run)
                ))
                .await?,
                "https://meet.example.invalid/private-topic"
            );
            assert_eq!(
                db.sql(&format!(
                    "select instructions from private.course_readiness_settings where course_run_id={}",
                    q(&run)
                ))
                .await?,
                "Existing confidential course instructions"
            );
            assert_eq!(
                db.sql("select count(*) from private.course_quiz_attempts")
                    .await?,
                "0"
            );
            assert_eq!(
                db.sql("select count(*) from private.course_exam_results")
                    .await?,
                "0"
            );

            assert_rejects_with(
                run_plan(
                    &db,
                    &admin,
                    &[update_op(
                        exam,
                        &run,
                        &exam_before["revision"],
                        json!({ "required": false }),
                    )],
                    true,
                    &random_uuid(),
                )
                .await,
                "PT409",
            );
            assert_rejects_with(
                run_plan(
                    &db,
                    &admin,
                    &[update_op(
                        quiz,
                        &run,
                        &saved["results"][2]["revision"],
                        json!({ "published": true }),
                    )],
                    true,
                    &random_uuid(),
                )
                .await,
                "22023",
            );

            let teacher_outline = run_plan(
                &db,
                &teacher,
                &[read_op(teaching_outline, &run)],
                true,
                &random_uuid(),
            )
            .await?["results"][0]
                .clone();
            assert_eq!(teacher_outline["values"]["can_update"], json!(true));
            assert_eq!(teacher_outline["editable"], json!(["version_id"]));
            let linked_outline = run_plan(
                &db,
                &teacher,
                &[update_op(
                    teaching_outline,
                    &run,
                    &teacher_outline["revision"],
                    json!({ "version_id": version }),
                )],
                true,
                &random_uuid(),
            )
            .await?;
            assert_eq!(linked_outline["results"][0]["revision"], json!("1"));
            let outline_read = run_plan(
                &db,
                &admin,
                &[read_op(teaching_outline, &run)],
                true,
                &random_uuid(),
            )
            .await?["results"][0]
                .clone();
            assert_eq!(
                outline_read["values"]["outlines"][0]["document"]["version_id"],
                json!(version)
            );
            assert_eq!(
                outline_read["values"]["outlines"][0]["document"].get("object_path"),
                None
            );
            assert_rejects_with(
                run_plan(
                    &db,
                    &teacher,
                    &[update_op(
                        teaching_outline,
                        &run,
                        &teacher_outline["revision"],
                        json!({ "version_id": version }),
                    )],
                    true,
                    &random_uuid(),
                )
                .await,
                "PT409",
            );

            let mut publish_quiz = quiz_values
                .as_object()
                .ok_or_else(|| QaError::new("quiz_values must be object"))?
                .clone();
            publish_quiz.insert("published".to_owned(), json!(true));
            let saved_quiz_rev = saved["results"][2]["revision"]
                .as_str()
                .ok_or_else(|| QaError::new("saved quiz revision missing"))?;
            db.actor(
                &admin,
                &format!(
                    "select public.course_workspace_action({},'quiz_config',\n    {}::jsonb,{})",
                    q(&run),
                    q(&Value::Object(publish_quiz).to_string()),
                    q(saved_quiz_rev),
                ),
            )
            .await?;

            let published = run_plan(
                &db,
                &admin,
                &[read_op(quiz, &run)],
                true,
                &random_uuid(),
            )
            .await?["results"][0]
                .clone();
            assert_eq!(published["editable"], json!([]));
            assert_rejects_with(
                run_plan(
                    &db,
                    &admin,
                    &[update_op(
                        quiz,
                        &run,
                        &published["revision"],
                        json!({ "max_attempts": 1 }),
                    )],
                    true,
                    &random_uuid(),
                )
                .await,
                "PT409",
            );
            assert_eq!(
                run_plan(&db, &admin, &[read_op(quiz, &run)], true, &random_uuid()).await?
                    ["results"][0]["values"]["published"],
                json!(true)
            );

            let curriculum = "course_curriculum_draft";
            let initial_curriculum = run_plan(
                &db,
                &admin,
                &[read_op(curriculum, &run)],
                true,
                &random_uuid(),
            )
            .await?["results"][0]
                .clone();
            assert_eq!(initial_curriculum["revision"], json!("0:0"));

            let authored = json!({
                "content": {
                    "modules": [
                        {
                            "id": random_uuid(),
                            "title": "First module",
                            "description": "Course introduction",
                            "lessons": [
                                {
                                    "id": random_uuid(),
                                    "title": "First lesson",
                                    "objectives": "Follow the fictional exercise",
                                    "duration_minutes": 30,
                                    "body": {
                                        "type": "doc",
                                        "content": [
                                            {
                                                "type": "paragraph",
                                                "content": [{ "type": "text", "text": "Complete the exercise." }],
                                            },
                                        ],
                                    },
                                    "blocks": [
                                        {
                                            "id": random_uuid(),
                                            "kind": "practice",
                                            "title": "Exercise",
                                            "text": "Try the example.",
                                            "answer": "Review the example.",
                                        },
                                    ],
                                },
                            ],
                        },
                    ],
                },
            });
            let save_draft = update_op(
                curriculum,
                &run,
                &initial_curriculum["revision"],
                authored.clone(),
            );
            let preview_draft = run_plan(
                &db,
                &admin,
                std::slice::from_ref(&save_draft),
                false,
                &random_uuid(),
            )
            .await?;
            assert_eq!(preview_draft["results"][0]["revision"], json!("0:1"));
            assert_eq!(
                run_plan(
                    &db,
                    &admin,
                    &[read_op(curriculum, &run)],
                    true,
                    &random_uuid(),
                )
                .await?["results"][0],
                initial_curriculum
            );

            let saved_draft =
                run_plan(&db, &admin, &[save_draft], true, &random_uuid()).await?;
            assert_eq!(saved_draft["results"][0]["revision"], json!("0:1"));
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.course_content_revisions where course_run_id={}",
                    q(&run)
                ))
                .await?,
                "0"
            );
            db.actor(
                &admin,
                &format!(
                    "select public.course_content_action({},'request_review','{{\"published_version\":0,\"draft_version\":1}}'::jsonb)",
                    q(&run)
                ),
            )
            .await?;
            let pending_draft = run_plan(
                &db,
                &admin,
                &[read_op(curriculum, &run)],
                true,
                &random_uuid(),
            )
            .await?["results"][0]
                .clone();
            assert_eq!(pending_draft["editable"], json!([]));
            assert_eq!(pending_draft["values"]["review_state"], json!("requested"));
            assert_rejects_with(
                run_plan(
                    &db,
                    &admin,
                    &[update_op(
                        curriculum,
                        &run,
                        &pending_draft["revision"],
                        authored,
                    )],
                    true,
                    &random_uuid(),
                )
                .await,
                "PT409",
            );

            Ok(())
        },
    )
    .await
    .expect("db_platform_json_course_tools failed");
}
