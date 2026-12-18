//! Ported from `scripts/lecturer-expenses-db-tests.mjs`.
//! Exercise the migrated expense workflow and role boundaries in an owned test database.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{q, with_default_test_database};
use crate::qa::util::random_uuid;

fn matches_code(err: &QaError, code: &str) -> bool {
    let needle = format!("{code}:");
    err.sqlstate.as_deref() == Some(code)
        || err.to_string().lines().any(|line| {
            line.trim_start()
                .strip_prefix("ERROR:")
                .is_some_and(|rest| rest.trim_start().starts_with(&needle))
        })
}

fn parse_json_or_null(raw: &str) -> Result<Value, QaError> {
    if raw.trim().is_empty() {
        Ok(Value::Null)
    } else {
        Ok(serde_json::from_str(raw)?)
    }
}

#[tokio::test]
async fn db_lecturer_expenses() {
    if !qa::require_portal_test_mode("db_lecturer_expenses") {
        return;
    }

    let container = std::env::var("PORTAL_DB_CONTAINER").unwrap_or_default();
    let container_ok = container
        .strip_prefix("supabase_db_luminovia-portal-test-")
        .is_some_and(|hex| {
            !hex.is_empty() && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        });
    assert!(
        container_ok,
        "expected PORTAL_DB_CONTAINER matching ^supabase_db_luminovia-portal-test-[a-f0-9]+$, got {container:?}"
    );

    with_default_test_database("lecturer_expenses", |db| async move {
        let lecturer = random_uuid();
        let finance = random_uuid();
        let other = random_uuid();
        let customer = random_uuid();
        let job_id = random_uuid();
        let claim_id = random_uuid();
        let session_id = random_uuid();
        let job = q(&job_id);
        let claim = q(&claim_id);
        let session = q(&session_id);

        let roles = [
            (&lecturer, "lecturer"),
            (&finance, "management"),
            (&other, "lecturer"),
            (&customer, "client"),
        ];
        let user_values = roles
            .iter()
            .map(|(who, _)| format!("({},{},now())", q(who), q(&format!("{who}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        let role_values = roles
            .iter()
            .map(|(who, role)| format!("({},{})", q(who), q(role)))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at) values {user_values};\
             insert into public.user_roles(user_id,role) values {role_values} on conflict do nothing;\
             insert into public.jobs(id,title,customer_name,delivery_type,amount,currency,rate_unit,total_amount,terms) values ({job},'Fictional model course','Fictional customer','online',350.00,'EUR','fixed_total',350.00,'Fictional scope');\
             insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,currency,rate_unit,total_amount,terms,terms_version) values ({claim},{job},{lecturer},{idk},350.00,'EUR','fixed_total',350.00,'Fictional scope',1);\
             insert into public.assignment_sessions(id,claim_id,lecturer_id,starts_at,ends_at) values ({session},{claim},{lecturer},current_date - interval '2 days', current_date - interval '2 days' + interval '1 hour');",
            lecturer = q(&lecturer),
            idk = q(&random_uuid()),
        ))
        .await?;

        let date = db.sql("select current_date::text").await?;
        db.sql(&format!(
            "update public.profiles set time_zone='Pacific/Kiritimati' where id={}",
            q(&finance)
        ))
        .await?;

        let report = |who: &str, staff: bool| {
            let db = db.clone();
            let who = who.to_owned();
            async move {
                let raw = db
                    .actor(
                        &who,
                        &format!("select public.lecturer_expense_report({staff}, current_date-7,current_date)"),
                    )
                    .await?;
                parse_json_or_null(&raw)
            }
        };

        let reserve = |who: &str, hash: &str, key: Option<&str>| {
            let db = db.clone();
            let who = who.to_owned();
            let hash = hash.to_owned();
            let key = key.map(str::to_owned).unwrap_or_else(random_uuid);
            async move {
                let raw = db
                    .actor(
                        &who,
                        &format!(
                            "select public.reserve_expense_receipt('Fictional receipt.pdf','application/pdf',200,{},{})",
                            q(&key),
                            q(&hash)
                        ),
                    )
                    .await?;
                parse_json_or_null(&raw)
            }
        };

        let download = |who: &str, expense: &str, version: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let expense = expense.to_owned();
            let version = version.to_owned();
            async move {
                let raw = db
                    .actor(
                        &who,
                        &format!(
                            "select public.expense_receipt_download({},{})",
                            q(&expense),
                            q(&version)
                        ),
                    )
                    .await?;
                parse_json_or_null(&raw)
            }
        };

        let action = |who: &str,
                      action_name: &str,
                      expense: Option<&str>,
                      revision: i64,
                      payload: &Value,
                      key: Option<&str>| {
            let db = db.clone();
            let who = who.to_owned();
            let expense_sql = match expense {
                Some(e) => q(e),
                None => "null".to_owned(),
            };
            let key_val = key.map(str::to_owned).unwrap_or_else(random_uuid);
            let args_sql = [
                q(action_name),
                expense_sql,
                revision.to_string(),
                q(&payload.to_string()),
                q(&key_val),
            ]
            .join(",");
            async move {
                let raw = db
                    .actor(&who, &format!("select public.lecturer_expense_action({args_sql})"))
                    .await?;
                parse_json_or_null(&raw)
            }
        };

        let action_across_utc_boundary = |who: &str,
                                          action_name: &str,
                                          expense: Option<&str>,
                                          revision: i64,
                                          payload: &Value,
                                          key: Option<&str>| {
            let db = db.clone();
            let who = who.to_owned();
            let expense_sql = match expense {
                Some(e) => q(e),
                None => "null".to_owned(),
            };
            let key_val = key.map(str::to_owned).unwrap_or_else(random_uuid);
            let args_sql = [
                q(action_name),
                expense_sql,
                revision.to_string(),
                q(&payload.to_string()),
                q(&key_val),
            ]
            .join(",");
            async move {
                let raw = db
                    .actor(
                        &who,
                        &format!("set local time zone 'Etc/GMT+12'; select public.lecturer_expense_action({args_sql})"),
                    )
                    .await?;
                parse_json_or_null(&raw)
            }
        };

        let service = |statement: String| {
            let db = db.clone();
            async move {
                db.sql(&format!("begin; set local role service_role; {statement}; commit;"))
                    .await
            }
        };

        let promote = |reservation: &Value, digest: &str| {
            let doc_id = reservation["document_id"]
                .as_str()
                .expect("document_id string")
                .to_owned();
            let ver_id = reservation["version_id"]
                .as_str()
                .expect("version_id string")
                .to_owned();
            let digest = digest.to_owned();
            async move {
                let document = q(&doc_id);
                let version = q(&ver_id);
                let lease_raw = service(format!(
                    "select public.deletion_upload_begin({document},{version})"
                ))
                .await?;
                let lease = q(&lease_raw);
                service(format!(
                    "update public.document_versions set status='scanning' where id={version}; update public.documents set status='scanning' where id={document}"
                ))
                .await?;
                let err = service(format!(
                    "select public.complete_document_upload({document},{version},{lease},{},'Luminovia file format validation v1')",
                    q(&"f".repeat(64))
                ))
                .await
                .expect_err("expected 22023");
                assert!(matches_code(&err, "22023"), "{err}");
                service(format!(
                    "select public.complete_document_upload({document},{version},{lease},{},'Luminovia file format validation v1')",
                    q(&digest)
                ))
                .await?;
                service(format!("select public.deletion_upload_end({lease})")).await?;
                Ok::<(), QaError>(())
            }
        };

        let digest = "a".repeat(64);
        let upload_key = random_uuid();
        let reservation = reserve(&lecturer, &digest, Some(&upload_key)).await?;
        assert_eq!(
            reserve(&lecturer, &digest, Some(&upload_key)).await?,
            reservation
        );
        let err = reserve(&lecturer, &"b".repeat(64), Some(&upload_key))
            .await
            .expect_err("expected PT409");
        assert!(matches_code(&err, "PT409"), "{err}");
        let err = reserve(&customer, &digest, None)
            .await
            .expect_err("expected 42501");
        assert!(matches_code(&err, "42501"), "{err}");
        let err = db
            .actor(
                &lecturer,
                &format!(
                    "select public.reserve_document('receipt.pdf','application/pdf',200,'personal','expense_receipt',null,null,{})",
                    q(&random_uuid())
                ),
            )
            .await
            .expect_err("expected 42501");
        assert!(matches_code(&err, "42501"), "{err}");
        let res_doc_id = reservation["document_id"]
            .as_str()
            .expect("document_id string");
        let res_ver_id = reservation["version_id"]
            .as_str()
            .expect("version_id string");
        assert_eq!(
            db.actor(
                &lecturer,
                &format!("select count(*) from public.documents where id={}", q(res_doc_id))
            )
            .await?,
            "0"
        );

        let submission_key = random_uuid();
        let submission_payload = json!({
            "claim_id": claim_id,
            "session_id": session_id,
            "receipt_version_id": res_ver_id,
            "category": "travel",
            "spent_on": date,
            "description": "Fictional public transport",
            "currency": "EUR",
            "amount": "130.50",
        });
        let err = action(
            &lecturer,
            "submit",
            None,
            0,
            &submission_payload,
            Some(&submission_key),
        )
        .await
        .expect_err("expected 42501");
        assert!(matches_code(&err, "42501"), "{err}");

        promote(&reservation, &digest).await?;
        let err = action(
            &other,
            "submit",
            None,
            0,
            &submission_payload,
            Some(&submission_key),
        )
        .await
        .expect_err("expected 42501");
        assert!(matches_code(&err, "42501"), "{err}");
        let mut wrong_session_payload = submission_payload.clone();
        wrong_session_payload["session_id"] = json!(random_uuid());
        let err = action(&lecturer, "submit", None, 0, &wrong_session_payload, None)
            .await
            .expect_err("expected 42501");
        assert!(matches_code(&err, "42501"), "{err}");

        let (first_res, replay_res) = tokio::join!(
            action(
                &lecturer,
                "submit",
                None,
                0,
                &submission_payload,
                Some(&submission_key),
            ),
            action(
                &lecturer,
                "submit",
                None,
                0,
                &submission_payload,
                Some(&submission_key),
            ),
        );
        let first = first_res?;
        let replay = replay_res?;
        assert_eq!(first, replay);
        assert_eq!(first["state"], "submitted");
        assert_eq!(first["revision"], 1);
        let first_id = first["id"].as_str().expect("first id string");

        let downloaded = download(&finance, first_id, res_ver_id).await?;
        let sha = downloaded["sha256"].as_str().expect("sha256 string");
        assert!(
            sha.len() == 64 && sha.bytes().all(|b| b == b'a'),
            "expected 64 'a's, got {sha}"
        );
        assert_eq!(download(&other, first_id, res_ver_id).await?, Value::Null);

        let err = report(&customer, true).await.expect_err("expected 42501");
        assert!(matches_code(&err, "42501"), "{err}");
        assert_eq!(
            report(&other, false).await?,
            json!({ "items": [], "totals": [] })
        );

        let duplicate_receipt = reserve(&lecturer, &digest, None).await?;
        promote(&duplicate_receipt, &digest).await?;
        let mut dup_payload = submission_payload.clone();
        dup_payload["receipt_version_id"] = duplicate_receipt["version_id"].clone();
        let err = action(&lecturer, "submit", None, 0, &dup_payload, None)
            .await
            .expect_err("expected 23505");
        assert!(matches_code(&err, "23505"), "{err}");

        action(
            &finance,
            "correction",
            Some(first_id),
            1,
            &json!({ "note": "Fictional correction" }),
            None,
        )
        .await?;
        let err = action(
            &finance,
            "approve",
            Some(first_id),
            1,
            &json!({ "amount": "42.12" }),
            None,
        )
        .await
        .expect_err("expected PT409");
        assert!(matches_code(&err, "PT409"), "{err}");

        let mut resubmit_payload = submission_payload.clone();
        resubmit_payload["amount"] = json!("120.50");
        action(
            &lecturer,
            "resubmit",
            Some(first_id),
            2,
            &resubmit_payload,
            None,
        )
        .await?;
        let err = action(
            &finance,
            "approve",
            Some(first_id),
            3,
            &json!({ "amount": "42.12" }),
            None,
        )
        .await
        .expect_err("expected 22023");
        assert!(matches_code(&err, "22023"), "{err}");

        let approval = action(
            &finance,
            "approve",
            Some(first_id),
            3,
            &json!({ "amount": "42.12", "note": "Fictional partial amount" }),
            None,
        )
        .await?;
        assert_eq!(approval["state"], "approved");
        assert_eq!(
            report(&finance, true).await?["totals"],
            json!([
                {
                    "currency": "EUR",
                    "submitted": "120.50",
                    "approved": "42.12",
                    "paid": "0",
                    "outstanding": "42.12",
                }
            ])
        );

        let paid_on_raw = db
            .sql("select (statement_timestamp() at time zone 'Pacific/Kiritimati')::date::text")
            .await?;
        let reimbursable_key = random_uuid();
        let reimbursable_payload = json!({
            "paid_on": paid_on_raw,
            "reference": "Fictional bank record",
        });
        let paid = action_across_utc_boundary(
            &finance,
            "reimburse",
            Some(first_id),
            4,
            &reimbursable_payload,
            Some(&reimbursable_key),
        )
        .await?;
        assert_eq!(paid["state"], "reimbursed");
        assert_eq!(
            action_across_utc_boundary(
                &finance,
                "reimburse",
                Some(first_id),
                4,
                &reimbursable_payload,
                Some(&reimbursable_key),
            )
            .await?,
            paid
        );
        let err = action(
            &finance,
            "reimburse",
            Some(first_id),
            5,
            &reimbursable_payload,
            None,
        )
        .await
        .expect_err("expected 22023");
        assert!(matches_code(&err, "22023"), "{err}");
        assert_eq!(
            report(&lecturer, false).await?["totals"],
            json!([
                {
                    "currency": "EUR",
                    "submitted": "120.50",
                    "approved": "42.12",
                    "paid": "42.12",
                    "outstanding": "0",
                }
            ])
        );

        let paid_on = format!("{}::date", q(&paid_on_raw));
        let journal = |name: &str| {
            let db = db.clone();
            let finance = finance.clone();
            let stmt = format!("select public.{name}({paid_on} - 1,{paid_on})");
            async move {
                let raw = db.actor(&finance, &stmt).await?;
                parse_json_or_null(&raw)
            }
        };
        assert_eq!(
            journal("accounting_settlement_journal").await?["items"],
            json!([])
        );
        let posted = journal("accounting_settlement_with_expenses").await?;
        assert_eq!(posted["items"][0]["kind"], "expense_reimbursement");
        assert_eq!(posted["items"][0]["amount"], "42.12");
        assert_eq!(posted["items"][0]["subject_id"], claim_id);
        assert_eq!(posted["totals"][0]["net"], "42.12");
        assert_eq!(
            db.sql(&format!(
                "select total_amount::text from public.job_claims where id={claim}"
            ))
            .await?,
            "350.00"
        );

        let delivery = q(&random_uuid());
        let timesheet_id = q(&random_uuid());
        db.sql(&format!(
            "insert into private.delivery_records(session_id,status,version) values ({session},'confirmed',1);\
             insert into private.delivery_submissions(id,session_id,revision,lecturer_id,outcome,actual_start,actual_end,time_zone,notes,correction_reason,scheduled_start,scheduled_end) \
             select {delivery},id,1,lecturer_id,'completed',starts_at,ends_at,'Europe/Berlin','','',starts_at,ends_at from public.assignment_sessions where id={session};\
             update private.delivery_records set latest_submission_id={delivery} where session_id={session};\
             insert into private.teaching_timesheets(id,session_id,lecturer_id,starts_at,ends_at,break_minutes,state) \
             select {timesheet_id},id,lecturer_id,starts_at,ends_at,10,'approved' from public.assignment_sessions where id={session};"
        ))
        .await?;

        let reconciled = parse_json_or_null(
            &db.actor(
                &finance,
                &format!("select public.assignment_finance_reconciliation({claim})"),
            )
            .await?,
        )?;
        assert_eq!(reconciled["agreed_lecturer"], "350.00");
        assert_eq!(reconciled["delivered_minutes"], 60);
        assert_eq!(reconciled["approved_timesheet_minutes"], 50);
        assert_eq!(reconciled["customer_invoice_number"], Value::Null);
        assert_eq!(reconciled["agreed_customer"], Value::Null);
        assert_eq!(reconciled["lecturer_outstanding"], Value::Null);
        assert_eq!(
            reconciled["expenses"],
            json!([
                {
                    "currency": "EUR",
                    "approved": "42.12",
                    "paid": "42.12",
                    "outstanding": "0.00",
                }
            ])
        );
        let err = db
            .actor(
                &lecturer,
                &format!("select public.assignment_finance_reconciliation({claim})"),
            )
            .await
            .expect_err("expected 42501");
        assert!(matches_code(&err, "42501"), "{err}");

        let exported = parse_json_or_null(
            &db.actor(
                &finance,
                &format!("select public.assignment_finance_export({paid_on} - 7,{paid_on})"),
            )
            .await?,
        )?;
        let exported_entry = exported["assignments"]
            .as_array()
            .expect("assignments array")
            .iter()
            .find(|entry| entry["claim_id"] == claim_id)
            .expect("matching claim_id in assignment_finance_export");
        assert_eq!(exported_entry["finance"], reconciled);

        let confirmation = parse_json_or_null(
            &db.actor(
                &lecturer,
                &format!("select public.assignment_confirmation({claim})"),
            )
            .await?,
        )?;
        assert_eq!(confirmation["data"]["assignment_version"], 1);
        assert_eq!(confirmation["data"]["delivery_type"], "online");
        assert_eq!(confirmation["data"]["physical_location"], Value::Null);
        let planned_minutes = &confirmation["data"]["planned_minutes"];
        assert_eq!(
            planned_minutes
                .as_f64()
                .or_else(|| planned_minutes.as_str().and_then(|s| s.parse::<f64>().ok())),
            Some(60.0)
        );
        assert_eq!(confirmation["data"]["total_amount"].as_f64(), Some(350.0));
        assert_eq!(
            confirmation["data"]["additional_compensation"]
                .as_array()
                .expect("additional_compensation array")
                .len(),
            0
        );
        assert!(confirmation["data"].get("agreed_customer").is_none());
        let err = db
            .actor(
                &customer,
                &format!("select public.assignment_confirmation({claim})"),
            )
            .await
            .expect_err("expected 42501");
        assert!(matches_code(&err, "42501"), "{err}");

        db.sql(&format!(
            "delete from public.user_roles where user_id={}",
            q(&finance)
        ))
        .await?;
        assert_eq!(download(&finance, first_id, res_ver_id).await?, Value::Null);
        println!(
            "PASS scan binding, isolation, correction, partial approval, reimbursement and settlement reconciliation"
        );
        Ok(())
    })
    .await
    .expect("db_lecturer_expenses failed");
}
