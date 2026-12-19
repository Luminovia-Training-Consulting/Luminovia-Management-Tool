//! Check timed text exams against actual role grants, immutable answers and release rules.
//! Ported from `scripts/course-text-exam-db-tests.mjs`.

use std::collections::HashSet;

use serde_json::{Value, json};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::qa::QaError;
use crate::qa::academy::{format_utc_millis, now_ms};
use crate::qa::contracts::assert_zod_schema;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::require_portal_test_mode;
use crate::qa::util::random_uuid;

fn parse_timestamp_ms(raw: &str) -> Result<i64, QaError> {
    let dt = OffsetDateTime::parse(raw, &Rfc3339)
        .map_err(|e| QaError::new(format!("Invalid timestamp {raw:?}: {e}")))?;
    Ok((dt.unix_timestamp_nanos() / 1_000_000) as i64)
}

async fn rpc(
    db: &TestDatabase,
    who: &str,
    name: &str,
    parameters: &[String],
) -> Result<Value, QaError> {
    let raw = db
        .actor(
            who,
            &format!("select to_jsonb(public.{name}({}))", parameters.join(",")),
        )
        .await?;
    if raw.trim().is_empty() {
        return Ok(Value::Null);
    }
    Ok(serde_json::from_str(&raw)?)
}

async fn read_exam(
    db: &TestDatabase,
    who: &str,
    revision: Option<i64>,
    subject: Option<&str>,
    offset: i64,
    course: &str,
) -> Result<Value, QaError> {
    let rev_sql = revision
        .map(|r| r.to_string())
        .unwrap_or_else(|| "null".to_owned());
    let subj_sql = subject.map(q).unwrap_or_else(|| "null".to_owned());
    rpc(
        db,
        who,
        "course_text_exam",
        &[q(course), rev_sql, subj_sql, offset.to_string()],
    )
    .await
}

async fn exam_action(
    db: &TestDatabase,
    who: &str,
    command: &str,
    revision: Option<i64>,
    expected: i64,
    payload: Value,
    course: &str,
) -> Result<Value, QaError> {
    let rev_sql = revision
        .map(|r| r.to_string())
        .unwrap_or_else(|| "null".to_owned());
    rpc(
        db,
        who,
        "course_text_exam_action",
        &[
            q(course),
            q(command),
            rev_sql,
            expected.to_string(),
            q(&payload.to_string()),
        ],
    )
    .await
}

fn assert_err_matches(res: Result<impl std::fmt::Debug, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching {pattern}"));
    assert!(err.matches(pattern), "expected {pattern}, got {err}");
}

async fn xapi_scored(db: &TestDatabase, admin: &str, run: &str) -> Result<Vec<Value>, QaError> {
    let archive = rpc(
        db,
        admin,
        "course_xapi_statements",
        &[
            q(run),
            "clock_timestamp() - interval '1 day'".to_owned(),
            "clock_timestamp() + interval '1 day'".to_owned(),
        ],
    )
    .await?;
    assert_zod_schema("courseXapiArchiveSchema", &archive)?;
    let statements = archive["statements"]
        .as_array()
        .ok_or_else(|| QaError::new("courseXapiArchiveSchema statements must be array"))?;
    let mut seen_ids = HashSet::with_capacity(statements.len());
    for row in statements {
        let id = row["id"]
            .as_str()
            .ok_or_else(|| QaError::new("xAPI statement missing string id"))?;
        assert!(
            seen_ids.insert(id.to_owned()),
            "Statement IDs must be unique"
        );
    }
    Ok(statements
        .iter()
        .filter(|entry| {
            entry["verb"]["id"]
                .as_str()
                .is_some_and(|s| s.ends_with("/scored"))
        })
        .cloned()
        .collect())
}

async fn weighted_evidence(db: &TestDatabase, run: &str, learner: &str) -> Result<Value, QaError> {
    let raw = db
        .sql(&format!(
            "select to_jsonb(private.course_weighted_source({},{},'text_exam'))",
            q(run),
            q(learner),
        ))
        .await?;
    if raw.trim().is_empty() {
        return Ok(Value::Null);
    }
    Ok(serde_json::from_str(&raw)?)
}

