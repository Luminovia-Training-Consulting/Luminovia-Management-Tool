//! Ported from `scripts/invoice-series-db-tests.mjs`.
//! Migrated PostgreSQL regression for reviewed interim payments and closing credits.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

#[derive(Clone)]
enum RpcArg {
    Text(String),
    Num(f64),
    Bool(bool),
}

impl RpcArg {
    fn to_sql(&self) -> String {
        match self {
            Self::Text(s) => q(s),
            Self::Num(n) => n.to_string(),
            Self::Bool(b) => b.to_string(),
        }
    }
}

fn s(val: &str) -> RpcArg {
    RpcArg::Text(val.to_owned())
}

fn n(val: f64) -> RpcArg {
    RpcArg::Num(val)
}

fn b(val: bool) -> RpcArg {
    RpcArg::Bool(val)
}

fn json_num_eq(val: &Value, expected: f64) -> bool {
    val.as_f64().is_some_and(|v| (v - expected).abs() < 1e-9)
}

fn assert_err_code(res: Result<impl std::fmt::Debug, QaError>, code: &str) {
    let err = res.expect_err(&format!("expected error matching {code}"));
    assert!(err.matches(code), "expected {code}, got {err}");
}

#[derive(Clone)]
struct ClaimFixture {
    job: String,
    claim: String,
    next: String,
}

