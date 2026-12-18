use std::collections::BTreeSet;

use serde_json::{Value, json};

use crate::qa::QaError;
use crate::qa::contracts::assert_lms_response;
use crate::qa::db::{
    TestDatabase, TestDatabaseOptions, q, with_default_test_database, with_test_database,
};
use crate::qa::util::{random_uuid, read_migration_text};

fn format_rpc_arg(value: &Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => q(s),
        Value::Array(arr) => {
            let items: Vec<String> = arr
                .iter()
                .map(|item| match item {
                    Value::String(s) => s.clone(),
                    other => other.to_string(),
                })
                .collect();
            q(&format!("{{{}}}", items.join(",")))
        }
        Value::Object(_) => q(&value.to_string()),
    }
}

async fn rpc(db: &TestDatabase, who: &str, name: &str, args: &[Value]) -> Result<Value, QaError> {
    let formatted_args: Vec<String> = args.iter().map(format_rpc_arg).collect();
    let sql = format!(
        "select to_jsonb(public.{name}({}))",
        formatted_args.join(",")
    );
    let raw = db.actor(who, &sql).await?;
    if raw.trim().is_empty() {
        Ok(Value::Null)
    } else {
        Ok(serde_json::from_str(&raw)?)
    }
}

async fn toggle_premium(
    db: &TestDatabase,
    who: &str,
    org: &str,
    enabled: bool,
    version: i64,
    request_id: &str,
) -> Result<Value, QaError> {
    let result = rpc(
        db,
        who,
        "set_company_premium",
        &[
            json!(org),
            json!(enabled),
            json!(version),
            json!(request_id),
        ],
    )
    .await?;
    assert_lms_response("set_company_premium", &result)?;
    Ok(result)
}

fn json_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(na), Value::Number(nb)) => {
            na == nb
                || match (na.as_f64(), nb.as_f64()) {
                    (Some(fa), Some(fb)) => fa == fb,
                    _ => false,
                }
        }
        (Value::Array(aa), Value::Array(ab)) => {
            aa.len() == ab.len() && aa.iter().zip(ab.iter()).all(|(x, y)| json_eq(x, y))
        }
        (Value::Object(oa), Value::Object(ob)) => {
            oa.len() == ob.len()
                && oa
                    .iter()
                    .all(|(k, v)| ob.get(k).is_some_and(|vb| json_eq(v, vb)))
        }
        _ => a == b,
    }
}

fn assert_json_eq(actual: &Value, expected: &Value) {
    assert!(
        json_eq(actual, expected),
        "JSON values differ:\n  actual:   {actual}\n  expected: {expected}"
    );
}

