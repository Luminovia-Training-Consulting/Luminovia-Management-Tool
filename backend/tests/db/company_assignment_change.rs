use std::collections::BTreeSet;

use serde_json::{Value, json};

use crate::qa::QaError;
use crate::qa::academy::{format_utc_millis, now_ms};
use crate::qa::db::{TestDatabase, TestDatabaseOptions, q, with_test_database};
use crate::qa::takeover::takeover_lecturer_fixtures;
use crate::qa::util::random_uuid;

fn format_rpc_arg(value: &Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => q(s),
        Value::Array(_) | Value::Object(_) => q(&value.to_string()),
    }
}

async fn rpc(db: &TestDatabase, who: &str, name: &str, values: &[Value]) -> Result<Value, QaError> {
    let args: Vec<String> = values.iter().map(format_rpc_arg).collect();
    let sql = format!("select to_jsonb(public.{name}({}))", args.join(","));
    let output = db.actor(who, &sql).await?;
    if output.trim().is_empty() {
        Ok(Value::Null)
    } else {
        Ok(serde_json::from_str(&output)?)
    }
}

async fn service(db: &TestDatabase, call: &str) -> Result<Value, QaError> {
    let sql = format!(
        "begin;set local role service_role;select coalesce(to_jsonb(public.{call}),'null'::jsonb);commit;"
    );
    db.sql_json(&sql).await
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
async fn db_company_assignment_change() {
    if !crate::qa::require_portal_test_mode("db_company_assignment_change") {
        return;
    }

    with_test_database(
        "company_assignment_change",
        TestDatabaseOptions::default().verbose(true),
        |db| async move {
            let admin = random_uuid();
            let lecturer = random_uuid();
            let client = random_uuid();
            let sibling = random_uuid();
            let outsider = random_uuid();
            let organisation = random_uuid();
            let template = random_uuid();
            let run = random_uuid();
            let job = random_uuid();

            let identities = [
                (&admin, "admin"),
                (&lecturer, "lecturer"),
                (&client, "client"),
                (&sibling, "client"),
                (&outsider, "client"),
            ];

            let day = 86_400_000_i64;
            let first = now_ms() + 8 * day;
            let slot = |offset: i64| -> Result<Value, QaError> {
                Ok(json!({
                    "starts_at": format_utc_millis(first + offset * day)?,
                    "ends_at": format_utc_millis(first + offset * day + 3_600_000)?,
                }))
            };
            let session_rows = [slot(0)?, slot(1)?];

            let auth_values = identities
                .iter()
                .enumerate()
                .map(|(index, (id, role))| {
                    let email = format!("course-company-{role}-{index}@example.invalid");
                    format!("({},{},now())", q(id), q(&email))
                })
                .collect::<Vec<_>>()
                .join(",");
            let role_values = identities
                .iter()
                .map(|(id, role)| format!("({},{})", q(id), q(role)))
                .collect::<Vec<_>>()
                .join(",");
            let session_values = session_rows
                .iter()
                .map(|session| {
                    format!(
                        "({},{},{},{})",
                        q(&random_uuid()),
                        q(&run),
                        q(session["starts_at"].as_str().unwrap()),
                        q(session["ends_at"].as_str().unwrap()),
                    )
                })
                .collect::<Vec<_>>()
                .join(",");

            db.sql(&format!(
                "
                insert into auth.users(id,email,email_confirmed_at)
                  values {auth_values};
                insert into public.user_roles(user_id,role)
                  values {role_values};
                insert into public.organisations(id,name) values ({},'Fictional workshop company');
                insert into public.client_organisation_memberships(organisation_id,user_id)
                  values ({},{}),({},{});
                insert into public.course_templates(id,title) values ({},'Fictional workshop');
                insert into public.course_runs(id,template_id,organisation_id)
                  values ({},{},{});
                insert into public.course_sessions(id,course_run_id,starts_at,ends_at)
                  values {session_values};
                insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,location,
                  amount,total_amount,currency,rate_unit,terms,created_by)
                  values ({},{},'Fictional workshop','Fictional workshop company','onsite','published',
                    'Original venue',100,100,'EUR','fixed_total','Private accepted terms',{});
                insert into public.job_sessions(job_id,course_session_id,starts_at,ends_at)
                select {},id,starts_at,ends_at from public.course_sessions where course_run_id={};
              ",
                q(&organisation),
                q(&organisation),
                q(&client),
                q(&organisation),
                q(&sibling),
                q(&template),
                q(&run),
                q(&template),
                q(&organisation),
                q(&job),
                q(&run),
                q(&admin),
                q(&job),
                q(&run),
            ))
            .await?;

            takeover_lecturer_fixtures(&db, &[&lecturer], true).await?;

            let pref_users = [&admin, &lecturer, &client, &outsider]
                .iter()
                .map(|id| q(id))
                .collect::<Vec<_>>()
                .join(",");
            db.sql(&format!(
                "
                  update private.delivery_preferences set quiet_start = null, quiet_end = null
                  where user_id in ({pref_users})
                "
            ))
            .await?;

            let change_mail = |recipient: &str, change_id: &str| {
                let db = db.clone();
                let recipient = recipient.to_owned();
                let change_id = change_id.to_owned();
                async move {
                    db.sql(&format!(
                        "
                          select delivery.id from private.notification_email_outbox delivery
                          join public.notifications notice on notice.id = delivery.notification_id
                          where notice.user_id = {} and notice.kind = 'assignment_change'
                            and notice.resource_id = {} and delivery.occurrence_at = notice.created_at
                        ",
                        q(&recipient),
                        q(&change_id),
                    ))
                    .await
                }
            };
            let lease_change_mail = |recipient: &str, change_id: &str| {
                let db = db.clone();
                let recipient = recipient.to_owned();
                let change_id = change_id.to_owned();
                async move {
                    let delivery_id = change_mail(&recipient, &change_id).await?;
                    assert!(
                        !delivery_id.is_empty(),
                        "A new assignment change queues an email"
                    );
                    let leases = service(&db, "lease_notification_emails(20)").await?;
                    let lease = leases
                        .as_array()
                        .unwrap()
                        .iter()
                        .find(|entry| entry["id"].as_str() == Some(delivery_id.as_str()))
                        .cloned()
                        .expect("The assignment change email can be leased");
                    Ok::<Value, QaError>(lease)
                }
            };
            let prepare_change_mail = |lease: Value| {
                let db = db.clone();
                async move {
                    service(
                        &db,
                        &format!(
                            "prepare_notification_email({},{})",
                            q(lease["id"].as_str().unwrap()),
                            q(lease["lease_token"].as_str().unwrap()),
                        ),
                    )
                    .await
                }
            };

            rpc(
                &db,
                &admin,
                "set_job_commission",
                &[json!(job), json!(300), json!(300), Value::Null],
            )
            .await?;
            let claim_version: i64 = db
                .sql(&format!(
                    "select private.role_quote_version(terms_version,{}) from public.jobs where id={}",
                    q(&lecturer),
                    q(&job),
                ))
                .await?
                .parse()
                .map_err(|err| QaError::new(format!("parse claim_version: {err}")))?;
            let assignment = rpc(
                &db,
                &lecturer,
                "claim_job",
                &[json!(job), json!(random_uuid()), json!(claim_version)],
            )
            .await?;
            assert_eq!(assignment["status"], "confirmed");
            let claim = assignment["claim_id"].as_str().unwrap().to_owned();

            let candidate = || {
                let db = db.clone();
                let client = client.clone();
                let claim = claim.clone();
                async move {
                    let list = rpc(&db, &client, "changeable_assignments", &[]).await?;
                    Ok::<Value, QaError>(
                        list.as_array()
                            .unwrap()
                            .iter()
                            .find(|item| item["claim_id"].as_str() == Some(claim.as_str()))
                            .cloned()
                            .expect("candidate in changeable_assignments"),
                    )
                }
            };
            let change = |id: &str, who: &str| {
                let db = db.clone();
                let id = id.to_owned();
                let who = who.to_owned();
                async move {
                    let list = rpc(&db, &who, "assignment_changes", &[json!(id)]).await?;
                    Ok::<Value, QaError>(list.as_array().unwrap()[0].clone())
                }
            };
            let submit = |payload: Value, key: &str, who: &str| {
                let db = db.clone();
                let claim = claim.clone();
                let key = key.to_owned();
                let who = who.to_owned();
                async move {
                    rpc(
                        &db,
                        &who,
                        "submit_company_assignment_change",
                        &[json!(claim), payload, json!(key)],
                    )
                    .await
                }
            };
            let decide = |id: &str, action: &str, version: i64, note: &str, key: &str, who: &str| {
                let db = db.clone();
                let id = id.to_owned();
                let action = action.to_owned();
                let note = note.to_owned();
                let key = key.to_owned();
                let who = who.to_owned();
                async move {
                    rpc(
                        &db,
                        &who,
                        "decide_company_assignment_change",
                        &[
                            json!(id),
                            json!(action),
                            json!(version),
                            json!(note),
                            json!(key),
                        ],
                    )
                    .await
                }
            };

            let loaded = candidate().await?;
            assert_eq!(loaded["company_change_editable"], true);
            assert_json_eq(
                &loaded["customer_price"],
                &json!({
                    "amount": 300,
                    "total_amount": 300,
                    "currency": "EUR",
                    "rate_unit": "fixed_total",
                }),
            );
            assert_eq!(loaded["current"]["amount"], Value::Null);
            assert_eq!(loaded["current"]["terms"], Value::Null);
            assert_eq!(loaded["can_direct_fee_correct"], false);
            assert_eq!(loaded["can_direct_schedule_correct"], false);
            assert!(
                !loaded
                    .as_object()
                    .unwrap()
                    .contains_key("retirement_candidates")
            );

            let staff_candidate = rpc(&db, &admin, "changeable_assignments", &[])
                .await?
                .as_array()
                .unwrap()
                .iter()
                .find(|item| item["claim_id"].as_str() == Some(claim.as_str()))
                .cloned()
                .expect("staffCandidate");
            assert_eq!(staff_candidate["company_change_editable"], false);
            assert_eq!(staff_candidate["can_direct_fee_correct"], true);
            assert_eq!(staff_candidate["can_direct_schedule_correct"], true);
            assert_json_eq(
                &rpc(
                    &db,
                    &client,
                    "changeable_assignments_for_link",
                    &[json!(job), Value::Null],
                )
                .await?,
                &json!([loaded]),
            );
            assert_json_eq(
                &rpc(
                    &db,
                    &admin,
                    "changeable_assignments_for_link",
                    &[Value::Null, json!(claim)],
                )
                .await?,
                &json!([staff_candidate]),
            );
            assert_eq!(
                rpc(
                    &db,
                    &client,
                    "changeable_assignments_for_link",
                    &[json!(job), json!(random_uuid())],
                )
                .await?,
                json!([])
            );
            assert_eq!(
                rpc(
                    &db,
                    &outsider,
                    "changeable_assignments_for_link",
                    &[json!(job), Value::Null],
                )
                .await?,
                json!([])
            );
            assert_eq!(
                rpc(
                    &db,
                    &admin,
                    "changeable_assignments_for_link",
                    &[Value::Null, Value::Null],
                )
                .await?,
                json!([])
            );
            assert!(
                !rpc(&db, &outsider, "changeable_assignments", &[])
                    .await?
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|item| item["claim_id"].as_str() == Some(claim.as_str()))
            );

            let source_version = loaded["company_source_version"].as_i64().unwrap();
            let update = json!({
                "reason": "Fictional request for an additional teaching day",
                "source_version": source_version,
                "changes": {
                    "location": "Reviewed venue",
                    "scope": "Reviewed workshop scope",
                    "sessions": [slot(0)?, slot(1)?, slot(2)?],
                },
            });

            let err = submit(update.clone(), &random_uuid(), &outsider)
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            let mut empty_reason = update.clone();
            empty_reason["reason"] = json!("");
            let err = submit(empty_reason, &random_uuid(), &client)
                .await
                .expect_err("expected 22023");
            assert!(err.matches("22023"), "{err}");

            let mut wrong_version = update.clone();
            wrong_version["source_version"] = json!(source_version + 1);
            let err = submit(wrong_version, &random_uuid(), &client)
                .await
                .expect_err("expected PT409");
            assert!(err.matches("PT409"), "{err}");

            let mut dup_sessions = update.clone();
            dup_sessions["changes"] = json!({ "sessions": [slot(0)?, slot(0)?] });
            let err = submit(dup_sessions, &random_uuid(), &client)
                .await
                .expect_err("expected 22023");
            assert!(err.matches("22023"), "{err}");

            let request_id = random_uuid();
            let id = submit(update.clone(), &request_id, &client)
                .await?
                .as_str()
                .unwrap()
                .to_owned();
            assert_eq!(submit(update.clone(), &request_id, &client).await?, id);

            let mut different_reason = update.clone();
            different_reason["reason"] = json!("Retry with a different reason");
            let err = submit(different_reason, &request_id, &client)
                .await
                .expect_err("expected 22023");
            assert!(err.matches("22023"), "{err}");

            assert_eq!(
                db.sql(&format!("select location from public.jobs where id={}", q(&job)))
                    .await?,
                "Original venue"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.job_sessions where job_id={}",
                    q(&job)
                ))
                .await?,
                "2"
            );

            let submitted = change(&id, &client).await?;
            assert_eq!(submitted["review_mode"], "management");
            assert_eq!(submitted["status"], "submitted");
            assert_eq!(submitted["proposed"]["sessions"].as_array().unwrap().len(), 3);
            assert_eq!(submitted["proposed"]["amount"], Value::Null);
            assert_eq!(submitted["can_review"], false);
            assert_eq!(submitted["can_withdraw"], false);
            let delayed_staff_mail = lease_change_mail(&admin, &id).await?;

            // Revalidate recipient authorization even if a stale or invalid notice is queued.
            db.sql(&format!(
                "
                  insert into public.notifications(user_id,kind,resource_id)
                  values ({},'assignment_change',{})
                ",
                q(&outsider),
                q(&id),
            ))
            .await?;
            assert_eq!(
                prepare_change_mail(lease_change_mail(&outsider, &id).await?).await?,
                Value::Null
            );
            assert_eq!(change(&id, &admin).await?["can_approve"], true);
            assert_json_eq(
                &rpc(&db, &client, "assignment_changes_for_view", &[json!(false)]).await?,
                &json!([submitted]),
            );
            assert_eq!(
                rpc(&db, &admin, "assignment_changes_for_view", &[json!(true)]).await?,
                json!([])
            );
            assert_eq!(
                rpc(&db, &sibling, "assignment_changes_for_view", &[json!(false)]).await?,
                json!([])
            );

            for who in [&sibling, &lecturer] {
                let err = change(&id, who).await.expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");
            }
            let err = decide(&id, "approve", 1, "", &random_uuid(), &client)
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            let err = rpc(
                &db,
                &admin,
                "assignment_change_action",
                &[
                    json!(id),
                    json!("accept"),
                    json!(1),
                    json!(""),
                    json!(random_uuid()),
                ],
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            let err = rpc(
                &db,
                &admin,
                "assignment_change_action",
                &[
                    json!(id),
                    json!("apply_direct_correction"),
                    json!(1),
                    json!("Review through the company decision"),
                    json!(random_uuid()),
                ],
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            let err = decide(&id, "approve", 2, "", &random_uuid(), &admin)
                .await
                .expect_err("expected PT409");
            assert!(err.matches("PT409"), "{err}");

            let decision = random_uuid();
            assert_eq!(
                decide(
                    &id,
                    "approve",
                    1,
                    "Reviewed new venue and schedule",
                    &decision,
                    &admin,
                )
                .await?,
                id
            );
            assert_eq!(
                decide(
                    &id,
                    "approve",
                    1,
                    "Reviewed new venue and schedule",
                    &decision,
                    &admin,
                )
                .await?,
                id
            );
            let approved = change(&id, &client).await?;
            assert_eq!(approved["status"], "applied");
            // A company decision queues a new state for the requester without changing the existing staff occurrence.
            let staff_mail = prepare_change_mail(delayed_staff_mail).await?;
            assert_eq!(
                staff_mail["assignment_change"],
                json!({ "id": id, "state": "submitted" })
            );
            assert_eq!(staff_mail["course_heading"], "Fictional workshop");
            assert_eq!(
                staff_mail["recipient"],
                "course-company-admin-0@example.invalid"
            );
            let staff_mail_json = serde_json::to_string(&staff_mail)?;
            assert!(
                !staff_mail_json.contains("Reviewed workshop scope")
                    && !staff_mail_json.contains("additional teaching day")
                    && !staff_mail_json.contains("Private accepted terms"),
                "unexpected private text in staffMail: {staff_mail_json}"
            );

            let company_mail = prepare_change_mail(lease_change_mail(&client, &id).await?).await?;
            assert_eq!(
                company_mail["assignment_change"],
                json!({ "id": id, "state": "rescheduled" })
            );
            assert_eq!(company_mail["course_heading"], "Fictional workshop");
            assert_eq!(
                company_mail["recipient"],
                "course-company-client-2@example.invalid"
            );
            assert_eq!(
                rpc(&db, &client, "assignment_changes_for_view", &[json!(false)]).await?,
                json!([])
            );
            assert_json_eq(
                &rpc(&db, &client, "assignment_changes_for_view", &[json!(true)]).await?,
                &json!([approved]),
            );
            assert_eq!(
                rpc(&db, &outsider, "assignment_changes_for_view", &[json!(true)]).await?,
                json!([])
            );
            assert_eq!(approved["lecturer_approved"], false);
            let actions: Vec<&str> = approved["events"]
                .as_array()
                .unwrap()
                .iter()
                .map(|e| e["action"].as_str().unwrap())
                .collect();
            assert_eq!(actions, vec!["submitted", "approved"]);
            assert_eq!(
                approved["events"][1]["note"],
                "Reviewed new venue and schedule"
            );
            assert_eq!(
                db.sql(&format!("select location from public.jobs where id={}", q(&job)))
                    .await?,
                "Reviewed venue"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.job_sessions where job_id={}",
                    q(&job)
                ))
                .await?,
                "3"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.assignment_sessions where claim_id={} and released_at is null",
                    q(&claim)
                ))
                .await?,
                "3"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.assignment_amendments where claim_id={}",
                    q(&claim)
                ))
                .await?,
                "1"
            );
            assert_eq!(
                db.sql(&format!(
                    "select approval_mode from private.assignment_amendments where claim_id={}",
                    q(&claim)
                ))
                .await?,
                "staff_correction"
            );

            let stale = submit(
                json!({
                    "reason": "Fictional simultaneous scope proposal",
                    "changes": { "scope": "Another scope based on the previous dates" },
                }),
                &random_uuid(),
                &client,
            )
            .await?
            .as_str()
            .unwrap()
            .to_owned();
            let fewer = submit(
                json!({
                    "reason": "Fictional removal of one teaching slot",
                    "changes": { "sessions": [slot(0)?, slot(2)?] },
                }),
                &random_uuid(),
                &client,
            )
            .await?
            .as_str()
            .unwrap()
            .to_owned();

            let (p1, p2) = tokio::join!(
                decide(&fewer, "approve", 1, "", &random_uuid(), &admin),
                decide(&fewer, "approve", 1, "", &random_uuid(), &admin),
            );
            let parallel = [p1, p2];
            assert_eq!(parallel.iter().filter(|entry| entry.is_ok()).count(), 1);
            let rejected = parallel
                .into_iter()
                .find_map(Result::err)
                .expect("expected one parallel rejection");
            assert!(rejected.matches("PT409"), "{rejected}");

            let err = decide(&stale, "approve", 1, "", &random_uuid(), &admin)
                .await
                .expect_err("expected PT409");
            assert!(err.matches("PT409"), "{err}");
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.job_sessions where job_id={}",
                    q(&job)
                ))
                .await?,
                "2"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.assignment_sessions where claim_id={} and released_at is null",
                    q(&claim)
                ))
                .await?,
                "2"
            );

            // The released correction flow still owns its separate draft and action.
            let staff_draft = rpc(
                &db,
                &admin,
                "save_assignment_change",
                &[
                    Value::Null,
                    json!(claim),
                    json!({
                        "reason": "Fictional staff correction to an existing teaching slot",
                        "changes": {
                            "direct_schedule_correction": true,
                            "sessions": [slot(0)?, slot(3)?],
                        },
                    }),
                    json!(0),
                    json!(random_uuid()),
                ],
            )
            .await?
            .as_str()
            .unwrap()
            .to_owned();

            let prefs = rpc(&db, &admin, "notification_channel_preferences", &[]).await?;
            let mut channels = prefs["channels"].clone();
            let channel_version = prefs["version"].clone();
            channels["email"]["events"] = json!(false);
            rpc(
                &db,
                &admin,
                "save_notification_channel_preferences",
                &[channels, channel_version],
            )
            .await?;

            let staff_review = change(&staff_draft, &admin).await?;
            assert!(!staff_review.as_object().unwrap().contains_key("review_mode"));
            assert_eq!(staff_review["can_apply_direct_correction"], true);
            rpc(
                &db,
                &admin,
                "assignment_change_action",
                &[
                    json!(staff_draft),
                    json!("apply_direct_correction"),
                    staff_review["version"].clone(),
                    json!("Confirmed independent staff correction"),
                    json!(random_uuid()),
                ],
            )
            .await?;
            assert_eq!(
                change(&staff_draft, &admin).await?["applied_as_correction"],
                true
            );
            assert_eq!(change_mail(&admin, &staff_draft).await?, "");
            let lecturer_mail =
                prepare_change_mail(lease_change_mail(&lecturer, &staff_draft).await?).await?;
            assert_eq!(
                lecturer_mail["assignment_change"],
                json!({ "id": staff_draft, "state": "rescheduled" })
            );
            assert_eq!(
                lecturer_mail["recipient"],
                "course-company-lecturer-1@example.invalid"
            );

            // Register the original invoice through its owning command. The company
            // may still request a review after this accounting boundary is reached.
            let document = random_uuid();
            let version = random_uuid();
            let upload = random_uuid();
            db.sql(&format!(
                "
                  insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)
                    values({},{},{},'personal','material','Fictional invoice.pdf','application/pdf',100,'clean',{});
                  insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,sha256,status)
                    values({},{},{},{},1,{},'Fictional invoice.pdf',
                      'application/pdf',100,{},'clean');
                  update public.documents set current_version_id={} where id={};
                ",
                q(&document),
                q(&admin),
                q(&admin),
                q(&upload),
                q(&version),
                q(&document),
                q(&admin),
                q(&upload),
                q(&format!("{admin}/{version}")),
                q(&"c".repeat(64)),
                q(&version),
                q(&document),
            ))
            .await?;
            let now = now_ms();
            let issued_on = format_utc_millis(now)?[..10].to_owned();
            let due_on = format_utc_millis(now + 14 * day)?[..10].to_owned();
            rpc(
                &db,
                &admin,
                "register_customer_invoice",
                &[
                    json!({
                        "claim_ids": [claim],
                        "number": "Fictional invoice-1",
                        "issued_on": issued_on,
                        "due_on": due_on,
                        "currency": "EUR",
                        "total_amount": "300.00",
                        "document_version_id": version,
                        "difference_reason": "",
                    }),
                    json!(random_uuid()),
                ],
            )
            .await?;

            assert_eq!(candidate().await?["company_change_editable"], true);
            let price = submit(
                json!({
                    "reason": "Fictional customer budget revision",
                    "changes": { "gross_amount": 330, "gross_total_amount": 330 },
                }),
                &random_uuid(),
                &client,
            )
            .await?
            .as_str()
            .unwrap()
            .to_owned();
            let price_review = change(&price, &admin).await?;
            assert_eq!(price_review["can_review"], true);
            assert_eq!(price_review["can_approve"], false);
            assert_json_eq(
                &price_review["customer_price"]["proposed"]["total_amount"],
                &json!(330),
            );
            let err = decide(&price, "approve", 1, "", &random_uuid(), &admin)
                .await
                .expect_err("expected PT409");
            assert!(err.matches("PT409"), "{err}");
            let err = decide(&price, "reject", 1, "", &random_uuid(), &admin)
                .await
                .expect_err("expected 22023");
            assert!(err.matches("22023"), "{err}");
            decide(
                &price,
                "reject",
                1,
                "The accepted customer agreement still applies.",
                &random_uuid(),
                &admin,
            )
            .await?;
            assert_eq!(change(&price, &client).await?["status"], "rejected");
            assert_eq!(
                db.sql(&format!(
                    "select gross_total_amount from private.claim_revenue_ledger where claim_id={}",
                    q(&claim)
                ))
                .await?,
                "300.00"
            );
            assert_eq!(
                db.sql(&format!(
                    "select invoice.total_amount from private.accounting_customer_items item
                     join private.accounting_customer_invoices invoice on invoice.id=item.invoice_id where item.claim_id={}",
                    q(&claim)
                ))
                .await?,
                "300.00"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.audit_events where resource_id={} and action like 'assignment.change.company_%'",
                    q(&price)
                ))
                .await?,
                "2"
            );

            // Closed history above the page limit must never displace a visible open request.
            db.sql(&format!(
                "
                  insert into private.assignment_change_requests (
                    claim_id,requester_id,lecturer_id,reason,status,original,proposed,source_hash,created_at)
                  select claim_id,requester_id,lecturer_id,reason,'rejected',original,proposed,source_hash,
                    now() + (entry / 3) * interval '1 second'
                  from private.assignment_change_requests, generate_series(1,251) entry
                  where id={};
                ",
                q(&price)
            ))
            .await?;

            let open_desk =
                rpc(&db, &admin, "assignment_changes_for_view", &[json!(false)]).await?;
            let open_items = open_desk.as_array().unwrap();
            assert!(
                open_items
                    .iter()
                    .any(|item| item["id"].as_str() == Some(stale.as_str()))
            );
            assert!(
                open_items
                    .iter()
                    .all(|item| item["status"].as_str() == Some("submitted"))
            );
            let desk_history =
                rpc(&db, &admin, "assignment_changes_for_view", &[json!(true)]).await?;
            let desk_history_items = desk_history.as_array().unwrap();
            assert_eq!(desk_history_items.len(), 250);
            assert!(
                desk_history_items
                    .iter()
                    .all(|item| item["status"].as_str() == Some("rejected"))
            );

            // The compact desk walks past the compatibility cap with equal timestamps
            // and preserves the current customer and staff scopes independently.
            let page_name = "assignment_change_cases_page";
            let new_open = rpc(&db, &admin, page_name, &[json!(false)]).await?;
            let new_open_items = new_open["items"].as_array().unwrap();
            assert!(
                new_open_items
                    .iter()
                    .any(|item| item["id"].as_str() == Some(stale.as_str()))
            );
            assert!(
                new_open_items
                    .iter()
                    .all(|item| item["status"].as_str() == Some("submitted"))
            );

            let mut page = rpc(&db, &admin, page_name, &[json!(true)]).await?;
            let mut seen = BTreeSet::new();
            assert_eq!(page["items"].as_array().unwrap().len(), 40);
            loop {
                for item in page["items"].as_array().unwrap() {
                    let item_id = item["id"].as_str().unwrap().to_owned();
                    assert!(!seen.contains(&item_id));
                    seen.insert(item_id);
                    assert!(!item.as_object().unwrap().contains_key("events"));
                    assert!(!item["original"].as_object().unwrap().contains_key("terms"));
                }
                if page["next_cursor"].is_null() {
                    break;
                }
                assert!(seen.len() <= 300);
                page = rpc(
                    &db,
                    &admin,
                    page_name,
                    &[
                        json!(true),
                        page["next_cursor"]["at"].clone(),
                        page["next_cursor"]["id"].clone(),
                    ],
                )
                .await?;
            }
            assert!(seen.len() > desk_history_items.len());

            let company_history = rpc(
                &db,
                &client,
                page_name,
                &[
                    Value::Null,
                    Value::Null,
                    Value::Null,
                    json!(job),
                    Value::Null,
                    json!(true),
                ],
            )
            .await?;
            let company_items = company_history["items"].as_array().unwrap();
            assert!(
                company_items
                    .iter()
                    .any(|item| item["id"].as_str() == Some(price.as_str()))
            );
            assert!(company_items.iter().all(|item| {
                item["review_mode"].as_str() == Some("management")
                    && item["original"]["job_id"].as_str() == Some(job.as_str())
                    && item["lecturer_name"].is_null()
            }));
            assert_eq!(
                rpc(
                    &db,
                    &outsider,
                    page_name,
                    &[
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        json!(job),
                        Value::Null,
                        json!(true),
                    ],
                )
                .await?["items"],
                json!([])
            );
            assert_eq!(
                rpc(
                    &db,
                    &admin,
                    page_name,
                    &[
                        Value::Null,
                        Value::Null,
                        Value::Null,
                        json!(job),
                        json!(random_uuid()),
                    ],
                )
                .await?["items"],
                json!([])
            );
            let err = rpc(
                &db,
                &admin,
                page_name,
                &[json!(true), json!(format_utc_millis(now_ms())?)],
            )
            .await
            .expect_err("expected 22023");
            assert!(err.matches("22023"), "{err}");

            let err = db
                .actor(
                    &admin,
                    &format!("set local request.method = 'GET'; select public.{page_name}(false)"),
                )
                .await
                .expect_err("expected PT405");
            assert!(err.matches("PT405"), "{err}");

            db.sql(&format!(
                "update public.client_organisation_memberships set removed_at=now() where user_id={} and organisation_id={}",
                q(&client),
                q(&organisation),
            ))
            .await?;
            let err = change(&id, &client).await.expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            let err = submit(update, &request_id, &client)
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            println!(
                "PASS scoped company intake, immutable price, add/remove dates, retries, audit, and decisions without lecturer consent"
            );
            Ok(())
        },
    )
    .await
    .expect("db_company_assignment_change failed");
}
