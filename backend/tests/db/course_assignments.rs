//! Ported from `scripts/course-assignments-db-tests.mjs`.
//! Verify assignment lifecycle, current permissions and exact scan binding in a disposable database.

use std::collections::BTreeSet;
use std::str::FromStr;

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::academy::{format_utc_millis, now_ms};
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

fn assert_rejects<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected rejection matching {pattern}"));
    assert!(err.matches(pattern), "expected {pattern}, got: {err}");
}

fn parse_iso_ms(raw: &str) -> Result<i64, QaError> {
    let ts = jiff::Timestamp::from_str(raw)
        .map_err(|err| QaError::new(format!("Invalid ISO timestamp {raw:?}: {err}")))?;
    Ok(ts.as_millisecond())
}

fn import_row(attempt_id: &str, rubric_version: i64, review_version: i64, scores: &[i64]) -> Value {
    json!({
        "attempt_id": attempt_id,
        "rubric_version": rubric_version,
        "review_version": review_version,
        "scores": scores,
    })
}

async fn rpc(db: &TestDatabase, id: &str, name: &str, args: &[String]) -> Result<Value, QaError> {
    db.actor_json(
        id,
        &format!("select to_jsonb(public.{name}({}));", args.join(",")),
    )
    .await
}

async fn action(
    db: &TestDatabase,
    id: &str,
    course: &str,
    target: &str,
    command: &str,
    input: &Value,
    version: i64,
) -> Result<Value, QaError> {
    rpc(
        db,
        id,
        "course_assignment_action",
        &[
            q(course),
            q(target),
            q(command),
            q(&input.to_string()),
            version.to_string(),
        ],
    )
    .await
}

async fn view(
    db: &TestDatabase,
    id: &str,
    course: &str,
    detail: bool,
    target: &str,
) -> Result<Value, QaError> {
    rpc(
        db,
        id,
        "course_assignments",
        &[
            q(course),
            if detail { q(target) } else { "null".to_owned() },
            "0".to_owned(),
        ],
    )
    .await
}

async fn feedback_links(db: &TestDatabase, id: &str) -> Result<Vec<String>, QaError> {
    let inbox = rpc(db, id, "notification_inbox", &[]).await?;
    let items = inbox["items"]
        .as_array()
        .ok_or_else(|| QaError::new("notification_inbox missing items array"))?;
    Ok(items
        .iter()
        .filter(|item| item["kind"] == "course_assignment_feedback")
        .filter_map(|item| item["href"].as_str().map(str::to_owned))
        .collect())
}

async fn scan(
    db: &TestDatabase,
    version: &Value,
    verb: &str,
    lease: Option<&str>,
    hash: Option<&str>,
    scanner: Option<&str>,
) -> Result<String, QaError> {
    let doc_id = version["document_id"]
        .as_str()
        .ok_or_else(|| QaError::new("missing document_id"))?;
    let ver_id = version["version_id"]
        .as_str()
        .ok_or_else(|| QaError::new("missing version_id"))?;
    let args = [Some(doc_id), Some(ver_id), Some(verb), lease, hash, scanner]
        .into_iter()
        .map(|v| match v {
            Some(s) => q(s),
            None => "null".to_owned(),
        })
        .collect::<Vec<_>>()
        .join(",");
    db.sql(&format!(
        "begin;set local role service_role;select public.course_submission_scan({args});commit;"
    ))
    .await
}

async fn promote(
    db: &TestDatabase,
    version: &Value,
    verdict: &str,
    digest: &str,
    scanner: &str,
) -> Result<(), QaError> {
    let lease = scan(db, version, "begin", None, Some(digest), None).await?;
    scan(
        db,
        version,
        verdict,
        Some(&lease),
        Some(digest),
        Some(scanner),
    )
    .await?;
    scan(db, version, "end", Some(&lease), None, None).await?;
    Ok(())
}

