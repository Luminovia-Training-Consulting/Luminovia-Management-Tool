//! Ported from `scripts/course-peer-feedback-db-tests.mjs`.
//! Exercises anonymous assignment, controlled release, safeguarding and deletion on real PostgreSQL.

use crate::qa::{
    self, QaError,
    academy::{format_utc_millis, now_ms},
    db::{TestDatabase, q, with_default_test_database},
    util::random_uuid,
};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::sync::Arc;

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

async fn read_round(
    db: &TestDatabase,
    who: &str,
    run: &str,
    round: Option<i64>,
) -> Result<Value, QaError> {
    let mut params = vec![q(run)];
    if let Some(r) = round {
        params.push(r.to_string());
    }
    rpc(db, who, "course_peer_feedback", &params).await
}

async fn command_round(
    db: &TestDatabase,
    who: &str,
    course: &str,
    action: &str,
    payload: &Value,
) -> Result<Value, QaError> {
    rpc(
        db,
        who,
        "course_peer_feedback_action",
        &[q(course), q(action), q(&payload.to_string())],
    )
    .await
}

fn definition(title: &str, label: &str, due_at: &str) -> Value {
    json!({
        "title": title,
        "instructions": "Provide a written solution.",
        "due_at": due_at,
        "max_attempts": 1,
        "rubric": [
            {
                "label": label,
                "levels": [
                    { "label": "Missing", "points": 0 },
                    { "label": "Provided", "points": 1 },
                ],
            },
        ],
    })
}

async fn assignment_action(
    db: &TestDatabase,
    admin: &str,
    run: &str,
    id: &str,
    action: &str,
    body: &Value,
    version: i64,
) -> Result<Value, QaError> {
    rpc(
        db,
        admin,
        "course_assignment_action",
        &[
            q(run),
            q(id),
            q(action),
            q(&body.to_string()),
            version.to_string(),
        ],
    )
    .await
}

