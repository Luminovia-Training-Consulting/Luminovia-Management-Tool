//! Isolated PostgreSQL invoice checks for eligibility, evidence, dates and review routing.
//!
//! Ported from `scripts/invoice-session-db-tests.mjs`.

use std::time::Duration;

use jiff::Timestamp;
use serde_json::{Value, json};
use tokio::time::Instant;

use crate::qa;
use crate::qa::QaError;
use crate::qa::contracts::assert_lms_response;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

fn assert_err_matches(err: &QaError, pattern: &str) {
    assert!(
        err.matches(pattern),
        "expected error matching {pattern:?}, got: {err}"
    );
}

fn assert_err_pt409_msg(err: &QaError, detail: &str) {
    let matched = err
        .message
        .find("PT409")
        .is_some_and(|idx| err.message[idx..].contains(detail));
    assert!(
        matched,
        "expected PT409 error containing {detail:?}, got: {err}"
    );
}

fn iso_ms(ms: i64) -> Result<String, QaError> {
    let ts = Timestamp::from_millisecond(ms)
        .map_err(|e| QaError::new(format!("invalid epoch millis {ms}: {e}")))?;
    Ok(ts.to_string())
}

fn format_rpc_arg(value: &Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::Array(arr) => {
            let joined = arr
                .iter()
                .map(|item| match item {
                    Value::String(s) => s.clone(),
                    other => other.to_string(),
                })
                .collect::<Vec<_>>()
                .join(",");
            q(&format!("{{{joined}}}"))
        }
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => q(s),
        Value::Object(_) => q(&value.to_string()),
    }
}

async fn rpc(db: &TestDatabase, who: &str, name: &str, args: &[Value]) -> Result<Value, QaError> {
    let inputs = args
        .iter()
        .map(format_rpc_arg)
        .collect::<Vec<_>>()
        .join(",");
    let call = format!("public.{name}({inputs})");
    let query = if matches!(
        name,
        "invoice_review_cases" | "my_invoice_review_candidates"
    ) {
        format!("select coalesce(jsonb_agg(result), '[]'::jsonb) from {call} result")
    } else {
        format!("select to_jsonb({call})")
    };
    let raw = db.actor(who, &query).await?;
    if raw.is_empty() {
        Ok(Value::Null)
    } else {
        Ok(serde_json::from_str(&raw)?)
    }
}

async fn make_invoice_pdf(db: &TestDatabase, lecturer: &str) -> Result<(String, String), QaError> {
    let document = random_uuid();
    let version = random_uuid();
    let client = random_uuid();
    let sha = "a".repeat(64);
    db.sql(&format!(
        "insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id) values('{document}','{lecturer}','{lecturer}','personal','invoice','Fictional invoice.pdf','application/pdf',100,'clean','{client}');\n            insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,sha256,status) values('{version}','{document}','{lecturer}','{client}',1,'{lecturer}/{document}/{version}','Fictional invoice.pdf','application/pdf',100,'{sha}','clean');\n            update public.documents set current_version_id='{version}' where id='{document}'",
    ))
    .await?;
    Ok((document, version))
}