#[tokio::test]
async fn db_course_assignments() {
    if !qa::require_portal_test_mode("db_course_assignments") {
        return;
    }

    with_default_test_database("course_assignments", |db| async move {
        let admin = random_uuid();
        let learner = random_uuid();
        let peer = random_uuid();
        let client = random_uuid();
        let org = random_uuid();
        let template = random_uuid();
        let run = random_uuid();
        let assignment = random_uuid();
        let outsider = random_uuid();
        let other_org = random_uuid();
        let other_run = random_uuid();

        let users_values = [&admin, &learner, &peer, &client, &outsider]
            .into_iter()
            .map(|id| {
                let email = format!("{id}@example.invalid");
                format!("({},{},now())", q(id), q(&email))
            })
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "\n    insert into auth.users(id,email,email_confirmed_at) values\n      {users_values};\n    \
             insert into public.user_roles(user_id,role) values\n      \
             ({},'admin'),({},'participant'),({},'participant'),({},'client'),({},'participant');\n    \
             insert into public.organisations(id,name) values\n      \
             ({},'Fictional assignment company'),({},'Fictional separate company');\n    \
             insert into public.client_organisation_memberships(user_id,organisation_id) values({},{});\n    \
             insert into public.course_templates(id,title,syllabus) values({},'Fictional course','Practical work');\n    \
             insert into public.course_runs(id,template_id,organisation_id) values\n      \
             ({},{},{}),({},{},{});\n    \
             insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)\n      \
             values ({},{},'enrolled',{}),({},{},'enrolled',{}),({},{},'enrolled',{});\n  ",
            q(&admin),
            q(&learner),
            q(&peer),
            q(&client),
            q(&outsider),
            q(&org),
            q(&other_org),
            q(&client),
            q(&org),
            q(&template),
            q(&run),
            q(&template),
            q(&org),
            q(&other_run),
            q(&template),
            q(&other_org),
            q(&run),
            q(&learner),
            q(&admin),
            q(&run),
            q(&peer),
            q(&admin),
            q(&run),
            q(&outsider),
            q(&admin),
        ))
        .await?;

        for participant in [&learner, &peer, &outsider] {
            let link = random_uuid();
            db.sql(&format!(
                "\n      insert into private.company_participant_link_requests(id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at)\n        \
                 select {},{},{},{},luminovia_user_id,id,'accepted',now() + interval '2 days'\n        \
                 from public.profiles where id={};\n      \
                 insert into private.company_participant_memberships(organisation_id,user_id,status,link_request_id,invited_by,joined_at,version)\n        \
                 values({},{},'active',{},{},now(),1);\n    ",
                q(&link),
                q(&org),
                q(&admin),
                q(&random_uuid()),
                q(participant),
                q(&org),
                q(participant),
                q(&link),
                q(&admin),
            ))
            .await?;
        }

        let feedback_href = |id: &str| format!("/courses/{run}/workspace?assignment={id}#course-submissions");
        let due_at = format_utc_millis(now_ms() + 60_000 * 60)?;
        let rubric = json!([
            {
                "label": "Evidence",
                "levels": [
                    { "label": "Missing", "points": 0 },
                    { "label": "Meets criteria", "points": 8 },
                ],
            }
        ]);
        let definition = json!({
            "title": "Practical lab",
            "instructions": "Upload your fictional evidence.",
            "due_at": due_at,
            "max_attempts": 2,
            "rubric": rubric,
        });

        assert_rejects(view(&db, &client, &run, false, &assignment).await, "42501");
        assert_rejects(
            action(&db, &client, &run, &assignment, "save", &definition, 0).await,
            "42501",
        );

        for company in [&org, &other_org] {
            rpc(
                &db,
                &admin,
                "set_company_premium",
                &[
                    q(company),
                    "true".to_owned(),
                    "0".to_owned(),
                    q(&random_uuid()),
                ],
            )
            .await?;
        }

        assert_rejects(
            view(&db, &client, &other_run, false, &assignment).await,
            "42501",
        );
        assert_rejects(
            action(&db, &client, &other_run, &random_uuid(), "save", &definition, 0).await,
            "42501",
        );
        assert_rejects(
            action(
                &db,
                &admin,
                &run,
                &assignment,
                "save",
                &json!({
                    "title": definition["title"],
                    "instructions": definition["instructions"],
                    "due_at": definition["due_at"],
                    "max_attempts": definition["max_attempts"],
                    "rubric": [
                        {
                            "label": "Evidence",
                            "levels": [
                                { "label": "A", "points": 2 },
                                { "label": "B", "points": 1 },
                            ],
                        }
                    ],
                }),
                0,
            )
            .await,
            "22023",
        );

        action(&db, &client, &run, &assignment, "save", &definition, 0).await?;
        let draft = view(&db, &client, &run, true, &assignment).await?;
        assert_eq!(draft["can_manage"], true);
        assert_eq!(draft["detail"]["title"], definition["title"]);
        assert_eq!(draft["detail"]["published_version"], Value::Null);
        assert_eq!(
            view(&db, &learner, &run, false, &assignment).await?["assignments"],
            json!([])
        );
        assert_rejects(view(&db, &learner, &run, true, &assignment).await, "42501");

        // A contact enrolled as a participant still sees only their course's learner view.
        db.sql(&format!(
            "insert into public.user_roles(user_id,role) values({},'client');\n    \
             insert into public.client_organisation_memberships(user_id,organisation_id) values({},{});",
            q(&peer),
            q(&peer),
            q(&org),
        ))
        .await?;
        assert_eq!(
            view(&db, &peer, &run, false, &assignment).await?,
            json!({ "can_manage": false, "assignments": [], "detail": null })
        );
        assert_rejects(
            action(&db, &peer, &run, &assignment, "publish", &json!({}), 1).await,
            "42501",
        );
        assert_rejects(
            action(&db, &client, &run, &assignment, "publish", &json!({}), 0).await,
            "PT409",
        );
        action(&db, &client, &run, &assignment, "publish", &json!({}), 1).await?;
        assert_eq!(
            view(&db, &learner, &run, true, &assignment).await?["detail"]["can_submit"],
            true
        );
        assert_eq!(
            view(&db, &peer, &run, true, &assignment).await?["detail"]["can_submit"],
            true
        );

        db.sql(&format!(
            "update public.client_organisation_memberships set removed_at=now()\n      \
             where user_id={} and organisation_id={};\n    \
             delete from public.user_roles where user_id={} and role='client';",
            q(&peer),
            q(&org),
            q(&peer),
        ))
        .await?;
        assert_eq!(
            view(&db, &client, &run, true, &assignment).await?["detail"]["can_submit"],
            false
        );

        let digest = "a".repeat(64);
        let reserve = |id: String, token: String, target: String| {
            let db = db.clone();
            let run = run.clone();
            let digest = digest.clone();
            async move {
                rpc(
                    &db,
                    &id,
                    "reserve_course_assignment_submission",
                    &[
                        q(&run),
                        q(&target),
                        q("evidence.pdf"),
                        q("application/pdf"),
                        "120".to_owned(),
                        q(&token),
                        q(&digest),
                    ],
                )
                .await
            }
        };

        let token = random_uuid();
        let file = reserve(learner.clone(), token.clone(), assignment.clone()).await?;
        assert_eq!(
            reserve(learner.clone(), token, assignment.clone()).await?,
            file
        );
        let file_doc = file["document_id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing document_id"))?;
        let file_ver = file["version_id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing version_id"))?;
        assert_eq!(
            rpc(
                &db,
                &learner,
                "course_submission_status",
                &[q(&run), q(file_doc), q(file_ver)],
            )
            .await?["document"]["kind"],
            "participant_submission"
        );
        assert_rejects(
            action(
                &db,
                &learner,
                &run,
                &assignment,
                "submit",
                &json!({ "file_version_id": file_ver }),
                1,
            )
            .await,
            "42501",
        );
        assert_rejects(
            action(
                &db,
                &peer,
                &run,
                &assignment,
                "submit",
                &json!({ "file_version_id": file_ver }),
                1,
            )
            .await,
            "42501",
        );
        assert_eq!(
            rpc(&db, &admin, "course_submissions", &[q(&run), "null".to_owned()]).await?["entries"],
            json!([])
        );
        assert_rejects(
            rpc(
                &db,
                &client,
                "course_submission_access",
                &[q(&run), q(file_ver), "false".to_owned()],
            )
            .await,
            "42501",
        );

        let default_scanner = "Luminovia file format validation v1";
        let rejected = reserve(learner.clone(), random_uuid(), assignment.clone()).await?;
        let rejected_ver = rejected["version_id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing rejected version_id"))?;
        promote(
            &db,
            &rejected,
            "rejected",
            &digest,
            "ClamAV 1.5.5/28196/Sun Nov 29 06:25:42 2026",
        )
        .await?;
        assert_rejects(
            action(
                &db,
                &learner,
                &run,
                &assignment,
                "submit",
                &json!({ "file_version_id": rejected_ver }),
                1,
            )
            .await,
            "42501",
        );
        promote(&db, &file, "clean", &digest, default_scanner).await?;
        let receipt = action(
            &db,
            &learner,
            &run,
            &assignment,
            "submit",
            &json!({ "file_version_id": file_ver }),
            1,
        )
        .await?;
        assert_eq!(
            action(
                &db,
                &learner,
                &run,
                &assignment,
                "submit",
                &json!({ "file_version_id": file_ver }),
                1,
            )
            .await?,
            receipt
        );
        let receipt_id = receipt["id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing receipt id"))?
            .to_owned();
        assert_eq!(
            view(&db, &peer, &run, true, &assignment).await?["detail"]["attempts"]
                .as_array()
                .map(Vec::len),
            Some(0)
        );
        assert_eq!(
            view(&db, &learner, &run, true, &assignment).await?["detail"]["can_submit"],
            false
        );
        let company_projection = view(&db, &client, &run, true, &assignment).await?;
        assert_eq!(company_projection["detail"]["attempts"], json!([]));
        assert_eq!(company_projection["detail"]["teams"], json!([]));
        assert_rejects(
            action(
                &db,
                &client,
                &run,
                &assignment,
                "review",
                &json!({ "attempt_id": receipt_id }),
                0,
            )
            .await,
            "42501",
        );
        assert_rejects(
            action(
                &db,
                &client,
                &run,
                &assignment,
                "import_reviews",
                &json!({ "rows": [] }),
                0,
            )
            .await,
            "42501",
        );
        assert_rejects(
            action(
                &db,
                &client,
                &run,
                &assignment,
                "save_team",
                &json!({}),
                0,
            )
            .await,
            "42501",
        );
        assert_eq!(
            rpc(
                &db,
                &admin,
                "course_submission_access",
                &[q(&run), q(file_ver), "false".to_owned()],
            )
            .await?["sha256"],
            digest
        );
        assert_rejects(
            rpc(
                &db,
                &client,
                "course_submission_access",
                &[q(&run), q(file_ver), "false".to_owned()],
            )
            .await,
            "42501",
        );
        assert_rejects(
            rpc(
                &db,
                &peer,
                "course_submission_access",
                &[q(&run), q(file_ver), "false".to_owned()],
            )
            .await,
            "42501",
        );

        let review = json!({
            "attempt_id": receipt_id,
            "scores": [8],
            "feedback": "Please revise the lab notes.",
            "private_note": "Staff-only moderation note",
            "state": "draft",
        });
        assert_rejects(
            action(&db, &peer, &run, &assignment, "review", &review, 0).await,
            "42501",
        );
        assert_rejects(
            action(
                &db,
                &admin,
                &run,
                &assignment,
                "review",
                &json!({
                    "attempt_id": receipt_id,
                    "scores": [7],
                    "feedback": review["feedback"],
                    "private_note": review["private_note"],
                    "state": review["state"],
                }),
                0,
            )
            .await,
            "22023",
        );

        let import_reviews = |rows: Value, who: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let run = run.clone();
            let assignment = assignment.clone();
            async move {
                let payload = json!({ "rows": rows });
                action(&db, &who, &run, &assignment, "import_reviews", &payload, 0).await
            }
        };

        let admin_view_1 = view(&db, &admin, &run, true, &assignment).await?;
        let importable = &admin_view_1["detail"]["attempts"][0];
        assert_eq!(importable["rubric_version"], 1);
        assert_eq!(importable["import_eligible"], true);
        assert_eq!(
            view(&db, &learner, &run, true, &assignment).await?["detail"]["attempts"][0]
                ["import_eligible"],
            Value::Null
        );
        assert_rejects(
            import_reviews(json!([import_row(&receipt_id, 1, 0, &[0])]), &peer).await,
            "42501",
        );
        assert_rejects(
            import_reviews(json!([import_row(&receipt_id, 2, 0, &[0])]), &admin).await,
            "PT409",
        );
        assert_rejects(
            import_reviews(json!([import_row(&receipt_id, 1, 0, &[7])]), &admin).await,
            "22023",
        );
        assert_rejects(
            import_reviews(
                json!([
                    import_row(&receipt_id, 1, 0, &[0]),
                    import_row(&receipt_id, 1, 0, &[0]),
                ]),
                &admin,
            )
            .await,
            "22023",
        );
        assert_eq!(
            view(&db, &admin, &run, true, &assignment).await?["detail"]["attempts"][0]["review"],
            Value::Null
        );

        let learner_enrolment = format!(
            "where course_run_id={} and user_id={}",
            q(&run),
            q(&learner)
        );
        db.sql(&format!(
            "update public.course_enrolments set status='removed' {learner_enrolment}"
        ))
        .await?;
        assert_eq!(
            view(&db, &admin, &run, true, &assignment).await?["detail"]["attempts"][0]
                ["import_eligible"],
            false
        );
        assert_rejects(
            import_reviews(json!([import_row(&receipt_id, 1, 0, &[0])]), &admin).await,
            "PT409",
        );
        db.sql(&format!(
            "update public.course_enrolments set status='enrolled' {learner_enrolment}"
        ))
        .await?;
        action(&db, &admin, &run, &assignment, "review", &review, 0).await?;
        assert_rejects(
            import_reviews(json!([import_row(&receipt_id, 1, 0, &[0])]), &admin).await,
            "PT409",
        );
        assert_eq!(
            import_reviews(json!([import_row(&receipt_id, 1, 1, &[0])]), &admin).await?,
            json!({ "id": assignment, "imported": 1 })
        );
        let admin_view_2 = view(&db, &admin, &run, true, &assignment).await?;
        let imported = &admin_view_2["detail"]["attempts"][0]["review"];
        assert_eq!(imported["scores"], json!([0]));
        assert_eq!(imported["feedback"], review["feedback"]);
        assert_eq!(imported["private_note"], review["private_note"]);
        assert_eq!(
            view(&db, &learner, &run, true, &assignment).await?["detail"]["attempts"][0]["review"],
            Value::Null
        );
        assert_eq!(feedback_links(&db, &learner).await?, Vec::<String>::new());

        let revision_requested_review = json!({
            "attempt_id": receipt_id,
            "scores": review["scores"],
            "feedback": review["feedback"],
            "private_note": review["private_note"],
            "state": "revision_requested",
        });
        assert_rejects(
            action(
                &db,
                &admin,
                &run,
                &assignment,
                "review",
                &revision_requested_review,
                0,
            )
            .await,
            "PT409",
        );
        action(
            &db,
            &admin,
            &run,
            &assignment,
            "review",
            &revision_requested_review,
            2,
        )
        .await?;
        assert_rejects(
            import_reviews(json!([import_row(&receipt_id, 1, 3, &[0])]), &admin).await,
            "PT409",
        );
        let resubmission_resp = view(&db, &learner, &run, true, &assignment).await?;
        let resubmission_view = &resubmission_resp["detail"];
        assert_eq!(
            resubmission_view["attempts"][0]["review"]["feedback"],
            review["feedback"]
        );
        assert_eq!(
            resubmission_view["attempts"][0]["review"]["private_note"],
            Value::Null
        );
        assert_eq!(resubmission_view["can_submit"], true);
        assert_eq!(
            feedback_links(&db, &learner).await?,
            vec![feedback_href(&assignment)]
        );
        db.sql(&format!(
            "insert into public.notifications(user_id,kind,resource_id) values\n    \
             ({},'course_assignment_feedback',{}),\n    \
             ({},'course_assignment_feedback',{});",
            q(&peer),
            q(&receipt_id),
            q(&client),
            q(&receipt_id),
        ))
        .await?;
        assert_eq!(feedback_links(&db, &peer).await?, Vec::<String>::new());
        assert_eq!(feedback_links(&db, &client).await?, Vec::<String>::new());
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.notifications where user_id={} and kind='course_assignment_feedback'",
                q(&learner),
            ))
            .await?,
            "1"
        );

        let mut updated_rubric_0 = rubric[0].clone();
        updated_rubric_0["label"] = json!("Updated evidence");
        action(
            &db,
            &admin,
            &run,
            &assignment,
            "save",
            &json!({
                "title": definition["title"],
                "instructions": definition["instructions"],
                "due_at": definition["due_at"],
                "max_attempts": definition["max_attempts"],
                "rubric": [updated_rubric_0],
            }),
            1,
        )
        .await?;
        action(&db, &admin, &run, &assignment, "publish", &json!({}), 2).await?;
        assert_eq!(
            view(&db, &learner, &run, true, &assignment).await?["detail"]["attempts"][0]
                ["rubric"][0]["label"],
            "Evidence"
        );

        let newer = reserve(learner.clone(), random_uuid(), assignment.clone()).await?;
        let rival = reserve(learner.clone(), random_uuid(), assignment.clone()).await?;
        promote(&db, &newer, "clean", &digest, default_scanner).await?;
        promote(&db, &rival, "clean", &digest, default_scanner).await?;
        let newer_ver = newer["version_id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing newer version_id"))?;
        let rival_ver = rival["version_id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing rival version_id"))?;
        let newer_payload = json!({ "file_version_id": newer_ver });
        let rival_payload = json!({ "file_version_id": rival_ver });
        let (submit_1, submit_2) = tokio::join!(
            action(
                &db,
                &learner,
                &run,
                &assignment,
                "submit",
                &newer_payload,
                2,
            ),
            action(
                &db,
                &learner,
                &run,
                &assignment,
                "submit",
                &rival_payload,
                2,
            ),
        );
        let settled_submits = [submit_1, submit_2];
        let fulfilled_count = settled_submits.iter().filter(|r| r.is_ok()).count();
        assert_eq!(fulfilled_count, 1);
        let final_submit = settled_submits
            .into_iter()
            .find_map(Result::ok)
            .ok_or_else(|| QaError::new("expected one successful submit"))?;
        let final_id = final_submit["id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing final attempt id"))?;

        action(
            &db,
            &admin,
            &run,
            &assignment,
            "review",
            &json!({
                "attempt_id": final_id,
                "scores": review["scores"],
                "feedback": review["feedback"],
                "private_note": review["private_note"],
                "state": "released",
            }),
            0,
        )
        .await?;
        assert_eq!(
            view(&db, &learner, &run, true, &assignment).await?["detail"]["attempts"][0]["review"]
                ["state"],
            "released"
        );
        assert_eq!(
            view(&db, &learner, &run, true, &assignment).await?["detail"]["can_submit"],
            false
        );

        let extended = format_utc_millis(now_ms() + 3 * 60_000 * 60)?;
        action(
            &db,
            &client,
            &run,
            &assignment,
            "extend",
            &json!({ "user_id": peer, "due_at": extended }),
            0,
        )
        .await?;
        let company_ext_view = view(&db, &client, &run, true, &assignment).await?;
        let company_extension = company_ext_view["detail"]["extensions"]
            .as_array()
            .and_then(|exts| exts.iter().find(|ext| ext["user_id"] == peer))
            .ok_or_else(|| QaError::new("missing peer extension"))?;
        let company_ext_due = company_extension["due_at"]
            .as_str()
            .ok_or_else(|| QaError::new("missing extension due_at"))?;
        assert_eq!(parse_iso_ms(company_ext_due)?, parse_iso_ms(&extended)?);
        assert_rejects(
            action(
                &db,
                &admin,
                &run,
                &assignment,
                "extend",
                &json!({ "user_id": peer, "due_at": extended }),
                0,
            )
            .await,
            "PT409",
        );
        let peer_effective = view(&db, &peer, &run, true, &assignment).await?;
        let peer_eff_due = peer_effective["detail"]["effective_due_at"]
            .as_str()
            .ok_or_else(|| QaError::new("missing peer effective_due_at"))?;
        assert_eq!(parse_iso_ms(peer_eff_due)?, parse_iso_ms(&extended)?);
        let learner_effective = view(&db, &learner, &run, true, &assignment).await?;
        let learner_eff_due = learner_effective["detail"]["effective_due_at"]
            .as_str()
            .ok_or_else(|| QaError::new("missing learner effective_due_at"))?;
        assert_eq!(parse_iso_ms(learner_eff_due)?, parse_iso_ms(&due_at)?);

        let team_assignment = random_uuid();
        let team_id = random_uuid();
        let team_rubric = json!([
            {
                "label": "Independent team rubric",
                "levels": [
                    { "label": "Missing", "points": 0 },
                    { "label": "Complete", "points": 12 },
                ],
            }
        ]);
        let team = json!({
            "team_id": team_id,
            "title": "Lab team",
            "member_ids": [learner, peer],
            "due_at": extended,
            "max_attempts": 1,
            "rubric": team_rubric,
        });

        let team_action = |id: &str, command: &str, input: &Value, version: i64| {
            let db = db.clone();
            let id = id.to_owned();
            let run = run.clone();
            let team_assignment = team_assignment.clone();
            let command = command.to_owned();
            let input = input.clone();
            async move { action(&db, &id, &run, &team_assignment, &command, &input, version).await }
        };
        let team_view = |id: &str| {
            let db = db.clone();
            let id = id.to_owned();
            let run = run.clone();
            let team_assignment = team_assignment.clone();
            async move {
                Ok::<Value, QaError>(
                    view(&db, &id, &run, true, &team_assignment).await?["detail"].clone(),
                )
            }
        };
        let download = |id: &str, version_id: &str| {
            let db = db.clone();
            let id = id.to_owned();
            let run = run.clone();
            let version_id = version_id.to_owned();
            async move {
                rpc(
                    &db,
                    &id,
                    "course_submission_access",
                    &[q(&run), q(&version_id), "false".to_owned()],
                )
                .await
            }
        };

        team_action(
            &admin,
            "save",
            &json!({
                "title": "Shared lab",
                "instructions": definition["instructions"],
                "due_at": definition["due_at"],
                "max_attempts": definition["max_attempts"],
                "rubric": definition["rubric"],
            }),
            0,
        )
        .await?;
        team_action(&admin, "publish", &json!({}), 1).await?;
        assert_rejects(team_action(&learner, "save_team", &team, 0).await, "42501");
        assert_eq!(
            team_action(&admin, "save_team", &team, 0).await?["id"],
            team_id
        );
        assert_rejects(
            team_action(
                &admin,
                "save_team",
                &json!({
                    "team_id": random_uuid(),
                    "title": "Competing team",
                    "member_ids": team["member_ids"],
                    "due_at": team["due_at"],
                    "max_attempts": team["max_attempts"],
                    "rubric": team["rubric"],
                }),
                0,
            )
            .await,
            "PT409",
        );
        assert_rejects(team_action(&admin, "save_team", &team, 0).await, "PT409");

        let admin_team_members: BTreeSet<String> = team_view(&admin).await?["teams"][0]
            ["member_ids"]
            .as_array()
            .ok_or_else(|| QaError::new("missing team member_ids"))?
            .iter()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect();
        let expected_members: BTreeSet<String> = [learner.clone(), peer.clone()].into_iter().collect();
        assert_eq!(admin_team_members, expected_members);
        let peer_team_due = team_view(&peer).await?["effective_due_at"]
            .as_str()
            .ok_or_else(|| QaError::new("missing peer team effective_due_at"))?
            .to_owned();
        assert_eq!(parse_iso_ms(&peer_team_due)?, parse_iso_ms(&extended)?);
        assert_eq!(
            team_view(&peer).await?["teams"][0]["member_ids"],
            json!([])
        );
        assert_eq!(team_view(&outsider).await?["teams"], json!([]));

        let (team_file, other_file) = tokio::try_join!(
            reserve(learner.clone(), random_uuid(), team_assignment.clone()),
            reserve(peer.clone(), random_uuid(), team_assignment.clone()),
        )?;
        promote(&db, &team_file, "clean", &digest, default_scanner).await?;
        promote(&db, &other_file, "clean", &digest, default_scanner).await?;
        let team_file_ver = team_file["version_id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing team_file version_id"))?;
        let other_file_ver = other_file["version_id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing other_file version_id"))?;

        assert_rejects(download(&peer, team_file_ver).await, "42501");
        let submitted = team_action(
            &learner,
            "submit",
            &json!({ "file_version_id": team_file_ver }),
            1,
        )
        .await?;
        assert_rejects(
            team_action(
                &peer,
                "submit",
                &json!({ "file_version_id": other_file_ver }),
                1,
            )
            .await,
            "42501",
        );
        assert_eq!(
            team_view(&peer).await?["attempts"][0]["id"],
            submitted["id"]
        );
        assert_eq!(
            team_view(&peer).await?["attempts"][0]["team_title"],
            team["title"]
        );
        assert_eq!(download(&peer, team_file_ver).await?["sha256"], digest);
        assert_eq!(team_view(&peer).await?["teams"][0]["locked"], true);
        assert_eq!(
            team_view(&outsider).await?["attempts"]
                .as_array()
                .map(Vec::len),
            Some(0)
        );
        assert_rejects(download(&outsider, team_file_ver).await, "42501");
        assert_rejects(
            team_action(&admin, "remove_team", &json!({ "team_id": team_id }), 1).await,
            "PT409",
        );
        assert_rejects(
            team_action(
                &admin,
                "save_team",
                &json!({
                    "team_id": team["team_id"],
                    "title": team["title"],
                    "member_ids": [learner, outsider],
                    "due_at": team["due_at"],
                    "max_attempts": team["max_attempts"],
                    "rubric": team["rubric"],
                }),
                1,
            )
            .await,
            "PT409",
        );

        let submitted_id = submitted["id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing submitted attempt id"))?;
        let team_review = json!({
            "attempt_id": submitted_id,
            "scores": review["scores"],
            "feedback": review["feedback"],
            "private_note": review["private_note"],
            "state": "revision_requested",
        });
        assert_eq!(
            team_view(&peer).await?["attempts"][0]["rubric"],
            team["rubric"]
        );
        assert_rejects(
            team_action(&admin, "review", &team_review, 0).await,
            "22023",
        );
        team_action(
            &admin,
            "review",
            &json!({
                "attempt_id": submitted_id,
                "scores": [12],
                "feedback": review["feedback"],
                "private_note": review["private_note"],
                "state": "revision_requested",
            }),
            0,
        )
        .await?;
        assert_eq!(team_view(&peer).await?["can_submit"], false);
        assert_rejects(
            team_action(
                &peer,
                "submit",
                &json!({ "file_version_id": other_file_ver }),
                1,
            )
            .await,
            "42501",
        );
        team_action(
            &admin,
            "save_team",
            &json!({
                "team_id": team["team_id"],
                "title": team["title"],
                "member_ids": team["member_ids"],
                "due_at": team["due_at"],
                "max_attempts": 2,
                "rubric": null,
            }),
            1,
        )
        .await?;
        assert_eq!(team_view(&peer).await?["can_submit"], true);
        assert_eq!(
            team_view(&peer).await?["attempts"][0]["rubric"],
            team["rubric"]
        );
        let revised = team_action(
            &peer,
            "submit",
            &json!({ "file_version_id": other_file_ver }),
            1,
        )
        .await?;
        assert_eq!(
            team_view(&learner).await?["attempts"][0]["id"],
            revised["id"]
        );
        assert_eq!(team_view(&learner).await?["attempts"][0]["attempt_no"], 2);

        let completion_evidence = |id: &str| {
            let db = db.clone();
            let team_assignment = team_assignment.clone();
            let id = id.to_owned();
            async move {
                db.sql(&format!(
                    "select private.course_completion_assignment_released({},{})",
                    q(&team_assignment),
                    q(&id),
                ))
                .await
            }
        };

        let revised_id = revised["id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing revised attempt id"))?;
        assert_eq!(completion_evidence(&learner).await?, "f");
        assert_eq!(
            team_view(&admin).await?["attempts"][0]["import_eligible"],
            true
        );
        assert_eq!(
            team_action(
                &admin,
                "import_reviews",
                &json!({ "rows": [import_row(revised_id, 1, 0, &[8])] }),
                0,
            )
            .await?,
            json!({ "id": team_assignment, "imported": 1 })
        );
        assert_eq!(
            team_view(&peer).await?["attempts"][0]["review"],
            Value::Null
        );
        assert_eq!(completion_evidence(&learner).await?, "f");
        team_action(
            &admin,
            "review",
            &json!({
                "attempt_id": revised_id,
                "scores": review["scores"],
                "feedback": review["feedback"],
                "private_note": review["private_note"],
                "state": "released",
            }),
            1,
        )
        .await?;
        assert_eq!(
            team_view(&learner).await?["attempts"][0]["review"]["state"],
            "released"
        );
        assert_eq!(
            team_view(&peer).await?["attempts"][0]["review"]["private_note"],
            Value::Null
        );
        for member in [&learner, &peer] {
            assert_eq!(completion_evidence(member).await?, "t");
            let evidence = db
                .sql_json(&format!(
                    "select private.course_weighted_source({},{},{})",
                    q(&run),
                    q(member),
                    q(&team_assignment),
                ))
                .await?;
            assert_eq!(evidence["attempt"], revised["id"]);
            assert_eq!(evidence["score"].as_f64(), Some(100.0));
        }
        assert_eq!(completion_evidence(&outsider).await?, "f");
        for member in [&learner, &peer] {
            assert!(
                feedback_links(&db, member)
                    .await?
                    .contains(&feedback_href(&team_assignment))
            );
        }
        assert_eq!(feedback_links(&db, &outsider).await?, Vec::<String>::new());
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.notifications where resource_id={} and kind='course_assignment_feedback'",
                q(revised_id),
            ))
            .await?,
            "2"
        );

        db.sql(&format!(
            "update public.course_enrolments set status='removed' where course_run_id={} and user_id={};",
            q(&run),
            q(&learner),
        ))
        .await?;
        assert_rejects(view(&db, &learner, &run, true, &assignment).await, "42501");
        assert_rejects(team_view(&learner).await, "42501");
        assert_eq!(feedback_links(&db, &learner).await?, Vec::<String>::new());
        assert!(
            feedback_links(&db, &peer)
                .await?
                .contains(&feedback_href(&team_assignment))
        );
        assert_eq!(completion_evidence(&learner).await?, "f");
        assert_rejects(download(&learner, other_file_ver).await, "42501");
        assert_eq!(download(&peer, team_file_ver).await?["sha256"], digest);
        assert_rejects(
            rpc(
                &db,
                &learner,
                "course_submission_access",
                &[q(&run), q(file_ver), "false".to_owned()],
            )
            .await,
            "42501",
        );
        assert_eq!(
            db.sql(
                "select has_function_privilege('anon','public.course_assignment_action(uuid,uuid,text,jsonb,integer)','execute')"
            )
            .await?,
            "f"
        );
        db.sql(&format!(
            "update public.client_organisation_memberships set removed_at=now()\n    where user_id={} and organisation_id={};",
            q(&client),
            q(&org),
        ))
        .await?;
        assert_rejects(view(&db, &client, &run, true, &assignment).await, "42501");
        assert_rejects(
            action(&db, &client, &run, &random_uuid(), "save", &definition, 0).await,
            "42501",
        );

        println!("PASS own Premium company coursework planning and deadlines, with unrelated courses and private attempts denied");
        println!(
            "PASS individual and team assignment publication, exact scans, current membership, shared revisions and feedback, notifications and revocation"
        );
        Ok(())
    })
    .await
    .expect("db_course_assignments failed");
}
