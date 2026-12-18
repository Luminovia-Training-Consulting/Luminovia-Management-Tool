//! Ported from `scripts/invoice-correction-notifications-db-tests.mjs`.
//! Correction inbox events use current, independent staff and the assigned lecturer.

use std::sync::Arc;

use serde_json::Value;

use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;
use crate::qa::{QaError, require_portal_test_mode};

enum RpcArg<'a> {
    Text(&'a str),
    Num(&'a str),
}

async fn rpc(
    db: &TestDatabase,
    who: &str,
    name: &str,
    args: &[RpcArg<'_>],
) -> Result<Value, QaError> {
    let rendered = args
        .iter()
        .map(|arg| match arg {
            RpcArg::Text(s) => q(s),
            RpcArg::Num(n) => (*n).to_owned(),
        })
        .collect::<Vec<_>>()
        .join(",");
    let result = db
        .actor(who, &format!("select to_jsonb(public.{name}({rendered}))"))
        .await?;
    if result.is_empty() {
        Ok(Value::Null)
    } else {
        Ok(serde_json::from_str(&result)?)
    }
}

async fn inbox(db: &TestDatabase, who: &str, action: &str) -> Result<Vec<Value>, QaError> {
    let payload = rpc(db, who, "notification_inbox", &[]).await?;
    let expected_kind = format!("invoice_correction_{action}");
    let items = payload["items"]
        .as_array()
        .ok_or_else(|| QaError::new("notification_inbox missing items array"))?;
    Ok(items
        .iter()
        .filter(|item| item["kind"].as_str() == Some(expected_kind.as_str()))
        .cloned()
        .collect())
}

async fn raw_count(db: &TestDatabase, who: &str, action: &str) -> Result<i64, QaError> {
    let raw = db
        .actor(
            who,
            &format!(
                "select count(*) from public.notifications where kind = 'invoice_correction_{action}'"
            ),
        )
        .await?;
    raw.trim()
        .parse()
        .map_err(|e| QaError::new(format!("Invalid count '{raw}': {e}")))
}

fn validate_notice(item: &Value, href: &str) -> Result<(), QaError> {
    assert_eq!(item["href"].as_str(), Some(href));
    assert_eq!(item["title"].as_str(), Some(""));
    let obj = item
        .as_object()
        .ok_or_else(|| QaError::new("notification item must be an object"))?;
    let mut keys: Vec<&str> = obj.keys().map(String::as_str).collect();
    keys.sort();
    assert_eq!(
        keys,
        vec!["created_at", "href", "id", "kind", "read_at", "title"]
    );
    let serialized = serde_json::to_string(item)?;
    assert!(!serialized.contains("Fictional"));
    Ok(())
}

#[tokio::test]
async fn db_invoice_correction_notifications() {
    if !require_portal_test_mode("db_invoice_correction_notifications") {
        return;
    }

    with_default_test_database("invoice_correction_inbox", |db: Arc<TestDatabase>| async move {
        let lecturer = random_uuid();
        let finance = random_uuid();
        let second_finance = random_uuid();
        let peer = random_uuid();
        let inactive = random_uuid();
        let claim = random_uuid();
        let job = random_uuid();
        let contract = random_uuid();
        let session = random_uuid();
        let document = random_uuid();
        let version = random_uuid();
        let client_id = random_uuid();
        let earning = random_uuid();
        let invoice = random_uuid();

        let note = "Fictional confidential adjudication and reference text.";
        let due = "2027-01-07";
        let received = "2024-01-07";
        let doc_sha = "c".repeat(64);

        db.sql(&format!(
            "
    insert into auth.users(id,email) values
      ('{lecturer}','correction-inbox-lecturer@example.invalid'),
      ('{finance}','correction-inbox-finance@example.invalid'),
      ('{second_finance}','correction-inbox-other-finance@example.invalid'),
      ('{peer}','correction-inbox-peer@example.invalid'),
      ('{inactive}','correction-inbox-disabled@example.invalid');
    insert into public.user_roles(user_id,role) values
      ('{lecturer}','lecturer'),('{lecturer}','management'),('{finance}','management'),
      ('{second_finance}','admin'),('{second_finance}','management'),
      ('{inactive}','admin'),('{peer}','lecturer');
    update public.profiles set active=false where id='{inactive}';
    insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)
      values ('{document}','{lecturer}','{lecturer}','personal','contract','Fictional.pdf','application/pdf',100,'clean','{client_id}');
    insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,sha256,status)
      values ('{version}','{document}','{lecturer}','{client_id}',1,'{lecturer}/{document}/{version}',
      'Fictional.pdf','application/pdf',100,'{doc_sha}','clean');
    update public.documents set current_version_id='{version}' where id='{document}';
    insert into public.contracts(id,user_id,status,effective_from,version,document_version_id,document_sha256)
      values ('{contract}','{lecturer}','active',now()-interval '1 year',1,'{version}','{doc_sha}');
    insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms)
      values ('{job}','Fictional private case','Fictional private customer','online','filled',125,125,'EUR','fixed_total','Fictional terms');
    insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,status,amount,currency,rate_unit,total_amount,terms,terms_version,contract_id)
      values ('{claim}','{job}','{lecturer}',gen_random_uuid(),'confirmed',125,'EUR','fixed_total',125,'Fictional terms',1,'{contract}');
    insert into public.job_sessions(job_id,starts_at,ends_at)
      values ('{job}',now()-interval '4 days',now()-interval '4 days'+interval '1 hour');
    insert into public.assignment_sessions(id,claim_id,lecturer_id,starts_at,ends_at)
      values ('{session}','{claim}','{lecturer}',now()-interval '4 days',now()-interval '4 days'+interval '1 hour');
    insert into private.invoice_series_approvals(id,claim_id,contract_id,contract_version,kind,currency,gross_amount,credit_amount,due_on,basis,note,approved_by,client_id)
      values ('{earning}','{claim}','{contract}',1,'interim','EUR',80,0,'{due}',
        private.invoice_exception_basis('{claim}'),'{note}','{finance}',gen_random_uuid());
    insert into public.invoices(id,user_id,number,issued_on,due_on,currency,total_amount,document_version_id,client_id,series_approval_id,status)
      values ('{invoice}','{lecturer}','Fictional private invoice','{received}','{due}','EUR',80,'{version}',gen_random_uuid(),'{earning}','paid');
    insert into public.invoice_items(invoice_id,claim_id,interim) values ('{invoice}','{claim}',true);
    insert into public.payment_records(invoice_id,amount,currency,paid_at,reference,recorded_by,client_id)
      values ('{invoice}',80,'EUR','{received}','Fictional private payment','{finance}',gen_random_uuid());
    update private.delivery_preferences set email_enabled=true where user_id in ('{lecturer}','{finance}','{second_finance}');
  "
        ))
        .await?;

        let own_href = |correction: &str| format!("/finance#correction-{correction}");
        let finance_href = format!("/finance?series={claim}");

        let propose = |key: &str| {
            let db = Arc::clone(&db);
            let finance = finance.clone();
            let claim = claim.clone();
            let contract = contract.clone();
            let key = key.to_owned();
            async move {
                let val = rpc(
                    &db,
                    &finance,
                    "propose_invoice_series_correction",
                    &[
                        RpcArg::Text(&claim),
                        RpcArg::Text(&contract),
                        RpcArg::Num("30.25"),
                        RpcArg::Text(due),
                        RpcArg::Text(note),
                        RpcArg::Text(&key),
                    ],
                )
                .await?;
                val.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| QaError::new("expected correction uuid string"))
            }
        };
        let withdraw = |correction: &str| {
            let db = Arc::clone(&db);
            let finance = finance.clone();
            let correction = correction.to_owned();
            async move {
                rpc(
                    &db,
                    &finance,
                    "withdraw_invoice_series_correction",
                    &[RpcArg::Text(&correction), RpcArg::Text(note)],
                )
                .await
            }
        };
        let record = |correction: &str, amount: &str, ref_text: &str, key: &str| {
            let db = Arc::clone(&db);
            let finance = finance.clone();
            let correction = correction.to_owned();
            let amount = amount.to_owned();
            let ref_text = ref_text.to_owned();
            let key = key.to_owned();
            async move {
                let val = rpc(
                    &db,
                    &finance,
                    "record_invoice_series_repayment",
                    &[
                        RpcArg::Text(&correction),
                        RpcArg::Num(&amount),
                        RpcArg::Text(received),
                        RpcArg::Text(&ref_text),
                        RpcArg::Text(&key),
                    ],
                )
                .await?;
                val.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| QaError::new("expected repayment uuid string"))
            }
        };

        let first_key = random_uuid();
        let (disputed_res, retry_res) = tokio::join!(propose(&first_key), propose(&first_key));
        let disputed = disputed_res?;
        let retry = retry_res?;
        assert_eq!(disputed, retry);

        let proposed_rows = inbox(&db, &lecturer, "proposed").await?;
        assert_eq!(proposed_rows.len(), 1);
        validate_notice(&proposed_rows[0], &own_href(&disputed))?;
        for other in [&finance, &second_finance, &peer] {
            assert_eq!(inbox(&db, other, "proposed").await?, Vec::<Value>::new());
            assert_eq!(raw_count(&db, other, "proposed").await?, 0);
        }

        rpc(
            &db,
            &lecturer,
            "dispute_invoice_series_correction",
            &[RpcArg::Text(&disputed), RpcArg::Text(note)],
        )
        .await?;
        rpc(
            &db,
            &lecturer,
            "dispute_invoice_series_correction",
            &[RpcArg::Text(&disputed), RpcArg::Text(note)],
        )
        .await?;

        assert_eq!(inbox(&db, &lecturer, "proposed").await?, Vec::<Value>::new());
        assert_eq!(raw_count(&db, &lecturer, "proposed").await?, 0);
        for recipient in [&finance, &second_finance] {
            let rows = inbox(&db, recipient, "disputed").await?;
            assert_eq!(rows.len(), 1);
            validate_notice(&rows[0], &finance_href)?;
        }
        assert_eq!(raw_count(&db, &lecturer, "disputed").await?, 0);
        assert_eq!(raw_count(&db, &peer, "disputed").await?, 0);
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.notifications where kind='invoice_correction_disputed' and user_id='{inactive}'"
            ))
            .await?,
            "0"
        );

        withdraw(&disputed).await?;
        withdraw(&disputed).await?;
        assert_eq!(inbox(&db, &finance, "disputed").await?, Vec::<Value>::new());
        assert_eq!(raw_count(&db, &second_finance, "disputed").await?, 0);
        let withdrawn_rows = inbox(&db, &lecturer, "withdrawn").await?;
        assert_eq!(withdrawn_rows.len(), 1);
        validate_notice(&withdrawn_rows[0], &own_href(&disputed))?;
        println!(
            "PASS proposal, independent finance dispute, withdrawal, exact recipients, private links, and transactional retry"
        );

        let stale = propose(&random_uuid()).await?;
        db.sql(&format!(
            "update public.assignment_sessions set ends_at=ends_at+interval '10 minutes' where id='{session}'"
        ))
        .await?;
        assert_eq!(raw_count(&db, &lecturer, "proposed").await?, 0);
        assert_eq!(inbox(&db, &lecturer, "proposed").await?, Vec::<Value>::new());
        withdraw(&stale).await?;

        let acknowledged = propose(&random_uuid()).await?;
        rpc(
            &db,
            &lecturer,
            "acknowledge_invoice_series_correction",
            &[RpcArg::Text(&acknowledged)],
        )
        .await?;
        rpc(
            &db,
            &lecturer,
            "acknowledge_invoice_series_correction",
            &[RpcArg::Text(&acknowledged)],
        )
        .await?;

        let finance_ack = inbox(&db, &finance, "acknowledged").await?;
        assert_eq!(finance_ack.len(), 1);
        validate_notice(&finance_ack[0], &finance_href)?;
        assert_eq!(inbox(&db, &second_finance, "acknowledged").await?.len(), 1);
        assert_eq!(
            inbox(&db, &lecturer, "acknowledged").await?,
            Vec::<Value>::new()
        );
        db.sql(&format!(
            "delete from public.user_roles where user_id='{second_finance}'; insert into public.user_roles(user_id,role) values ('{second_finance}','lecturer')"
        ))
        .await?;
        assert_eq!(raw_count(&db, &second_finance, "acknowledged").await?, 0);
        assert_eq!(
            inbox(&db, &second_finance, "acknowledged").await?,
            Vec::<Value>::new()
        );
        println!(
            "PASS stale proposals, completed confirmations, and current finance role hide obsolete inbox and Realtime rows"
        );

        let receipt_key = random_uuid();
        let first_receipt =
            record(&acknowledged, "19.75", "Hidden reference A", &receipt_key).await?;
        assert_eq!(
            record(&acknowledged, "19.75", "Hidden reference A", &receipt_key).await?,
            first_receipt
        );
        record(
            &acknowledged,
            "30",
            "Hidden reference B",
            &random_uuid(),
        )
        .await?;

        let receipts = inbox(&db, &lecturer, "repayment_recorded").await?;
        assert_eq!(receipts.len(), 2);
        for item in &receipts {
            validate_notice(item, &own_href(&acknowledged))?;
        }
        assert_eq!(
            inbox(&db, &peer, "repayment_recorded").await?,
            Vec::<Value>::new()
        );
        assert_eq!(
            inbox(&db, &finance, "repayment_recorded").await?,
            Vec::<Value>::new()
        );

        rpc(
            &db,
            &finance,
            "void_invoice_series_repayment",
            &[RpcArg::Text(&first_receipt), RpcArg::Text(note)],
        )
        .await?;
        rpc(
            &db,
            &finance,
            "void_invoice_series_repayment",
            &[RpcArg::Text(&first_receipt), RpcArg::Text(note)],
        )
        .await?;

        assert_eq!(raw_count(&db, &lecturer, "repayment_recorded").await?, 1);
        let voided = inbox(&db, &lecturer, "repayment_voided").await?;
        assert_eq!(voided.len(), 1);
        validate_notice(&voided[0], &own_href(&acknowledged))?;
        assert_eq!(
            inbox(&db, &finance, "repayment_voided").await?,
            Vec::<Value>::new()
        );
        assert_eq!(
            db.sql(
                "
    select count(*) from public.notifications n where left(n.kind,19)='invoice_correction_'
      and (exists (select from private.notification_email_outbox e where e.notification_id=n.id)
      or exists (select from private.notification_push_outbox p where p.notification_id=n.id))
  "
            )
            .await?,
            "0"
        );
        db.sql(&format!(
            "delete from public.user_roles where user_id='{lecturer}' and role='lecturer'"
        ))
        .await?;
        assert_eq!(raw_count(&db, &lecturer, "repayment_recorded").await?, 0);
        assert_eq!(
            inbox(&db, &lecturer, "repayment_voided").await?,
            Vec::<Value>::new()
        );
        println!(
            "PASS recorded and voided repayments produce individual opaque in-app receipts and obey role revocation"
        );
        Ok(())
    })
    .await
    .expect("db_invoice_correction_notifications failed");
}