#[tokio::test]
async fn db_company_premium() {
    if !crate::qa::require_portal_test_mode("db_company_premium") {
        return;
    }

    with_default_test_database("company_premium_test", |db| async move {
        let mut checks: usize = 0;

        let admin = random_uuid();
        let second_admin = random_uuid();
        let manager = random_uuid();
        let lecturer = random_uuid();
        let participant = random_uuid();
        let client = random_uuid();
        let outsider = random_uuid();
        let company_a = random_uuid();
        let company_b = random_uuid();
        let template = random_uuid();
        let run_a = random_uuid();
        let run_b = random_uuid();
        let session_a = random_uuid();
        let session_b = random_uuid();
        let job_a = random_uuid();
        let claim_a = random_uuid();
        let room_b = random_uuid();
        let membership_a = random_uuid();
        let membership_b = random_uuid();
        let exam_paper_document = random_uuid();
        let exam_key_document = random_uuid();
        let exam_paper_version = random_uuid();
        let exam_key_version = random_uuid();
        let learner_resource = random_uuid();
        let learner_completion = random_uuid();

        let users_values = [
            &admin,
            &second_admin,
            &manager,
            &lecturer,
            &participant,
            &client,
            &outsider,
        ]
        .iter()
        .map(|id| {
            let email = format!("{id}@example.invalid");
            format!("({},{})", q(id), q(&email))
        })
        .collect::<Vec<_>>()
        .join(",");

        db.sql(&format!(
            "insert into auth.users(id, email)
             values {users_values};
            update auth.users
            set email_confirmed_at=now()
            where id = {};
            insert into public.user_roles(user_id, role)
            values ({}, 'admin'),
                   ({}, 'admin'),
                   ({}, 'management'),
                   ({}, 'lecturer'),
                   ({}, 'participant'),
                   ({}, 'client'),
                   ({}, 'guest');
            insert into public.organisations(id, name)
            values ({}, 'Fictional Premium Academy A'),
                   ({}, 'Fictional Premium Academy B');
            insert into public.client_organisation_memberships(user_id, organisation_id)
            values ({}, {});
            insert into public.course_templates(id, title, syllabus)
            values ({}, 'Fictional retained LMS course', 'Fictional course syllabus');
            insert into public.course_runs(id, template_id, organisation_id)
            values ({}, {}, {}),
                   ({}, {}, {});
            insert into public.course_sessions(id, course_run_id, starts_at, ends_at)
            values ({}, {}, now() + interval '2 days', now() + interval '2 days 1 hour'),
                   ({}, {}, now() + interval '3 days', now() + interval '3 days 1 hour');
            insert into public.jobs(id, course_run_id, title, customer_name, delivery_type, status, amount, currency, rate_unit, total_amount, terms)
            values ({}, {}, 'Fictional Premium lecturer', 'Fictional customer', 'online', 'filled', 100, 'EUR', 'fixed_total', 100, 'Fictional terms');
            insert into public.job_claims(id, job_id, lecturer_id, idempotency_key, amount, currency, rate_unit, total_amount, terms, terms_version)
            values ({}, {}, {}, {}, 100, 'EUR', 'fixed_total', 100, 'Fictional terms', 1);
            insert into public.course_enrolments(course_run_id, user_id, status, enrolled_by)
            values ({}, {}, 'enrolled', {}),
                   ({}, {}, 'enrolled', {});
            insert into public.chat_rooms(id, kind, title, owner_id, course_run_id)
            values ({}, 'participant_course', 'Fictional company B room', {}, {});
            insert into public.chat_members(room_id, user_id)
            values ({}, {});
            insert into private.company_participant_link_requests(id, organisation_id, requested_by, request_id, luminovia_user_id, target_user_id, status, expires_at)
            values ('{membership_a}', '{company_a}', '{admin}', '{}', (select luminovia_user_id from public.profiles where id = '{participant}'), '{participant}', 'accepted', now() + interval '14 days'),
                   ('{membership_b}', '{company_b}', '{admin}', '{}', (select luminovia_user_id from public.profiles where id = '{participant}'), '{participant}', 'accepted', now() + interval '14 days');
            insert into private.company_participant_memberships(organisation_id, user_id, status, link_request_id, invited_by, joined_at, version)
            values ('{company_a}', '{participant}', 'active', '{membership_a}', '{admin}', now(), 1),
                   ('{company_b}', '{participant}', 'active', '{membership_b}', '{admin}', now(), 1);",
            q(&participant),
            q(&admin),
            q(&second_admin),
            q(&manager),
            q(&lecturer),
            q(&participant),
            q(&client),
            q(&outsider),
            q(&company_a),
            q(&company_b),
            q(&client),
            q(&company_a),
            q(&template),
            q(&run_a),
            q(&template),
            q(&company_a),
            q(&run_b),
            q(&template),
            q(&company_b),
            q(&session_a),
            q(&run_a),
            q(&session_b),
            q(&run_b),
            q(&job_a),
            q(&run_a),
            q(&claim_a),
            q(&job_a),
            q(&lecturer),
            q(&random_uuid()),
            q(&run_a),
            q(&participant),
            q(&admin),
            q(&run_b),
            q(&participant),
            q(&admin),
            q(&room_b),
            q(&admin),
            q(&run_b),
            q(&room_b),
            q(&participant),
            random_uuid(),
            random_uuid(),
        ))
        .await?;

        // Check 1: Existing and new company entitlements default OFF; unrelated actors cannot change them
        {
            let settings = rpc(&db, &admin, "company_premium_settings", &[]).await?;
            assert_lms_response("company_premium_settings", &settings)?;
            assert_lms_response(
                "company_premium_settings",
                &rpc(&db, &manager, "company_premium_settings", &[]).await?,
            )?;
            let err = rpc(&db, &lecturer, "company_premium_settings", &[])
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            let mut actual_rows: Vec<(String, bool, i64)> = settings
                .as_array()
                .expect("settings array")
                .iter()
                .map(|item| {
                    (
                        item["organisation_id"].as_str().unwrap().to_owned(),
                        item["enabled"].as_bool().unwrap(),
                        item["version"].as_i64().unwrap(),
                    )
                })
                .collect();
            actual_rows.sort();
            let mut expected_rows = vec![
                (company_a.clone(), false, 0_i64),
                (company_b.clone(), false, 0_i64),
            ];
            expected_rows.sort();
            assert_eq!(actual_rows, expected_rows);

            for who in [&lecturer, &participant, &client, &outsider] {
                let err = toggle_premium(&db, who, &company_a, true, 0, &random_uuid())
                    .await
                    .expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");
            }
            checks += 1;
            println!("PASS Existing and new company entitlements default OFF; unrelated actors cannot change them");
        }

        // Check 2: Administration and Management company entitlement changes are idempotent and reject stale concurrent versions
        let room_a = {
            let request_id = random_uuid();
            let updated =
                toggle_premium(&db, &manager, &company_b, true, 0, &request_id).await?;
            assert_eq!(
                updated,
                json!({"status": "updated", "enabled": true, "version": 1})
            );
            assert_eq!(
                toggle_premium(&db, &manager, &company_b, true, 0, &request_id).await?,
                updated
            );
            let stale =
                toggle_premium(&db, &admin, &company_b, false, 0, &random_uuid()).await?;
            assert_eq!(
                stale,
                json!({"status": "conflict", "enabled": true, "version": 1})
            );
            let req1 = random_uuid();
            let req2 = random_uuid();
            let (c1, c2) = tokio::join!(
                toggle_premium(&db, &admin, &company_a, true, 0, &req1),
                toggle_premium(&db, &second_admin, &company_a, true, 0, &req2),
            );
            let mut statuses = vec![
                c1?["status"].as_str().unwrap().to_owned(),
                c2?["status"].as_str().unwrap().to_owned(),
            ];
            statuses.sort();
            assert_eq!(statuses, vec!["conflict", "updated"]);

            let audit = db
                .sql(&format!(
                    "select count(*) from private.company_premium_audit where organisation_id in ('{company_a}','{company_b}')"
                ))
                .await?;
            assert_eq!(audit, "4");

            for who in [&client, &participant, &lecturer] {
                let err = rpc(
                    &db,
                    who,
                    "academy_ensure_course_chat",
                    &[json!(run_a)],
                )
                .await
                .expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");
            }
            let ensure_args = [json!(run_a)];
            let (fp1, fp2) = tokio::join!(
                rpc(&db, &admin, "academy_ensure_course_chat", &ensure_args),
                rpc(&db, &admin, "academy_ensure_course_chat", &ensure_args),
            );
            let first_room = fp1?.as_str().unwrap().to_owned();
            assert_eq!(fp2?.as_str().unwrap(), first_room);
            let err = rpc(
                &db,
                &second_admin,
                "academy_ensure_course_chat",
                &[json!(run_a)],
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            let err = rpc(
                &db,
                &admin,
                "create_chat_group",
                &[
                    json!("Duplicate participant room"),
                    json!([]),
                    json!("participant_course"),
                    json!(job_a),
                ],
            )
            .await
            .expect_err("expected 23505");
            assert!(err.matches("23505"), "{err}");

            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.chat_members where room_id={} and user_id in ({},{}) and removed_at is null",
                    q(&first_room),
                    q(&participant),
                    q(&lecturer),
                ))
                .await?,
                "2"
            );

            checks += 1;
            println!("PASS Administration and Management company entitlement changes are idempotent and reject stale concurrent versions");
            first_room
        };

        // Check 3: Participant search reaches only scoped REST filter and live company course
        {
            assert_eq!(
                db.actor(
                    &participant,
                    "set local request.path='/rpc/unified_search';select private.require_portal_access();select 1",
                )
                .await?,
                "1"
            );
            assert_eq!(
                db.actor(
                    &participant,
                    "set local request.path='/rpc/course_welcome_content';select private.require_portal_access();select 1",
                )
                .await?,
                "1"
            );
            let err = db
                .actor(
                    &participant,
                    "set local request.path='/rpc/retained_company_lms';select private.require_portal_access()",
                )
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            let err = db
                .actor(
                    &participant,
                    "set local request.path='/rpc/company_participants';select private.require_portal_access()",
                )
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            for kind in ["", "clients", "finance", "people", "jobs", "files"] {
                let err = rpc(
                    &db,
                    &participant,
                    "unified_search",
                    &[
                        json!("Fictional"),
                        json!(kind),
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        json!(40),
                    ],
                )
                .await
                .expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");
            }

            let result = rpc(
                &db,
                &participant,
                "unified_search",
                &[
                    json!("Fictional retained LMS course"),
                    json!("courses"),
                    Value::Null,
                    Value::Null,
                    Value::Null,
                    json!(40),
                ],
            )
            .await?;
            let mut actual_ids: Vec<String> = result["items"]
                .as_array()
                .expect("items array")
                .iter()
                .map(|item| item["id"].as_str().unwrap().to_owned())
                .collect();
            actual_ids.sort();
            let mut expected_ids = vec![run_a.clone(), run_b.clone()];
            expected_ids.sort();
            assert_eq!(actual_ids, expected_ids);

            checks += 1;
            println!("PASS Participant search reaches only scoped REST filter and live company course");
        }

        // Check 4: Company roster read works when Premium is ON and denies participant or other company
        {
            let roster = rpc(&db, &client, "course_enrolments", &[json!(run_a)]).await?;
            let user_ids: Vec<&str> = roster
                .as_array()
                .expect("roster array")
                .iter()
                .map(|item| item["user_id"].as_str().unwrap())
                .collect();
            assert_eq!(user_ids, vec![participant.as_str()]);
            let err = rpc(&db, &client, "course_enrolments", &[json!(run_b)])
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            let err = rpc(&db, &participant, "course_enrolments", &[json!(run_a)])
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            checks += 1;
            println!("PASS Company roster read works when Premium is ON and denies participant or other company");
        }

        // Check 5: Exam PDF settings and exact clean files separate learners from course editors
        let (exam_paper_id, exam_key_id, learner_resource_version) = {
            db.sql(&format!(
                "insert into public.documents(id, owner_id, uploaded_by, scope, kind, original_name, mime_type, size_bytes, status, client_id)
                 values ({}, {}, {}, 'personal', 'material', 'Fictional exam.pdf', 'application/pdf', 20, 'clean', {}),
                        ({}, {}, {}, 'personal', 'material', 'Fictional answer key.pdf', 'application/pdf', 20, 'clean', {});
                 insert into public.document_versions(id, document_id, uploaded_by, client_id, version, object_path, original_name, mime_type, size_bytes, status, sha256)
                 values ({}, {}, {}, {}, 1, 'fictional/exam.pdf', 'Fictional exam.pdf', 'application/pdf', 20, 'clean', {}),
                        ({}, {}, {}, {}, 1, 'fictional/key.pdf', 'Fictional answer key.pdf', 'application/pdf', 20, 'clean', {});
                 update public.documents set current_version_id={} where id={};
                 update public.documents set current_version_id={} where id={};",
                q(&exam_paper_document),
                q(&admin),
                q(&admin),
                q(&random_uuid()),
                q(&exam_key_document),
                q(&admin),
                q(&admin),
                q(&random_uuid()),
                q(&exam_paper_version),
                q(&exam_paper_document),
                q(&admin),
                q(&random_uuid()),
                q(&"a".repeat(64)),
                q(&exam_key_version),
                q(&exam_key_document),
                q(&admin),
                q(&random_uuid()),
                q(&"b".repeat(64)),
                q(&exam_paper_version),
                q(&exam_paper_document),
                q(&exam_key_version),
                q(&exam_key_document),
            ))
            .await?;

            assert_eq!(
                rpc(&db, &participant, "course_workspace", &[json!(run_a)]).await?["exams"]
                    ["documents"],
                json!([])
            );
            db.sql(&format!(
                "update public.document_versions set status='quarantined' where id={}",
                q(&exam_paper_version)
            ))
            .await?;
            let err = rpc(
                &db,
                &admin,
                "share_course_exam_pdf",
                &[json!(run_a), json!(exam_paper_version), json!("students")],
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            db.sql(&format!(
                "update public.document_versions set status='clean' where id={}",
                q(&exam_paper_version)
            ))
            .await?;
            let err = rpc(
                &db,
                &admin,
                "share_course_exam_pdf",
                &[json!(run_a), json!(exam_paper_version), json!("students")],
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            // Represent a course with a student paper published before timed exams were introduced.
            db.sql(&format!(
                "insert into private.course_exam_settings(run_id,allow_untimed_papers) values({},true)",
                q(&run_a)
            ))
            .await?;

            let paper_id = rpc(
                &db,
                &admin,
                "share_course_exam_pdf",
                &[json!(run_a), json!(exam_paper_version), json!("students")],
            )
            .await?
            .as_str()
            .unwrap()
            .to_owned();
            let key_id = rpc(
                &db,
                &admin,
                "share_course_exam_pdf",
                &[json!(run_a), json!(exam_key_version), json!("exam_staff")],
            )
            .await?
            .as_str()
            .unwrap()
            .to_owned();

            let err = rpc(
                &db,
                &client,
                "share_course_exam_pdf",
                &[json!(run_a), json!(exam_key_version), json!("exam_staff")],
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            assert_eq!(
                rpc(&db, &participant, "course_workspace", &[json!(run_a)]).await?["exams"]
                    ["documents"],
                json!([])
            );
            for doc_id in [&paper_id, &key_id] {
                let err = rpc(
                    &db,
                    &participant,
                    "course_document_access",
                    &[json!("exam"), json!(doc_id)],
                )
                .await
                .expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");
            }
            let err = rpc(
                &db,
                &participant,
                "set_course_exam_required",
                &[json!(run_a), json!(true), json!(0)],
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            let err = rpc(
                &db,
                &client,
                "share_course_exam_pdf",
                &[json!(run_b), json!(exam_paper_version), json!("students")],
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            assert_eq!(
                rpc(
                    &db,
                    &client,
                    "set_course_exam_required",
                    &[json!(run_a), json!(true), json!(0)],
                )
                .await?,
                json!({"required": true, "version": 1})
            );
            let err = rpc(
                &db,
                &admin,
                "set_course_exam_required",
                &[json!(run_a), json!(false), json!(0)],
            )
            .await
            .expect_err("expected PT409");
            assert!(err.matches("PT409"), "{err}");

            let learner_ws = rpc(&db, &participant, "course_workspace", &[json!(run_a)]).await?;
            let learner_exams = &learner_ws["exams"];
            let learner_doc_ids: Vec<&str> = learner_exams["documents"]
                .as_array()
                .unwrap()
                .iter()
                .map(|item| item["id"].as_str().unwrap())
                .collect();
            assert_eq!(learner_doc_ids, vec![paper_id.as_str()]);
            assert_eq!(learner_exams["version"], Value::Null);

            let client_ws = rpc(&db, &client, "course_workspace", &[json!(run_a)]).await?;
            let client_doc_ids: Vec<&str> = client_ws["exams"]["documents"]
                .as_array()
                .unwrap()
                .iter()
                .map(|item| item["id"].as_str().unwrap())
                .collect();
            assert_eq!(client_doc_ids, vec![paper_id.as_str()]);

            assert_eq!(
                rpc(
                    &db,
                    &participant,
                    "course_document_access",
                    &[json!("exam"), json!(paper_id)],
                )
                .await?["id"],
                exam_paper_version
            );
            for who in [&participant, &client] {
                let err = rpc(
                    &db,
                    who,
                    "course_document_access",
                    &[json!("exam"), json!(key_id)],
                )
                .await
                .expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");
            }
            let err = rpc(
                &db,
                &client,
                "remove_course_exam_pdf",
                &[json!(run_a), json!(key_id)],
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            assert_eq!(
                rpc(
                    &db,
                    &admin,
                    "course_document_access",
                    &[json!("exam"), json!(key_id)],
                )
                .await?["id"],
                exam_key_version
            );

            db.sql(&format!(
                "update public.document_versions set status='quarantined' where id={}",
                q(&exam_paper_version)
            ))
            .await?;
            assert_eq!(
                rpc(&db, &participant, "course_workspace", &[json!(run_a)]).await?["exams"]
                    ["documents"],
                json!([])
            );
            assert_eq!(
                rpc(
                    &db,
                    &participant,
                    "course_document_access",
                    &[json!("exam"), json!(paper_id)],
                )
                .await?,
                Value::Null
            );
            db.sql(&format!(
                "update public.document_versions set status='clean' where id={}",
                q(&exam_paper_version)
            ))
            .await?;

            rpc(
                &db,
                &admin,
                "remove_course_exam_pdf",
                &[json!(run_a), json!(key_id)],
            )
            .await?;
            let err = rpc(
                &db,
                &admin,
                "course_document_access",
                &[json!("exam"), json!(key_id)],
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            assert_eq!(
                rpc(
                    &db,
                    &admin,
                    "share_course_exam_pdf",
                    &[json!(run_a), json!(exam_key_version), json!("exam_staff")],
                )
                .await?,
                key_id
            );

            rpc(
                &db,
                &client,
                "set_course_exam_required",
                &[json!(run_a), json!(false), json!(1)],
            )
            .await?;
            assert_eq!(
                rpc(&db, &participant, "course_workspace", &[json!(run_a)]).await?["exams"]
                    ["documents"],
                json!([])
            );
            let err = rpc(
                &db,
                &participant,
                "course_document_access",
                &[json!("exam"), json!(paper_id)],
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            rpc(
                &db,
                &lecturer,
                "set_course_exam_required",
                &[json!(run_a), json!(true), json!(2)],
            )
            .await?;
            let lecturer_ws = rpc(&db, &lecturer, "course_workspace", &[json!(run_a)]).await?;
            let lecturer_doc_ids: Vec<&str> = lecturer_ws["exams"]["documents"]
                .as_array()
                .unwrap()
                .iter()
                .map(|item| item["id"].as_str().unwrap())
                .collect();
            assert_eq!(lecturer_doc_ids, vec![paper_id.as_str(), key_id.as_str()]);

            let err = rpc(
                &db,
                &lecturer,
                "set_course_exam_required",
                &[json!(run_b), json!(false), json!(0)],
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            let revised_paper = random_uuid();
            let separate_paper = random_uuid();
            let separate_version = random_uuid();
            db.sql(&format!(
                "insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)
                values ({},{},{},'personal','material','Fictional separate paper.pdf','application/pdf',20,'clean',{});
                insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256)
                values ({},{},{},{},2,'fictional/revised.pdf','Fictional revised exam.pdf','application/pdf',20,'clean',{}),
                  ({},{},{},{},1,'fictional/separate.pdf','Fictional separate paper.pdf','application/pdf',20,'clean',{});
                update public.documents set current_version_id={} where id={};
                update public.documents set current_version_id={} where id={};",
                q(&separate_paper),
                q(&admin),
                q(&admin),
                q(&random_uuid()),
                q(&revised_paper),
                q(&exam_paper_document),
                q(&admin),
                q(&random_uuid()),
                q(&"d".repeat(64)),
                q(&separate_version),
                q(&separate_paper),
                q(&admin),
                q(&random_uuid()),
                q(&"e".repeat(64)),
                q(&revised_paper),
                q(&exam_paper_document),
                q(&separate_version),
                q(&separate_paper),
            ))
            .await?;

            // Even a newer scanner-confirmed upload leaves the older published
            // bytes in place until an editor explicitly publishes the update.
            assert_eq!(
                rpc(
                    &db,
                    &participant,
                    "course_document_access",
                    &[json!("exam"), json!(paper_id)],
                )
                .await?["id"],
                exam_paper_version
            );
            let revised_share = rpc(
                &db,
                &admin,
                "share_course_exam_pdf",
                &[json!(run_a), json!(revised_paper), json!("students")],
            )
            .await?
            .as_str()
            .unwrap()
            .to_owned();
            let separate_share = rpc(
                &db,
                &admin,
                "share_course_exam_pdf",
                &[json!(run_a), json!(separate_version), json!("students")],
            )
            .await?
            .as_str()
            .unwrap()
            .to_owned();

            let learner_papers = || {
                let db = db.clone();
                let participant = participant.clone();
                let run_a = run_a.clone();
                async move {
                    let ws = rpc(&db, &participant, "course_workspace", &[json!(run_a)]).await?;
                    let ids: BTreeSet<String> = ws["exams"]["documents"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|doc| doc["id"].as_str().unwrap().to_owned())
                        .collect();
                    Ok::<BTreeSet<String>, QaError>(ids)
                }
            };

            assert_eq!(
                learner_papers().await?,
                BTreeSet::from([revised_share.clone(), separate_share.clone()])
            );
            let err = rpc(
                &db,
                &participant,
                "course_document_access",
                &[json!("exam"), json!(paper_id)],
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            assert_eq!(
                rpc(
                    &db,
                    &admin,
                    "course_document_access",
                    &[json!("exam"), json!(paper_id)],
                )
                .await?["id"],
                exam_paper_version
            );
            assert_eq!(
                rpc(
                    &db,
                    &participant,
                    "course_document_access",
                    &[json!("exam"), json!(revised_share)],
                )
                .await?["id"],
                revised_paper
            );

            rpc(
                &db,
                &client,
                "set_course_exam_required",
                &[json!(run_a), json!(false), json!(3)],
            )
            .await?;
            assert_eq!(learner_papers().await?, BTreeSet::new());
            let err = rpc(
                &db,
                &participant,
                "course_document_access",
                &[json!("exam"), json!(revised_share)],
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            rpc(
                &db,
                &lecturer,
                "set_course_exam_required",
                &[json!(run_a), json!(true), json!(4)],
            )
            .await?;
            assert_eq!(
                learner_papers().await?,
                BTreeSet::from([revised_share.clone(), separate_share.clone()])
            );
            rpc(
                &db,
                &admin,
                "remove_course_exam_pdf",
                &[json!(run_a), json!(revised_share)],
            )
            .await?;
            assert_eq!(
                learner_papers().await?,
                BTreeSet::from([separate_share.clone()])
            );
            for old_id in [&paper_id, &revised_share] {
                let err = rpc(
                    &db,
                    &participant,
                    "course_document_access",
                    &[json!("exam"), json!(old_id)],
                )
                .await
                .expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");
            }
            assert_eq!(
                db.sql(&format!(
                    "select status from public.document_versions where id={}",
                    q(&exam_paper_version)
                ))
                .await?,
                "clean"
            );

            // Reuse the fixture's format-validated metadata to exercise the legacy
            // learner dispatcher without sharing the exam's actual attachment.
            let document = random_uuid();
            let version = random_uuid();
            db.sql(&format!(
                "insert into public.documents(id, owner_id, uploaded_by, scope, kind, original_name, mime_type, size_bytes, status, client_id)
                 values ({},{},{},'personal','material','Fictional handout.pdf','application/pdf',20,'clean',{});
                 insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256)
                 values ({},{},{},{},1,'fictional/handout.pdf','Fictional handout.pdf','application/pdf',20,'clean',{});
                 update public.documents set current_version_id={} where id={};
                 insert into private.course_resources(id,run_id,version_id,audience,category,created_by)
                 values ({},{},{},'participants','material',{});
                 insert into private.course_completion_records(id,run_id,user_id,snapshot)
                 values ({},{},{},'{{\"course\":\"Fictional course\"}}');",
                q(&document),
                q(&admin),
                q(&admin),
                q(&random_uuid()),
                q(&version),
                q(&document),
                q(&admin),
                q(&random_uuid()),
                q(&"c".repeat(64)),
                q(&version),
                q(&document),
                q(&learner_resource),
                q(&run_a),
                q(&version),
                q(&admin),
                q(&learner_completion),
                q(&run_a),
                q(&participant),
            ))
            .await?;

            assert_eq!(
                rpc(
                    &db,
                    &participant,
                    "course_document_access",
                    &[json!("resource"), json!(learner_resource)],
                )
                .await?["id"],
                version
            );
            assert_eq!(
                rpc(
                    &db,
                    &participant,
                    "course_document_access",
                    &[json!("completion"), json!(learner_completion)],
                )
                .await?["id"],
                learner_completion
            );
            let err = rpc(
                &db,
                &participant,
                "course_document_access",
                &[json!("attendance"), json!(run_a)],
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            checks += 1;
            println!("PASS Exam PDF settings and exact clean files separate learners from course editors");
            (paper_id, key_id, version)
        };

        // Check 6: Course chat auto-membership, text posting and closed private chat paths
        let (course_chat_message_id, course_chat_message_b) = {
            db.sql(&format!(
                "delete from public.chat_members where room_id={} and user_id={}",
                q(&room_a),
                q(&participant),
            ))
            .await?;
            rpc(
                &db,
                &admin,
                "manage_course_enrolment",
                &[json!(run_a), json!(participant), json!("enrolled")],
            )
            .await?;
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.chat_members where room_id={} and user_id={} and removed_at is null",
                    q(&room_a),
                    q(&participant),
                ))
                .await?,
                "1"
            );
            assert_eq!(
                rpc(&db, &participant, "course_chat_rooms", &[json!(run_a)]).await?,
                json!([{"id": room_a, "title": "Fictional retained LMS course", "can_post": true}])
            );
            let err = rpc(
                &db,
                &lecturer,
                "course_chat_messages",
                &[json!(room_b), Value::Null, Value::Null, json!(50)],
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            let err = rpc(
                &db,
                &participant,
                "course_chat_messages",
                &[json!(random_uuid()), Value::Null, Value::Null, json!(50)],
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            let err = db
                .actor(
                    &participant,
                    "set local request.path='/rpc/send_message';select private.require_portal_access()",
                )
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            assert_eq!(
                db.actor(
                    &participant,
                    "set local request.path='/rpc/send_course_chat_message';select private.require_portal_access();select 1",
                )
                .await?,
                "1"
            );

            let request_id = random_uuid();
            let msg_id = rpc(
                &db,
                &participant,
                "send_course_chat_message",
                &[
                    json!(room_a),
                    json!("Fictional course question"),
                    json!(request_id),
                ],
            )
            .await?
            .as_str()
            .unwrap()
            .to_owned();
            assert_eq!(
                rpc(
                    &db,
                    &participant,
                    "send_course_chat_message",
                    &[
                        json!(room_a),
                        json!("Fictional course question"),
                        json!(request_id),
                    ],
                )
                .await?,
                msg_id
            );

            let messages = rpc(
                &db,
                &participant,
                "course_chat_messages",
                &[json!(room_a), Value::Null, Value::Null, json!(50)],
            )
            .await?;
            let msg_pairs: Vec<(&str, &str)> = messages
                .as_array()
                .unwrap()
                .iter()
                .map(|item| (item["id"].as_str().unwrap(), item["body"].as_str().unwrap()))
                .collect();
            assert_eq!(msg_pairs, vec![(msg_id.as_str(), "Fictional course question")]);

            let default_page =
                rpc(&db, &participant, "course_chat_messages", &[json!(room_a)]).await?;
            assert_lms_response("course_chat_messages", &default_page)?;
            assert_eq!(default_page, messages);

            let err = rpc(
                &db,
                &participant,
                "course_chat_messages",
                &[json!(room_a), messages[0]["created_at"].clone()],
            )
            .await
            .expect_err("expected Invalid course chat page");
            assert!(err.matches("Invalid course chat page"), "{err}");

            let err = rpc(
                &db,
                &participant,
                "send_course_chat_message",
                &[
                    json!(room_a),
                    json!("x".repeat(8001)),
                    json!(random_uuid()),
                ],
            )
            .await
            .expect_err("expected Invalid message");
            assert!(err.matches("Invalid message"), "{err}");

            assert!(
                !messages[0]
                    .as_object()
                    .unwrap()
                    .contains_key("document_id")
            );
            assert_eq!(
                rpc(&db, &client, "course_chat_rooms", &[json!(run_a)]).await?,
                json!([{"id": room_a, "title": "Fictional retained LMS course", "can_post": false}])
            );
            assert_eq!(
                rpc(
                    &db,
                    &client,
                    "course_chat_messages",
                    &[json!(room_a), Value::Null, Value::Null, json!(50)],
                )
                .await?,
                messages
            );

            let err = rpc(
                &db,
                &client,
                "course_chat_messages",
                &[json!(room_b), Value::Null, Value::Null, json!(50)],
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            let err = rpc(
                &db,
                &client,
                "send_course_chat_message",
                &[
                    json!(room_a),
                    json!("Rejected company post"),
                    json!(random_uuid()),
                ],
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            assert_eq!(
                db.actor(
                    &client,
                    &format!("select count(*) from public.messages where id={}", q(&msg_id)),
                )
                .await?,
                "0"
            );

            let learner_search = rpc(
                &db,
                &participant,
                "unified_search",
                &[
                    json!("Fictional course question"),
                    json!("chats"),
                    Value::Null,
                    Value::Null,
                    Value::Null,
                    json!(40),
                ],
            )
            .await?;
            assert_eq!(
                learner_search["items"][0]["url"],
                format!("/courses/{run_a}/workspace#course-chat")
            );
            let staff_search = rpc(
                &db,
                &admin,
                "unified_search",
                &[
                    json!("Fictional course question"),
                    json!("chats"),
                    Value::Null,
                    Value::Null,
                    Value::Null,
                    json!(40),
                ],
            )
            .await?;
            assert_eq!(staff_search["items"][0]["url"], format!("/chats?room={room_a}"));

            let msg_b = rpc(
                &db,
                &participant,
                "send_course_chat_message",
                &[
                    json!(room_b),
                    json!("Fictional company B safe message"),
                    json!(random_uuid()),
                ],
            )
            .await?
            .as_str()
            .unwrap()
            .to_owned();

            checks += 1;
            println!("PASS Course chat auto-membership, text posting and closed private chat paths");
            (msg_id, msg_b)
        };

        // Check 7: Realtime activity carries only an opaque room revision and follows current chat scope
        {
            let events = |who: &str| {
                let db = db.clone();
                let who = who.to_owned();
                async move {
                    db.actor_json(
                        &who,
                        "select coalesce(jsonb_agg(to_jsonb(activity) order by room_id),'[]') from public.course_chat_activity activity",
                    )
                    .await
                }
            };
            let event_for = |entries: &Value, room: &str| -> Option<Value> {
                entries
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|entry| entry["room_id"].as_str() == Some(room))
                    .cloned()
            };

            let participant_events = events(&participant).await?;
            let initial = event_for(&participant_events, &room_a).expect("initial roomA event");
            let mut initial_keys: Vec<&str> = initial
                .as_object()
                .unwrap()
                .keys()
                .map(String::as_str)
                .collect();
            initial_keys.sort();
            assert_eq!(initial_keys, vec!["id", "revision", "room_id"]);
            assert_eq!(events(&client).await?, json!([initial]));
            assert_eq!(events(&lecturer).await?, json!([initial]));
            assert_eq!(events(&manager).await?, json!([]));
            assert_eq!(
                db.actor(
                    &client,
                    &format!(
                        "select count(*) from public.messages where id={}",
                        q(&course_chat_message_id)
                    ),
                )
                .await?,
                "0"
            );

            let err = db
                .sql("set role anon; select count(*) from public.course_chat_activity")
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            let err = db
                .actor(
                    &participant,
                    "set local request.path='/course_chat_activity';select private.require_portal_access()",
                )
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            let err = db
                .actor(
                    &lecturer,
                    &format!(
                        "update public.course_chat_activity set revision=gen_random_uuid() where room_id={}",
                        q(&room_a)
                    ),
                )
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            // A rolled-back change cannot update a committed marker. A real edit
            // changes the revision while retaining the opaque replica identity.
            db.sql(&format!(
                "begin; update public.messages set body='Rolled back' where id={}; rollback;",
                q(&course_chat_message_id)
            ))
            .await?;
            let after_rollback = event_for(&events(&participant).await?, &room_a).unwrap();
            assert_eq!(after_rollback, initial);

            db.sql(&format!(
                "update public.messages set body=body where id={};",
                q(&course_chat_message_id)
            ))
            .await?;
            let after_edit = event_for(&events(&participant).await?, &room_a).unwrap();
            assert_eq!(after_edit["id"], initial["id"]);
            assert_ne!(after_edit["revision"], initial["revision"]);
            assert_eq!(
                db.sql("select relreplident from pg_class where oid='public.course_chat_activity'::regclass")
                    .await?,
                "d"
            );

            db.sql(&format!(
                "update public.chat_members set removed_at=now() where room_id={} and user_id={};",
                q(&room_a),
                q(&participant),
            ))
            .await?;
            let participant_events_after = events(&participant).await?;
            let participant_room_ids: Vec<&str> = participant_events_after
                .as_array()
                .unwrap()
                .iter()
                .map(|entry| entry["room_id"].as_str().unwrap())
                .collect();
            assert_eq!(participant_room_ids, vec![room_b.as_str()]);
            assert!(event_for(&events(&client).await?, &room_a).is_some());
            db.sql(&format!(
                "update public.chat_members set removed_at=null where room_id={} and user_id={};",
                q(&room_a),
                q(&participant),
            ))
            .await?;

            db.sql(&format!(
                "update public.client_organisation_memberships set removed_at=now() where organisation_id={} and user_id={};",
                q(&company_a),
                q(&client),
            ))
            .await?;
            assert_eq!(events(&client).await?, json!([]));
            db.sql(&format!(
                "update public.client_organisation_memberships set removed_at=null where organisation_id={} and user_id={};",
                q(&company_a),
                q(&client),
            ))
            .await?;
            assert!(event_for(&events(&client).await?, &room_a).is_some());

            checks += 1;
            println!("PASS Realtime activity carries only an opaque room revision and follows current chat scope");
        }

        // Check 8: Course chat drafts are owner scoped; only a clean exact version can be posted and read
        let (attached_chat_message, attached_version) = {
            let owned_draft = rpc(
                &db,
                &lecturer,
                "reserve_message_document",
                &[
                    json!("Staff exercise.txt"),
                    json!("text/plain"),
                    json!(12),
                    json!(room_a),
                    json!(random_uuid()),
                ],
            )
            .await?;
            let err = rpc(
                &db,
                &lecturer,
                "reserve_document",
                &[
                    json!("Replacement.txt"),
                    json!("text/plain"),
                    json!(12),
                    json!("room"),
                    json!("chat"),
                    json!(room_a),
                    Value::Null,
                    json!(random_uuid()),
                    owned_draft["document_id"].clone(),
                    Value::Null,
                ],
            )
            .await
            .expect_err("expected 22023");
            assert!(err.matches("22023"), "{err}");

            let key = random_uuid();
            let reserve = [
                json!("Exercise.txt"),
                json!("text/plain"),
                json!(12),
                json!(room_a),
                json!(key),
            ];
            let err = rpc(&db, &client, "reserve_course_chat_document", &reserve)
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            let err = rpc(
                &db,
                &lecturer,
                "reserve_course_chat_document",
                &[
                    json!("Exercise.txt"),
                    json!("text/plain"),
                    json!(12),
                    json!(room_b),
                    json!(key),
                ],
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            let err = rpc(
                &db,
                &participant,
                "reserve_document",
                &[
                    json!("Exercise.txt"),
                    json!("text/plain"),
                    json!(12),
                    json!("room"),
                    json!("chat"),
                    json!(room_a),
                    Value::Null,
                    json!(key),
                    Value::Null,
                    Value::Null,
                ],
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            for path in ["/documents", "/document_versions", "/rpc/reserve_message_document"] {
                let err = db
                    .actor(
                        &participant,
                        &format!(
                            "set local request.path={};select public.require_portal_access()",
                            q(path)
                        ),
                    )
                    .await
                    .expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");
            }
            db.actor(
                &participant,
                "set local request.path='/rpc/reserve_course_chat_document';select public.require_portal_access()",
            )
            .await?;

            let draft = rpc(&db, &participant, "reserve_course_chat_document", &reserve).await?;
            assert_eq!(
                rpc(&db, &participant, "reserve_course_chat_document", &reserve).await?,
                draft
            );
            let draft_id = draft["document_id"].as_str().unwrap().to_owned();
            let version = draft["version_id"].as_str().unwrap().to_owned();

            assert_eq!(
                db.actor(
                    &participant,
                    &format!("select count(*) from public.documents where id={}", q(&draft_id)),
                )
                .await?,
                "0"
            );
            assert_eq!(
                rpc(
                    &db,
                    &participant,
                    "course_chat_upload_status",
                    &[json!(room_a), json!(draft_id), json!(version)],
                )
                .await?["document"]["status"],
                "quarantined"
            );
            assert_eq!(
                rpc(
                    &db,
                    &lecturer,
                    "course_chat_upload_status",
                    &[json!(room_a), json!(draft_id), json!(version)],
                )
                .await?,
                Value::Null
            );

            let request_id = random_uuid();
            let post = [
                json!(room_a),
                json!(""),
                json!(request_id),
                json!(draft_id),
                json!(version),
            ];
            let err = rpc(&db, &participant, "send_course_chat_attachment", &post)
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            let hash = "d".repeat(64);
            db.sql(&format!(
                "update public.documents set status='clean' where id={};
                 update public.document_versions set status='clean', sha256={} where id={};",
                q(&draft_id),
                q(&hash),
                q(&version),
            ))
            .await?;

            let err = rpc(&db, &lecturer, "send_course_chat_attachment", &post)
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            let err = rpc(
                &db,
                &participant,
                "send_course_chat_attachment",
                &[
                    json!(room_a),
                    json!(""),
                    json!(request_id),
                    json!(draft_id),
                    json!(random_uuid()),
                ],
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            let attached_msg_id = rpc(&db, &participant, "send_course_chat_attachment", &post)
                .await?
                .as_str()
                .unwrap()
                .to_owned();
            assert_eq!(
                rpc(&db, &participant, "send_course_chat_attachment", &post).await?,
                attached_msg_id
            );

            let history = rpc(
                &db,
                &client,
                "course_chat_messages",
                &[json!(room_a), Value::Null, Value::Null, json!(50)],
            )
            .await?;
            let msg_entry = history
                .as_array()
                .unwrap()
                .iter()
                .find(|m| m["id"].as_str() == Some(attached_msg_id.as_str()))
                .expect("attached message in history");
            assert_eq!(
                msg_entry["attachment"],
                json!({"version_id": version, "name": "Exercise.txt", "size_bytes": 12})
            );

            let route = [
                json!(attached_msg_id),
                json!(version),
                Value::Null,
                Value::Null,
            ];
            for who in [&client, &lecturer, &participant] {
                assert_eq!(
                    rpc(&db, who, "course_chat_attachment_access", &route).await?["sha256"],
                    hash
                );
            }
            let err = rpc(
                &db,
                &participant,
                "course_chat_attachment_access",
                &[
                    json!(attached_msg_id),
                    json!(random_uuid()),
                    Value::Null,
                    Value::Null,
                ],
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            let err = rpc(&db, &manager, "course_chat_attachment_access", &route)
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            db.sql(&format!(
                "insert into private.chat_hidden_messages(user_id,message_id) values({},{})",
                q(&lecturer),
                q(&attached_msg_id),
            ))
            .await?;
            let err = rpc(&db, &lecturer, "course_chat_attachment_access", &route)
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            db.sql(&format!(
                "update public.chat_members set removed_at=now() where room_id={} and user_id={}",
                q(&room_a),
                q(&participant),
            ))
            .await?;
            let err = rpc(&db, &participant, "send_course_chat_attachment", &post)
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            let err = rpc(&db, &participant, "course_chat_attachment_access", &route)
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            assert_eq!(
                rpc(
                    &db,
                    &participant,
                    "course_chat_upload_status",
                    &[json!(room_a), json!(draft_id), json!(version)],
                )
                .await?,
                Value::Null
            );
            db.sql(&format!(
                "update public.chat_members set removed_at=null where room_id={} and user_id={}",
                q(&room_a),
                q(&participant),
            ))
            .await?;

            checks += 1;
            println!("PASS Course chat drafts are owner scoped; only a clean exact version can be posted and read");
            (attached_msg_id, version)
        };

        // Check 9: Published OpenAPI matches Premium workspaces, commands and the company roster
        {
            let config = json!({
                "questions": [{"prompt": "Select option one", "options": ["One", "Two"], "correct": 0}],
                "pass_percent": 50,
                "max_attempts": 2,
                "published": true,
            });
            assert_lms_response(
                "course_workspace_action",
                &rpc(
                    &db,
                    &lecturer,
                    "course_workspace_action",
                    &[json!(run_a), json!("quiz_config"), config, json!(0)],
                )
                .await?,
            )?;
            assert_lms_response(
                "course_workspace_action",
                &rpc(
                    &db,
                    &participant,
                    "course_workspace_action",
                    &[
                        json!(run_a),
                        json!("notebook"),
                        json!({"body": "Fictional note"}),
                        json!(0),
                    ],
                )
                .await?,
            )?;
            let learner = rpc(&db, &participant, "course_workspace", &[json!(run_a)]).await?;
            let teacher = rpc(&db, &lecturer, "course_workspace", &[json!(run_a)]).await?;
            let company = rpc(&db, &client, "course_workspace", &[json!(run_a)]).await?;
            for dto in [&learner, &teacher, &company] {
                assert_lms_response("course_workspace", dto)?;
            }
            assert_eq!(learner["roster"], json!([]));
            assert_eq!(learner["attendance_history"], json!([]));
            assert_eq!(learner["notebook"]["body"], "Fictional note");
            assert!(
                !learner["quiz"]["questions"][0]
                    .as_object()
                    .unwrap()
                    .contains_key("correct")
            );
            assert_eq!(teacher["quiz"]["questions"][0]["correct"], 0);
            assert!(
                !company["quiz"]["questions"][0]
                    .as_object()
                    .unwrap()
                    .contains_key("correct")
            );
            assert_lms_response(
                "course_enrolments",
                &rpc(&db, &client, "course_enrolments", &[json!(run_a)]).await?,
            )?;
            assert_lms_response(
                "my_course_workspaces",
                &rpc(&db, &participant, "my_course_workspaces", &[]).await?,
            )?;

            checks += 1;
            println!("PASS Published OpenAPI matches Premium workspaces, commands and the company roster");
        }

        // Check 10: A OFF keeps Standard enrolment and workspace while scoped Premium actions are unavailable
        {
            let settings = rpc(&db, &admin, "company_premium_settings", &[]).await?;
            let status_a = settings
                .as_array()
                .unwrap()
                .iter()
                .find(|item| item["organisation_id"].as_str() == Some(company_a.as_str()))
                .expect("companyA setting");
            assert_eq!(status_a["enabled"], true);
            let off = toggle_premium(
                &db,
                &admin,
                &company_a,
                false,
                status_a["version"].as_i64().unwrap(),
                &random_uuid(),
            )
            .await?;
            assert_eq!(
                db.actor_json(
                    &participant,
                    "select jsonb_agg(room_id) from public.course_chat_activity",
                )
                .await?,
                json!([room_b])
            );
            assert_eq!(
                db.actor(
                    &client,
                    "select count(*) from public.course_chat_activity",
                )
                .await?,
                "0"
            );
            assert_eq!(off["enabled"], false);

            let err = rpc(&db, &client, "course_chat_rooms", &[json!(run_a)])
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            let err = rpc(
                &db,
                &client,
                "course_chat_messages",
                &[json!(room_a), Value::Null, Value::Null, json!(50)],
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            let standard = rpc(&db, &participant, "course_workspace", &[json!(run_a)]).await?;
            assert_eq!(standard["access"]["learner"], true);
            assert_eq!(standard["lms_enabled"], false);
            assert_eq!(standard["quiz"], Value::Null);
            assert_eq!(standard["completion"], Value::Null);

            let err = rpc(&db, &participant, "course_chat_rooms", &[json!(run_a)])
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            let err = rpc(
                &db,
                &participant,
                "course_chat_messages",
                &[json!(room_a), Value::Null, Value::Null, json!(50)],
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            let err = rpc(
                &db,
                &participant,
                "send_course_chat_message",
                &[json!(room_a), json!("blocked"), json!(random_uuid())],
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            let err = rpc(
                &db,
                &admin,
                "create_chat_group",
                &[
                    json!("Blocked OFF course"),
                    json!([admin]),
                    json!("participant_course"),
                    json!(job_a),
                ],
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            let err = rpc(
                &db,
                &admin,
                "academy_ensure_course_chat",
                &[json!(run_a)],
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            assert_eq!(
                rpc(&db, &participant, "course_chat_rooms", &[json!(run_b)]).await?,
                json!([{"id": room_b, "title": "Fictional company B room", "can_post": true}])
            );
            assert_eq!(
                rpc(
                    &db,
                    &participant,
                    "course_chat_messages",
                    &[json!(room_b), Value::Null, Value::Null, json!(50)],
                )
                .await?
                .as_array()
                .unwrap()
                .len(),
                1
            );

            let visible_chats = rpc(
                &db,
                &participant,
                "unified_search",
                &[
                    json!("Fictional company"),
                    json!("chats"),
                    Value::Null,
                    Value::Null,
                    Value::Null,
                    json!(40),
                ],
            )
            .await?;
            let visible_chat_ids: Vec<&str> = visible_chats["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|item| item["id"].as_str().unwrap())
                .collect();
            assert_eq!(visible_chat_ids, vec![course_chat_message_b.as_str()]);
            assert_eq!(
                visible_chats["items"][0]["url"],
                format!("/courses/{run_b}/workspace#course-chat")
            );
            assert_eq!(
                db.actor(
                    &participant,
                    &format!(
                        "select count(*) from public.messages where id={}",
                        q(&course_chat_message_id)
                    ),
                )
                .await?,
                "0"
            );

            let err = rpc(
                &db,
                &admin,
                "inspect_company_course_chat",
                &[
                    json!(company_a),
                    json!(run_b),
                    json!("Fictional audit"),
                    Value::Null,
                    Value::Null,
                ],
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            for who in [&manager, &participant] {
                let err = rpc(
                    &db,
                    who,
                    "inspect_company_course_chat",
                    &[
                        json!(company_a),
                        json!(run_a),
                        json!("Fictional audit"),
                        Value::Null,
                        Value::Null,
                    ],
                )
                .await
                .expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");
            }
            let err = rpc(
                &db,
                &second_admin,
                "inspect_company_course_chat",
                &[
                    json!(company_a),
                    json!(run_a),
                    json!("short"),
                    Value::Null,
                    Value::Null,
                ],
            )
            .await
            .expect_err("expected 22023");
            assert!(err.matches("22023"), "{err}");
            assert_eq!(
                db.actor(
                    &second_admin,
                    &format!(
                        "select count(*) from public.messages where id={}",
                        q(&course_chat_message_id)
                    ),
                )
                .await?,
                "0"
            );

            let audit_chat = rpc(
                &db,
                &second_admin,
                "inspect_company_course_chat",
                &[
                    json!(company_a),
                    json!(run_a),
                    json!("Fictional audit"),
                    Value::Null,
                    Value::Null,
                ],
            )
            .await?;
            let audit_ids: Vec<&str> = audit_chat["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|item| item["id"].as_str().unwrap())
                .collect();
            assert_eq!(
                audit_ids,
                vec![attached_chat_message.as_str(), course_chat_message_id.as_str()]
            );
            assert_eq!(
                audit_chat["items"][0]["attachment"]["version_id"],
                attached_version
            );
            let mut item_keys: Vec<&str> = audit_chat["items"][0]
                .as_object()
                .unwrap()
                .keys()
                .map(String::as_str)
                .collect();
            item_keys.sort();
            assert_eq!(
                item_keys,
                vec![
                    "attachment",
                    "body",
                    "created_at",
                    "id",
                    "room_title",
                    "sender_name",
                ]
            );
            let audit_detail = db
                .sql_json(&format!(
                    "select details from public.audit_events where action='course.chat_inspected' and resource_id={}",
                    q(&run_a)
                ))
                .await?;
            assert_eq!(audit_detail["purpose"], "Fictional audit");
            assert_eq!(audit_detail["premium_enabled"], false);

            for who in [&participant, &lecturer, &client] {
                let err = rpc(
                    &db,
                    who,
                    "course_chat_attachment_access",
                    &[
                        json!(attached_chat_message),
                        json!(attached_version),
                        Value::Null,
                        Value::Null,
                    ],
                )
                .await
                .expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");
            }
            let err = rpc(
                &db,
                &second_admin,
                "course_chat_attachment_access",
                &[
                    json!(attached_chat_message),
                    json!(attached_version),
                    json!(company_b),
                    json!("Fictional audit"),
                ],
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            assert_eq!(
                rpc(
                    &db,
                    &second_admin,
                    "course_chat_attachment_access",
                    &[
                        json!(attached_chat_message),
                        json!(attached_version),
                        json!(company_a),
                        json!("Fictional audit"),
                    ],
                )
                .await?["version_id"],
                attached_version
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.audit_events where action='course.chat_inspected'
                     and resource_id={} and details->>'attachment_version_id'={}",
                    q(&run_a),
                    q(&attached_version),
                ))
                .await?,
                "1"
            );

            let err = rpc(
                &db,
                &participant,
                "course_document_access",
                &[json!("exam"), json!(exam_paper_id)],
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            assert_eq!(
                rpc(
                    &db,
                    &participant,
                    "course_document_access",
                    &[json!("resource"), json!(learner_resource)],
                )
                .await?["id"],
                learner_resource_version
            );
            assert_eq!(standard["resources"][0]["id"], learner_resource);
            assert_eq!(standard["share_options"], json!([]));

            let manager_workspace = rpc(&db, &admin, "course_workspace", &[json!(run_a)]).await?;
            assert!(
                manager_workspace["share_options"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|item| item["id"].as_str() == Some(learner_resource_version.as_str()))
            );
            assert!(
                !manager_workspace["share_options"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|item| item["id"].as_str() == Some(exam_paper_version.as_str()))
            );
            assert_lms_response("course_workspace", &manager_workspace)?;

            let old_browser =
                rpc(&db, &admin, "course_workspace", &[json!(run_a), json!("browser")]).await?;
            let compact_browser = rpc(
                &db,
                &admin,
                "course_workspace",
                &[json!(run_a), json!("browser_compact")],
            )
            .await?;
            assert!(
                old_browser["share_options"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|item| item["id"].as_str() == Some(learner_resource_version.as_str()))
            );
            let mut expected_compact = old_browser.clone();
            expected_compact
                .as_object_mut()
                .unwrap()
                .insert("share_options".to_owned(), json!([]));
            assert_eq!(compact_browser, expected_compact);

            let err = rpc(
                &db,
                &client,
                "course_document_access",
                &[json!("resource"), json!(learner_resource)],
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            let err = rpc(
                &db,
                &participant,
                "course_document_access",
                &[json!("completion"), json!(learner_completion)],
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            let err = rpc(
                &db,
                &participant,
                "course_workspace_action",
                &[
                    json!(run_a),
                    json!("quiz_submit"),
                    json!({"answer": "fictional"}),
                    json!(0),
                ],
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            assert!(
                rpc(&db, &manager, "course_enrolments", &[json!(run_a)])
                    .await?
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|row| row["user_id"].as_str() == Some(participant.as_str()))
            );
            let err = rpc(
                &db,
                &client,
                "manage_course_enrolment",
                &[json!(run_b), json!(participant), json!("removed")],
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            let err = rpc(
                &db,
                &participant,
                "course_document_access",
                &[json!("attendance"), json!(run_a)],
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            assert_eq!(
                db.actor(
                    &participant,
                    &format!("select count(*) from public.chat_rooms where id='{room_a}'"),
                )
                .await?,
                "0"
            );
            assert_eq!(
                db.actor(
                    &participant,
                    &format!("select count(*) from public.chat_rooms where id='{room_b}'"),
                )
                .await?,
                "1"
            );

            let search = rpc(
                &db,
                &participant,
                "unified_search",
                &[
                    json!("Fictional retained LMS course"),
                    json!("courses"),
                    Value::Null,
                    Value::Null,
                    Value::Null,
                    json!(40),
                ],
            )
            .await?;
            let search_ids: Vec<&str> = search["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|item| item["id"].as_str().unwrap())
                .collect();
            assert_eq!(search_ids, vec![run_b.as_str()]);

            let b_workspace =
                rpc(&db, &participant, "course_workspace", &[json!(run_b)]).await?;
            assert_eq!(b_workspace["lms_enabled"], true);
            assert_eq!(b_workspace["access"]["learner"], true);

            let visible = rpc(&db, &participant, "my_course_workspaces", &[]).await?;
            let visible_ids: BTreeSet<String> = visible
                .as_array()
                .unwrap()
                .iter()
                .map(|course| course["id"].as_str().unwrap().to_owned())
                .collect();
            assert_eq!(visible_ids, BTreeSet::from([run_a.clone(), run_b.clone()]));

            for who in [&manager, &lecturer, &client] {
                let workspace = rpc(&db, who, "course_workspace", &[json!(run_a)]).await?;
                assert_lms_response("course_workspace", &workspace)?;
                assert_eq!(workspace["lms_enabled"], false);
                assert_eq!(workspace["title"], "Fictional retained LMS course");
                let sess_ids: Vec<&str> = workspace["sessions"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|s| s["id"].as_str().unwrap())
                    .collect();
                assert_eq!(sess_ids, vec![session_a.as_str()]);
                assert_eq!(workspace["sessions"][0]["can_verify"], false);
                let res_ids: Vec<&str> = workspace["resources"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|r| r["id"].as_str().unwrap())
                    .collect();
                let expected_res = if who == &client {
                    Vec::new()
                } else {
                    vec![learner_resource.as_str()]
                };
                assert_eq!(res_ids, expected_res);
                assert_eq!(workspace["exams"]["documents"], json!([]));
                assert_eq!(workspace["roster"], json!([]));
                assert_eq!(workspace["preparation"], json!([]));
                assert_eq!(workspace["meeting_link"], Value::Null);
            }
            let err = rpc(&db, &client, "course_workspace", &[json!(run_b)])
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            let err = rpc(
                &db,
                &manager,
                "course_workspace_action",
                &[json!(run_a), json!("contact_select"), json!({}), json!(0)],
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            let base_courses = rpc(&db, &manager, "my_course_workspaces", &[]).await?;
            let company_run = base_courses
                .as_array()
                .unwrap()
                .iter()
                .find(|course| course["id"].as_str() == Some(run_a.as_str()))
                .expect("runA in my_course_workspaces");
            assert_eq!(company_run["lms_enabled"], false);
            assert_eq!(company_run["title"], "Fictional retained LMS course");

            checks += 1;
            println!("PASS A OFF keeps Standard enrolment and workspace while scoped Premium actions are unavailable");
        }

        // Check 11: Re-enable restores only current memberships; retained-data access is admin-only and audited
        {
            let settings = rpc(&db, &admin, "company_premium_settings", &[]).await?;
            let version = settings
                .as_array()
                .unwrap()
                .iter()
                .find(|item| item["organisation_id"].as_str() == Some(company_a.as_str()))
                .unwrap()["version"]
                .as_i64()
                .unwrap();
            rpc(
                &db,
                &admin,
                "set_company_premium",
                &[json!(company_a), json!(true), json!(version), json!(random_uuid())],
            )
            .await?;

            let mut ws_ids: Vec<String> =
                rpc(&db, &participant, "my_course_workspaces", &[])
                    .await?
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|course| course["id"].as_str().unwrap().to_owned())
                    .collect();
            ws_ids.sort();
            let mut expected_ws = vec![run_a.clone(), run_b.clone()];
            expected_ws.sort();
            assert_eq!(ws_ids, expected_ws);

            rpc(
                &db,
                &admin,
                "remove_company_participant",
                &[
                    json!(company_a),
                    json!(participant),
                    json!(1),
                    json!(random_uuid()),
                ],
            )
            .await?;

            let err = rpc(
                &db,
                &participant,
                "course_chat_messages",
                &[json!(room_a), Value::Null, Value::Null, json!(50)],
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            let err = rpc(
                &db,
                &participant,
                "course_chat_attachment_access",
                &[
                    json!(attached_chat_message),
                    json!(attached_version),
                    Value::Null,
                    Value::Null,
                ],
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            assert_eq!(
                db.actor(
                    &participant,
                    &format!(
                        "select count(*) from public.messages where id={}",
                        q(&attached_chat_message)
                    ),
                )
                .await?,
                "0"
            );

            let current = rpc(&db, &admin, "company_premium_settings", &[])
                .await?
                .as_array()
                .unwrap()
                .iter()
                .find(|item| item["organisation_id"].as_str() == Some(company_a.as_str()))
                .unwrap()["version"]
                .as_i64()
                .unwrap();
            rpc(
                &db,
                &admin,
                "set_company_premium",
                &[json!(company_a), json!(false), json!(current), json!(random_uuid())],
            )
            .await?;
            let current = rpc(&db, &admin, "company_premium_settings", &[])
                .await?
                .as_array()
                .unwrap()
                .iter()
                .find(|item| item["organisation_id"].as_str() == Some(company_a.as_str()))
                .unwrap()["version"]
                .as_i64()
                .unwrap();
            rpc(
                &db,
                &admin,
                "set_company_premium",
                &[json!(company_a), json!(true), json!(current), json!(random_uuid())],
            )
            .await?;

            let ws_after_val = rpc(&db, &participant, "my_course_workspaces", &[]).await?;
            let ws_after: Vec<&str> = ws_after_val
                .as_array()
                .unwrap()
                .iter()
                .map(|course| course["id"].as_str().unwrap())
                .collect();
            assert_eq!(ws_after, vec![run_b.as_str()]);

            let retained = rpc(&db, &admin, "retained_company_lms", &[json!(company_a)]).await?;
            assert_lms_response("retained_company_lms", &retained)?;
            assert_eq!(retained["premium_enabled"], true);
            assert_eq!(retained["course_count"], 1);
            assert_eq!(retained["courses"][0]["title"], "Fictional retained LMS course");
            assert!(
                !retained["courses"][0]
                    .as_object()
                    .unwrap()
                    .contains_key("notebook")
            );
            let err = rpc(&db, &manager, "retained_company_lms", &[json!(company_a)])
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.audit_events where actor_id='{admin}' and action='company.premium_retained_data_viewed' and resource_id='{company_a}'"
                ))
                .await?,
                "1"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.course_enrolments where course_run_id='{run_a}' and user_id='{participant}' and status='removed'"
                ))
                .await?,
                "1"
            );

            checks += 1;
            println!("PASS Re-enable restores only current memberships; retained-data access is admin-only and audited");
        }

        // Check 12: Retained attendance inspection preserves scope while Standard retains the register
        {
            let reason = "Fictional archived register review";
            let inspection = [json!(company_a), json!(run_a), json!(reason)];
            let err = rpc(&db, &admin, "inspect_retained_course_attendance", &inspection)
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            let version = rpc(&db, &admin, "company_premium_settings", &[])
                .await?
                .as_array()
                .unwrap()
                .iter()
                .find(|setting| setting["organisation_id"].as_str() == Some(company_a.as_str()))
                .unwrap()["version"]
                .as_i64()
                .unwrap();
            toggle_premium(&db, &admin, &company_a, false, version, &random_uuid()).await?;

            let ids: Vec<String> = (0..50).map(|_| random_uuid()).collect();
            let user_inserts = ids
                .iter()
                .map(|id| format!("({}, {})", q(id), q(&format!("{id}@example.invalid"))))
                .collect::<Vec<_>>()
                .join(",");
            let mut attendance_ids = vec![participant.clone()];
            attendance_ids.extend(ids.iter().cloned());
            let attendance_inserts = attendance_ids
                .iter()
                .map(|id| {
                    format!(
                        "({},{},'absent','excused','Fictional retained note')",
                        q(&session_a),
                        q(id)
                    )
                })
                .collect::<Vec<_>>()
                .join(",");

            db.sql(&format!(
                "insert into auth.users(id, email)
                  values {user_inserts};
                  insert into private.course_attendance(session_id,user_id,state,register_status,staff_note)
                  values {attendance_inserts};
                  insert into private.course_attendance(session_id,user_id,state,staff_note)
                  values ({},{},'attended','Other company note');",
                q(&session_b),
                q(&participant),
            ))
            .await?;

            for who in [&outsider, &manager, &lecturer, &client, &participant] {
                let err = rpc(&db, who, "inspect_retained_course_attendance", &inspection)
                    .await
                    .expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");
            }
            let err = rpc(
                &db,
                &admin,
                "inspect_retained_course_attendance",
                &[json!(company_a), json!(run_b), json!(reason)],
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            let err = rpc(
                &db,
                &admin,
                "inspect_retained_course_attendance",
                &[json!(company_a), json!(run_a), json!("short")],
            )
            .await
            .expect_err("expected 22023");
            assert!(err.matches("22023"), "{err}");
            let err = rpc(
                &db,
                &admin,
                "inspect_retained_course_attendance",
                &[
                    json!(company_a),
                    json!(run_a),
                    json!(reason),
                    json!("2026-06-01T00:00:00Z"),
                    Value::Null,
                    Value::Null,
                ],
            )
            .await
            .expect_err("expected 22023");
            assert!(err.matches("22023"), "{err}");

            let register = rpc(
                &db,
                &admin,
                "course_session_register",
                &[json!(run_a), json!(session_a)],
            )
            .await?;
            assert_eq!(register["evidence"], json!([]));
            let err = rpc(
                &db,
                &admin,
                "save_course_session_attendance",
                &[
                    json!(run_a),
                    json!(session_b),
                    json!(participant),
                    json!("present"),
                    Value::Null,
                    Value::Null,
                    json!(""),
                    json!("Fictional cross-course edit"),
                    json!(1),
                ],
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            let page = rpc(&db, &admin, "inspect_retained_course_attendance", &inspection).await?;
            assert_lms_response("inspect_retained_course_attendance", &page)?;
            assert_eq!(page["items"].as_array().unwrap().len(), 50);
            let next = &page["next_cursor"];
            assert!(!next.is_null(), "expected next_cursor");

            let last = rpc(
                &db,
                &admin,
                "inspect_retained_course_attendance",
                &[
                    json!(company_a),
                    json!(run_a),
                    json!(reason),
                    next["starts_at"].clone(),
                    next["session_id"].clone(),
                    next["user_id"].clone(),
                ],
            )
            .await?;
            assert_lms_response("inspect_retained_course_attendance", &last)?;
            assert_eq!(last["next_cursor"], Value::Null);
            assert_eq!(last["items"].as_array().unwrap().len(), 1);

            let mut rows = page["items"].as_array().unwrap().clone();
            rows.extend(last["items"].as_array().unwrap().iter().cloned());
            let mut row_user_ids: Vec<String> = rows
                .iter()
                .map(|row| row["user_id"].as_str().unwrap().to_owned())
                .collect();
            row_user_ids.sort();
            let mut expected_user_ids = attendance_ids.clone();
            expected_user_ids.sort();
            assert_eq!(row_user_ids, expected_user_ids);
            assert!(rows.iter().all(|row| {
                row["session_id"].as_str() == Some(session_a.as_str())
                    && row["status"].as_str() == Some("excused")
                    && row["note"].as_str() == Some("Fictional retained note")
            }));

            let audit = db
                .sql_json(&format!(
                    "select jsonb_agg(details order by (details->>'returned_count')::int desc) from public.audit_events
                     where action='course.retained_attendance_inspected' and actor_id={} and resource_id={}",
                    q(&admin),
                    q(&run_a),
                ))
                .await?;
            assert_json_eq(
                &audit,
                &json!([
                    {"organisation_id": company_a, "purpose": reason, "returned_count": 50},
                    {"organisation_id": company_a, "purpose": reason, "returned_count": 1},
                ]),
            );

            checks += 1;
            println!("PASS Retained attendance inspection preserves scope while Standard retains the register");
        }

        // Check 13: Retained file inspection binds current internal admin, company, course and clean exact versions
        {
            let reason = "Fictional file audit";
            let inspection = [json!(company_a), json!(run_a), json!(reason)];
            let exact_exam = [
                json!(company_a),
                json!(run_a),
                json!("exam"),
                json!(exam_key_id),
                json!(exam_key_version),
                json!(reason),
            ];
            let exact_material = [
                json!(company_a),
                json!(run_a),
                json!("material"),
                json!(learner_resource),
                json!(learner_resource_version),
                json!(reason),
            ];
            let access = |who: &str, args: &[Value], audit: bool| {
                let db = db.clone();
                let who = who.to_owned();
                let mut full_args = args.to_vec();
                full_args.push(json!(audit));
                async move { rpc(&db, &who, "retained_course_file_access", &full_args).await }
            };

            for who in [&outsider, &manager, &lecturer, &client, &participant] {
                let err = rpc(&db, who, "inspect_retained_course_files", &inspection)
                    .await
                    .expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");
                let err = access(who, &exact_exam, false)
                    .await
                    .expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");
            }

            db.sql(&format!(
                "update public.profiles set active=false where id={};",
                q(&second_admin)
            ))
            .await?;
            let err = access(&second_admin, &exact_exam, false)
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            db.sql(&format!(
                "update public.profiles set active=true where id={};",
                q(&second_admin)
            ))
            .await?;

            let err = rpc(
                &db,
                &admin,
                "inspect_retained_course_files",
                &[json!(company_a), json!(run_b), json!(reason)],
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            let err = rpc(
                &db,
                &admin,
                "inspect_retained_course_files",
                &[
                    json!(company_a),
                    json!(run_a),
                    json!(reason),
                    json!("exam"),
                ],
            )
            .await
            .expect_err("expected 22023");
            assert!(err.matches("22023"), "{err}");
            let err = rpc(
                &db,
                &admin,
                "inspect_retained_course_files",
                &[json!(company_a), json!(run_a), json!("short")],
            )
            .await
            .expect_err("expected 22023");
            assert!(err.matches("22023"), "{err}");

            let err = access(
                &admin,
                &[
                    json!(company_b),
                    json!(run_b),
                    exact_exam[2].clone(),
                    exact_exam[3].clone(),
                    exact_exam[4].clone(),
                    exact_exam[5].clone(),
                ],
                false,
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            let err = access(
                &admin,
                &[
                    json!(company_a),
                    json!(run_a),
                    json!("material"),
                    exact_exam[3].clone(),
                    exact_exam[4].clone(),
                    exact_exam[5].clone(),
                ],
                false,
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            let err = access(
                &admin,
                &[
                    exact_exam[0].clone(),
                    exact_exam[1].clone(),
                    exact_exam[2].clone(),
                    exact_exam[3].clone(),
                    json!(exam_paper_version),
                    json!(reason),
                ],
                false,
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            assert_eq!(
                rpc(
                    &db,
                    &admin,
                    "course_document_access",
                    &[json!("resource"), json!(learner_resource)],
                )
                .await?["id"],
                learner_resource_version
            );

            db.sql(&format!(
                "update private.course_exam_documents set removed_at=now() where id={};
                 update public.document_versions set status='quarantined' where id={};",
                q(&exam_key_id),
                q(&exam_paper_version),
            ))
            .await?;

            let page = rpc(&db, &admin, "inspect_retained_course_files", &inspection).await?;
            assert_lms_response("inspect_retained_course_files", &page)?;
            assert_eq!(page["next_cursor"], Value::Null);
            let items = page["items"].as_array().unwrap();
            assert!(
                items
                    .iter()
                    .all(|file| file["version_id"].as_str() != Some(exam_paper_version.as_str()))
            );
            let exam_item = items
                .iter()
                .find(|file| file["id"].as_str() == Some(exam_key_id.as_str()))
                .expect("examKeyId in retained files");
            assert_eq!(
                exam_item,
                &json!({
                    "file_kind": "exam",
                    "id": exam_key_id,
                    "version_id": exam_key_version,
                    "version": 1,
                    "name": "Fictional answer key.pdf",
                    "audience": "exam_staff",
                    "withdrawn": true,
                })
            );
            let material_item = items
                .iter()
                .find(|file| file["id"].as_str() == Some(learner_resource.as_str()))
                .expect("learnerResource in retained files");
            assert_eq!(material_item["version_id"], learner_resource_version);

            let proof = access(&admin, &exact_exam, false).await?;
            assert_eq!(proof["version_id"], exam_key_version);
            assert_eq!(proof["sha256"], "b".repeat(64));
            assert!(!proof.as_object().unwrap().contains_key("object_path"));
            assert_eq!(
                access(&admin, &exact_material, false).await?["version_id"],
                learner_resource_version
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.audit_events
                     where action='course.retained_file_download_authorized' and resource_id={}",
                    q(&run_a),
                ))
                .await?,
                "0"
            );
            assert_eq!(access(&admin, &exact_exam, true).await?, proof);
            let audit = db
                .sql_json(&format!(
                    "select details from public.audit_events
                     where action='course.retained_file_download_authorized' and actor_id={} and resource_id={}",
                    q(&admin),
                    q(&run_a),
                ))
                .await?;
            assert_eq!(
                audit,
                json!({
                    "organisation_id": company_a,
                    "purpose": reason,
                    "file_kind": "exam",
                    "file_id": exam_key_id,
                    "version_id": exam_key_version,
                })
            );

            let fence = random_uuid();
            let scope = json!([{"table": "public.documents", "predicate": format!("x.id = {}", q(&exam_key_document))}]);
            db.sql(&format!(
                "insert into private.deletion_operations(id, actor_id, request_id, plan_id, kind, target_id, scope, authority)
                 values ({}, {}, {}, {}, 'document',
                   {}, {}, 'Fictional deletion fixture')",
                q(&fence),
                q(&admin),
                q(&random_uuid()),
                q(&random_uuid()),
                q(&exam_key_document),
                q(&scope.to_string()),
            ))
            .await?;

            let fenced = rpc(&db, &admin, "inspect_retained_course_files", &inspection).await?;
            assert!(
                fenced["items"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|file| file["id"].as_str() != Some(exam_key_id.as_str()))
            );
            let err = access(&admin, &exact_exam, false)
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            let err = access(&admin, &exact_exam, true)
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            assert_eq!(
                access(&admin, &exact_material, false).await?["version_id"],
                learner_resource_version
            );
            db.sql(&format!(
                "delete from private.deletion_operations where id={}",
                q(&fence)
            ))
            .await?;

            let version = rpc(&db, &admin, "company_premium_settings", &[])
                .await?
                .as_array()
                .unwrap()
                .iter()
                .find(|setting| setting["organisation_id"].as_str() == Some(company_a.as_str()))
                .unwrap()["version"]
                .as_i64()
                .unwrap();
            toggle_premium(&db, &admin, &company_a, true, version, &random_uuid()).await?;
            let err = rpc(&db, &admin, "inspect_retained_course_files", &inspection)
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            let err = access(&admin, &exact_exam, true)
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            checks += 1;
            println!("PASS Retained file inspection binds current internal admin, company, course and clean exact versions");
        }

        println!("PASS: {checks} isolated company Premium database groups.");
        Ok(())
    })
    .await
    .expect("db_company_premium failed");
}

#[tokio::test]
async fn db_course_chat_publication() {
    if !crate::qa::require_portal_test_mode("db_course_chat_publication") {
        return;
    }

    with_test_database(
        "course_chat_publication",
        TestDatabaseOptions::migrations_through("20261122007099"),
        |db| async move {
            db.sql("create publication supabase_realtime for table public.messages, public.chat_members")
                .await?;
            db.sql(read_migration_text("20261122007100_course_chat_activity.sql")?)
                .await?;
            assert_eq!(
                db.sql(
                    "select string_agg(tablename,',' order by tablename)
                     from pg_publication_tables where pubname='supabase_realtime' and schemaname='public'",
                )
                .await?,
                "chat_members,course_chat_activity,messages"
            );
            println!("PASS exact migration registers the metadata marker in the existing Realtime publication");
            Ok(())
        },
    )
    .await
    .expect("db_course_chat_publication failed");
}