#[tokio::test]
async fn db_course_peer_feedback() {
    if !qa::require_portal_test_mode("db_course_peer_feedback") {
        return;
    }

    with_default_test_database("course_peer_feedback", |db: Arc<TestDatabase>| async move {
        let admin = random_uuid();
        let organisation = random_uuid();
        let foreign_org = random_uuid();
        let template = random_uuid();
        let course = random_uuid();
        let foreign_course = random_uuid();
        let learners = [random_uuid(), random_uuid(), random_uuid(), random_uuid()];
        let requests = [random_uuid(), random_uuid(), random_uuid(), random_uuid()];

        let auth_users_values = std::iter::once(&admin)
            .chain(learners.iter())
            .map(|id| format!("({},{},now())", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        let learner_roles = learners
            .iter()
            .map(|id| format!("({},'participant')", q(id)))
            .collect::<Vec<_>>()
            .join(",");
        let link_requests_values = learners
            .iter()
            .enumerate()
            .map(|(index, id)| {
                format!(
                    "({},{},{},{},
      (select luminovia_user_id from public.profiles where id={}),{},'accepted',now()+interval '1 day')",
                    q(&requests[index]),
                    q(&organisation),
                    q(&admin),
                    q(&random_uuid()),
                    q(id),
                    q(id),
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        let memberships_values = learners
            .iter()
            .enumerate()
            .map(|(index, id)| {
                format!(
                    "({},{},'active',{},{},now())",
                    q(&organisation),
                    q(id),
                    q(&requests[index]),
                    q(&admin),
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        let enrolments_values = learners
            .iter()
            .map(|id| format!("({},{},'enrolled',{})", q(&course), q(id), q(&admin)))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "
    insert into auth.users(id,email,email_confirmed_at) values
      {auth_users_values};
    insert into public.user_roles(user_id,role) values ({},'admin'),
      {learner_roles};
    insert into public.organisations(id,name) values
      ({},'Fictional peer course'),({},'Other peer course');
    insert into public.course_templates(id,title) values ({},'Fictional learning exercise');
    insert into public.course_runs(id,template_id,organisation_id,published) values
      ({},{},{},true),({},{},{},true);
    insert into private.company_participant_link_requests(
      id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at
    ) values {link_requests_values};
    insert into private.company_participant_memberships(organisation_id,user_id,status,link_request_id,invited_by,joined_at)
      values {memberships_values};
    insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)
      values {enrolments_values};
  ",
            q(&admin),
            q(&organisation),
            q(&foreign_org),
            q(&template),
            q(&course),
            q(&template),
            q(&organisation),
            q(&foreign_course),
            q(&template),
            q(&foreign_org),
        ))
        .await?;

        for org in [&organisation, &foreign_org] {
            rpc(
                &db,
                &admin,
                "set_company_premium",
                &[q(org), "true".to_owned(), "0".to_owned(), q(&random_uuid())],
            )
            .await?;
        }

        let [first, second, third, withdrawn] = &learners;

        let err = read_round(&db, first, &foreign_course, None)
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        let err = command_round(
            &db,
            first,
            &course,
            "open",
            &json!({ "body": "An unauthorized round" }),
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        assert_eq!(
            command_round(
                &db,
                &admin,
                &course,
                "open",
                &json!({ "body": "Explain the problem you investigated" }),
            )
            .await?,
            true
        );

        let err = command_round(
            &db,
            &admin,
            &course,
            "open",
            &json!({ "round": 2, "body": "Round one is still open" }),
        )
        .await
        .expect_err("expected PT409");
        assert!(err.matches("PT409"), "{err}");

        assert_eq!(
            read_round(&db, first, &course, None).await?["own_entry"],
            Value::Null
        );

        for (index, learner) in learners.iter().enumerate() {
            assert_eq!(
                command_round(
                    &db,
                    learner,
                    &course,
                    "entry",
                    &json!({ "revision": 0, "body": format!("Entry {index}") }),
                )
                .await?,
                true
            );
        }

        let err = command_round(
            &db,
            first,
            &course,
            "approve_entry",
            &json!({ "revision": 1, "id": random_uuid() }),
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        assert_eq!(
            command_round(&db, withdrawn, &course, "withdraw", &json!({ "revision": 1 })).await?,
            true
        );
        assert_eq!(
            read_round(&db, withdrawn, &course, None).await?["own_entry"],
            Value::Null
        );
        assert_eq!(
            read_round(&db, first, &course, None).await?["assignment"],
            Value::Null
        );
        assert_eq!(
            read_round(&db, first, &course, None).await?["entries"]
                .as_array()
                .expect("entries")
                .len(),
            0
        );

        let err = command_round(&db, &admin, &course, "start", &json!({}))
            .await
            .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");

        let admin_entries = read_round(&db, &admin, &course, None).await?["entries"]
            .as_array()
            .expect("entries")
            .clone();
        for row in admin_entries {
            let mut keys: Vec<&str> = row
                .as_object()
                .expect("entry object")
                .keys()
                .map(String::as_str)
                .collect();
            keys.sort();
            assert_eq!(keys, ["approved", "attachment", "body", "id", "revision"]);
            command_round(
                &db,
                &admin,
                &course,
                "approve_entry",
                &json!({ "id": row["id"], "revision": row["revision"] }),
            )
            .await?;
        }

        let original = read_round(&db, &admin, &course, None).await?["entries"]
            .as_array()
            .expect("entries")
            .iter()
            .find(|row| row["body"] == "Entry 0")
            .cloned()
            .expect("Entry 0");

        assert_eq!(
            command_round(
                &db,
                first,
                &course,
                "entry",
                &json!({ "revision": 1, "body": "Updated entry 0" }),
            )
            .await?,
            true
        );
        assert_eq!(
            read_round(&db, first, &course, None).await?["own_entry"]["approved"],
            false
        );

        let err = command_round(
            &db,
            &admin,
            &course,
            "approve_entry",
            &json!({ "id": original["id"], "revision": 1 }),
        )
        .await
        .expect_err("expected PT409");
        assert!(err.matches("PT409"), "{err}");

        command_round(
            &db,
            &admin,
            &course,
            "approve_entry",
            &json!({ "id": original["id"], "revision": 2 }),
        )
        .await?;
        assert_eq!(
            command_round(&db, &admin, &course, "start", &json!({})).await?,
            true
        );
        assert_eq!(
            read_round(&db, withdrawn, &course, None).await?["assignment"],
            Value::Null
        );

        let active = [first, second, third];
        let (v0, v1, v2) = tokio::join!(
            read_round(&db, active[0], &course, None),
            read_round(&db, active[1], &course, None),
            read_round(&db, active[2], &course, None),
        );
        let views = [v0?, v1?, v2?];
        let mut linked_bodies = HashSet::new();
        for view in &views {
            let mut keys: Vec<&str> = view["assignment"]
                .as_object()
                .expect("assignment object")
                .keys()
                .map(String::as_str)
                .collect();
            keys.sort();
            assert_eq!(keys, ["attachment", "body", "feedback", "scores"]);
            assert_ne!(view["own_entry"]["body"], view["assignment"]["body"]);
            assert_eq!(view["received"], Value::Null);
            linked_bodies.insert(
                view["assignment"]["body"]
                    .as_str()
                    .expect("assignment body")
                    .to_owned(),
            );
        }
        assert_eq!(linked_bodies.len(), 3);

        let err = command_round(&db, first, &course, "withdraw", &json!({ "revision": 2 }))
            .await
            .expect_err("expected PT409");
        assert!(err.matches("PT409"), "{err}");

        let err = command_round(
            &db,
            withdrawn,
            &course,
            "feedback",
            &json!({ "body": "Unassigned feedback" }),
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        for (index, learner) in active.iter().enumerate() {
            assert_eq!(
                command_round(
                    &db,
                    learner,
                    &course,
                    "feedback",
                    &json!({ "body": format!("Review {index}") }),
                )
                .await?,
                true
            );
        }

        let err = command_round(&db, &admin, &course, "release", &json!({}))
            .await
            .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");

        let selected = read_round(&db, &admin, &course, None).await?["reviews"]
            .as_array()
            .expect("reviews")
            .iter()
            .find(|row| row["feedback"] == "Review 0")
            .cloned()
            .expect("Review 0");

        command_round(
            &db,
            &admin,
            &course,
            "approve_feedback",
            &json!({ "id": selected["id"] }),
        )
        .await?;
        assert_eq!(
            read_round(&db, second, &course, None).await?["received"],
            Value::Null
        );
        assert_eq!(
            command_round(&db, &admin, &course, "release", &json!({})).await?,
            true
        );

        let (r0, r1, r2) = tokio::join!(
            read_round(&db, active[0], &course, None),
            read_round(&db, active[1], &course, None),
            read_round(&db, active[2], &course, None),
        );
        let recipients = [r0?, r1?, r2?];
        assert_eq!(
            recipients
                .iter()
                .filter(|r| {
                    r.get("received")
                        .and_then(|rec| rec.get("feedback"))
                        .and_then(Value::as_str)
                        .is_some_and(|s| !s.is_empty())
                })
                .count(),
            1
        );
        let recipient_idx = recipients
            .iter()
            .position(|r| {
                r.get("received")
                    .and_then(|rec| rec.get("feedback"))
                    .and_then(Value::as_str)
                    == Some("Review 0")
            })
            .expect("Review 0 recipient");
        let recipient = active[recipient_idx];

        let err = command_round(
            &db,
            first,
            &course,
            "dispute",
            &json!({ "body": "This is not my review" }),
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        let local_assignment = random_uuid();
        let out_of_scope = random_uuid();
        let due_at = format_utc_millis(now_ms() + 86_400_000)?;

        assignment_action(
            &db,
            &admin,
            &course,
            &local_assignment,
            "save",
            &definition("Fictional rubric", "Explain results", &due_at),
            0,
        )
        .await?;
        assert_eq!(
            read_round(&db, &admin, &course, None).await?["available_assignments"],
            json!([])
        );
        assignment_action(
            &db,
            &admin,
            &course,
            &local_assignment,
            "publish",
            &json!({}),
            1,
        )
        .await?;
        assignment_action(
            &db,
            &admin,
            &foreign_course,
            &out_of_scope,
            "save",
            &definition("Foreign rubric", "Foreign results", &due_at),
            0,
        )
        .await?;
        assignment_action(
            &db,
            &admin,
            &foreign_course,
            &out_of_scope,
            "publish",
            &json!({}),
            1,
        )
        .await?;

        assert_eq!(
            read_round(&db, first, &course, None).await?["available_assignments"],
            json!([])
        );
        let admin_available_view = read_round(&db, &admin, &course, None).await?;
        let available_ids: Vec<&str> = admin_available_view["available_assignments"]
            .as_array()
            .expect("available_assignments")
            .iter()
            .filter_map(|item| item.get("id").and_then(Value::as_str))
            .collect();
        assert_eq!(available_ids, vec![local_assignment.as_str()]);

        let new_round = json!({
            "round": 2,
            "body": "Review a solution to another problem",
            "assignment_id": local_assignment,
            "assignment_version": 1,
            "scored": true,
        });

        let err = command_round(
            &db,
            &admin,
            &course,
            "open",
            &json!({ "round": 2, "body": "Scored without a rubric", "scored": true }),
        )
        .await
        .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");

        let err = command_round(
            &db,
            &admin,
            &course,
            "open",
            &json!({
                "round": 2,
                "body": "Review a solution to another problem",
                "assignment_id": out_of_scope,
                "assignment_version": 1,
                "scored": true,
            }),
        )
        .await
        .expect_err("expected PT409");
        assert!(err.matches("PT409"), "{err}");

        let err = command_round(
            &db,
            &admin,
            &course,
            "open",
            &json!({
                "round": 2,
                "body": "Review a solution to another problem",
                "assignment_id": local_assignment,
                "assignment_version": 2,
                "scored": true,
            }),
        )
        .await
        .expect_err("expected PT409");
        assert!(err.matches("PT409"), "{err}");

        let (o1, o2) = tokio::join!(
            command_round(&db, &admin, &course, "open", &new_round),
            command_round(&db, &admin, &course, "open", &new_round),
        );
        let open_err = match (o1, o2) {
            (Ok(_), Err(e)) | (Err(e), Ok(_)) => e,
            (Ok(_), Ok(_)) => panic!("expected only one open to succeed"),
            (Err(e1), Err(e2)) => panic!("expected one open success, got {e1} and {e2}"),
        };
        assert!(open_err.matches("PT409"), "{open_err}");

        let second_round = read_round(&db, first, &course, None).await?;
        assert_eq!(second_round["round_number"], 2);
        assert_eq!(
            second_round["assignment_rubric"],
            json!({
                "title": "Fictional rubric",
                "version": 1,
                "criteria": ["Explain results"],
            })
        );
        assert_eq!(
            read_round(&db, first, &course, Some(1)).await?["assignment_rubric"],
            Value::Null
        );
        assert_eq!(
            read_round(&db, first, &course, Some(1)).await?["scoring_rubric"],
            Value::Null
        );
        assert_eq!(
            second_round["scoring_rubric"],
            definition("", "Explain results", &due_at)["rubric"]
        );

        assignment_action(
            &db,
            &admin,
            &course,
            &local_assignment,
            "save",
            &definition("Revised rubric", "New criteria", &due_at),
            1,
        )
        .await?;
        assignment_action(
            &db,
            &admin,
            &course,
            &local_assignment,
            "publish",
            &json!({}),
            2,
        )
        .await?;
        assert_eq!(
            read_round(&db, first, &course, None).await?["assignment_rubric"]["criteria"][0],
            "Explain results"
        );
        let rounds_summary: Vec<(i64, &str)> = second_round["rounds"]
            .as_array()
            .expect("rounds")
            .iter()
            .map(|r| {
                (
                    r["number"].as_i64().expect("round number"),
                    r["stage"].as_str().expect("round stage"),
                )
            })
            .collect();
        assert_eq!(rounds_summary, vec![(2, "collecting"), (1, "released")]);
        assert_eq!(second_round["assignment"], Value::Null);
        assert_eq!(second_round["own_entry"], Value::Null);
        assert_eq!(
            read_round(&db, recipient, &course, Some(1)).await?["received"]["feedback"],
            "Review 0"
        );

        let err = read_round(&db, first, &foreign_course, Some(1))
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        let err = read_round(&db, first, &course, Some(3))
            .await
            .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");

        let err = command_round(
            &db,
            first,
            &course,
            "entry",
            &json!({ "revision": 0, "body": "Cannot overwrite a released entry" }),
        )
        .await
        .expect_err("expected PT409");
        assert!(err.matches("PT409"), "{err}");

        let err = command_round(
            &db,
            &admin,
            &course,
            "approve_entry",
            &json!({ "round": 2, "id": original["id"], "revision": 2 }),
        )
        .await
        .expect_err("expected PT409");
        assert!(err.matches("PT409"), "{err}");

        assert_eq!(
            command_round(
                &db,
                first,
                &course,
                "entry",
                &json!({ "round": 2, "revision": 0, "body": "An independent second entry" }),
            )
            .await?,
            true
        );
        assert_eq!(
            read_round(&db, first, &course, None).await?["own_entry"]["body"],
            "An independent second entry"
        );
        assert_eq!(
            read_round(&db, first, &course, Some(1)).await?["own_entry"]["body"],
            "Updated entry 0"
        );

        let sha = "d".repeat(64);
        let upload = rpc(
            &db,
            first,
            "reserve_learning_portfolio_evidence",
            &[
                q("learner-name.txt"),
                q("text/plain"),
                "33".to_owned(),
                q(&random_uuid()),
                q(&sha),
            ],
        )
        .await?;
        let upload_version_id = upload["version_id"]
            .as_str()
            .expect("upload version_id")
            .to_owned();
        let upload_document_id = upload["document_id"]
            .as_str()
            .expect("upload document_id")
            .to_owned();

        let attachment = |who: &str, version: &str, run: &str, round: i64| {
            let db = Arc::clone(&db);
            let who = who.to_owned();
            let version = version.to_owned();
            let run = run.to_owned();
            async move {
                rpc(
                    &db,
                    &who,
                    "course_peer_feedback_attachment",
                    &[q(&run), round.to_string(), q(&version)],
                )
                .await
            }
        };
        let attach = |who: &str, revision: i64| {
            let db = Arc::clone(&db);
            let who = who.to_owned();
            let course = course.clone();
            let upload_version_id = upload_version_id.clone();
            async move {
                command_round(
                    &db,
                    &who,
                    &course,
                    "entry",
                    &json!({
                        "round": 2,
                        "revision": revision,
                        "body": "An independent second entry",
                        "attachment_version": upload_version_id,
                    }),
                )
                .await
            }
        };

        let err = attach(first, 1).await.expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        db.sql(&format!(
            "
    update public.document_versions set status='clean', sha256={}, scanner_version='Luminovia file format validation v1'
      where id={};
    update public.documents set status='clean', current_version_id={}
      where id={};
  ",
            q(&sha),
            q(&upload_version_id),
            q(&upload_version_id),
            q(&upload_document_id),
        ))
        .await?;

        let err = attach(second, 0).await.expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");
        assert_eq!(attach(first, 1).await?, true);

        let clean = attachment(first, &upload_version_id, &course, 2).await?;
        assert_eq!(
            clean,
            json!({
                "version_id": upload_version_id,
                "name": "peer-attachment.txt",
                "sha256": sha,
                "size_bytes": 33,
                "mime_type": "text/plain",
            })
        );
        assert_eq!(
            read_round(&db, first, &course, None).await?["own_entry"]["attachment"],
            json!({
                "version_id": upload_version_id,
                "name": "peer-attachment.txt",
            })
        );
        assert_eq!(
            attachment(&admin, &upload_version_id, &course, 2).await?,
            clean
        );

        let err = attachment(second, &upload_version_id, &course, 2)
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        let err = attachment(first, &upload_version_id, &foreign_course, 2)
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        let err = attachment(first, &upload_version_id, &course, 1)
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        for learner in [second, third] {
            command_round(
                &db,
                learner,
                &course,
                "entry",
                &json!({ "round": 2, "revision": 0, "body": "Another second entry" }),
            )
            .await?;
        }
        let round2_entries = read_round(&db, &admin, &course, None).await?["entries"]
            .as_array()
            .expect("entries")
            .clone();
        for row in round2_entries {
            command_round(
                &db,
                &admin,
                &course,
                "approve_entry",
                &json!({ "round": 2, "id": row["id"], "revision": row["revision"] }),
            )
            .await?;
        }
        command_round(&db, &admin, &course, "start", &json!({ "round": 2 })).await?;

        let (m0, m1) = tokio::join!(
            read_round(&db, second, &course, None),
            read_round(&db, third, &course, None),
        );
        let match_views = [m0?, m1?];
        let reviewer_index = match_views
            .iter()
            .position(|view| {
                view.get("assignment")
                    .and_then(|a| a.get("attachment"))
                    .and_then(|att| att.get("version_id"))
                    .and_then(Value::as_str)
                    == Some(upload_version_id.as_str())
            })
            .expect("expected one reviewer with attachment");
        let reviewer = [second, third][reviewer_index];
        let other = [third, second][reviewer_index];

        assert_eq!(
            attachment(reviewer, &upload_version_id, &course, 2).await?,
            clean
        );
        let err = attachment(other, &upload_version_id, &course, 2)
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");
        let err = attachment(withdrawn, &upload_version_id, &course, 2)
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        let err = command_round(
            &db,
            reviewer,
            &course,
            "feedback",
            &json!({ "round": 2, "body": "The revised result is reproducible" }),
        )
        .await
        .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");

        let err = command_round(
            &db,
            reviewer,
            &course,
            "feedback",
            &json!({ "round": 2, "body": "The revised result is reproducible", "scores": [2] }),
        )
        .await
        .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");

        let err = command_round(
            &db,
            reviewer,
            &course,
            "feedback",
            &json!({ "round": 2, "body": "The revised result is reproducible", "scores": ["1"] }),
        )
        .await
        .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");

        assert_eq!(
            command_round(
                &db,
                reviewer,
                &course,
                "feedback",
                &json!({ "round": 2, "body": "The revised result is reproducible", "scores": [1] }),
            )
            .await?,
            true
        );
        assert_eq!(
            command_round(
                &db,
                reviewer,
                &course,
                "feedback",
                &json!({ "round": 2, "body": "The revised result is reproducible", "scores": [1] }),
            )
            .await?,
            true
        );
        let err = command_round(
            &db,
            reviewer,
            &course,
            "feedback",
            &json!({ "round": 2, "body": "The revised result is reproducible", "scores": [0] }),
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        assert_eq!(
            read_round(&db, first, &course, None).await?["received"],
            Value::Null
        );
        let scored_review = read_round(&db, &admin, &course, None).await?["reviews"][0].clone();
        assert_eq!(scored_review["scores"], json!([1]));
        command_round(
            &db,
            &admin,
            &course,
            "approve_feedback",
            &json!({ "round": 2, "id": scored_review["id"] }),
        )
        .await?;
        assert_eq!(
            read_round(&db, first, &course, None).await?["received"],
            Value::Null
        );
        command_round(&db, &admin, &course, "release", &json!({ "round": 2 })).await?;
        assert_eq!(
            read_round(&db, first, &course, None).await?["received"]["scores"],
            json!([1])
        );
        command_round(
            &db,
            first,
            &course,
            "dispute",
            &json!({ "round": 2, "body": "Please check the rating" }),
        )
        .await?;
        assert_eq!(
            read_round(&db, first, &course, None).await?["received"]["scores"],
            Value::Null
        );
        command_round(
            &db,
            &admin,
            &course,
            "resolve",
            &json!({
                "round": 2,
                "id": scored_review["id"],
                "keep": false,
                "body": "The rating was withdrawn",
            }),
        )
        .await?;
        assert_eq!(
            read_round(&db, first, &course, None).await?["received"]["scores"],
            Value::Null
        );

        let err = attachment(reviewer, &upload_version_id, &course, 2)
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");
        assert_eq!(
            attachment(first, &upload_version_id, &course, 2).await?,
            clean
        );

        command_round(
            &db,
            recipient,
            &course,
            "dispute",
            &json!({ "body": "Please review the tone" }),
        )
        .await?;
        let withheld = read_round(&db, recipient, &course, Some(1)).await?;
        assert_eq!(withheld["received"]["feedback"], Value::Null);
        assert_eq!(withheld["received"]["dispute"], "Please review the tone");

        command_round(
            &db,
            &admin,
            &course,
            "resolve",
            &json!({ "id": selected["id"], "keep": false, "body": "Feedback was withdrawn" }),
        )
        .await?;
        assert_eq!(
            read_round(&db, recipient, &course, Some(1)).await?["received"]["resolution"],
            "Feedback was withdrawn"
        );
        assert_eq!(
            read_round(&db, recipient, &course, Some(1)).await?["received"]["feedback"],
            Value::Null
        );

        let err = db
            .actor(first, "select feedback from private.lms_peer_matches")
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        db.sql(&format!(
            "update public.course_enrolments set status='removed' where course_run_id={} and user_id={}",
            q(&course),
            q(first),
        ))
        .await?;
        let err = read_round(&db, first, &course, None)
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        assert_eq!(
            read_round(&db, recipient, &course, Some(1)).await?["received"],
            Value::Null
        );
        db.sql(&format!(
            "delete from private.lms_peer_entries where run_id={} and user_id={}",
            q(&course),
            q(first),
        ))
        .await?;
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.lms_peer_matches where run_id={} and round_number=1",
                q(&course),
            ))
            .await?,
            "1"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.course_quiz_attempts where run_id={}",
                q(&course),
            ))
            .await?,
            "0"
        );
        println!(
            "PASS isolated round history, pinned scores, scanned attachments, anonymous matching, disputes and linked cleanup"
        );

        Ok(())
    })
    .await
    .expect("db_course_peer_feedback failed");
}