#[tokio::test]
async fn db_invoice_series() {
    if !qa::require_portal_test_mode("db_invoice_series") {
        return;
    }

    with_default_test_database("invoice_series", |db: std::sync::Arc<TestDatabase>| async move {
        let lecturer = random_uuid();
        let stranger = random_uuid();
        let finance = random_uuid();
        let contract = random_uuid();
        let note = "Fictional finance review of the agreement and receipts.";
        let issued = "2026-11-22";
        let due = "2026-10-21";

        db.sql(&format!(
            "
    insert into auth.users(id,email) values
      ('{lecturer}','lecturer-series@example.invalid'), ('{stranger}','stranger-series@example.invalid'),
      ('{finance}','finance-series@example.invalid');
    insert into public.user_roles(user_id,role) values
      ('{lecturer}','lecturer'), ('{stranger}','lecturer'), ('{finance}','management');
  "
        ))
        .await?;

        let add_pdf = |owner: &str, kind: &str, status: &str| {
            let db = db.clone();
            let owner = owner.to_owned();
            let kind = kind.to_owned();
            let status = status.to_owned();
            async move {
                let document = random_uuid();
                let version = random_uuid();
                let key = random_uuid();
                let hash = "c".repeat(64);
                db.sql(&format!(
                    "
      insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)
      values ('{document}','{owner}','{owner}','personal','{kind}','Fictional PDF.pdf','application/pdf',100,'{status}','{key}');
      insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,sha256,status)
      values ('{version}','{document}','{owner}','{key}',1,'{owner}/{document}/{version}',
        'Fictional PDF.pdf','application/pdf',100,'{hash}','{status}');
      update public.documents set current_version_id='{version}' where id='{document}';
    "
                ))
                .await?;
                Ok::<String, QaError>(version)
            }
        };

        let contract_pdf = add_pdf(&lecturer, "contract", "clean").await?;
        let invoice_pdf = add_pdf(&lecturer, "invoice", "clean").await?;
        let next_pdf = add_pdf(&lecturer, "invoice", "clean").await?;
        let final_pdf = add_pdf(&lecturer, "invoice", "clean").await?;
        let foreign_pdf = add_pdf(&stranger, "invoice", "clean").await?;
        let blocked_pdf = add_pdf(&lecturer, "invoice", "quarantined").await?;

        let contract_hash = "c".repeat(64);
        db.sql(&format!(
            "
    insert into public.contracts(id,user_id,status,effective_from,version,document_version_id,document_sha256)
    values ('{contract}','{lecturer}','active',now()-interval '1 year',1,'{contract_pdf}','{contract_hash}');
  "
        ))
        .await?;

        let add_claim = |currency: &str, days: i64| {
            let db = db.clone();
            let lecturer = lecturer.clone();
            let contract = contract.clone();
            let currency = currency.to_owned();
            async move {
                let job = random_uuid();
                let claim = random_uuid();
                let first = random_uuid();
                let next = random_uuid();
                db.sql(&format!(
                    "
      insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms)
      values ('{job}','Fictional {currency} series','Fictional Academy','online','filled',300,300,'{currency}','fixed_total','Fictional terms');
      insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,status,amount,currency,rate_unit,total_amount,terms,terms_version,contract_id)
      values ('{claim}','{job}','{lecturer}',gen_random_uuid(),'confirmed',300,'{currency}','fixed_total',300,'Fictional terms',1,'{contract}');
      insert into public.job_sessions(job_id,starts_at,ends_at)
      values ('{job}',now()-make_interval(days=>{days}),now()-make_interval(days=>{days})+interval '1 hour'),
             ('{job}',now()+make_interval(days=>{days}),now()+make_interval(days=>{days},hours=>1));
      insert into public.assignment_sessions(id,claim_id,lecturer_id,starts_at,ends_at)
      values ('{first}','{claim}','{lecturer}',now()-make_interval(days=>{days}),now()-make_interval(days=>{days})+interval '1 hour'),
             ('{next}','{claim}','{lecturer}',now()+make_interval(days=>{days}),now()+make_interval(days=>{days},hours=>1));
    "
                ))
                .await?;
                Ok::<ClaimFixture, QaError>(ClaimFixture { job, claim, next })
            }
        };

        let finish = |cf: &ClaimFixture, days: i64| {
            let db = db.clone();
            let job = cf.job.clone();
            let next = cf.next.clone();
            async move {
                db.sql(&format!(
                    "
    update public.job_sessions set starts_at=now()-make_interval(days=>{days}),ends_at=now()-make_interval(days=>{days})+interval '1 hour'
    where job_id='{job}' and starts_at>now();
    update public.assignment_sessions set starts_at=now()-make_interval(days=>{days}),ends_at=now()-make_interval(days=>{days})+interval '1 hour'
    where id='{next}';
  "
                ))
                .await
            }
        };

        let rpc = |who: &str, name: &str, args: Vec<RpcArg>| {
            let db = db.clone();
            let who = who.to_owned();
            let name = name.to_owned();
            async move {
                let arg_sql = args
                    .iter()
                    .map(RpcArg::to_sql)
                    .collect::<Vec<_>>()
                    .join(",");
                let raw = db
                    .actor(&who, &format!("select to_jsonb(public.{name}({arg_sql}))"))
                    .await?;
                if raw.trim().is_empty() {
                    Ok::<Value, QaError>(Value::Null)
                } else {
                    Ok::<Value, QaError>(serde_json::from_str(&raw)?)
                }
            }
        };

        let approve = |claim: &str, kind: &str, amount: f64, key: &str, version: &str| {
            rpc(
                &finance,
                "approve_invoice_series_entry",
                vec![
                    s(claim),
                    s(version),
                    s(kind),
                    n(amount),
                    s(due),
                    s(note),
                    s(key),
                ],
            )
        };
        let submit = |entry: &str, number: &str, file: &str, key: &str| {
            rpc(
                &lecturer,
                "submit_invoice_series_entry",
                vec![s(entry), s(number), s(file), s(issued), s(key)],
            )
        };
        let review = |invoice: &str, status: &str| {
            rpc(&finance, "review_invoice", vec![s(invoice), s(status), s(note)])
        };
        let pay = |invoice: &str, amount: f64| {
            rpc(
                &finance,
                "record_invoice_payment",
                vec![
                    s(invoice),
                    n(amount),
                    s("2024-01-07T00:00:00Z"),
                    s("Fictional receipt"),
                    s(&random_uuid()),
                ],
            )
        };
        let revoke = |approval: &str| {
            rpc(&finance, "revoke_invoice_series_entry", vec![s(approval), s(note)])
        };
        let void_payment = |payment: &str| {
            rpc(&finance, "void_invoice_payment", vec![s(payment), s(note)])
        };
        let access = |claim: &str| rpc(&finance, "invoice_series_options", vec![s(claim)]);
        let own = || rpc(&lecturer, "invoice_series_records", vec![b(false)]);
        let inbox = |who: &str, kind: &str| {
            let fut = rpc(who, "notification_inbox", vec![]);
            let kind = kind.to_owned();
            async move {
                let res = fut.await?;
                let items = res["items"]
                    .as_array()
                    .ok_or_else(|| QaError::new("expected items array"))?;
                Ok::<Vec<Value>, QaError>(
                    items
                        .iter()
                        .filter(|item| item["kind"].as_str() == Some(&kind))
                        .cloned()
                        .collect(),
                )
            }
        };
        let read_statement = || {
            let db = db.clone();
            let lecturer = lecturer.clone();
            async move {
                let parsed = db
                    .actor_json(
                        &lecturer,
                        "select public.finance_statement(current_date - 25, current_date + 1, false)",
                    )
                    .await?;
                Ok::<Value, QaError>(parsed["data"].clone())
            }
        };
        let paid = |claim: &str| {
            let db = db.clone();
            let claim = claim.to_owned();
            async move {
                let raw = db
                    .sql(&format!("select private.claim_paid_amount('{claim}')"))
                    .await?;
                raw.trim()
                    .parse::<f64>()
                    .map_err(|e| QaError::new(format!("parse claim_paid_amount: {e}")))
            }
        };

        let eur = add_claim("EUR", 14).await?;
        assert_eq!(
            rpc(&stranger, "invoice_series_records", vec![b(false)]).await?,
            json!([])
        );
        assert_err_code(
            rpc(&lecturer, "invoice_series_records", vec![b(true)]).await,
            "42501",
        );
        assert_err_code(
            rpc(&lecturer, "invoice_series_options", vec![s(&eur.claim)]).await,
            "42501",
        );
        assert_eq!(access(&eur.claim).await?["can_interim"], json!(true));
        assert_err_code(
            approve(&eur.claim, "final", 150.0, &random_uuid(), &contract).await,
            "PT409",
        );
        assert_err_code(
            approve(&eur.claim, "interim", 301.0, &random_uuid(), &contract).await,
            "22023",
        );
        assert_err_code(
            approve(&eur.claim, "interim", 50.0, &random_uuid(), &random_uuid()).await,
            "22023",
        );

        let approval_key = random_uuid();
        let (first_res, replay_res) = tokio::join!(
            approve(&eur.claim, "interim", 50.25, &approval_key, &contract),
            approve(&eur.claim, "interim", 50.25, &approval_key, &contract),
        );
        let first_approval_val = first_res?;
        let replay_approval_val = replay_res?;
        assert_eq!(first_approval_val, replay_approval_val);
        let first_approval = first_approval_val
            .as_str()
            .ok_or_else(|| QaError::new("expected first_approval string"))?
            .to_owned();

        let notices = inbox(&lecturer, "invoice_series_available").await?;
        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0]["href"], json!("/finance"));
        assert_eq!(
            inbox(&stranger, "invoice_series_available").await?,
            Vec::<Value>::new()
        );
        assert_eq!(
            inbox(&finance, "invoice_series_available").await?,
            Vec::<Value>::new()
        );
        assert_err_code(
            approve(&eur.claim, "interim", 51.0, &approval_key, &contract).await,
            "22023",
        );
        assert_err_code(
            approve(&eur.claim, "interim", 30.0, &random_uuid(), &contract).await,
            "PT409",
        );
        assert_err_code(
            rpc(
                &stranger,
                "submit_invoice_series_entry",
                vec![
                    s(&first_approval),
                    s("FOREIGN"),
                    s(&foreign_pdf),
                    s(issued),
                    s(&random_uuid()),
                ],
            )
            .await,
            "42501",
        );
        assert_err_code(
            submit(&first_approval, "SERIES-1", &foreign_pdf, &random_uuid()).await,
            "42501",
        );
        assert_err_code(
            submit(&first_approval, "SERIES-1", &blocked_pdf, &random_uuid()).await,
            "42501",
        );
        assert_eq!(own().await?[0]["state"], json!("ready"));

        let submit_key = random_uuid();
        let (first_inv_res, replay_inv_res) = tokio::join!(
            submit(&first_approval, "SERIES-1", &invoice_pdf, &submit_key),
            submit(&first_approval, "SERIES-1", &invoice_pdf, &submit_key),
        );
        let first_invoice_val = first_inv_res?;
        let replay_invoice_val = replay_inv_res?;
        assert_eq!(first_invoice_val, replay_invoice_val);
        let first_invoice = first_invoice_val
            .as_str()
            .ok_or_else(|| QaError::new("expected first_invoice string"))?
            .to_owned();

        assert_eq!(
            inbox(&lecturer, "invoice_series_available").await?,
            Vec::<Value>::new()
        );
        assert_err_code(
            submit(&first_approval, "SERIES-WRONG", &invoice_pdf, &submit_key).await,
            "22023",
        );
        assert_err_code(revoke(&first_approval).await, "PT409");
        review(&first_invoice, "approved").await?;

        let first_receipt = pay(&first_invoice, 20.0)
            .await?
            .as_str()
            .ok_or_else(|| QaError::new("expected first_receipt string"))?
            .to_owned();
        assert_eq!(paid(&eur.claim).await?, 20.0);
        assert_err_code(
            approve(&eur.claim, "interim", 30.0, &random_uuid(), &contract).await,
            "PT409",
        );
        assert_err_code(pay(&first_invoice, 31.0).await, "22023");
        let second_receipt = pay(&first_invoice, 30.25)
            .await?
            .as_str()
            .ok_or_else(|| QaError::new("expected second_receipt string"))?
            .to_owned();
        assert!(json_num_eq(&access(&eur.claim).await?["credited"], 50.25));
        assert_err_code(
            approve(&eur.claim, "interim", 250.0, &random_uuid(), &contract).await,
            "22023",
        );

        let second_approval = approve(&eur.claim, "interim", 59.75, &random_uuid(), &contract)
            .await?
            .as_str()
            .ok_or_else(|| QaError::new("expected second_approval string"))?
            .to_owned();
        let second_invoice = submit(&second_approval, "SERIES-2", &next_pdf, &random_uuid())
            .await?
            .as_str()
            .ok_or_else(|| QaError::new("expected second_invoice string"))?
            .to_owned();
        review(&second_invoice, "approved").await?;
        let third_receipt = pay(&second_invoice, 59.75)
            .await?
            .as_str()
            .ok_or_else(|| QaError::new("expected third_receipt string"))?
            .to_owned();
        assert_eq!(paid(&eur.claim).await?, 110.0);

        let interim_statement = read_statement().await?;
        let eur_interim_total = interim_statement["totals"]
            .as_array()
            .and_then(|arr| arr.iter().find(|t| t["currency"].as_str() == Some("EUR")))
            .ok_or_else(|| QaError::new("expected EUR in interim_statement.totals"))?;
        assert!(json_num_eq(&eur_interim_total["invoiced"], 110.0));
        assert_eq!(
            db.actor(
                &lecturer,
                &format!(
                    "select count(*) from public.finance_earnings(false) where claim_id='{}'",
                    eur.claim
                ),
            )
            .await?,
            "1"
        );
        println!(
            "PASS exact retries, scanned ownership, contract limits, partial payments and two interim invoices"
        );

        finish(&eur, 2).await?;
        assert_eq!(access(&eur.claim).await?["can_final"], json!(true));
        assert_eq!(access(&eur.claim).await?["can_interim"], json!(false));
        assert_err_code(
            approve(&eur.claim, "final", 109.0, &random_uuid(), &contract).await,
            "22023",
        );
        assert_err_code(
            approve(&eur.claim, "final", 301.0, &random_uuid(), &contract).await,
            "22023",
        );
        let final_approval = approve(&eur.claim, "final", 230.0, &random_uuid(), &contract)
            .await?
            .as_str()
            .ok_or_else(|| QaError::new("expected final_approval string"))?
            .to_owned();
        let own_records = own().await?;
        let closing = own_records
            .as_array()
            .and_then(|arr| arr.iter().find(|r| r["id"].as_str() == Some(&final_approval)))
            .ok_or_else(|| QaError::new("expected closing record"))?;
        assert!(json_num_eq(&closing["gross_amount"], 230.0));
        assert!(json_num_eq(&closing["credit_amount"], 110.0));
        assert!(json_num_eq(&closing["amount"], 120.0));

        let mut closing_credit_ids: Vec<String> = closing["credits"]
            .as_array()
            .ok_or_else(|| QaError::new("expected closing.credits array"))?
            .iter()
            .filter_map(|c| c["payment_id"].as_str().map(str::to_owned))
            .collect();
        closing_credit_ids.sort();
        let mut expected_receipts = vec![first_receipt.clone(), second_receipt, third_receipt];
        expected_receipts.sort();
        assert_eq!(closing_credit_ids, expected_receipts);

        let final_invoice = submit(&final_approval, "SERIES-CLOSING", &final_pdf, &random_uuid())
            .await?
            .as_str()
            .ok_or_else(|| QaError::new("expected final_invoice string"))?
            .to_owned();
        let final_row = db
            .sql_json(&format!(
                "select to_jsonb(i) from public.invoices i where id='{final_invoice}'"
            ))
            .await?;
        assert!(json_num_eq(&final_row["total_amount"], 120.0));
        assert_eq!(final_row["due_on"], json!(due));
        assert_eq!(final_row["currency"], json!("EUR"));
        assert_eq!(paid(&eur.claim).await?, 110.0);
        assert_err_code(void_payment(&first_receipt).await, "PT409");
        review(&final_invoice, "approved").await?;
        pay(&final_invoice, 46.0).await?;
        assert_eq!(paid(&eur.claim).await?, 156.0);
        pay(&final_invoice, 74.0).await?;
        assert_eq!(paid(&eur.claim).await?, 230.0);
        assert_eq!(
            db.sql(&format!(
                "select total_amount from public.job_claims where id='{}'",
                eur.claim
            ))
            .await?,
            "300.00"
        );
        assert_eq!(
            db.actor(
                &lecturer,
                &format!(
                    "select total_amount from public.finance_earnings(false) where claim_id='{}'",
                    eur.claim
                ),
            )
            .await?,
            "230.00"
        );
        let statement = read_statement().await?;
        let eur_total = statement["totals"]
            .as_array()
            .and_then(|arr| arr.iter().find(|t| t["currency"].as_str() == Some("EUR")))
            .ok_or_else(|| QaError::new("expected EUR in statement.totals"))?;
        assert!(json_num_eq(&eur_total["invoiced"], 230.0));
        let claims_arr = statement["claims"]
            .as_array()
            .ok_or_else(|| QaError::new("expected statement.claims array"))?;
        let matching_claims: Vec<&Value> = claims_arr
            .iter()
            .filter(|c| c["claim_id"].as_str() == Some(&eur.claim))
            .collect();
        assert_eq!(matching_claims.len(), 1);
        let statement_entry = matching_claims[0];
        assert!(json_num_eq(&statement_entry["total_amount"], 230.0));
        assert!(json_num_eq(&statement_entry["paid_amount"], 230.0));
        assert_eq!(statement_entry["invoice_id"], json!(final_invoice));
        assert_err_code(
            approve(&eur.claim, "final", 230.0, &random_uuid(), &contract).await,
            "PT409",
        );
        println!(
            "PASS final applies exact payment IDs once and statements show the correct cash and final reference"
        );

        let aud = add_claim("AUD", 16).await?;
        let aud_approval = approve(&aud.claim, "interim", 80.0, &random_uuid(), &contract)
            .await?
            .as_str()
            .ok_or_else(|| QaError::new("expected aud_approval string"))?
            .to_owned();
        let aud_invoice = submit(&aud_approval, "SERIES-AUD-I", &invoice_pdf, &random_uuid())
            .await?
            .as_str()
            .ok_or_else(|| QaError::new("expected aud_invoice string"))?
            .to_owned();
        review(&aud_invoice, "approved").await?;
        let aud_receipt = pay(&aud_invoice, 80.0)
            .await?
            .as_str()
            .ok_or_else(|| QaError::new("expected aud_receipt string"))?
            .to_owned();
        finish(&aud, 4).await?;
        db.sql(&format!(
            "update public.job_claims set status='cancelled' where id='{}'",
            aud.claim
        ))
        .await?;
        let zero_approval = approve(&aud.claim, "final", 80.0, &random_uuid(), &contract)
            .await?
            .as_str()
            .ok_or_else(|| QaError::new("expected zero_approval string"))?
            .to_owned();
        let zero_invoice = submit(&zero_approval, "SERIES-AUD-F", &final_pdf, &random_uuid())
            .await?
            .as_str()
            .ok_or_else(|| QaError::new("expected zero_invoice string"))?
            .to_owned();
        review(&zero_invoice, "approved").await?;
        review(&zero_invoice, "approved").await?;
        assert_eq!(
            db.sql(&format!(
                "select status from public.invoices where id='{zero_invoice}'"
            ))
            .await?,
            "paid"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.payment_records where invoice_id='{zero_invoice}'"
            ))
            .await?,
            "0"
        );
        assert_eq!(paid(&aud.claim).await?, 80.0);
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.notifications where user_id='{lecturer}'
    and resource_id='{zero_invoice}' and kind='invoice_fully_credited'"
            ))
            .await?,
            "1"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.notifications where resource_id='{zero_invoice}'
    and kind='invoice_paid'"
            ))
            .await?,
            "0"
        );
        assert_err_code(pay(&zero_invoice, 0.01).await, "22023");
        assert_err_code(void_payment(&aud_receipt).await, "PT409");
        review(&zero_invoice, "cancelled").await?;
        revoke(&zero_approval).await?;
        void_payment(&aud_receipt).await?;
        assert_eq!(paid(&aud.claim).await?, 0.0);
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.invoice_series_credits where invoice_id='{zero_invoice}'"
            ))
            .await?,
            "1"
        );
        assert_err_code(review(&zero_invoice, "approved").await, "PT409");
        println!(
            "PASS cancelled assignment with a zero-balance PDF and audited correction of credited payments"
        );

        let stale = add_claim("EUR", 18).await?;
        let outdated = approve(&stale.claim, "interim", 40.0, &random_uuid(), &contract)
            .await?
            .as_str()
            .ok_or_else(|| QaError::new("expected outdated string"))?
            .to_owned();
        db.sql(&format!(
            "update public.assignment_sessions set ends_at=ends_at+interval '5 minutes' where id='{}'",
            stale.next
        ))
        .await?;
        let own_stale = own().await?;
        let outdated_row = own_stale
            .as_array()
            .and_then(|arr| arr.iter().find(|r| r["id"].as_str() == Some(&outdated)))
            .ok_or_else(|| QaError::new("expected outdated row"))?;
        assert_eq!(outdated_row["state"], json!("stale"));
        assert_err_code(
            submit(&outdated, "SERIES-STALE", &invoice_pdf, &random_uuid()).await,
            "PT409",
        );
        revoke(&outdated).await?;
        revoke(&outdated).await?;
        let reapproved = approve(&stale.claim, "interim", 45.0, &random_uuid(), &contract).await?;
        assert_ne!(reapproved, json!(outdated));
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.audit_events where resource_id='{outdated}'
    and action in ('invoice.series_approved','invoice.series_revoked')"
            ))
            .await?,
            "2"
        );
        assert_err_code(
            db.sql(
                "begin; set local role anon; select public.invoice_series_records(false); commit;",
            )
            .await,
            "42501",
        );
        println!(
            "PASS changed schedules need a new decision; revocation can be retried without losing the audit"
        );
        Ok(())
    })
    .await
    .expect("db_invoice_series failed");
}
