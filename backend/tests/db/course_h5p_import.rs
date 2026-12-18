//! Ported from `scripts/course-h5p-import-db-tests.mjs`.
//! Verify licensed H5P provenance through bank revisions, scoped quizzes and canonical scoring.

use std::collections::HashSet;

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::contracts::{assert_zod_schema, ecma_regex_matches};
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

fn assert_err_code(res: Result<impl std::fmt::Debug, QaError>, code: &str) {
    let err = res.expect_err(&format!("expected error matching {code}"));
    assert!(err.matches(code), "expected {code}, got {err}");
}

fn validate_course_xapi_archive(archive: &Value) -> Result<(), QaError> {
    assert_zod_schema("courseXapiArchiveSchema", archive)?;
    let statements = archive["statements"]
        .as_array()
        .ok_or_else(|| QaError::new("expected statements array"))?;
    let ids: HashSet<&str> = statements
        .iter()
        .filter_map(|row| row["id"].as_str())
        .collect();
    if ids.len() != statements.len() {
        return Err(QaError::new("Statement IDs must be unique"));
    }
    Ok(())
}

#[tokio::test]
async fn db_course_h5p_import() {
    if !qa::require_portal_test_mode("db_course_h5p_import") {
        return;
    }

    with_default_test_database(
        "course_hfivep_import",
        |db: std::sync::Arc<TestDatabase>| async move {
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
                "
    insert into auth.users(id,email,email_confirmed_at) values
    {user_values};
    insert into public.user_roles(user_id,role) values
      ({adm},'admin'), ({tch},'lecturer'), ({oth_tch},'lecturer'), ({lrn},'participant');
    insert into public.organisations(id,name) values
      ({cmp},'Fictional teaching company'), ({oth_cmp},'Other fictional company');
    insert into public.course_templates(id,title) values ({tpl},'Fictional course template');
    insert into public.course_runs(id,template_id,organisation_id,published) values
      ({run},{tpl},{cmp},true), ({sib},{tpl},{cmp},true),
      ({frg},{tpl},{oth_cmp},true);
    insert into public.course_sessions(course_run_id,starts_at,ends_at)
      values ({run},now()-interval '2 hours',now()-interval '1 hour');
    insert into private.company_participant_link_requests(
      id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at
    ) values ({req},{cmp},{adm},{req_id},
      (select luminovia_user_id from public.profiles where id={lrn}),{lrn},'accepted',now()+interval '1 day');
    insert into private.company_participant_memberships(
      organisation_id,user_id,status,link_request_id,invited_by,joined_at,version
    ) values ({cmp},{lrn},'active',{req},{adm},now(),1);
    insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)
      values ({run},{lrn},'enrolled',{adm});
  ",
                adm = q(&admin),
                tch = q(&teacher),
                oth_tch = q(&other_teacher),
                lrn = q(&learner),
                cmp = q(&company),
                oth_cmp = q(&other_company),
                tpl = q(&template),
                run = q(&run),
                sib = q(&sibling),
                frg = q(&foreign),
                req = q(&request),
                req_id = q(&random_uuid()),
            ))
            .await?;

            for instructor in [&teacher, &other_teacher] {
                let job = random_uuid();
                db.sql(&format!(
                    "
      insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms)
      values ({job},{run},'Fictional teaching job','Fictional company','online','filled',100,'EUR','fixed_total',100,'Training');
      insert into public.job_claims(job_id,lecturer_id,idempotency_key,amount,currency,rate_unit,total_amount,terms,terms_version)
      values ({job},{ins},{idk},100,'EUR','fixed_total',100,'Training',1);
    ",
                    job = q(&job),
                    run = q(&run),
                    ins = q(instructor),
                    idk = q(&random_uuid()),
                ))
                .await?;
            }

            let rpc = |who: &str, name: &str, parameters: Vec<String>| {
                let db = db.clone();
                let who = who.to_owned();
                let name = name.to_owned();
                async move {
                    db.actor_json(
                        &who,
                        &format!("select to_jsonb(public.{name}({}))", parameters.join(",")),
                    )
                    .await
                }
            };

            for org in [&company, &other_company] {
                rpc(
                    &admin,
                    "set_company_premium",
                    vec![q(org), "true".to_owned(), "0".to_owned(), q(&random_uuid())],
                )
                .await?;
            }

            let save_import = |who: &str, payload: &Value, course: &str| {
                let payload_str = serde_json::to_string(payload);
                let course_q = q(course);
                let fut_db = db.clone();
                let who = who.to_owned();
                async move {
                    let payload_q = q(&payload_str?);
                    fut_db
                        .actor_json(
                            &who,
                            &format!(
                                "select to_jsonb(public.course_h5p_question_import({course_q},{payload_q}))"
                            ),
                        )
                        .await
                }
            };

            let question = json!({
                "prompt": "Which command lists a directory?",
                "options": ["ls", "pwd"],
                "correct": 0,
            });
            let attribution = json!({
                "title": "A fictional H5P question",
                "language": "en",
                "license": "CC-BY-4.0",
                "library": "H5P.MultiChoice 1.16",
                "authors": [{ "name": "Fictional author", "role": "Author" }],
                "source_url": "https://example.invalid/resource",
                "license_notice": null,
                "changes": [],
            });
            let payload = json!({
                "package_sha256": "12".repeat(32),
                "attribution": attribution,
                "question": question,
            });

            assert_err_code(save_import(&learner, &payload, &run).await, "42501");
            assert_err_code(save_import(&teacher, &payload, &sibling).await, "42501");

            let mut bad_license = payload.clone();
            bad_license["attribution"]["license"] = json!("U");
            assert_err_code(save_import(&teacher, &bad_license, &run).await, "22023");

            let mut bad_authors = payload.clone();
            bad_authors["attribution"]["authors"] = json!([]);
            assert_err_code(save_import(&teacher, &bad_authors, &run).await, "22023");

            let mut bad_url = payload.clone();
            bad_url["attribution"]["source_url"] = json!("invalid-url");
            assert_err_code(save_import(&teacher, &bad_url, &run).await, "22023");

            let mut extra_field = payload.clone();
            extra_field["uploaded_binary"] = json!("not part of the contract");
            assert_err_code(save_import(&teacher, &extra_field, &run).await, "22023");

            let (left_res, right_res) = tokio::join!(
                save_import(&teacher, &payload, &run),
                save_import(&admin, &payload, &sibling),
            );
            let left = left_res?;
            let right = right_res?;
            assert_eq!(left["id"], right["id"]);
            assert_eq!(left["revision"], json!(1));
            assert_eq!(left["h5p_attribution"], attribution);
            assert_eq!(
                db.sql("select count(*) from private.lms_h5p_question_imports")
                    .await?,
                "1"
            );

            let mut changed_correct = payload.clone();
            changed_correct["question"]["correct"] = json!(1);
            assert_err_code(save_import(&teacher, &changed_correct, &run).await, "PT409");
            assert_err_code(
                db.actor(&learner, "select * from private.lms_h5p_question_imports")
                    .await,
                "42501",
            );

            let foreign_item = save_import(&admin, &payload, &foreign).await?;
            assert_ne!(foreign_item["id"], left["id"]);

            let bank = rpc(
                &teacher,
                "course_question_bank",
                vec![q(&run), q(""), "false".to_owned(), "0".to_owned()],
            )
            .await?;
            assert_eq!(bank["items"][0]["h5p_attribution"], attribution);
            assert_eq!(bank["items"][0]["id"], left["id"]);

            let action = |who: &str, action_name: &str, body: Value, version: i64| {
                let run_q = q(&run);
                let act_q = q(action_name);
                let body_str = serde_json::to_string(&body);
                let fut_db = db.clone();
                let who = who.to_owned();
                async move {
                    let body_q = q(&body_str?);
                    fut_db
                        .actor_json(
                            &who,
                            &format!(
                                "select to_jsonb(public.course_question_bank_action({run_q},{act_q},{body_q},{version}))"
                            ),
                        )
                        .await
                }
            };

            let mut revised = question.clone();
            revised["prompt"] = json!("Which command displays the files in a directory?");
            action(
                &admin,
                "save",
                json!({
                    "id": left["id"],
                    "topic": left["topic"],
                    "difficulty": left["difficulty"],
                    "content": revised,
                }),
                1,
            )
            .await?;
            assert_eq!(save_import(&teacher, &payload, &run).await?["revision"], json!(2));
            assert_eq!(
                save_import(&teacher, &payload, &run).await?["h5p_attribution"],
                attribution
            );

            action(
                &teacher,
                "configure",
                json!({
                    "entries": [{ "question_id": left["id"], "revision": 2 }],
                    "pass_percent": 80,
                    "max_attempts": 1,
                    "published": true,
                    "shuffle": false,
                }),
                0,
            )
            .await?;

            let learner_quiz = rpc(&learner, "course_workspace", vec![q(&run)]).await?["quiz"].clone();
            assert_eq!(
                learner_quiz["questions"],
                json!([{
                    "prompt": revised["prompt"],
                    "options": revised["options"],
                    "h5p_attribution": attribution,
                }])
            );
            let teacher_quiz = rpc(&teacher, "course_workspace", vec![q(&run)]).await?["quiz"].clone();
            assert_eq!(
                teacher_quiz["questions"][0]["source"],
                json!({ "question_id": left["id"], "revision": 2 })
            );
            assert_eq!(teacher_quiz["questions"][0]["correct"], json!(0));

            let attempt = rpc(
                &learner,
                "course_workspace_action",
                vec![
                    q(&run),
                    q("quiz_attempt"),
                    q(&serde_json::to_string(&json!({
                        "answers": [0],
                        "request_id": random_uuid(),
                    }))?),
                    "1".to_owned(),
                ],
            )
            .await?;
            assert_eq!(attempt["score"], json!(100));
            assert_err_code(
                db.sql("update private.lms_h5p_question_imports set attribution='{}'")
                    .await,
                "55000",
            );
            println!(
                "PASS H5P import validation, concurrent receipt, organisation and actor scope, immutable attribution and canonical grading"
            );

            let save_collection = |who: &str, collection: &Value, course: &str| {
                let col_str = serde_json::to_string(collection);
                let course_q = q(course);
                let fut_db = db.clone();
                let who = who.to_owned();
                async move {
                    let col_q = q(&col_str?);
                    fut_db
                        .actor_json(
                            &who,
                            &format!(
                                "select to_jsonb(public.course_h5p_collection_import({course_q},{col_q}))"
                            ),
                        )
                        .await
                }
            };

            let mut nested_credits = attribution.clone();
            nested_credits["title"] = json!("An independently attributed item");
            nested_credits["library"] = json!("H5P.TrueFalse 1.8");
            nested_credits["authors"] =
                json!([{ "name": "Fictional second author", "role": "Author" }]);

            let second = json!({
                "question": {
                    "prompt": "The command pwd writes the working directory.",
                    "options": ["True", "False"],
                    "correct": 0,
                },
                "library": "H5P.TrueFalse 1.8",
                "subcontent": nested_credits,
            });
            let mut collection_attr = attribution.clone();
            collection_attr["title"] = json!("Fictional collection");
            collection_attr["library"] = json!("H5P.QuestionSet 1.21");
            let collection_sha = "34".repeat(32);
            let collection = json!({
                "package_sha256": collection_sha,
                "attribution": collection_attr,
                "questions": [
                    { "question": question, "library": attribution["library"], "subcontent": null },
                    second,
                ],
            });

            assert_err_code(save_collection(&learner, &collection, &run).await, "42501");
            assert_err_code(save_collection(&teacher, &collection, &sibling).await, "42501");

            let mut bad_second = second.clone();
            bad_second["question"]["options"] = json!(["True", "False", "Other"]);
            let mut bad_collection = collection.clone();
            bad_collection["questions"] = json!([collection["questions"][0], bad_second]);
            assert_err_code(save_collection(&admin, &bad_collection, &run).await, "22023");

            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.lms_h5p_question_imports where package_sha256={}",
                    q(&collection_sha)
                ))
                .await?,
                "0"
            );

            let (first_receipt_res, concurrent_receipt_res) = tokio::join!(
                save_collection(&teacher, &collection, &run),
                save_collection(&admin, &collection, &sibling),
            );
            let first_receipt = first_receipt_res?;
            let concurrent_receipt = concurrent_receipt_res?;

            let ids: Vec<String> = first_receipt["questions"]
                .as_array()
                .ok_or_else(|| QaError::new("expected first_receipt.questions array"))?
                .iter()
                .filter_map(|q_row| q_row["id"].as_str().map(str::to_owned))
                .collect();
            let unique_ids: HashSet<&str> = ids.iter().map(String::as_str).collect();
            assert_eq!(unique_ids.len(), 2);
            let concurrent_ids: Vec<String> = concurrent_receipt["questions"]
                .as_array()
                .ok_or_else(|| QaError::new("expected concurrent_receipt.questions array"))?
                .iter()
                .filter_map(|q_row| q_row["id"].as_str().map(str::to_owned))
                .collect();
            assert_eq!(concurrent_ids, ids);

            let mut expected_sub_attr = collection_attr.clone();
            expected_sub_attr["subcontent"] = nested_credits.clone();
            assert_eq!(
                first_receipt["questions"][1]["h5p_attribution"],
                expected_sub_attr
            );
            assert_eq!(
                db.sql(&format!(
                    "select string_agg(package_position::text, ',' order by package_position)
    from private.lms_h5p_question_imports where package_sha256={}",
                    q(&collection_sha)
                ))
                .await?,
                "1,2"
            );

            let mut swapped_collection = collection.clone();
            swapped_collection["questions"] = json!([second, collection["questions"][0]]);
            assert_err_code(
                save_collection(&teacher, &swapped_collection, &run).await,
                "PT409",
            );

            let mut single_item_collection = collection.clone();
            single_item_collection["questions"] = json!([second]);
            assert_err_code(
                save_collection(&teacher, &single_item_collection, &run).await,
                "PT409",
            );

            let mut colliding_import = payload.clone();
            colliding_import["package_sha256"] = json!(collection_sha);
            assert_err_code(save_import(&teacher, &colliding_import, &run).await, "PT409");

            let other_company_receipt = save_collection(&admin, &collection, &foreign).await?;
            let other_ok = other_company_receipt["questions"]
                .as_array()
                .ok_or_else(|| QaError::new("expected other_company_receipt.questions"))?
                .iter()
                .all(|item| {
                    item["id"]
                        .as_str()
                        .is_some_and(|id| !ids.iter().any(|existing_id| existing_id == id))
                });
            assert!(other_ok);

            let mut sc_attr = attribution.clone();
            sc_attr["library"] = json!("H5P.SingleChoiceSet 1.11");
            let mut sc_q_wrong = question.clone();
            sc_q_wrong["correct"] = json!(1);
            let mut single_choice = json!({
                "package_sha256": "56".repeat(32),
                "attribution": sc_attr,
                "questions": [{
                    "library": "H5P.SingleChoiceSet 1.11",
                    "subcontent": null,
                    "question": sc_q_wrong,
                }],
            });
            assert_err_code(save_collection(&teacher, &single_choice, &run).await, "22023");
            single_choice["questions"][0]["question"]["correct"] = json!(0);
            assert_eq!(
                save_collection(&teacher, &single_choice, &run).await?["questions"][0]["content"]
                    ["correct"],
                json!(0)
            );

            let entries: Vec<Value> = ids
                .iter()
                .map(|question_id| json!({ "question_id": question_id, "revision": 1 }))
                .collect();
            action(
                &teacher,
                "configure",
                json!({
                    "entries": entries,
                    "pass_percent": 50,
                    "max_attempts": 1,
                    "published": true,
                    "shuffle": false,
                }),
                1,
            )
            .await?;

            let published = rpc(&learner, "course_workspace", vec![q(&run)]).await?["quiz"].clone();
            let pub_questions = published["questions"]
                .as_array()
                .ok_or_else(|| QaError::new("expected published.questions"))?;
            let pub_prompts: Vec<&Value> = pub_questions.iter().map(|item| &item["prompt"]).collect();
            assert_eq!(
                pub_prompts,
                vec![&question["prompt"], &second["question"]["prompt"]]
            );
            assert_eq!(
                pub_questions[1]["h5p_attribution"]["subcontent"],
                nested_credits
            );
            assert!(pub_questions.iter().all(|item| {
                item.as_object()
                    .is_some_and(|obj| !obj.contains_key("correct") && !obj.contains_key("source"))
            }));
            assert_eq!(
                rpc(
                    &learner,
                    "course_workspace_action",
                    vec![
                        q(&run),
                        q("quiz_attempt"),
                        q(&serde_json::to_string(&json!({
                            "answers": [0, 1],
                            "request_id": random_uuid(),
                        }))?),
                        "2".to_owned(),
                    ],
                )
                .await?["score"],
                json!(50)
            );
            println!(
                "PASS both H5P collection types, package atomicity, scoped retry and native grading"
            );

            let export_xapi = |who: &str| {
                rpc(
                    who,
                    "course_xapi_statements",
                    vec![
                        q(&run),
                        "now() - interval '1 day'".to_owned(),
                        "now() + interval '1 minute'".to_owned(),
                    ],
                )
            };
            assert_err_code(export_xapi(&learner).await, "42501");

            let archive = export_xapi(&admin).await?;
            validate_course_xapi_archive(&archive)?;
            let is_answered = |row: &Value| {
                row["verb"]["id"]
                    .as_str()
                    .is_some_and(|id| id.ends_with("/answered"))
            };
            let statements = archive["statements"]
                .as_array()
                .ok_or_else(|| QaError::new("expected archive.statements"))?;
            let answered: Vec<&Value> = statements.iter().filter(|r| is_answered(r)).collect();
            assert_eq!(answered.len(), 3);
            let quiz2_results: Vec<&Value> = answered
                .iter()
                .filter(|row| {
                    row["object"]["id"]
                        .as_str()
                        .is_some_and(|id| id.contains("/quiz/2/"))
                })
                .map(|row| &row["result"])
                .collect();
            assert_eq!(
                quiz2_results,
                vec![
                    &json!({ "completion": true, "response": "choice-1", "success": true }),
                    &json!({ "completion": true, "response": "choice-2", "success": false }),
                ]
            );
            let author_name = attribution["authors"][0]["name"]
                .as_str()
                .ok_or_else(|| QaError::new("expected author name"))?;
            for row in &answered {
                let parent_id = row["context"]["contextActivities"]["parent"][0]["id"]
                    .as_str()
                    .ok_or_else(|| QaError::new("expected parent id"))?;
                assert!(ecma_regex_matches(r"/quiz/[1-9][0-9]*$", parent_id)?);
                assert_eq!(
                    row["object"]["definition"]["choices"],
                    json!([{ "id": "choice-1" }, { "id": "choice-2" }])
                );
                let serialized = serde_json::to_string(row)?;
                assert!(!serialized.contains(&learner));
                assert!(!serialized.contains(author_name));
            }
            assert_eq!(export_xapi(&admin).await?["statements"], archive["statements"]);

            action(
                &teacher,
                "configure",
                json!({
                    "entries": entries,
                    "draw_count": 1,
                    "pass_percent": 50,
                    "max_attempts": 1,
                    "published": true,
                    "shuffle": false,
                }),
                2,
            )
            .await?;

            let draw = rpc(
                &learner,
                "start_course_quiz_pool",
                vec![q(&run), "3".to_owned()],
            )
            .await?;
            let drawn = rpc(&learner, "course_workspace", vec![q(&run)]).await?["quiz"]
                ["questions"]
                .as_array()
                .ok_or_else(|| QaError::new("expected drawn questions"))?
                .clone();
            assert_eq!(drawn.len(), 1);
            let prompt_candidates = [&question["prompt"], &second["question"]["prompt"]];
            let ordinal = prompt_candidates
                .iter()
                .position(|p| *p == &drawn[0]["prompt"])
                .map(|idx| idx + 1)
                .unwrap_or(0);
            assert!(ordinal > 0);

            rpc(
                &learner,
                "course_workspace_action",
                vec![
                    q(&run),
                    q("quiz_attempt"),
                    q(&serde_json::to_string(&json!({
                        "answers": [0],
                        "request_id": draw["request_id"],
                    }))?),
                    "3".to_owned(),
                ],
            )
            .await?;

            let new_archive = export_xapi(&admin).await?;
            validate_course_xapi_archive(&new_archive)?;
            let drawn_answers: Vec<&Value> = new_archive["statements"]
                .as_array()
                .ok_or_else(|| QaError::new("expected new_archive.statements"))?
                .iter()
                .filter(|row| {
                    is_answered(row)
                        && row["object"]["id"]
                            .as_str()
                            .is_some_and(|id| id.contains("/quiz/3/"))
                })
                .collect();
            assert_eq!(drawn_answers.len(), 1);
            assert!(
                drawn_answers[0]["object"]["id"]
                    .as_str()
                    .is_some_and(|id| id.ends_with(&format!("/h5p/{ordinal}")))
            );
            assert_eq!(drawn_answers[0]["result"]["response"], json!("choice-1"));
            assert_eq!(drawn_answers[0]["result"]["success"], json!(true));
            println!(
                "PASS pseudonymous answered xAPI for fixed and persisted pooled H5P questions"
            );
            Ok(())
        },
    )
    .await
    .expect("db_course_h5p_import failed");
}
