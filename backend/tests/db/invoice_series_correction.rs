//! Ported from `scripts/invoice-series-correction-db-tests.mjs`.
//! Exercises the bounded overpayment correction without changing retained invoice/payment history.

use crate::qa;
use crate::qa::QaError;
use crate::qa::academy::format_utc_millis;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;
use jiff::Timestamp;
use serde_json::{Value, json};

const DATE: &str = "2024-01-07";
const NOTE: &str = "Fictional independent review confirms the agreement and prior payments.";

fn parse_ts_ms(raw: &str) -> Result<i64, QaError> {
    raw.parse::<Timestamp>()
        .map(|ts| ts.as_millisecond())
        .map_err(|e| QaError::new(format!("invalid timestamp {raw:?}: {e}")))
}

fn format_rpc_arg(value: &Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::String(s) => q(s),
        Value::Array(_) | Value::Object(_) => q(&value.to_string()),
    }
}

async fn rpc(db: &TestDatabase, who: &str, name: &str, args: &[Value]) -> Result<Value, QaError> {
    let formatted = args
        .iter()
        .map(format_rpc_arg)
        .collect::<Vec<_>>()
        .join(",");
    let result = db
        .actor(who, &format!("select to_jsonb(public.{name}({formatted}))"))
        .await?;
    if result.is_empty() {
        Ok(Value::Null)
    } else {
        Ok(serde_json::from_str(&result)?)
    }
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

async fn list_corrections(db: &TestDatabase, who: &str) -> Result<Value, QaError> {
    rpc(
        db,
        who,
        "invoice_series_corrections",
        &[json!(null), json!(false)],
    )
    .await
}

async fn correction_options(db: &TestDatabase, claim: &str, who: &str) -> Result<Value, QaError> {
    rpc(
        db,
        who,
        "invoice_series_corrections",
        &[json!(claim), json!(true)],
    )
    .await
}

async fn propose_correction(
    db: &TestDatabase,
    claim: &str,
    amount: Value,
    who: &str,
    key: &str,
    agreement: &str,
) -> Result<Value, QaError> {
    rpc(
        db,
        who,
        "propose_invoice_series_correction",
        &[
            json!(claim),
            json!(agreement),
            amount,
            json!(DATE),
            json!(NOTE),
            json!(key),
        ],
    )
    .await
}

async fn record_repayment(
    db: &TestDatabase,
    correction: &str,
    amount: Value,
    key: &str,
    who: &str,
    when: &str,
    reference: &str,
) -> Result<Value, QaError> {
    rpc(
        db,
        who,
        "record_invoice_series_repayment",
        &[
            json!(correction),
            amount,
            json!(when),
            json!(reference),
            json!(key),
        ],
    )
    .await
}

async fn acknowledge_correction(
    db: &TestDatabase,
    correction: &str,
    who: &str,
) -> Result<Value, QaError> {
    rpc(
        db,
        who,
        "acknowledge_invoice_series_correction",
        &[json!(correction)],
    )
    .await
}

async fn withdraw_correction(
    db: &TestDatabase,
    correction: &str,
    who: &str,
) -> Result<Value, QaError> {
    rpc(
        db,
        who,
        "withdraw_invoice_series_correction",
        &[json!(correction), json!(NOTE)],
    )
    .await
}

async fn void_repayment(db: &TestDatabase, manager: &str, receipt: &str) -> Result<Value, QaError> {
    rpc(
        db,
        manager,
        "void_invoice_series_repayment",
        &[json!(receipt), json!(NOTE)],
    )
    .await
}

async fn correction_entry(
    db: &TestDatabase,
    lecturer: &str,
    entry_id: &str,
) -> Result<Value, QaError> {
    let listed = list_corrections(db, lecturer).await?;
    listed["entries"]
        .as_array()
        .ok_or_else(|| QaError::new("expected entries array"))?
        .iter()
        .find(|value| value["id"].as_str() == Some(entry_id))
        .cloned()
        .ok_or_else(|| QaError::new(format!("missing correction entry {entry_id}")))
}

async fn settlement_journal(
    db: &TestDatabase,
    who: &str,
    from: &str,
    to: &str,
) -> Result<Value, QaError> {
    rpc(
        db,
        who,
        "accounting_settlement_journal",
        &[json!(from), json!(to)],
    )
    .await
}

#[tokio::test]
async fn db_invoice_series_correction() {
    if !qa::require_portal_test_mode("db_invoice_series_correction") {
        return;
    }

    with_default_test_database("invoice_series_correction", |db| async move {
        let lecturer = random_uuid();
        let manager = random_uuid();
        let outsider = random_uuid();
        let contract = random_uuid();
        let claim = random_uuid();
        let job = random_uuid();
        let doc = random_uuid();
        let version = random_uuid();
        let upload = random_uuid();
        let contract_doc = random_uuid();
        let contract_version = random_uuid();
        let contract_upload = random_uuid();
        let past = random_uuid();
        let future = random_uuid();

        let dispute = "Fictional lecturer disputes the recorded eligible delivery.";
        let c64 = "c".repeat(64);
        let b64 = "b".repeat(64);
        db.sql(&format!(
            "insert into auth.users(id,email) values
      ('{lecturer}','correction-lecturer@example.invalid'),
      ('{manager}','correction-finance@example.invalid'),
      ('{outsider}','correction-other@example.invalid');
    insert into public.user_roles(user_id,role) values ('{lecturer}','lecturer'),('{manager}','management'),('{outsider}','lecturer');
    insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)
      values ('{doc}','{lecturer}','{lecturer}','personal','invoice','Fixture.pdf','application/pdf',100,'clean','{upload}'),
             ('{contract_doc}','{lecturer}','{lecturer}','personal','contract','Agreement.pdf','application/pdf',110,'clean','{contract_upload}');
    insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,sha256,status)
      values ('{version}','{doc}','{lecturer}','{upload}',1,'{lecturer}/{doc}/{version}',
      'Fixture.pdf','application/pdf',100,'{c64}','clean'),
      ('{contract_version}','{contract_doc}','{lecturer}','{contract_upload}',1,'{lecturer}/{contract_doc}/{contract_version}',
      'Agreement.pdf','application/pdf',110,'{b64}','clean');
    update public.documents set current_version_id='{version}' where id='{doc}';
    update public.documents set current_version_id='{contract_version}' where id='{contract_doc}';
    insert into public.contracts(id,user_id,status,effective_from,version,document_version_id,document_sha256)
      values ('{contract}','{lecturer}','active',now()-interval '1 year',1,'{contract_version}','{b64}');
    insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms)
      values ('{job}','Fictional cancellation','Fictional Academy','online','filled',300,300,'AUD','fixed_total','Fictional terms');
    insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,status,amount,currency,rate_unit,total_amount,terms,terms_version,contract_id)
      values ('{claim}','{job}','{lecturer}',gen_random_uuid(),'confirmed',300,'AUD','fixed_total',300,'Fictional terms',1,'{contract}');
    insert into public.job_sessions(job_id,starts_at,ends_at)
      values ('{job}',now()-interval '5 days',now()-interval '5 days'+interval '1 hour'),
             ('{job}',now()+interval '5 days',now()+interval '5 days 1 hour');
    insert into public.assignment_sessions(id,claim_id,lecturer_id,starts_at,ends_at)
      values ('{past}','{claim}','{lecturer}',now()-interval '5 days',now()-interval '5 days'+interval '1 hour'),
             ('{future}','{claim}','{lecturer}',now()+interval '5 days',now()+interval '5 days 1 hour');"
        ))
        .await?;

        assert_eq!(
            correction_options(&db, &claim, &manager).await?["options"]["can_propose"],
            json!(false)
        );
        let err = propose_correction(&db, &claim, json!(20), &manager, &random_uuid(), &contract)
            .await
            .expect_err("expected PT409 before completion");
        assert!(err.matches("PT409"), "{err}");
        let err = correction_options(&db, &claim, &lecturer)
            .await
            .expect_err("expected 42501 for lecturer options");
        assert!(err.matches("42501"), "{err}");
        let err = rpc(
            &db,
            &manager,
            "invoice_series_corrections",
            &[json!(null), json!(true)],
        )
        .await
        .expect_err("expected 22023 when claim missing with include_options=true");
        assert!(err.matches("22023"), "{err}");

        let interim = rpc(
            &db,
            &manager,
            "approve_invoice_series_entry",
            &[
                json!(claim),
                json!(contract),
                json!("interim"),
                json!(125),
                json!(DATE),
                json!(NOTE),
                json!(random_uuid()),
            ],
        )
        .await?;
        let invoice = rpc(
            &db,
            &lecturer,
            "submit_invoice_series_entry",
            &[
                interim,
                json!("AUD-INTERIM"),
                json!(version),
                json!(DATE),
                json!(random_uuid()),
            ],
        )
        .await?
        .as_str()
        .ok_or_else(|| QaError::new("missing invoice id"))?
        .to_owned();
        rpc(
            &db,
            &manager,
            "review_invoice",
            &[json!(invoice), json!("approved"), json!(NOTE)],
        )
        .await?;
        let p1 = rpc(
            &db,
            &manager,
            "record_invoice_payment",
            &[
                json!(invoice),
                json!(85),
                json!(DATE),
                json!("Fictional bank reference"),
                json!(random_uuid()),
            ],
        )
        .await?
        .as_str()
        .ok_or_else(|| QaError::new("missing p1 id"))?
        .to_owned();
        let p2 = rpc(
            &db,
            &manager,
            "record_invoice_payment",
            &[
                json!(invoice),
                json!(40),
                json!(DATE),
                json!("Fictional bank reference"),
                json!(random_uuid()),
            ],
        )
        .await?
        .as_str()
        .ok_or_else(|| QaError::new("missing p2 id"))?
        .to_owned();

        let snapshot_sql = format!(
            "select jsonb_build_object(
    'invoice', (select to_jsonb(i) from public.invoices i where i.id='{invoice}'),
    'payments', (select jsonb_agg(to_jsonb(p) order by p.id) from public.payment_records p where p.invoice_id='{invoice}')
  )"
        );
        let snapshot = db.sql(&snapshot_sql).await?;

        assert_eq!(
            correction_options(&db, &claim, &manager).await?["options"]["can_propose"],
            json!(false)
        );
        db.sql(&format!(
            "update public.job_sessions set starts_at=now()-interval '2 days',ends_at=now()-interval '2 days'+interval '1 hour'
      where job_id='{job}' and starts_at>now();
    update public.assignment_sessions set starts_at=now()-interval '2 days',ends_at=now()-interval '2 days'+interval '1 hour'
      where id='{future}';"
        ))
        .await?;

        let opts_after = correction_options(&db, &claim, &manager).await?;
        assert_eq!(opts_after["options"]["can_propose"], json!(true));
        assert_json_eq(&opts_after["options"]["credited"], &json!(125));

        let err = propose_correction(&db, &claim, json!(125), &manager, &random_uuid(), &contract)
            .await
            .expect_err("expected 22023 for amount == credited");
        assert!(err.matches("22023"), "{err}");
        let err = propose_correction(&db, &claim, json!(-1), &manager, &random_uuid(), &contract)
            .await
            .expect_err("expected 22023 for negative amount");
        assert!(err.matches("22023"), "{err}");
        let err = propose_correction(
            &db,
            &claim,
            json!(70),
            &manager,
            &random_uuid(),
            &random_uuid(),
        )
        .await
        .expect_err("expected 22023 for unknown agreement");
        assert!(err.matches("22023"), "{err}");
        let err = propose_correction(&db, &claim, json!(75), &outsider, &random_uuid(), &contract)
            .await
            .expect_err("expected 42501 for outsider");
        assert!(err.matches("42501"), "{err}");

        db.sql(&format!(
            "insert into public.user_roles(user_id,role) values ('{lecturer}','management')"
        ))
        .await?;
        assert_eq!(
            correction_options(&db, &claim, &lecturer).await?["options"]["can_propose"],
            json!(false)
        );
        let err = propose_correction(&db, &claim, json!(80), &lecturer, &random_uuid(), &contract)
            .await
            .expect_err("expected 42501 for self-finance lecturer");
        assert!(err.matches("42501"), "{err}");

        let first_key = random_uuid();
        let (first_res, original_res) = tokio::join!(
            propose_correction(&db, &claim, json!(80), &manager, &first_key, &contract),
            propose_correction(&db, &claim, json!(80), &manager, &first_key, &contract),
        );
        let first = first_res?
            .as_str()
            .ok_or_else(|| QaError::new("missing first correction id"))?
            .to_owned();
        let original = original_res?
            .as_str()
            .ok_or_else(|| QaError::new("missing original correction id"))?
            .to_owned();
        assert_eq!(first, original);

        let err = propose_correction(&db, &claim, json!(90), &manager, &first_key, &contract)
            .await
            .expect_err("expected 22023 for reused key with different amount");
        assert!(err.matches("22023"), "{err}");

        let first_entry = correction_entry(&db, &lecturer, &first).await?;
        assert_json_eq(&first_entry["balance"], &json!(-45));
        assert_json_eq(&first_entry["credited"], &json!(125));
        assert_json_eq(&first_entry["outstanding"], &json!(45));
        assert_eq!(first_entry["currency"], json!("AUD"));
        assert_eq!(first_entry["state"], json!("proposed"));

        let mut credit_ids: Vec<String> = first_entry["credits"]
            .as_array()
            .ok_or_else(|| QaError::new("expected credits array"))?
            .iter()
            .filter_map(|c| c["payment_id"].as_str().map(str::to_owned))
            .collect();
        credit_ids.sort();
        let mut expected_credits = vec![p1.clone(), p2.clone()];
        expected_credits.sort();
        assert_eq!(credit_ids, expected_credits);

        assert_eq!(
            list_corrections(&db, &outsider).await?,
            json!({ "options": null, "entries": [] })
        );
        let err = acknowledge_correction(&db, &first, &outsider)
            .await
            .expect_err("expected 42501 for outsider acknowledge");
        assert!(err.matches("42501"), "{err}");
        let err = record_repayment(
            &db,
            &first,
            json!(1),
            &random_uuid(),
            &manager,
            DATE,
            "Fictional receipt x",
        )
        .await
        .expect_err("expected PT409 before acknowledge");
        assert!(err.matches("PT409"), "{err}");

        let err = rpc(
            &db,
            &manager,
            "approve_invoice_series_entry",
            &[
                json!(claim),
                json!(contract),
                json!("final"),
                json!(200),
                json!(DATE),
                json!(NOTE),
                json!(random_uuid()),
            ],
        )
        .await
        .expect_err("expected PT409 on approve_invoice_series_entry");
        assert!(err.matches("PT409"), "{err}");

        let err = rpc(
            &db,
            &manager,
            "void_invoice_payment",
            &[json!(p1), json!(NOTE)],
        )
        .await
        .expect_err("expected PT409 on void_invoice_payment");
        assert!(err.matches("PT409"), "{err}");

        let err = db
            .actor(
                &outsider,
                "select count(*) from private.invoice_series_corrections",
            )
            .await
            .expect_err("expected 42501 on direct private table select");
        assert!(err.matches("42501"), "{err}");
        println!("PASS original receipt IDs, reviewed contract and negative AUD balance, independent finance and cross-role denial");

        rpc(
            &db,
            &lecturer,
            "dispute_invoice_series_correction",
            &[json!(first), json!(dispute)],
        )
        .await?;
        rpc(
            &db,
            &lecturer,
            "dispute_invoice_series_correction",
            &[json!(first), json!(dispute)],
        )
        .await?;
        assert_eq!(
            correction_entry(&db, &lecturer, &first).await?["state"],
            json!("disputed")
        );

        let err = acknowledge_correction(&db, &first, &lecturer)
            .await
            .expect_err("expected PT409 acknowledging disputed");
        assert!(err.matches("PT409"), "{err}");
        let err = record_repayment(
            &db,
            &first,
            json!(1),
            &random_uuid(),
            &manager,
            DATE,
            "Fictional receipt x",
        )
        .await
        .expect_err("expected PT409 recording on disputed");
        assert!(err.matches("PT409"), "{err}");

        withdraw_correction(&db, &first, &manager).await?;
        withdraw_correction(&db, &first, &manager).await?;
        let first_withdrawn = correction_entry(&db, &lecturer, &first).await?;
        assert_eq!(first_withdrawn["state"], json!("withdrawn"));
        assert_eq!(first_withdrawn["dispute_note"], json!(dispute));

        let stale = propose_correction(&db, &claim, json!(50), &manager, &random_uuid(), &contract)
            .await?
            .as_str()
            .ok_or_else(|| QaError::new("missing stale correction id"))?
            .to_owned();
        db.sql(&format!(
            "update public.assignment_sessions set ends_at=ends_at+interval '5 minutes' where id='{future}'"
        ))
        .await?;
        assert_eq!(
            correction_entry(&db, &lecturer, &stale).await?["state"],
            json!("stale")
        );
        let err = acknowledge_correction(&db, &stale, &lecturer)
            .await
            .expect_err("expected PT409 acknowledging stale");
        assert!(err.matches("PT409"), "{err}");
        withdraw_correction(&db, &stale, &manager).await?;
        println!("PASS dispute and stale evidence block confirmation and receipts; review history survives withdrawal");

        let current =
            propose_correction(&db, &claim, json!(80), &manager, &random_uuid(), &contract)
                .await?
                .as_str()
                .ok_or_else(|| QaError::new("missing current correction id"))?
                .to_owned();
        acknowledge_correction(&db, &current, &lecturer).await?;
        acknowledge_correction(&db, &current, &lecturer).await?;
        assert_eq!(
            correction_entry(&db, &lecturer, &current).await?["state"],
            json!("acknowledged")
        );

        let err = record_repayment(
            &db,
            &current,
            json!(1),
            &random_uuid(),
            &lecturer,
            DATE,
            "Fictional receipt x",
        )
        .await
        .expect_err("expected 42501 for lecturer recording repayment");
        assert!(err.matches("42501"), "{err}");
        let err = record_repayment(
            &db,
            &current,
            json!(1),
            &random_uuid(),
            &manager,
            "2099-01-01",
            "Fictional receipt x",
        )
        .await
        .expect_err("expected 22023 for future repayment date");
        assert!(err.matches("22023"), "{err}");

        let receipt_key = random_uuid();
        let receipt_ref = format!("Fictional receipt {receipt_key}");
        let (partial_res, replay_res) = tokio::join!(
            record_repayment(
                &db,
                &current,
                json!(20.25),
                &receipt_key,
                &manager,
                DATE,
                &receipt_ref
            ),
            record_repayment(
                &db,
                &current,
                json!(20.25),
                &receipt_key,
                &manager,
                DATE,
                &receipt_ref
            ),
        );
        let partial = partial_res?
            .as_str()
            .ok_or_else(|| QaError::new("missing partial repayment id"))?
            .to_owned();
        let replay = replay_res?
            .as_str()
            .ok_or_else(|| QaError::new("missing replay repayment id"))?
            .to_owned();
        assert_eq!(partial, replay);

        let err = record_repayment(
            &db,
            &current,
            json!(7),
            &random_uuid(),
            &manager,
            DATE,
            &receipt_ref,
        )
        .await
        .expect_err("expected duplicate active repayment reference error");
        assert!(
            err.matches("PT409") && err.matches("Duplicate active repayment reference"),
            "{err}"
        );
        let err = record_repayment(
            &db,
            &current,
            json!(20),
            &receipt_key,
            &manager,
            DATE,
            &receipt_ref,
        )
        .await
        .expect_err("expected 22023 for reused receipt_key with different amount");
        assert!(err.matches("22023"), "{err}");
        let err = withdraw_correction(&db, &current, &manager)
            .await
            .expect_err("expected PT409 withdrawing with recorded repayment");
        assert!(err.matches("PT409"), "{err}");

        let k_race_1 = random_uuid();
        let k_race_2 = random_uuid();
        let ref_race_1 = format!("Fictional receipt {k_race_1}");
        let ref_race_2 = format!("Fictional receipt {k_race_2}");
        let (race_0, race_1) = tokio::join!(
            record_repayment(
                &db,
                &current,
                json!(24.75),
                &k_race_1,
                &manager,
                DATE,
                &ref_race_1
            ),
            record_repayment(
                &db,
                &current,
                json!(24.75),
                &k_race_2,
                &manager,
                DATE,
                &ref_race_2
            ),
        );
        match (&race_0, &race_1) {
            (Ok(_), Err(err)) | (Err(err), Ok(_)) => {
                assert!(err.matches("PT409"), "{err}");
            }
            _ => {
                return Err(QaError::new(format!(
                    "expected 1 fulfilled and 1 rejected repayment race: race_0={race_0:?}, race_1={race_1:?}"
                )));
            }
        }

        let settled = correction_entry(&db, &lecturer, &current).await?;
        assert_eq!(settled["state"], json!("settled"));
        assert_json_eq(&settled["repaid"], &json!(45));
        assert_json_eq(&settled["outstanding"], &json!(0));

        void_repayment(&db, &manager, &partial).await?;
        void_repayment(&db, &manager, &partial).await?;
        let after_void = correction_entry(&db, &lecturer, &current).await?;
        assert_eq!(after_void["state"], json!("acknowledged"));
        assert_json_eq(&after_void["outstanding"], &json!(20.25));
        let voided_repayment = after_void["repayments"]
            .as_array()
            .ok_or_else(|| QaError::new("expected repayments array"))?
            .iter()
            .find(|r| r["id"].as_str() == Some(partial.as_str()))
            .cloned()
            .ok_or_else(|| QaError::new("missing voided repayment"))?;
        let voided_at = voided_repayment["voided_at"]
            .as_str()
            .ok_or_else(|| QaError::new("expected non-null voided_at"))?;
        assert!(!voided_at.is_empty());
        assert_json_eq(&voided_repayment["amount"], &json!(20.25));

        let err = withdraw_correction(&db, &current, &manager)
            .await
            .expect_err("expected PT409 withdrawing after void");
        assert!(err.matches("PT409"), "{err}");

        record_repayment(
            &db,
            &current,
            json!(20.25),
            &random_uuid(),
            &manager,
            DATE,
            &receipt_ref,
        )
        .await?;
        let restored = correction_entry(&db, &lecturer, &current).await?;
        assert_eq!(restored["state"], json!("settled"));
        assert_eq!(restored["repayments"].as_array().map(Vec::len), Some(3));
        let paid_amount: f64 = db
            .sql(&format!("select private.claim_paid_amount('{claim}')"))
            .await?
            .parse()
            .map_err(|e| QaError::new(format!("invalid claim_paid_amount: {e}")))?;
        assert_eq!(paid_amount, 125.0);
        assert_eq!(db.sql(&snapshot_sql).await?, snapshot);
        println!("PASS explicit acknowledge, partial and concurrent repayment cap, additive void/re-entry and byte-identical historic invoice and payments");

        let report = settlement_journal(&db, &manager, DATE, DATE).await?;
        assert_eq!(report["scopes"], json!(["lecturer"]));
        let report_items = report["items"]
            .as_array()
            .ok_or_else(|| QaError::new("expected report items array"))?;
        assert_eq!(report_items.len(), 3);
        assert!(report_items.iter().all(|item| {
            item["subject_id"].as_str() == Some(current.as_str())
                && item["effective_on"].as_str() == Some(DATE)
                && item["reverses_id"].is_null()
        }));
        let partial_item = report_items
            .iter()
            .find(|item| item["id"].as_str() == Some(partial.as_str()))
            .ok_or_else(|| QaError::new("missing partial journal item"))?;
        assert_eq!(partial_item["amount"], json!("20.25"));
        assert_eq!(
            report["totals"],
            json!([{
                "kind": "lecturer_repayment",
                "currency": "AUD",
                "recorded": "65.25",
                "reversed": "0.00",
                "net": "65.25",
            }])
        );

        let void_day = format_utc_millis(parse_ts_ms(voided_at)?)?[..10].to_owned();
        let report_void = settlement_journal(&db, &manager, &void_day, &void_day).await?;
        let void_items = report_void["items"]
            .as_array()
            .ok_or_else(|| QaError::new("expected reportVoid items array"))?;
        assert_eq!(void_items.len(), 1);
        assert_eq!(void_items[0]["id"], json!(partial));
        assert_eq!(void_items[0]["reverses_id"], json!(partial));
        assert_eq!(void_items[0]["reference"], json!(receipt_ref));
        assert_eq!(
            report_void["totals"],
            json!([{
                "kind": "lecturer_repayment",
                "currency": "AUD",
                "recorded": "0.00",
                "reversed": "20.25",
                "net": "-20.25",
            }])
        );
        assert!(!serde_json::to_string(&report_void)?.contains(NOTE));
        assert_json_eq(
            &settlement_journal(&db, &lecturer, DATE, DATE).await?["items"],
            &report["items"],
        );

        db.sql(&format!(
            "delete from public.user_roles where user_id={} and role='management'",
            q(&lecturer)
        ))
        .await?;
        let err = settlement_journal(&db, &lecturer, DATE, DATE)
            .await
            .expect_err("expected 42501 for lecturer after management role removal");
        assert!(err.matches("42501"), "{err}");
        let err = settlement_journal(&db, &outsider, DATE, DATE)
            .await
            .expect_err("expected 42501 for outsider journal");
        assert!(err.matches("42501"), "{err}");
        println!("PASS lecturer receipt dates, later void entries, exact totals and finance-only report");

        Ok(())
    })
    .await
    .expect("db_invoice_series_correction failed");
}
