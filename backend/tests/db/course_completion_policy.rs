//! Ported from `scripts/course-completion-policy-db-tests.mjs`.
//! Verify policy versions and the shared status/issuance decision using synthetic course evidence.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

fn assert_err_matches(res: Result<impl std::fmt::Debug, QaError>, code: &str) {
    let err = res.expect_err(&format!("expected error matching {code}"));
    assert!(err.matches(code), "expected {code}, got: {err}");
}

async fn rpc(
    db: &TestDatabase,
    id: &str,
    endpoint: &str,
    args: &[String],
    method: &str,
) -> Result<Value, QaError> {
    let stmt = format!(
        "set local request.path={};\n      set local request.method={};\n      select public.require_portal_access();\n      select to_jsonb(public.{endpoint}({}));",
        q(&format!("/rpc/{endpoint}")),
        q(method),
        args.join(","),
    );
    db.actor_json(id, &stmt).await
}

fn with_field(base: &Value, key: &str, val: Value) -> Value {
    let mut obj = base.as_object().expect("JSON object").clone();
    obj.insert(key.to_owned(), val);
    Value::Object(obj)
}

#[tokio::test]
async fn db_course_completion_policy() {
    if !qa::require_portal_test_mode("db_course_completion_policy") {
        return;
    }

    with_default_test_database("lms_completion_policy", |db| async move {
        let manager = random_uuid();
        let learner = random_uuid();
        let legacy = random_uuid();
        let future = random_uuid();
        let org = random_uuid();
        let template = random_uuid();
        let run = random_uuid();
        let session = random_uuid();
        let assignment = random_uuid();
        let attempt = random_uuid();
        let framework = random_uuid();
        let guided = random_uuid();
        let independent = random_uuid();
        let competency = random_uuid();

        let accounts = [
            (&manager, "admin"),
            (&learner, "participant"),
            (&legacy, "participant"),
            (&future, "participant"),
        ];
        let users_values = accounts
            .iter()
            .map(|(id, _)| format!("({}, {}, now())", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        let roles_values = accounts
            .iter()
            .map(|(id, role)| format!("({}, {})", q(id), q(role)))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "
            insert into auth.users(id,email,email_confirmed_at) values
              {users_values};
            insert into public.user_roles(user_id,role) values
              {roles_values};
            insert into public.organisations(id,name) values ({org},'Fictional completion company');
            insert into public.course_templates(id,title) values({template},'Fictional completion course');
            insert into public.course_runs(id,template_id,organisation_id) values({run},{template},{org});
            insert into public.course_sessions(id,course_run_id,starts_at,ends_at)
              values({session},{run},date_trunc('minute',now())-interval '2 hours',date_trunc('minute',now())-interval '1 hour');
            insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)
              values ({run},{legacy},'completed',{manager});
            insert into private.course_assignments(id,run_id,current_version,published_version) values
              ({assignment},{run},1,1);
            insert into private.course_assignment_definitions(assignment_id,version,title,instructions,due_at,max_attempts,rubric)
              values({assignment},1,'Demonstrate evidence','Synthetic evidence',now(),2,'[]');
            ",
            org = q(&org),
            template = q(&template),
            run = q(&run),
            session = q(&session),
            legacy = q(&legacy),
            manager = q(&manager),
            assignment = q(&assignment),
        ))
        .await?;

        for participant in [&learner, &legacy, &future] {
            let link = random_uuid();
            db.sql(&format!(
                "
                insert into private.company_participant_link_requests(id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at)
                  select {},{},{},{},luminovia_user_id,id,'accepted',now() + interval '2 days'
                  from public.profiles where id={};
                insert into private.company_participant_memberships(organisation_id,user_id,status,link_request_id,invited_by,joined_at,version)
                  values({},{},'active',{},{},now(),1);
                ",
                q(&link),
                q(&org),
                q(&manager),
                q(&random_uuid()),
                q(participant),
                q(&org),
                q(participant),
                q(&link),
                q(&manager),
            ))
            .await?;
        }

        let status = |id: &str, subject: Option<&str>| {
            let db = db.clone();
            let id = id.to_owned();
            let run = run.clone();
            let subject = subject.map(str::to_owned);
            async move {
                let subj_sql = match subject.as_deref() {
                    Some(s) => q(s),
                    None => "null".to_owned(),
                };
                rpc(&db, &id, "course_completion_status", &[q(&run), subj_sql], "GET").await
            }
        };
        let edit = |id: &str, verb: &str, payload: &Value, expected: i64| {
            let db = db.clone();
            let id = id.to_owned();
            let run = run.clone();
            let verb = verb.to_owned();
            let payload_str = payload.to_string();
            async move {
                rpc(
                    &db,
                    &id,
                    "course_completion_policy_action",
                    &[q(&run), q(&verb), q(&payload_str), expected.to_string()],
                    "POST",
                )
                .await
            }
        };
        let policy = |id: &str| {
            let db = db.clone();
            let id = id.to_owned();
            let run = run.clone();
            async move { rpc(&db, &id, "course_completion_policy", &[q(&run)], "GET").await }
        };
        let competency_action = |verb: &str, input: &Value, revision: i64| {
            let db = db.clone();
            let manager = manager.clone();
            let run = run.clone();
            let verb = verb.to_owned();
            let input_str = input.to_string();
            async move {
                rpc(
                    &db,
                    &manager,
                    "course_competency_action",
                    &[q(&run), q(&verb), q(&input_str), revision.to_string()],
                    "POST",
                )
                .await
            }
        };
        let workspace = |id: &str, verb: &str, input: &Value, revision: i64| {
            let db = db.clone();
            let id = id.to_owned();
            let run = run.clone();
            let verb = verb.to_owned();
            let input_str = input.to_string();
            async move {
                rpc(
                    &db,
                    &id,
                    "course_workspace_action",
                    &[q(&run), q(&verb), q(&input_str), revision.to_string()],
                    "POST",
                )
                .await
            }
        };
        let enroll = |id: &str| {
            let db = db.clone();
            let manager = manager.clone();
            let run = run.clone();
            let id = id.to_owned();
            async move {
                db.actor(
                    &manager,
                    &format!(
                        "set local request.path='/rpc/manage_course_enrolment';\n      set local request.method='POST';\n      select public.require_portal_access();\n      select public.manage_course_enrolment({}, {}, 'completed');",
                        q(&run),
                        q(&id),
                    ),
                )
                .await
            }
        };
        let attendance = |id: &str, minutes: i64, revision: i64| {
            let payload = json!({
                "session_id": session,
                "user_id": id,
                "state": "attended",
                "minutes": minutes,
                "reason": "Fictional verified attendance",
            });
            workspace(&manager, "attendance_verify", &payload, revision)
        };

        rpc(
            &db,
            &manager,
            "set_company_premium",
            &[q(&org), "true".to_owned(), "0".to_owned(), q(&random_uuid())],
            "POST",
        )
        .await?;

        competency_action(
            "save_framework",
            &json!({
                "id": framework,
                "content": {
                    "title": "Fictional competency framework",
                    "levels": [
                        { "id": guided, "title": "Guided" },
                        { "id": independent, "title": "Independent" },
                    ],
                    "competencies": [
                        { "id": competency, "code": "LAB", "title": "Demonstrates evidence" },
                    ],
                },
            }),
            0,
        )
        .await?;

        competency_action(
            "pin",
            &json!({
                "framework_id": framework,
                "framework_revision": 1,
            }),
            0,
        )
        .await?;

        let first = json!({
            "attendance_percent": 60,
            "assignment_id": assignment,
            "competency_pin": 1,
            "competency_id": competency,
            "minimum_level_id": independent,
            "lecturer_verification": true,
            "target_at": "2026-01-05T10:00:00Z",
        });
        let second = with_field(&first, "attendance_percent", json!(100));

        let latest = policy(&manager).await?;
        assert_eq!(latest["head"], Value::Null);
        assert_eq!(latest["framework"]["pin_version"], 1);
        assert_eq!(
            latest["assignments"],
            json!([{ "id": assignment, "title": "Demonstrate evidence" }])
        );

        let legacy_status = status(&legacy, None).await?;
        assert_eq!(legacy_status["rule_version"], 1);
        assert!(legacy_status.get("policy").is_none());
        assert_err_matches(policy(&legacy).await, "42501");
        assert_err_matches(edit(&legacy, "publish", &first, 0).await, "42501");
        assert_err_matches(
            edit(
                &manager,
                "publish",
                &with_field(&first, "attendance_percent", json!(0)),
                0,
            )
            .await,
            "22023",
        );
        assert_eq!(edit(&manager, "publish", &first, 0).await?, json!(1));

        enroll(&learner).await?;
        let (race_a, race_b) = tokio::join!(
            edit(&manager, "publish", &second, 1),
            edit(&manager, "publish", &second, 1),
        );
        let results = [race_a, race_b];
        let fulfilled = results.iter().filter(|r| r.is_ok()).count();
        assert_eq!(fulfilled, 1);
        let rejected = results
            .iter()
            .find_map(|r| r.as_ref().err())
            .expect("expected one rejected race branch");
        assert!(rejected.matches("PT409"), "expected PT409, got: {rejected}");

        enroll(&future).await?;
        assert_eq!(status(&learner, None).await?["policy"]["version"], 1);
        assert_eq!(status(&future, None).await?["policy"]["version"], 2);
        assert_eq!(status(&legacy, None).await?["rule_version"], 1);
        assert_err_matches(status(&future, Some(&learner)).await, "42501");
        assert_err_matches(
            edit(
                &manager,
                "pin",
                &json!({ "user_id": learner, "policy_version": 1 }),
                1,
            )
            .await,
            "PT409",
        );

        attendance(&legacy, 48, 0).await?;
        assert_eq!(status(&legacy, None).await?["state"], "ready");
        let legacy_receipt = workspace(&legacy, "completion_issue", &json!({}), 0).await?;
        let legacy_receipt_id = legacy_receipt["id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing legacy receipt id"))?;
        assert_eq!(
            db.sql(&format!(
                "select snapshot ? 'completion_policy_version' from private.course_completion_records where id={}",
                q(legacy_receipt_id),
            ))
            .await?,
            "f"
        );
        assert_err_matches(
            edit(
                &manager,
                "pin",
                &json!({ "user_id": legacy, "policy_version": 2 }),
                0,
            )
            .await,
            "PT409",
        );

        attendance(&learner, 36, 0).await?;
        attendance(&future, 36, 0).await?;
        assert_eq!(status(&learner, None).await?["verified_count"], 1);
        assert_eq!(status(&future, None).await?["verified_count"], 0);
        assert_eq!(
            status(&learner, None).await?["policy"]["assignment"]["met"],
            false
        );

        let assignment_exception = json!({
            "user_id": learner,
            "policy_version": 1,
            "requirement": "assignment",
            "accepted": true,
            "reason": "Staff-only alternative assignment evidence",
        });
        assert_err_matches(
            edit(&future, "exception", &assignment_exception, 0).await,
            "42501",
        );
        assert_err_matches(
            edit(
                &manager,
                "exception",
                &with_field(&assignment_exception, "requirement", json!("attendance")),
                0,
            )
            .await,
            "22023",
        );
        assert_eq!(
            edit(&manager, "exception", &assignment_exception, 0).await?,
            json!(1)
        );
        assert_eq!(
            status(&learner, None).await?["policy"]["assignment"]["exception"],
            json!({ "accepted": true, "revision": 1 })
        );
        assert_eq!(
            status(&learner, None).await?["policy"]["assignment"]["met"],
            false
        );
        assert_eq!(status(&learner, None).await?["state"], "pending");
        assert_err_matches(
            edit(
                &manager,
                "exception",
                &with_field(&assignment_exception, "accepted", json!(false)),
                0,
            )
            .await,
            "PT409",
        );
        assert_eq!(
            edit(
                &manager,
                "exception",
                &with_field(&assignment_exception, "accepted", json!(false)),
                1,
            )
            .await?,
            json!(2)
        );
        assert_eq!(
            status(&learner, None).await?["policy"]["assignment"]["exception"]["accepted"],
            false
        );

        db.sql(&format!(
            "
            insert into private.course_assignment_attempts(id,assignment_id,assignment_version,user_id,attempt_no,file_name)
              values({},{},1,{},1,'synthetic-evidence.txt');
            insert into private.course_assignment_reviews(attempt_id,version,state,scores,feedback,private_note)
              values({},1,'draft','[]','','Staff-only review');
            ",
            q(&attempt),
            q(&assignment),
            q(&learner),
            q(&attempt),
        ))
        .await?;
        assert_eq!(
            status(&learner, None).await?["policy"]["assignment"]["met"],
            false
        );

        db.sql(&format!(
            "
            insert into private.course_assignment_reviews(attempt_id,version,state,scores,feedback,private_note)
              values({},2,'released','[]','Released assessment','Staff-only review');
            ",
            q(&attempt),
        ))
        .await?;
        assert_eq!(
            status(&learner, None).await?["policy"]["assignment"]["met"],
            true
        );

        competency_action(
            "assess",
            &json!({
                "pin_revision": 1,
                "user_id": learner,
                "competency_id": competency,
                "level_id": guided,
                "evidence_note": "Synthetic guided observation",
                "include_quiz": false,
            }),
            0,
        )
        .await?;
        assert_eq!(
            status(&learner, None).await?["policy"]["competency"]["met"],
            false
        );

        competency_action(
            "assess",
            &json!({
                "pin_revision": 1,
                "user_id": learner,
                "competency_id": competency,
                "level_id": independent,
                "evidence_note": "Synthetic independent observation",
                "include_quiz": false,
            }),
            1,
        )
        .await?;
        assert_eq!(
            status(&learner, None).await?["policy"]["competency"]["met"],
            true
        );
        assert_eq!(status(&learner, None).await?["state"], "pending");
        assert_err_matches(
            workspace(&learner, "completion_issue", &json!({}), 0).await,
            "22023",
        );

        let proof = json!({
            "user_id": learner,
            "policy_version": 1,
            "accepted": true,
            "reason": "Staff-only verification reason",
        });
        assert_err_matches(edit(&future, "verify", &proof, 0).await, "42501");
        assert_eq!(edit(&manager, "verify", &proof, 0).await?, json!(1));
        assert_err_matches(edit(&manager, "verify", &proof, 0).await, "PT409");

        let verified = status(&learner, None).await?;
        assert_eq!(verified["state"], "ready");
        let verified_json = verified.to_string();
        for secret in ["Staff-only", "observation", "synthetic-evidence.txt"] {
            assert!(
                !verified_json.contains(secret),
                "unexpected secret '{secret}' in {verified_json}"
            );
        }

        assert_eq!(
            edit(
                &manager,
                "verify",
                &with_field(&proof, "accepted", json!(false)),
                1,
            )
            .await?,
            json!(2)
        );
        assert_eq!(status(&learner, None).await?["state"], "pending");
        assert_err_matches(
            workspace(&learner, "completion_issue", &json!({}), 0).await,
            "22023",
        );
        assert_eq!(edit(&manager, "verify", &proof, 2).await?, json!(3));

        let issued = workspace(&learner, "completion_issue", &json!({}), 0).await?;
        assert_eq!(
            workspace(&learner, "completion_issue", &json!({}), 0).await?["id"],
            issued["id"]
        );
        assert_eq!(status(&manager, Some(&learner)).await?["state"], "issued");
        assert_eq!(status(&learner, None).await?["state"], "issued");
        let issued_id = issued["id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing issued receipt id"))?;
        assert_eq!(
            db.sql(&format!(
                "select snapshot->>'completion_policy_version' from private.course_completion_records where id={}",
                q(issued_id),
            ))
            .await?,
            "1"
        );
        assert_err_matches(
            edit(
                &manager,
                "pin",
                &json!({ "user_id": learner, "policy_version": 2 }),
                1,
            )
            .await,
            "PT409",
        );
        assert_err_matches(
            edit(
                &manager,
                "verify",
                &with_field(&proof, "accepted", json!(false)),
                3,
            )
            .await,
            "PT409",
        );
        assert_err_matches(
            edit(&manager, "exception", &assignment_exception, 2).await,
            "PT409",
        );

        let mut future_exception = assignment_exception.clone();
        if let Some(obj) = future_exception.as_object_mut() {
            obj.insert("user_id".to_owned(), json!(future));
            obj.insert("policy_version".to_owned(), json!(2));
        }
        assert_eq!(
            edit(&manager, "exception", &future_exception, 0).await?,
            json!(1)
        );
        assert_eq!(
            edit(
                &manager,
                "exception",
                &with_field(&future_exception, "requirement", json!("competency")),
                0,
            )
            .await?,
            json!(1)
        );
        let mut future_proof = proof.clone();
        if let Some(obj) = future_proof.as_object_mut() {
            obj.insert("user_id".to_owned(), json!(future));
            obj.insert("policy_version".to_owned(), json!(2));
        }
        assert_eq!(
            edit(&manager, "verify", &future_proof, 0).await?,
            json!(1)
        );

        assert_eq!(status(&future, None).await?["state"], "pending");
        assert_err_matches(
            workspace(&future, "completion_issue", &json!({}), 0).await,
            "22023",
        );
        attendance(&future, 60, 1).await?;

        let waived = status(&future, None).await?;
        assert_eq!(waived["policy"]["assignment"]["met"], false);
        assert_eq!(waived["policy"]["competency"]["met"], false);
        assert_eq!(waived["state"], "ready");
        let waived_receipt = workspace(&future, "completion_issue", &json!({}), 0).await?;
        let waived_receipt_id = waived_receipt["id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing waived receipt id"))?;
        assert_eq!(
            db.sql_json(&format!(
                "select jsonb_build_array(\n    snapshot->'assignment_exception_revision', snapshot->'competency_exception_revision')\n    from private.course_completion_records where id={}",
                q(waived_receipt_id),
            ))
            .await?,
            json!([1, 1])
        );

        println!(
            "Versioned completion policy, legacy and pinned receipts, assignment, competency, individual exceptions and course-staff verification passed."
        );
        Ok(())
    })
    .await
    .expect("db_course_completion_policy failed");
}