#[tokio::test]
async fn db_invoice_session() {
    if !qa::require_portal_test_mode("db_invoice_session") {
        return;
    }

    with_default_test_database("invoice_session_test", |db| async move {
        let lecturer = random_uuid();
        let other_lecturer = random_uuid();
        let manager = random_uuid();

        db.sql(&format!(
            "insert into auth.users(id,email) values('{lecturer}','invoice-owner@example.invalid'),('{other_lecturer}','other-invoice-owner@example.invalid'),('{manager}','invoice-manager@example.invalid');insert into public.user_roles(user_id,role) values('{lecturer}','lecturer'),('{other_lecturer}','lecturer'),('{manager}','management');",
        ))
        .await?;

        let future_claim = random_uuid();
        let completed_claim = random_uuid();
        let partial_claim = random_uuid();
        let cancelled_claim = random_uuid();
        let aud_claim = random_uuid();
        let other_claim = random_uuid();

        let future_job = random_uuid();
        let completed_job = random_uuid();
        let partial_job = random_uuid();
        let cancelled_job = random_uuid();
        let aud_job = random_uuid();
        let other_job = random_uuid();

        let future_session = random_uuid();
        let completed_session = random_uuid();
        let partial_session_a = random_uuid();
        let partial_session_b = random_uuid();
        let cancelled_session = random_uuid();
        let aud_session = random_uuid();
        let other_session = random_uuid();

        let now_ms = Timestamp::now().as_millisecond();
        let future_start = iso_ms(now_ms + 86_400_000)?;
        let future_end = iso_ms(now_ms + 90_000_000)?;
        let past_start = iso_ms(now_ms - 4 * 86_400_000)?;
        let past_end = iso_ms(now_ms - 4 * 86_400_000 + 3_600_000)?;
        let partial_start_a = iso_ms(now_ms - 3 * 86_400_000)?;
        let partial_end_a = iso_ms(now_ms - 3 * 86_400_000 + 3_600_000)?;
        let partial_start_b = iso_ms(now_ms - 2 * 86_400_000)?;
        let partial_end_b = iso_ms(now_ms - 2 * 86_400_000 + 3_600_000)?;
        let aud_start = iso_ms(now_ms - 5 * 86_400_000)?;
        let aud_end = iso_ms(now_ms - 5 * 86_400_000 + 3_600_000)?;

        db.sql(&format!(
            "insert into public.jobs(id, title, customer_name, delivery_type, status, amount, total_amount, currency, rate_unit, terms, created_by)\n         values ('{future_job}', 'Future invoice fixture', 'Fictional academy', 'online', 'filled', 200, 200, 'EUR', 'fixed_total', 'Accepted terms', '{manager}'),\n                ('{completed_job}', 'Completed invoice fixture', 'Fictional academy', 'online', 'filled', 200, 200, 'EUR', 'fixed_total', 'Accepted terms', '{manager}'),\n                ('{partial_job}', 'Partial invoice fixture', 'Fictional academy', 'online', 'filled', 400, 400, 'EUR', 'fixed_total', 'Accepted terms', '{manager}'),\n                ('{cancelled_job}', 'Cancelled invoice fixture', 'Fictional academy', 'online', 'draft', 200, 200, 'EUR', 'fixed_total', 'Accepted terms', '{manager}'),\n                ('{aud_job}', 'AUD invoice fixture', 'Fictional academy', 'online', 'filled', 200, 200, 'AUD', 'fixed_total', 'Accepted terms', '{manager}'),\n                ('{other_job}', 'Other invoice fixture', 'Fictional academy', 'online', 'filled', 200, 200, 'EUR', 'fixed_total', 'Accepted terms', '{manager}');\n        insert into public.job_sessions(id, job_id, starts_at, ends_at)\n        values ('{future_session}', '{future_job}', '{future_start}', '{future_end}'),\n               ('{completed_session}', '{completed_job}', '{past_start}', '{past_end}'),\n               ('{partial_session_a}', '{partial_job}', '{partial_start_a}', '{partial_end_a}'),\n               ('{partial_session_b}', '{partial_job}', '{partial_start_b}', '{partial_end_b}'),\n               ('{cancelled_session}', '{cancelled_job}', '{past_start}', '{past_end}'),\n               ('{aud_session}', '{aud_job}', '{aud_start}', '{aud_end}'),\n               ('{other_session}', '{other_job}', '{past_start}', '{past_end}');\n        insert into public.job_claims(id, job_id, lecturer_id, idempotency_key, status, amount, currency, rate_unit, total_amount, terms, terms_version)\n        values ('{future_claim}', '{future_job}', '{lecturer}', '{}', 'confirmed', 200, 'EUR', 'fixed_total', 200, 'Accepted terms', 1),\n               ('{completed_claim}', '{completed_job}', '{lecturer}', '{}', 'confirmed', 200, 'EUR', 'fixed_total', 200, 'Accepted terms', 1),\n               ('{partial_claim}', '{partial_job}', '{lecturer}', '{}', 'confirmed', 400, 'EUR', 'fixed_total', 400, 'Accepted terms', 1),\n               ('{cancelled_claim}', '{cancelled_job}', '{lecturer}', '{}', 'cancelled', 200, 'EUR', 'fixed_total', 200, 'Accepted terms', 1),\n               ('{aud_claim}', '{aud_job}', '{lecturer}', '{}', 'confirmed', 200, 'AUD', 'fixed_total', 200, 'Accepted terms', 1),\n               ('{other_claim}', '{other_job}', '{other_lecturer}', '{}', 'confirmed', 200, 'EUR', 'fixed_total', 200, 'Accepted terms', 1);\n        insert into public.assignment_sessions(id, claim_id, lecturer_id, starts_at, ends_at, released_at)\n        values ('{future_session}', '{future_claim}', '{lecturer}', '{future_start}', '{future_end}', null),\n               ('{completed_session}', '{completed_claim}', '{lecturer}', '{past_start}', '{past_end}', null),\n               ('{partial_session_a}', '{partial_claim}', '{lecturer}', '{partial_start_a}', '{partial_end_a}', null),\n               ('{partial_session_b}', '{partial_claim}', '{lecturer}', '{partial_start_b}', '{partial_end_b}', now()),\n               ('{aud_session}', '{aud_claim}', '{lecturer}', '{aud_start}', '{aud_end}', null),\n               ('{other_session}', '{other_claim}', '{other_lecturer}', '{past_start}', '{past_end}', null);",
            random_uuid(),
            random_uuid(),
            random_uuid(),
            random_uuid(),
            random_uuid(),
            random_uuid(),
        ))
        .await?;

        let (document, version) = make_invoice_pdf(&db, &lecturer).await?;
        let issue_time = Timestamp::now().as_millisecond();
        let issued = iso_ms(issue_time)?[..10].to_owned();
        let default_due = iso_ms(issue_time + 30 * 86_400_000)?[..10].to_owned();

        let mut checks: usize = 0;

        // 1. Invoice submission waits for an evidence archive and leaves no invoice when archive commits first
        {
            let draft = make_invoice_pdf(&db, &lecturer).await?;
            let archive_tag = random_uuid();
            let submit_tag = random_uuid();
            let request = random_uuid();

            let archive_sql = format!(
                "set local application_name={};\n              select public.rename_document({},'Fictional invoice.pdf',true);\n              reset role;\n              do $barrier$ declare deadline timestamptz := clock_timestamp()+interval '10 seconds'; begin loop\n                perform pg_stat_clear_snapshot();\n                exit when exists(select 1 from pg_stat_activity waiter where waiter.datname=current_database()\n                  and waiter.application_name={} and pg_backend_pid()=any(pg_blocking_pids(waiter.pid)));\n                if clock_timestamp()>deadline then raise exception 'Invoice submission must wait for the evidence archive'; end if;\n                perform pg_sleep(0.03);\n              end loop; end;$barrier$",
                q(&archive_tag),
                q(&draft.0),
                q(&submit_tag),
            );
            let archive_handle = tokio::spawn({
                let db = db.clone();
                let lecturer = lecturer.clone();
                async move { db.actor(&lecturer, &archive_sql).await }
            });

            let step_res: Result<(), QaError> = async {
                let readiness_deadline = Instant::now() + Duration::from_secs(5);
                loop {
                    let active = db
                        .sql(&format!(
                            "select exists(select 1 from pg_stat_activity where datname=current_database()\n              and application_name={} and wait_event='PgSleep')",
                            q(&archive_tag),
                        ))
                        .await?;
                    if active == "t" {
                        break;
                    }
                    assert!(
                        Instant::now() < readiness_deadline,
                        "Evidence archive did not reach its transaction barrier"
                    );
                    tokio::time::sleep(Duration::from_millis(25)).await;
                }
                let err = db
                    .actor(
                        &lecturer,
                        &format!(
                            "set local application_name={};set local statement_timeout='15s';\n              select public.submit_invoice('ARCHIVED-EVIDENCE',array[{}::uuid],{},{},null,{})",
                            q(&submit_tag),
                            q(&completed_claim),
                            q(&draft.1),
                            q(&issued),
                            q(&request),
                        ),
                    )
                    .await
                    .unwrap_err();
                assert_err_matches(&err, "42501: Own clean invoice PDF required");
                Ok(())
            }
            .await;

            let archive_res = archive_handle.await;
            step_res?;
            let _ = archive_res
                .map_err(|e| QaError::new(format!("archive task panicked: {e}")))??;

            assert_eq!(
                db.sql(&format!(
                    "select deleted_at is not null from public.documents where id={}",
                    q(&draft.0),
                ))
                .await?,
                "t"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.invoices where client_id={}",
                    q(&request),
                ))
                .await?,
                "0"
            );
            checks += 1;
            println!(
                "PASS Invoice submission waits for an evidence archive and leaves no invoice when archive commits first"
            );
        }

        // 2. Invoice eligibility uses the final scheduled assignment session, not attendance or quizzes
        {
            let err = rpc(
                &db,
                &lecturer,
                "submit_invoice",
                &[
                    json!("FUTURE-1"),
                    json!([future_claim]),
                    json!(version),
                    json!(issued),
                    Value::Null,
                    json!(random_uuid()),
                ],
            )
            .await
            .unwrap_err();
            assert_err_matches(&err, "invoice_not_ready");

            let err = rpc(
                &db,
                &lecturer,
                "submit_invoice",
                &[
                    json!("MIXED-1"),
                    json!([completed_claim, aud_claim]),
                    json!(version),
                    json!(issued),
                    Value::Null,
                    json!(random_uuid()),
                ],
            )
            .await
            .unwrap_err();
            assert_err_matches(&err, "22023: Invoice must use one original currency");

            let submission_req = random_uuid();
            let submission = [
                json!("COMPLETED-1"),
                json!([completed_claim]),
                json!(version),
                json!(issued),
                Value::Null,
                json!(submission_req),
            ];
            let invoice = rpc(&db, &lecturer, "submit_invoice", &submission).await?;
            assert_lms_response("submit_invoice", &invoice)?;

            let err = rpc(
                &db,
                &lecturer,
                "rename_document",
                &[json!(document), json!("Fictional invoice.pdf"), json!(true)],
            )
            .await
            .unwrap_err();
            assert_err_matches(
                &err,
                "23514: This file is retained by a contract or invoice record",
            );

            assert_eq!(
                rpc(
                    &db,
                    &lecturer,
                    "submit_invoice",
                    &[
                        submission[0].clone(),
                        submission[1].clone(),
                        submission[2].clone(),
                        submission[3].clone(),
                        json!(default_due),
                        submission[5].clone(),
                    ],
                )
                .await?,
                invoice
            );

            let err = rpc(
                &db,
                &lecturer,
                "submit_invoice",
                &[
                    json!("ALTERED-1"),
                    submission[1].clone(),
                    submission[2].clone(),
                    submission[3].clone(),
                    submission[4].clone(),
                    submission[5].clone(),
                ],
            )
            .await
            .unwrap_err();
            assert_err_matches(&err, "22023: Invoice idempotency conflict");

            let err = rpc(
                &db,
                &lecturer,
                "submit_invoice",
                &[
                    submission[0].clone(),
                    submission[1].clone(),
                    submission[2].clone(),
                    submission[3].clone(),
                    submission[4].clone(),
                    json!(random_uuid()),
                ],
            )
            .await
            .unwrap_err();
            assert_err_matches(&err, "23505: A claim already has an active invoice");

            let invoice_str = invoice.as_str().unwrap();
            let dates_row = db
                .sql(&format!(
                    "select issued_on::text||'|'||due_on::text from public.invoices where id='{invoice_str}'",
                ))
                .await?;
            assert_eq!(dates_row, format!("{issued}|{default_due}"));
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.invoice_items where claim_id='{completed_claim}'",
                ))
                .await?,
                "1"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.invoice_items where claim_id='{aud_claim}'",
                ))
                .await?,
                "0"
            );
            checks += 1;
            println!(
                "PASS Invoice eligibility uses the final scheduled assignment session, not attendance or quizzes"
            );
        }

        // 3. Lecturer invoices and payments reject infinite dates and retain exact finite receipts
        {
            let evidence = make_invoice_pdf(&db, &lecturer).await?;
            let submission_req = random_uuid();
            let submission = [
                json!("FINITE-AUD"),
                json!([aud_claim]),
                json!(evidence.1),
                json!(issued),
                Value::Null,
                json!(submission_req),
            ];
            for (invalid_issue, invalid_due) in [
                (json!(issued), json!("infinity")),
                (json!("-infinity"), Value::Null),
                (json!("infinity"), json!("infinity")),
            ] {
                let err = rpc(
                    &db,
                    &lecturer,
                    "submit_invoice",
                    &[
                        submission[0].clone(),
                        submission[1].clone(),
                        submission[2].clone(),
                        invalid_issue,
                        invalid_due,
                        submission[5].clone(),
                    ],
                )
                .await
                .unwrap_err();
                assert_err_matches(&err, "22023: Invalid invoice metadata");
            }
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.invoices where client_id={}",
                    q(&submission_req),
                ))
                .await?,
                "0"
            );
            let invoice = rpc(&db, &lecturer, "submit_invoice", &submission).await?;
            assert_eq!(
                rpc(&db, &lecturer, "submit_invoice", &submission).await?,
                invoice
            );
            rpc(
                &db,
                &manager,
                "review_invoice",
                &[invoice.clone(), json!("approved"), json!("Fictional review")],
            )
            .await?;

            let paid_at = db
                .sql("select (clock_timestamp()-interval '5 minutes')::text")
                .await?;
            for invalid_paid_at in ["-infinity", "infinity"] {
                let err = rpc(
                    &db,
                    &manager,
                    "record_invoice_payment",
                    &[
                        invoice.clone(),
                        json!(200),
                        json!(invalid_paid_at),
                        json!("Fictional transfer"),
                        json!(random_uuid()),
                    ],
                )
                .await
                .unwrap_err();
                assert_err_matches(&err, "22023: Invalid payment record");
            }

            let invoice_str = invoice.as_str().unwrap();
            assert_eq!(
                db.sql(&format!(
                    "select status from public.invoices where id={}",
                    q(invoice_str),
                ))
                .await?,
                "approved"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.payment_records where invoice_id={}",
                    q(invoice_str),
                ))
                .await?,
                "0"
            );

            let partial = [
                invoice.clone(),
                json!(75),
                json!(paid_at),
                json!("Bank transfer AUD-T103"),
                json!(random_uuid()),
            ];
            let partial_receipt = rpc(&db, &manager, "record_invoice_payment", &partial).await?;
            assert_eq!(
                rpc(&db, &manager, "record_invoice_payment", &partial).await?,
                partial_receipt
            );
            let err = rpc(
                &db,
                &manager,
                "record_invoice_payment",
                &[
                    partial[0].clone(),
                    partial[1].clone(),
                    partial[2].clone(),
                    json!(" bank transfer AUD-t103 "),
                    json!(random_uuid()),
                ],
            )
            .await
            .unwrap_err();
            assert_err_pt409_msg(&err, "payment_already_recorded");

            let balance = [
                invoice.clone(),
                json!(125),
                json!(paid_at),
                json!("Separate AUD transfer"),
                json!(random_uuid()),
            ];
            let receipt = rpc(&db, &manager, "record_invoice_payment", &balance).await?;
            assert_eq!(
                rpc(&db, &manager, "record_invoice_payment", &balance).await?,
                receipt
            );

            let second_manager = random_uuid();
            db.sql(&format!(
                "insert into auth.users(id,email)\n                values({},'second-finance@example.invalid');\n              insert into public.user_roles(user_id,role) values({},'management')",
                q(&second_manager),
                q(&second_manager),
            ))
            .await?;

            let reason = "The original transfer reference was corrected";
            rpc(
                &db,
                &manager,
                "void_invoice_payment",
                &[partial_receipt.clone(), json!(reason)],
            )
            .await?;
            rpc(
                &db,
                &manager,
                "void_invoice_payment",
                &[partial_receipt.clone(), json!(format!(" {reason} "))],
            )
            .await?;
            let err = rpc(
                &db,
                &manager,
                "void_invoice_payment",
                &[
                    partial_receipt.clone(),
                    json!("Different proposed correction"),
                ],
            )
            .await
            .unwrap_err();
            assert_err_pt409_msg(&err, "payment_already_voided");
            let err = rpc(
                &db,
                &second_manager,
                "void_invoice_payment",
                &[partial_receipt.clone(), json!(reason)],
            )
            .await
            .unwrap_err();
            assert_err_pt409_msg(&err, "payment_already_voided");

            let partial_receipt_str = partial_receipt.as_str().unwrap();
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.audit_events\n              where action='invoice.payment_voided' and resource_id={}",
                    q(partial_receipt_str),
                ))
                .await?,
                "1"
            );
            assert_eq!(
                db.sql(&format!(
                    "select void_reason from public.payment_records\n              where id={}",
                    q(partial_receipt_str),
                ))
                .await?,
                reason
            );
            assert_eq!(
                db.sql(&format!(
                    "select status from public.invoices where id={}",
                    q(invoice_str),
                ))
                .await?,
                "approved"
            );

            let reentered = rpc(
                &db,
                &second_manager,
                "record_invoice_payment",
                &[
                    partial[0].clone(),
                    partial[1].clone(),
                    partial[2].clone(),
                    partial[3].clone(),
                    json!(random_uuid()),
                ],
            )
            .await?;
            assert_ne!(reentered, partial_receipt);
            assert_eq!(
                db.sql(&format!(
                    "select status from public.invoices where id={}",
                    q(invoice_str),
                ))
                .await?,
                "paid"
            );
            checks += 1;
            println!(
                "PASS Lecturer invoices and payments reject infinite dates and retain exact finite receipts"
            );
        }

        // 4. Cancelled and partial blocks require a scoped human review, never a direct invoice
        {
            let err = rpc(
                &db,
                &lecturer,
                "submit_invoice",
                &[
                    json!("PARTIAL-1"),
                    json!([partial_claim]),
                    json!(version),
                    json!(issued),
                    Value::Null,
                    json!(random_uuid()),
                ],
            )
            .await
            .unwrap_err();
            assert_err_matches(&err, "invoice_review_required");

            let err = rpc(
                &db,
                &lecturer,
                "submit_invoice",
                &[
                    json!("CANCELLED-1"),
                    json!([cancelled_claim]),
                    json!(version),
                    json!(issued),
                    Value::Null,
                    json!(random_uuid()),
                ],
            )
            .await
            .unwrap_err();
            assert_err_matches(&err, "invoice_review_required");

            let err = rpc(
                &db,
                &lecturer,
                "submit_invoice",
                &[
                    json!("FOREIGN-1"),
                    json!([other_claim]),
                    json!(version),
                    json!(issued),
                    Value::Null,
                    json!(random_uuid()),
                ],
            )
            .await
            .unwrap_err();
            assert_err_matches(&err, "42501");

            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.invoice_items where claim_id in ('{partial_claim}','{cancelled_claim}','{other_claim}')",
                ))
                .await?,
                "0"
            );
            checks += 1;
            println!(
                "PASS Cancelled and partial blocks require a scoped human review, never a direct invoice"
            );
        }

        // 5. Invoice review requests are idempotent, lecturer-scoped and separately resolved by finance
        {
            let request_id = random_uuid();
            let review_id = rpc(
                &db,
                &lecturer,
                "request_invoice_review",
                &[json!(partial_claim), json!(request_id)],
            )
            .await?;
            assert_lms_response("request_invoice_review", &review_id)?;
            assert_eq!(
                rpc(
                    &db,
                    &lecturer,
                    "request_invoice_review",
                    &[json!(partial_claim), json!(request_id)],
                )
                .await?,
                review_id
            );

            let err = rpc(
                &db,
                &other_lecturer,
                "request_invoice_review",
                &[json!(partial_claim), json!(random_uuid())],
            )
            .await
            .unwrap_err();
            assert_err_matches(&err, "Own accepted claim required");

            let err = rpc(&db, &lecturer, "invoice_review_cases", &[])
                .await
                .unwrap_err();
            assert_err_matches(&err, "42501");

            let manager_cases = rpc(&db, &manager, "invoice_review_cases", &[]).await?;
            let manager_cases_arr = manager_cases.as_array().unwrap();
            assert_eq!(manager_cases_arr.len(), 1);
            assert_eq!(manager_cases_arr[0]["id"], review_id);
            assert_eq!(manager_cases_arr[0]["reason"], "partial_delivery");

            rpc(
                &db,
                &manager,
                "resolve_invoice_review_request",
                &[
                    review_id,
                    json!("Fictional finance review recorded for this accepted block."),
                ],
            )
            .await?;

            let requester = rpc(&db, &lecturer, "my_invoice_review_candidates", &[]).await?;
            let found = requester
                .as_array()
                .unwrap()
                .iter()
                .find(|item| item["claim_id"] == partial_claim)
                .expect("partial claim candidate must exist");
            assert_eq!(found["review_status"], "resolved");

            assert_eq!(
                rpc(&db, &manager, "invoice_review_cases", &[])
                    .await?
                    .as_array()
                    .unwrap()
                    .len(),
                0
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.invoice_items where claim_id in ('{partial_claim}','{cancelled_claim}')",
                ))
                .await?,
                "0"
            );
            checks += 1;
            println!(
                "PASS Invoice review requests are idempotent, lecturer-scoped and separately resolved by finance"
            );
        }

        println!("PASS: {checks} isolated invoice session/review database groups.");
        Ok(())
    })
    .await
    .expect("db_invoice_session failed");
}