async fn grade_notices(db: &TestDatabase, who: &str) -> Result<Vec<Value>, QaError> {
    let inbox = rpc(db, who, "notification_inbox", &[]).await?;
    Ok(inbox["items"]
        .as_array()
        .ok_or_else(|| QaError::new("notification_inbox items must be array"))?
        .iter()
        .filter(|item| item["kind"].as_str() == Some("course_text_exam_graded"))
        .cloned()
        .collect())
}

#[tokio::test]
async fn db_course_text_exam() {
    if !require_portal_test_mode("db_course_text_exam") {
        return;
    }

    with_default_test_database("course_text_exams", |db| async move {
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

        let users_sql = [&admin, &teacher, &other_teacher, &learner]
            .iter()
            .map(|id| format!("({},{},now())", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "
    insert into auth.users(id,email,email_confirmed_at) values
    {users_sql};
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
                &[
                    q(org),
                    "true".to_owned(),
                    "0".to_owned(),
                    q(&random_uuid()),
                ],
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

        let now = now_ms();
        let opens_at = format_utc_millis(now + 3_600_000)?;
        let closes_at = format_utc_millis(now + 7_200_000)?;
        let window = json!({
            "title": "Network fundamentals",
            "opens_at": opens_at,
            "closes_at": closes_at,
            "pass_percent": 70,
            "questions": [
                { "prompt": "Explain a default route.", "max_points": 6 },
                { "prompt": "Explain the purpose of a loopback interface.", "max_points": 4 },
            ],
        });

        assert!(read_exam(&db, &learner, None, None, 0, &run).await?["exam"].is_null());
        assert_eq!(
            read_exam(&db, &admin, None, None, 0, &run).await?["can_author"],
            true
        );
        assert_eq!(
            read_exam(&db, &teacher, None, None, 0, &run).await?["can_author"],
            true
        );
        assert_eq!(
            read_exam(&db, &learner, None, None, 0, &run).await?["can_author"],
            false
        );

        assert_err_matches(
            read_exam(&db, &learner, None, Some(&second_learner), 0, &run).await,
            "42501",
        );
        assert_err_matches(
            read_exam(&db, &learner, None, None, 0, &foreign).await,
            "42501",
        );
        assert_err_matches(
            read_exam(&db, &teacher, None, None, 0, &sibling).await,
            "42501",
        );
        assert_err_matches(
            db.actor(&learner, "select count(*) from private.course_text_exam_versions")
                .await,
            "42501",
        );

        for other_course in [&sibling, &foreign] {
            assert_err_matches(
                exam_action(
                    &db,
                    &teacher,
                    "save_exam",
                    None,
                    0,
                    window.clone(),
                    other_course,
                )
                .await,
                "42501",
            );
            assert_err_matches(
                exam_action(&db, &teacher, "publish", None, 1, json!({}), other_course).await,
                "42501",
            );
        }

        assert_err_matches(
            exam_action(&db, &learner, "save_exam", None, 0, window.clone(), &run).await,
            "42501",
        );
        assert_err_matches(
            exam_action(&db, &learner, "publish", None, 1, json!({}), &run).await,
            "42501",
        );
        let mut empty_questions_window = window.clone();
        empty_questions_window["questions"] = json!([]);
        assert_err_matches(
            exam_action(
                &db,
                &admin,
                "save_exam",
                None,
                0,
                empty_questions_window,
                &run,
            )
            .await,
            "22023",
        );

        assert_eq!(
            exam_action(&db, &teacher, "save_exam", None, 0, window.clone(), &run).await?,
            1
        );
        assert_eq!(
            exam_action(&db, &admin, "save_exam", None, 0, window.clone(), &run).await?,
            1
        );
        assert!(read_exam(&db, &learner, None, None, 0, &run).await?["exam"].is_null());
        assert_eq!(
            exam_action(&db, &teacher, "publish", None, 1, json!({}), &run).await?,
            1
        );
        assert_eq!(
            exam_action(&db, &admin, "publish", None, 1, json!({}), &run).await?,
            1
        );
        assert!(
            read_exam(&db, &learner, None, None, 0, &run).await?["exam"]["questions"].is_null()
        );

        let set_time = |who: &str, expected: i64, minutes: Value, subject: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let run = run.clone();
            let subject = subject.to_owned();
            async move {
                exam_action(
                    &db,
                    &who,
                    "set_extra_time",
                    Some(1),
                    expected,
                    json!({
                        "learner_id": subject,
                        "extra_minutes": minutes,
                    }),
                    &run,
                )
                .await
            }
        };

        let admin_read_1 = read_exam(&db, &admin, Some(1), None, 0, &run).await?;
        let initial_allowance = admin_read_1["time_allowances"]["rows"]
            .as_array()
            .expect("time_allowances.rows array")
            .iter()
            .find(|row| row["learner_id"].as_str() == Some(&learner))
            .expect("learner allowance row present");
        assert_eq!(initial_allowance["revision"], 0);
        assert_eq!(initial_allowance["extra_minutes"], 0);
        assert_eq!(
            read_exam(&db, &admin, Some(1), None, 25, &run).await?["time_allowances"]["rows"]
                .as_array()
                .expect("rows array")
                .len(),
            0
        );
        assert!(
            read_exam(&db, &teacher, Some(1), None, 0, &run).await?["time_allowances"].is_null()
        );
        assert!(
            read_exam(&db, &learner, Some(1), None, 0, &run).await?["time_allowances"].is_null()
        );

        assert_err_matches(set_time(&teacher, 0, json!(30), &learner).await, "42501");
        assert_err_matches(set_time(&learner, 0, json!(30), &learner).await, "42501");
        assert_err_matches(set_time(&admin, 0, json!(30), &admin).await, "42501");
        assert_err_matches(set_time(&admin, 0, json!(481), &learner).await, "22023");
        assert_err_matches(set_time(&admin, 0, json!(1.5), &learner).await, "22023");
        assert_eq!(set_time(&admin, 0, json!(20), &learner).await?, 1);
        assert_eq!(set_time(&admin, 0, json!(20), &learner).await?, 1);
        assert_err_matches(set_time(&admin, 0, json!(25), &learner).await, "PT409");
        assert_eq!(set_time(&admin, 1, json!(25), &learner).await?, 2);
        assert_err_matches(set_time(&admin, 0, json!(25), &learner).await, "PT409");

        let learner_deadline = read_exam(&db, &learner, Some(1), None, 0, &run).await?["exam"]
            ["deadline"]
            .as_str()
            .expect("learner deadline")
            .to_owned();
        let closes_at_ms = parse_timestamp_ms(&closes_at)?;
        assert_eq!(
            parse_timestamp_ms(&learner_deadline)?,
            closes_at_ms + 25 * 60_000
        );
        let second_deadline = read_exam(&db, &second_learner, Some(1), None, 0, &run).await?
            ["exam"]["deadline"]
            .as_str()
            .expect("second learner deadline")
            .to_owned();
        assert_eq!(parse_timestamp_ms(&second_deadline)?, closes_at_ms);

        let answers = json!([
            "Traffic with no more specific prefix uses this route.",
            "It provides a stable logical address.",
        ]);
        assert_err_matches(
            exam_action(
                &db,
                &learner,
                "submit",
                Some(1),
                0,
                json!({ "answers": answers }),
                &run,
            )
            .await,
            "PT409",
        );

        let mut edited = window.clone();
        edited["title"] = json!("Network fundamentals revised");
        edited["second_reviewer_required"] = json!(true);
        assert_eq!(
            exam_action(&db, &admin, "save_exam", None, 1, edited, &run).await?,
            2
        );
        assert_eq!(
            read_exam(&db, &learner, None, None, 0, &run).await?["exam"]["title"],
            window["title"]
        );
        assert_err_matches(
            exam_action(&db, &admin, "publish", None, 1, json!({}), &run).await,
            "PT409",
        );
        assert_err_matches(
            exam_action(&db, &admin, "publish", None, 2, json!({}), &run).await,
            "PT409",
        );

        // Move only the disposable fixture's immutable window through real
        // PostgreSQL time. All candidate and course staff actions use public RPCs.
        db.sql(&format!(
            "update private.course_text_exam_versions
    set opens_at=clock_timestamp()-interval '1 minute', closes_at=clock_timestamp()+interval '5 minutes'
    where run_id={} and revision=1",
            q(&run),
        ))
        .await?;
        assert_eq!(
            read_exam(&db, &learner, None, None, 0, &run).await?["exam"]["questions"],
            window["questions"]
        );
        let draft = json!({ "answers": [answers[0], ""] });
        assert_eq!(
            exam_action(
                &db,
                &learner,
                "save_answers",
                Some(1),
                0,
                draft.clone(),
                &run,
            )
            .await?,
            1
        );
        assert_eq!(
            read_exam(&db, &learner, None, None, 0, &run).await?["attempt"]["answers"],
            draft["answers"]
        );
        assert!(
            read_exam(&db, &second_learner, None, None, 0, &run).await?["attempt"].is_null()
        );
        assert!(
            read_exam(&db, &teacher, Some(1), Some(&learner), 0, &run).await?["attempt"].is_null()
        );
        assert_eq!(
            read_exam(&db, &teacher, Some(1), None, 0, &run).await?["submissions"]
                .as_array()
                .expect("submissions array")
                .len(),
            0
        );
        assert_err_matches(
            exam_action(
                &db,
                &learner,
                "submit",
                Some(1),
                1,
                draft.clone(),
                &run,
            )
            .await,
            "22023",
        );
        assert_err_matches(
            exam_action(
                &db,
                &learner,
                "submit",
                Some(1),
                0,
                json!({ "answers": answers }),
                &run,
            )
            .await,
            "PT409",
        );
        assert_err_matches(set_time(&admin, 2, json!(30), &learner).await, "PT409");
        assert!(
            read_exam(&db, &admin, Some(1), None, 0, &run).await?["time_allowances"].is_null()
        );

        db.sql(&format!(
            "update private.course_text_exam_versions
    set closes_at=clock_timestamp()-interval '1 second'
    where run_id={} and revision=1",
            q(&run),
        ))
        .await?;
        assert_err_matches(
            exam_action(
                &db,
                &second_learner,
                "submit",
                Some(1),
                0,
                json!({ "answers": answers }),
                &run,
            )
            .await,
            "PT409",
        );

        let (sub_a, sub_b) = tokio::join!(
            exam_action(
                &db,
                &learner,
                "submit",
                Some(1),
                1,
                json!({ "answers": answers }),
                &run,
            ),
            exam_action(
                &db,
                &learner,
                "submit",
                Some(1),
                1,
                json!({ "answers": answers }),
                &run,
            ),
        );
        assert_eq!(vec![sub_a?, sub_b?], vec![json!(2), json!(2)]);
        assert_eq!(
            read_exam(&db, &teacher, Some(1), Some(&learner), 0, &run).await?["attempt"]
                ["answers"],
            answers
        );
        assert_eq!(
            read_exam(&db, &teacher, Some(1), None, 0, &run).await?["submissions"][0]
                ["review_state"],
            "ungraded"
        );
        assert_eq!(
            read_exam(&db, &teacher, Some(1), None, 25, &run).await?["submissions"]
                .as_array()
                .expect("submissions array")
                .len(),
            0
        );
        assert_err_matches(
            exam_action(
                &db,
                &learner,
                "save_answers",
                Some(1),
                2,
                draft.clone(),
                &run,
            )
            .await,
            "PT409",
        );

        let score = json!({
            "learner_id": learner,
            "points": [5, 2],
            "feedback": "Be precise about the stability of logical interfaces.",
        });
        assert_err_matches(
            exam_action(
                &db,
                &teacher,
                "save_review",
                Some(1),
                0,
                score.clone(),
                &run,
            )
            .await,
            "PT409",
        );

        let import_review = |who: &str, rows: Value, version: i64| {
            let db = db.clone();
            let who = who.to_owned();
            let run = run.clone();
            async move {
                exam_action(
                    &db,
                    &who,
                    "import_reviews",
                    Some(version),
                    0,
                    json!({ "rows": rows }),
                    &run,
                )
                .await
            }
        };
        let candidate = |learner_id: &str, revision: i64, points: [i64; 2]| {
            json!({
                "learner_id": learner_id,
                "expected_revision": revision,
                "points": points,
            })
        };

        assert!(
            read_exam(&db, &teacher, Some(1), None, 0, &run).await?["submissions"][0]
                ["import_draft"]
                .is_null()
        );
        assert_err_matches(
            import_review(&teacher, json!([candidate(&learner, 0, [5, 2])]), 1).await,
            "PT409",
        );

        db.sql(&format!(
            "update private.course_text_exam_versions
    set opens_at=clock_timestamp()-interval '31 minutes', closes_at=clock_timestamp()-interval '26 minutes'
    where run_id={} and revision=1",
            q(&run),
        ))
        .await?;
        assert_err_matches(
            exam_action(
                &db,
                &second_learner,
                "submit",
                Some(1),
                0,
                json!({ "answers": answers }),
                &run,
            )
            .await,
            "PT409",
        );
        assert_err_matches(
            exam_action(
                &db,
                &learner,
                "save_review",
                Some(1),
                0,
                score.clone(),
                &run,
            )
            .await,
            "42501",
        );
        let mut invalid_score = score.clone();
        invalid_score["points"] = json!([7, 0]);
        assert_err_matches(
            exam_action(
                &db,
                &teacher,
                "save_review",
                Some(1),
                0,
                invalid_score,
                &run,
            )
            .await,
            "22023",
        );
        let mut second_score = score.clone();
        second_score["learner_id"] = json!(second_learner);
        assert_err_matches(
            exam_action(
                &db,
                &teacher,
                "save_review",
                Some(1),
                0,
                second_score,
                &run,
            )
            .await,
            "42501",
        );
        assert_eq!(
            read_exam(&db, &teacher, Some(1), None, 0, &run).await?["submissions"][0]
                ["import_draft"],
            json!({ "revision": 0, "points": null })
        );
        assert_err_matches(
            import_review(&learner, json!([candidate(&learner, 0, [5, 2])]), 1).await,
            "42501",
        );
        assert_err_matches(
            import_review(&teacher, json!([candidate(&learner, 0, [7, 1])]), 1).await,
            "22023",
        );
        assert_err_matches(
            import_review(&teacher, json!([candidate(&learner, 0, [5, 2])]), 2).await,
            "42501",
        );
        // The valid row runs first. The later duplicate aborts the whole transaction.
        assert_err_matches(
            import_review(
                &teacher,
                json!([
                    candidate(&learner, 0, [3, 2]),
                    candidate(&learner, 0, [5, 2]),
                ]),
                1,
            )
            .await,
            "22023",
        );
        assert!(
            read_exam(&db, &teacher, Some(1), Some(&learner), 0, &run).await?["review"].is_null()
        );
        assert_err_matches(
            import_review(&teacher, json!([candidate(&second_learner, 0, [5, 2])]), 1).await,
            "PT409",
        );
        assert_eq!(
            import_review(&teacher, json!([candidate(&learner, 0, [3, 2])]), 1).await?,
            1
        );
        assert_eq!(
            read_exam(&db, &teacher, Some(1), Some(&learner), 0, &run).await?["review"]["score"],
            5
        );
        let mut score_3_2 = score.clone();
        score_3_2["points"] = json!([3, 2]);
        assert_eq!(
            exam_action(&db, &teacher, "save_review", Some(1), 1, score_3_2, &run).await?,
            2
        );
        assert_err_matches(
            import_review(&teacher, json!([candidate(&learner, 1, [5, 2])]), 1).await,
            "PT409",
        );
        assert_eq!(
            import_review(&teacher, json!([candidate(&learner, 2, [5, 2])]), 1).await?,
            1
        );
        assert_eq!(
            read_exam(&db, &teacher, Some(1), Some(&learner), 0, &run).await?["review"]
                ["feedback"],
            score["feedback"]
        );
        assert!(read_exam(&db, &learner, None, None, 0, &run).await?["review"].is_null());

        assert_eq!(xapi_scored(&db, &admin, &run).await?, Vec::<Value>::new());
        assert_eq!(weighted_evidence(&db, &run, &learner).await?, Value::Null);
        assert_eq!(grade_notices(&db, &learner).await?, Vec::<Value>::new());

        let moderation = read_exam(&db, &teacher, Some(1), Some(&learner), 0, &run).await?;
        assert_eq!(moderation["review"]["score"], 7);
        assert!(moderation["review"]["released_at"].is_null());
        assert_eq!(
            read_exam(&db, &teacher, Some(1), None, 0, &run).await?["submissions"][0]
                ["review_state"],
            "draft"
        );
        assert_eq!(
            exam_action(
                &db,
                &teacher,
                "release",
                Some(1),
                3,
                json!({ "learner_id": learner }),
                &run,
            )
            .await?,
            3
        );
        assert_eq!(
            read_exam(&db, &learner, None, None, 0, &run).await?["review"]["passed"],
            true
        );
        assert_eq!(
            read_exam(&db, &learner, None, None, 0, &run).await?["review"]["max_points"],
            10
        );
        assert!(
            read_exam(&db, &second_learner, None, None, 0, &run).await?["review"].is_null()
        );
        assert_eq!(weighted_evidence(&db, &run, &learner).await?["score"].as_f64(), Some(70.0));
        let learner_notices = grade_notices(&db, &learner).await?;
        assert_eq!(learner_notices.len(), 1);
        let receipt = &learner_notices[0];
        assert_eq!(
            receipt["href"],
            format!("/courses/{run}/workspace?textExamRevision=1#course-exam-results")
        );
        assert_eq!(
            grade_notices(&db, &second_learner).await?,
            Vec::<Value>::new()
        );
        let xapi_first = xapi_scored(&db, &admin, &run).await?;
        assert_eq!(xapi_first.len(), 1);
        let first_statement = xapi_first[0].clone();
        assert_eq!(first_statement["result"]["score"]["raw"].as_f64(), Some(70.0));
        assert!(
            first_statement["object"]["id"]
                .as_str()
                .expect("object id")
                .ends_with("/text-exam/1")
        );
        assert!(!first_statement.to_string().contains(&learner));

        assert!(
            read_exam(&db, &teacher, Some(1), None, 0, &run).await?["submissions"][0]
                ["import_draft"]
                .is_null()
        );
        assert_err_matches(
            import_review(&teacher, json!([candidate(&learner, 3, [6, 4])]), 1).await,
            "PT409",
        );
        let mut correction = score.clone();
        correction["points"] = json!([3, 2]);
        assert_eq!(
            exam_action(&db, &teacher, "save_review", Some(1), 3, correction, &run).await?,
            4
        );
        assert_eq!(
            read_exam(&db, &learner, None, None, 0, &run).await?["review"]["score"],
            7
        );
        assert_eq!(weighted_evidence(&db, &run, &learner).await?["score"].as_f64(), Some(70.0));
        assert_eq!(
            xapi_scored(&db, &admin, &run).await?,
            vec![first_statement.clone()]
        );
        assert_eq!(
            exam_action(
                &db,
                &teacher,
                "release",
                Some(1),
                4,
                json!({ "learner_id": learner }),
                &run,
            )
            .await?,
            4
        );
        assert_eq!(
            read_exam(&db, &learner, None, None, 0, &run).await?["review"]["passed"],
            false
        );
        assert_eq!(weighted_evidence(&db, &run, &learner).await?["score"].as_f64(), Some(50.0));
        let corrected_notices = grade_notices(&db, &learner).await?;
        let corrected_ids: Vec<Value> = corrected_notices
            .iter()
            .map(|n| n["id"].clone())
            .collect();
        assert_eq!(corrected_ids, vec![receipt["id"].clone()]);

        let scored = xapi_scored(&db, &admin, &run).await?;
        let raw_scores: Vec<Option<f64>> = scored
            .iter()
            .map(|entry| entry["result"]["score"]["raw"].as_f64())
            .collect();
        assert_eq!(raw_scores, vec![Some(70.0), Some(50.0)]);
        assert_eq!(scored[0], first_statement);
        assert_ne!(scored[0]["id"], scored[1]["id"]);
        assert_eq!(
            read_exam(&db, &teacher, Some(1), None, 0, &run).await?["submissions"][0]
                ["review_state"],
            "released"
        );
        assert_eq!(
            exam_action(&db, &admin, "publish", None, 2, json!({}), &run).await?,
            2
        );
        assert_eq!(
            read_exam(&db, &learner, None, None, 0, &run).await?["exam"]["revision"],
            2
        );
        assert_eq!(grade_notices(&db, &learner).await?[0]["href"], receipt["href"]);
        assert_eq!(weighted_evidence(&db, &run, &learner).await?, Value::Null);
        assert_eq!(
            read_exam(&db, &learner, Some(1), None, 0, &run).await?["review"]["score"],
            5
        );
        assert_eq!(
            exam_action(
                &db,
                &learner,
                "submit",
                Some(1),
                1,
                json!({ "answers": answers }),
                &run,
            )
            .await?,
            2
        );

        db.sql(&format!(
            "update private.course_text_exam_versions
    set opens_at=clock_timestamp()-interval '1 minute', closes_at=clock_timestamp()+interval '5 minutes'
    where run_id={} and revision=2",
            q(&run),
        ))
        .await?;
        assert_eq!(
            exam_action(
                &db,
                &learner,
                "submit",
                Some(2),
                0,
                json!({ "answers": answers }),
                &run,
            )
            .await?,
            1
        );
        assert_eq!(
            exam_action(
                &db,
                &second_learner,
                "submit",
                Some(2),
                0,
                json!({ "answers": answers }),
                &run,
            )
            .await?,
            1
        );
        db.sql(&format!(
            "update private.course_text_exam_versions set closes_at=clock_timestamp()-interval '1 second'
    where run_id={} and revision=2",
            q(&run),
        ))
        .await?;
        assert_eq!(
            import_review(&teacher, json!([candidate(&learner, 0, [5, 4])]), 2).await?,
            1
        );
        assert_eq!(
            read_exam(&db, &teacher, Some(2), Some(&learner), 0, &run).await?["review"]
                ["can_release"],
            false
        );
        assert_err_matches(
            exam_action(
                &db,
                &teacher,
                "release",
                Some(2),
                1,
                json!({ "learner_id": learner }),
                &run,
            )
            .await,
            "42501",
        );
        assert!(
            read_exam(&db, &learner, Some(2), None, 0, &run).await?["review"].is_null()
        );
        assert_eq!(
            exam_action(
                &db,
                &other_teacher,
                "release",
                Some(2),
                1,
                json!({ "learner_id": learner }),
                &run,
            )
            .await?,
            1
        );
        assert_eq!(
            read_exam(&db, &learner, Some(2), None, 0, &run).await?["review"]["score"],
            9
        );
        let later_notices = grade_notices(&db, &learner).await?;
        assert_eq!(later_notices.len(), 1);
        let later_receipt = &later_notices[0];
        assert_eq!(later_receipt["id"], receipt["id"]);
        assert_eq!(
            later_receipt["href"],
            format!("/courses/{run}/workspace?textExamRevision=2#course-exam-results")
        );
        assert_eq!(
            grade_notices(&db, &second_learner).await?,
            Vec::<Value>::new()
        );

        // Current completions stay in the examiner's roster. Withdrawing the
        // enrolment or ending company membership hides both the row and its details.
        let roster_ids = |viewer: &str| {
            let db = db.clone();
            let viewer = viewer.to_owned();
            let run = run.clone();
            async move {
                let res = read_exam(&db, &viewer, Some(2), None, 0, &run).await?;
                Ok::<Vec<String>, QaError>(
                    res["submissions"]
                        .as_array()
                        .expect("submissions array")
                        .iter()
                        .map(|s| {
                            s["learner_id"]
                                .as_str()
                                .expect("learner_id string")
                                .to_owned()
                        })
                        .collect(),
                )
            }
        };

        db.sql(&format!(
            "update public.course_enrolments set status='completed'
    where course_run_id={} and user_id={}",
            q(&run),
            q(&learner),
        ))
        .await?;
        assert!(roster_ids(&teacher).await?.contains(&learner));
        assert_eq!(
            read_exam(&db, &teacher, Some(2), Some(&learner), 0, &run).await?["review"]["score"],
            9
        );
        db.sql(&format!(
            "update public.course_enrolments set status='removed'
    where course_run_id={} and user_id={}",
            q(&run),
            q(&learner),
        ))
        .await?;
        assert_eq!(roster_ids(&teacher).await?, vec![second_learner.clone()]);
        assert!(
            read_exam(&db, &teacher, Some(2), Some(&learner), 0, &run).await?["attempt"].is_null()
        );
        db.sql(&format!(
            "update public.course_enrolments set status='completed'
    where course_run_id={} and user_id={}",
            q(&run),
            q(&learner),
        ))
        .await?;
        let removed = rpc(
            &db,
            &admin,
            "remove_company_participant",
            &[
                q(&company),
                q(&learner),
                "1".to_owned(),
                q(&random_uuid()),
            ],
        )
        .await?;
        assert_eq!(removed["status"], "removed");
        assert_eq!(roster_ids(&teacher).await?, vec![second_learner.clone()]);
        assert!(
            read_exam(&db, &teacher, Some(2), Some(&learner), 0, &run).await?["attempt"].is_null()
        );
        assert!(
            read_exam(&db, &teacher, Some(2), Some(&learner), 0, &run).await?["review"].is_null()
        );
        assert_eq!(
            read_exam(&db, &admin, Some(2), Some(&learner), 0, &run).await?["review"]["score"],
            9
        );
        assert_eq!(
            read_exam(&db, &second_learner, Some(2), None, 0, &run).await?["attempt"]["revision"],
            1
        );

        // Losing the last confirmed assignment revokes authoring on the same course.
        db.sql(&format!(
            "update public.job_claims set status='cancelled' where lecturer_id={}",
            q(&teacher),
        ))
        .await?;
        assert_err_matches(
            read_exam(&db, &teacher, None, None, 0, &run).await,
            "42501",
        );
        assert_err_matches(
            exam_action(&db, &teacher, "save_exam", None, 2, window.clone(), &run).await,
            "42501",
        );
        assert_err_matches(
            exam_action(&db, &teacher, "publish", None, 2, json!({}), &run).await,
            "42501",
        );

        db.actor(
            &learner,
            "set local request.path='/rpc/course_text_exam'; set local request.method='POST'; select public.require_portal_access()",
        )
        .await?;
        db.actor(
            &learner,
            "set local request.path='/rpc/course_text_exam_action'; set local request.method='POST'; select public.require_portal_access()",
        )
        .await?;
        rpc(
            &db,
            &admin,
            "set_company_premium",
            &[
                q(&company),
                "false".to_owned(),
                "1".to_owned(),
                q(&random_uuid()),
            ],
        )
        .await?;
        assert_err_matches(
            read_exam(&db, &admin, None, None, 0, &run).await,
            "42501",
        );
        assert_err_matches(
            read_exam(&db, &learner, None, None, 0, &run).await,
            "42501",
        );
        assert_err_matches(
            read_exam(&db, &other_teacher, None, None, 0, &run).await,
            "42501",
        );
        assert_err_matches(
            exam_action(&db, &other_teacher, "save_exam", None, 2, window, &run).await,
            "42501",
        );
        assert_eq!(grade_notices(&db, &learner).await?, Vec::<Value>::new());

        Ok(())
    })
    .await
    .expect("db_course_text_exam failed");
    println!("Course text exam database scenarios passed.");
}
