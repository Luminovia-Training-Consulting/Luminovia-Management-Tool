//! Ported from `scripts/invoice-exception-db-tests.mjs`.
//! Exercise exceptional final invoices on isolated PostgreSQL with fictional contracts.

use serde_json::{Value, json};

use crate::qa::QaError;
use crate::qa::academy::{format_utc_millis, now_ms};
use crate::qa::contracts::assert_zod_schema;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::require_portal_test_mode;
use crate::qa::util::random_uuid;

#[derive(Clone, Copy)]
enum RpcArg<'a> {
    Str(&'a str),
    Num(f64),
    Int(i64),
}

impl<'a> From<&'a str> for RpcArg<'a> {
    fn from(value: &'a str) -> Self {
        Self::Str(value)
    }
}

impl<'a> From<&'a String> for RpcArg<'a> {
    fn from(value: &'a String) -> Self {
        Self::Str(value.as_str())
    }
}

impl From<f64> for RpcArg<'static> {
    fn from(value: f64) -> Self {
        Self::Num(value)
    }
}

impl From<i64> for RpcArg<'static> {
    fn from(value: i64) -> Self {
        Self::Int(value)
    }
}

fn format_rpc_arg(arg: RpcArg<'_>) -> String {
    match arg {
        RpcArg::Str(s) => q(s),
        RpcArg::Num(n) => {
            if n.fract() == 0.0 && n.abs() < (i64::MAX as f64) {
                format!("{}", n as i64)
            } else {
                format!("{n}")
            }
        }
        RpcArg::Int(i) => format!("{i}"),
    }
}

async fn rpc(
    db: &TestDatabase,
    who: &str,
    name: &str,
    args: &[RpcArg<'_>],
) -> Result<Value, QaError> {
    let formatted: Vec<String> = args.iter().copied().map(format_rpc_arg).collect();
    let raw = db
        .actor(
            who,
            &format!("select to_jsonb(public.{name}({}))", formatted.join(",")),
        )
        .await?;
    if raw.trim().is_empty() {
        Ok(Value::Null)
    } else {
        Ok(serde_json::from_str(&raw)?)
    }
}

async fn add_pdf(
    db: &TestDatabase,
    owner: &str,
    kind: &str,
    status: &str,
) -> Result<String, QaError> {
    let document = random_uuid();
    let version = random_uuid();
    let request = random_uuid();
    let hash = "a".repeat(64);
    let obj_path = format!("{owner}/{document}/{version}");
    db.sql(&format!(
        "
          insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)
          values ({doc},{own},{own},'personal',{kind},'Fictional PDF.pdf','application/pdf',100,{st},{req});
          insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,sha256,status)
          values ({ver},{doc},{own},{req},1,{obj},
            'Fictional PDF.pdf','application/pdf',100,{h},{st});
          update public.documents set current_version_id={ver} where id={doc};
        ",
        doc = q(&document),
        own = q(owner),
        kind = q(kind),
        st = q(status),
        req = q(&request),
        ver = q(&version),
        obj = q(&obj_path),
        h = q(&hash),
    ))
    .await?;
    Ok(version)
}

async fn inbox(db: &TestDatabase, who: &str, kind: &str) -> Result<Vec<Value>, QaError> {
    let res = rpc(db, who, "notification_inbox", &[]).await?;
    let items = res["items"]
        .as_array()
        .ok_or_else(|| QaError::new("notification_inbox missing items array"))?;
    Ok(items
        .iter()
        .filter(|item| item.get("kind").and_then(Value::as_str) == Some(kind))
        .cloned()
        .collect())
}

fn parse_accounting_cents(value: &str) -> Result<i128, QaError> {
    let (whole, frac) = value
        .split_once('.')
        .ok_or_else(|| QaError::new(format!("Invalid accounting decimal: {value}")))?;
    if frac.len() != 2 || !frac.bytes().all(|b| b.is_ascii_digit()) {
        return Err(QaError::new(format!("Invalid accounting decimal: {value}")));
    }
    let digits = format!("{whole}{frac}");
    digits
        .parse::<i128>()
        .map_err(|e| QaError::new(format!("Invalid accounting decimal {value}: {e}")))
}

/// Mirrors the Zod `.superRefine()` invariants on `accountingInvoiceSchema`
/// in `src/features/accounting/schema.ts`.
fn assert_accounting_invoice_invariants(record: &Value) -> Result<(), QaError> {
    let total = parse_accounting_cents(
        record["recorded_total"]
            .as_str()
            .ok_or_else(|| QaError::new("recorded_total missing"))?,
    )?;
    let paid = parse_accounting_cents(
        record["paid_total"]
            .as_str()
            .ok_or_else(|| QaError::new("paid_total missing"))?,
    )?;
    let outstanding = parse_accounting_cents(
        record["outstanding_total"]
            .as_str()
            .ok_or_else(|| QaError::new("outstanding_total missing"))?,
    )?;
    let currency = record["currency"]
        .as_str()
        .ok_or_else(|| QaError::new("currency missing"))?;
    let kind = record["kind"]
        .as_str()
        .ok_or_else(|| QaError::new("kind missing"))?;
    let due_on = record["due_on"]
        .as_str()
        .ok_or_else(|| QaError::new("due_on missing"))?;
    let issued_on = record["issued_on"]
        .as_str()
        .ok_or_else(|| QaError::new("issued_on missing"))?;
    let payments = record["payments"]
        .as_array()
        .ok_or_else(|| QaError::new("payments missing"))?;

    let mut sum = 0_i128;
    let mut currency_mismatch = false;
    for p in payments {
        if p.get("currency").and_then(Value::as_str) != Some(currency) {
            currency_mismatch = true;
        }
        let voided = p.get("voided_at").is_some_and(|v| !v.is_null());
        if !voided {
            let amt = parse_accounting_cents(
                p["amount"]
                    .as_str()
                    .ok_or_else(|| QaError::new("payment.amount missing"))?,
            )?;
            let reverses = p.get("reverses_id").is_some_and(|v| !v.is_null());
            sum += if reverses { -amt } else { amt };
        }
    }

    if paid + outstanding != total
        || sum != paid
        || paid > total
        || (kind == "customer_invoice" && due_on < issued_on)
        || currency_mismatch
    {
        return Err(QaError::new(
            "Inconsistent original-currency invoice/payment totals",
        ));
    }
    Ok(())
}

fn parse_accounting_page(val: &Value) -> Result<(), QaError> {
    assert_zod_schema("accountingPageSchema", val)?;
    let items = val["items"]
        .as_array()
        .ok_or_else(|| QaError::new("accountingPageSchema items missing"))?;
    for item in items {
        assert_accounting_invoice_invariants(item)?;
    }
    Ok(())
}

fn parse_accounting_export(val: &Value) -> Result<(), QaError> {
    assert_zod_schema("accountingExportSchema", val)?;
    let invoices = val["invoices"]
        .as_array()
        .ok_or_else(|| QaError::new("accountingExportSchema invoices missing"))?;
    for invoice in invoices {
        assert_accounting_invoice_invariants(invoice)?;
    }
    Ok(())
}

fn assert_rejects<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err("expected SQL/RPC rejection");
    assert!(err.matches(pattern), "expected {pattern}, got {err}");
}

#[tokio::test]
async fn db_invoice_exception() {
    if !require_portal_test_mode("db_invoice_exception") {
        return;
    }

    with_default_test_database("invoice_exception", |db| async move {
        let lecturer = random_uuid();
        let other = random_uuid();
        let finance = random_uuid();
        let contract = random_uuid();
        let alternate = random_uuid();
        let cancelled = random_uuid();
        let partial = random_uuid();
        let cancelled_job = random_uuid();
        let partial_job = random_uuid();
        let partial_released = random_uuid();

        db.sql(&format!(
            "
      insert into auth.users(id,email) values
        ({lecturer},'lecturer@example.invalid'), ({other},'other@example.invalid'),
        ({finance},'finance@example.invalid');
      insert into public.user_roles(user_id,role) values
        ({lecturer},'lecturer'), ({other},'lecturer'),
        ({finance},'management'), ({finance},'lecturer');
      insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms)
      values ({cancelled_job},'Cancelled fixture','Fictional Academy','online','draft',200,200,'EUR','fixed_total','Accepted terms'),
             ({partial_job},'Partial fixture','Fictional Academy','online','filled',400,400,'AUD','fixed_total','Accepted terms');
    ",
            lecturer = q(&lecturer),
            other = q(&other),
            finance = q(&finance),
            cancelled_job = q(&cancelled_job),
            partial_job = q(&partial_job),
        ))
        .await?;

        let contract_file = add_pdf(&db, &lecturer, "contract", "clean").await?;
        let alternate_file = add_pdf(&db, &lecturer, "contract", "clean").await?;
        let invoice_pdf = add_pdf(&db, &lecturer, "invoice", "clean").await?;
        let replacement_pdf = add_pdf(&db, &lecturer, "invoice", "clean").await?;
        let foreign_pdf = add_pdf(&db, &other, "invoice", "clean").await?;
        let blocked_pdf = add_pdf(&db, &lecturer, "invoice", "quarantined").await?;

        let sha = "a".repeat(64);
        db.sql(&format!(
            "
      insert into public.contracts(id,user_id,status,effective_from,version,document_version_id,document_sha256)
      values ({contract},{lecturer},'active',now()-interval '1 year',1,{contract_file},{sha}),
             ({alternate},{lecturer},'active',now()-interval '6 months',2,{alternate_file},{sha});
      insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,status,amount,currency,rate_unit,total_amount,terms,terms_version,contract_id)
      values ({cancelled},{cancelled_job},{lecturer},gen_random_uuid(),'cancelled',200,'EUR','fixed_total',200,'Accepted terms',1,{contract}),
             ({partial},{partial_job},{lecturer},gen_random_uuid(),'confirmed',400,'AUD','fixed_total',400,'Accepted terms',1,null);
      insert into public.job_sessions(job_id,starts_at,ends_at)
      values ({partial_job},now()-interval '5 days',now()-interval '5 days'+interval '1 hour'),
             ({partial_job},now()-interval '4 days',now()-interval '4 days'+interval '1 hour');
      insert into public.assignment_sessions(id,claim_id,lecturer_id,starts_at,ends_at,released_at)
      values (gen_random_uuid(),{partial},{lecturer},now()-interval '5 days',now()-interval '5 days'+interval '1 hour',null),
             ({partial_released},{partial},{lecturer},now()-interval '4 days',now()-interval '4 days'+interval '1 hour',now());
    ",
            contract = q(&contract),
            alternate = q(&alternate),
            lecturer = q(&lecturer),
            contract_file = q(&contract_file),
            alternate_file = q(&alternate_file),
            sha = q(&sha),
            cancelled = q(&cancelled),
            cancelled_job = q(&cancelled_job),
            partial = q(&partial),
            partial_job = q(&partial_job),
            partial_released = q(&partial_released),
        ))
        .await?;

        let req_cancel = random_uuid();
        let cancellation_review_val = rpc(
            &db,
            &lecturer,
            "request_invoice_review",
            &[RpcArg::from(&cancelled), RpcArg::from(&req_cancel)],
        )
        .await?;
        let cancellation_review = cancellation_review_val
            .as_str()
            .ok_or_else(|| QaError::new("cancellation_review must be string"))?
            .to_owned();

        let req_partial = random_uuid();
        let partial_review_val = rpc(
            &db,
            &lecturer,
            "request_invoice_review",
            &[RpcArg::from(&partial), RpcArg::from(&req_partial)],
        )
        .await?;
        let partial_review = partial_review_val
            .as_str()
            .ok_or_else(|| QaError::new("partial_review must be string"))?
            .to_owned();

        let finance_review_kind = "invoice_review_requested";
        let mut actual_hrefs: Vec<String> = inbox(&db, &finance, finance_review_kind)
            .await?
            .into_iter()
            .map(|item| item["href"].as_str().unwrap_or_default().to_owned())
            .collect();
        actual_hrefs.sort();
        let mut expected_hrefs = vec![
            format!("/admin/finance?reviewRequest={cancellation_review}"),
            format!("/admin/finance?reviewRequest={partial_review}"),
        ];
        expected_hrefs.sort();
        assert_eq!(actual_hrefs, expected_hrefs);
        assert_eq!(
            inbox(&db, &lecturer, finance_review_kind).await?,
            Vec::<Value>::new()
        );

        let req_repeat = random_uuid();
        let repeated_cancellation_review = rpc(
            &db,
            &lecturer,
            "request_invoice_review",
            &[RpcArg::from(&cancelled), RpcArg::from(&req_repeat)],
        )
        .await?;
        assert_eq!(repeated_cancellation_review, cancellation_review_val);
        assert_eq!(inbox(&db, &finance, finance_review_kind).await?.len(), 2);

        db.sql(&format!(
            "delete from public.user_roles where user_id={} and role='management'",
            q(&finance)
        ))
        .await?;
        assert_eq!(
            inbox(&db, &finance, finance_review_kind).await?,
            Vec::<Value>::new()
        );
        assert_eq!(
            db.actor(
                &finance,
                "select count(*) from public.notifications where kind='invoice_review_requested'",
            )
            .await?,
            "0"
        );
        db.sql(&format!(
            "insert into public.user_roles(user_id,role) values ({},'management')",
            q(&finance)
        ))
        .await?;

        let pay_due = "2026-10-22";
        let issue = "2026-11-22";
        let note = "Fictional finance team reviewed the delivered units and the deadline.";
        let approve = |request: &str, agreement: &str, amount: f64| {
            let db = db.clone();
            let finance = finance.clone();
            let request = request.to_owned();
            let agreement = agreement.to_owned();
            async move {
                rpc(
                    &db,
                    &finance,
                    "approve_invoice_exception",
                    &[
                        RpcArg::from(&request),
                        RpcArg::from(&agreement),
                        RpcArg::from(amount),
                        RpcArg::from(pay_due),
                        RpcArg::from(note),
                    ],
                )
                .await
            }
        };

        assert_rejects(
            rpc(
                &db,
                &lecturer,
                "invoice_exception_options",
                &[RpcArg::from(&cancellation_review)],
            )
            .await,
            "42501",
        );
        assert_rejects(
            rpc(
                &db,
                &lecturer,
                "approve_invoice_exception",
                &[
                    RpcArg::from(&cancellation_review),
                    RpcArg::from(&contract),
                    RpcArg::from(1_i64),
                    RpcArg::from(pay_due),
                    RpcArg::from(note),
                ],
            )
            .await,
            "42501",
        );
        assert_rejects(
            db.sql("begin; set local role anon; select public.my_invoice_exceptions(); commit;")
                .await,
            "42501",
        );
        assert_eq!(
            rpc(&db, &lecturer, "my_invoice_exceptions", &[]).await?,
            json!([])
        );

        let options = rpc(
            &db,
            &finance,
            "invoice_exception_options",
            &[RpcArg::from(&cancellation_review)],
        )
        .await?;
        let contracts_summary: Vec<Value> = options["contracts"]
            .as_array()
            .ok_or_else(|| QaError::new("options.contracts missing"))?
            .iter()
            .map(|c| json!({ "id": c["id"], "version": c["version"] }))
            .collect();
        assert_eq!(contracts_summary, vec![json!({ "id": contract, "version": 1 })]);
        assert_eq!(options["can_approve"], true);
        assert_eq!(options["maximum_amount"].as_f64(), Some(200.0));

        assert_rejects(approve(&cancellation_review, &alternate, 90.25).await, "22023");
        assert_rejects(approve(&cancellation_review, &contract, 200.01).await, "22023");
        assert_rejects(approve(&cancellation_review, &contract, 0.0).await, "22023");

        let (app0, app1) = tokio::join!(
            approve(&cancellation_review, &contract, 90.25),
            approve(&cancellation_review, &contract, 90.25),
        );
        let app0 = app0?;
        let app1 = app1?;
        assert_eq!(app0, app1);
        let cancel_approval = app0
            .as_str()
            .ok_or_else(|| QaError::new("cancel_approval must be string"))?
            .to_owned();

        assert_rejects(
            rpc(&db, &lecturer, "finance_pending_invoice_exceptions", &[]).await,
            "42501",
        );
        let waiting = || rpc(&db, &finance, "finance_pending_invoice_exceptions", &[]);
        let waiting_summary: Vec<Value> = waiting()
            .await?
            .as_array()
            .ok_or_else(|| QaError::new("waiting must be array"))?
            .iter()
            .map(|r| json!({ "request_id": r["request_id"], "title": r["title"] }))
            .collect();
        assert_eq!(
            waiting_summary,
            vec![json!({ "request_id": cancellation_review, "title": "Cancelled fixture" })]
        );

        let available_kind = "invoice_exception_available";
        let revoked_kind = "invoice_exception_revoked";
        assert_eq!(inbox(&db, &finance, finance_review_kind).await?.len(), 1);
        let lecturer_approvals = inbox(&db, &lecturer, available_kind).await?;
        assert_eq!(lecturer_approvals.len(), 1);
        assert_eq!(lecturer_approvals[0]["href"], "/finance");
        assert_eq!(lecturer_approvals[0]["title"], "");
        assert_eq!(
            inbox(&db, &other, available_kind).await?,
            Vec::<Value>::new()
        );
        assert_eq!(
            inbox(&db, &finance, available_kind).await?,
            Vec::<Value>::new()
        );
        assert_eq!(db.sql("select count(*) from public.invoices").await?, "0");
        assert_eq!(
            db.sql("select count(*) from public.payment_records").await?,
            "0"
        );

        let available = rpc(&db, &lecturer, "my_invoice_exceptions", &[]).await?;
        let available_arr = available
            .as_array()
            .ok_or_else(|| QaError::new("available must be array"))?;
        assert_eq!(available_arr.len(), 1);
        let mut first_available = available_arr[0].clone();
        first_available
            .as_object_mut()
            .ok_or_else(|| QaError::new("available[0] must be object"))?
            .remove("approved_at");
        assert_eq!(
            first_available,
            json!({
                "id": cancel_approval,
                "claim_id": cancelled,
                "title": "Cancelled fixture",
                "contract_version": 1,
                "amount": 90.25,
                "currency": "EUR",
                "due_on": pay_due,
            })
        );
        assert_eq!(
            rpc(&db, &other, "my_invoice_exceptions", &[]).await?,
            json!([])
        );

        let r1 = random_uuid();
        assert_rejects(
            rpc(
                &db,
                &other,
                "submit_exception_invoice",
                &[
                    RpcArg::from(&cancel_approval),
                    RpcArg::from("OTHER-1"),
                    RpcArg::from(&foreign_pdf),
                    RpcArg::from(issue),
                    RpcArg::from(&r1),
                ],
            )
            .await,
            "42501",
        );
        let r2 = random_uuid();
        assert_rejects(
            rpc(
                &db,
                &lecturer,
                "submit_exception_invoice",
                &[
                    RpcArg::from(&cancel_approval),
                    RpcArg::from("FOREIGN-PDF"),
                    RpcArg::from(&foreign_pdf),
                    RpcArg::from(issue),
                    RpcArg::from(&r2),
                ],
            )
            .await,
            "42501",
        );
        let r3 = random_uuid();
        assert_rejects(
            rpc(
                &db,
                &lecturer,
                "submit_exception_invoice",
                &[
                    RpcArg::from(&cancel_approval),
                    RpcArg::from("UNSCANNED-PDF"),
                    RpcArg::from(&blocked_pdf),
                    RpcArg::from(issue),
                    RpcArg::from(&r3),
                ],
            )
            .await,
            "42501",
        );

        let submit_idem = random_uuid();
        let submit_args = [
            RpcArg::from(&cancel_approval),
            RpcArg::from("EXCEPTION-1"),
            RpcArg::from(&invoice_pdf),
            RpcArg::from(issue),
            RpcArg::from(&submit_idem),
        ];
        let (created0, created1) = tokio::join!(
            rpc(&db, &lecturer, "submit_exception_invoice", &submit_args),
            rpc(&db, &lecturer, "submit_exception_invoice", &submit_args),
        );
        let created0 = created0?;
        let created1 = created1?;
        assert_eq!(created0, created1);
        let invoice = created0
            .as_str()
            .ok_or_else(|| QaError::new("invoice must be string"))?
            .to_owned();

        let owner_invoice_path = format!("/finance?invoice={invoice}");
        let submitted_receipts = inbox(&db, &lecturer, "invoice_submitted").await?;
        let submitted_receipt = submitted_receipts
            .first()
            .ok_or_else(|| QaError::new("missing invoice_submitted receipt"))?;
        assert_eq!(submitted_receipt["href"], owner_invoice_path);
        assert_eq!(submitted_receipt["title"], "EXCEPTION-1");

        let submitted_review_kind = "invoice_received_for_review";
        let submitted_reviews: Vec<Value> = inbox(&db, &finance, submitted_review_kind)
            .await?
            .into_iter()
            .map(|r| json!({ "href": r["href"], "title": r["title"] }))
            .collect();
        assert_eq!(
            submitted_reviews,
            vec![json!({
                "href": format!("/admin/finance?reviewInvoice={invoice}"),
                "title": "",
            })]
        );
        assert_eq!(
            inbox(&db, &lecturer, submitted_review_kind).await?,
            Vec::<Value>::new()
        );
        assert_eq!(
            inbox(&db, &other, submitted_review_kind).await?,
            Vec::<Value>::new()
        );

        let r4 = random_uuid();
        assert_rejects(
            rpc(
                &db,
                &lecturer,
                "submit_exception_invoice",
                &[
                    RpcArg::from(&cancel_approval),
                    RpcArg::from("EXCEPTION-2"),
                    RpcArg::from(&invoice_pdf),
                    RpcArg::from(issue),
                    RpcArg::from(&r4),
                ],
            )
            .await,
            "PT409",
        );
        assert_rejects(
            rpc(
                &db,
                &lecturer,
                "submit_exception_invoice",
                &[
                    RpcArg::from(&cancel_approval),
                    RpcArg::from("IDEMPOTENCY-CONFLICT"),
                    RpcArg::from(&invoice_pdf),
                    RpcArg::from(issue),
                    RpcArg::from(&submit_idem),
                ],
            )
            .await,
            "22023",
        );
        assert_eq!(waiting().await?, json!([]));
        assert_eq!(
            inbox(&db, &lecturer, available_kind).await?,
            Vec::<Value>::new()
        );
        assert_rejects(
            rpc(
                &db,
                &finance,
                "revoke_invoice_exception",
                &[
                    RpcArg::from(&cancel_approval),
                    RpcArg::from("An invoice blocks a revocation."),
                ],
            )
            .await,
            "PT409",
        );
        assert_eq!(
            db.sql(&format!(
                "select total_amount||'|'||currency||'|'||due_on from public.invoices where id={}",
                q(&invoice)
            ))
            .await?,
            "90.25|EUR|2026-10-22"
        );

        let projection = rpc(&db, &lecturer, "accounting_invoices", &[]).await?;
        parse_accounting_page(&projection)?;
        let projected_item = projection["items"]
            .as_array()
            .and_then(|items| items.iter().find(|item| item["id"].as_str() == Some(&invoice)))
            .ok_or_else(|| QaError::new("invoice missing from accounting_invoices"))?;
        assert_eq!(projected_item["due_on"], pay_due);

        let exported = db
            .actor(
                &lecturer,
                &format!(
                    "select public.create_accounting_export('own', array[{}]::uuid[], {})",
                    q(&invoice),
                    q(&random_uuid()),
                ),
            )
            .await?;
        let archive: Value = serde_json::from_str(&exported)?;
        parse_accounting_export(&archive)?;
        assert_eq!(archive["invoices"][0]["due_on"], pay_due);
        assert_eq!(archive["invoices"][0]["issued_on"], issue);

        assert_eq!(
            db.sql(&format!(
                "select total_amount from public.job_claims where id={}",
                q(&cancelled)
            ))
            .await?,
            "200.00"
        );
        assert_eq!(
            rpc(&db, &lecturer, "my_invoice_exceptions", &[]).await?,
            json!([])
        );
        rpc(
            &db,
            &finance,
            "review_invoice",
            &[
                RpcArg::from(&invoice),
                RpcArg::from("approved"),
                RpcArg::from("Reviewed the exceptional PDF."),
            ],
        )
        .await?;
        let approval_receipts = inbox(&db, &lecturer, "invoice_approved").await?;
        let approval_receipt = approval_receipts
            .first()
            .ok_or_else(|| QaError::new("missing invoice_approved receipt"))?;
        assert_eq!(approval_receipt["href"], owner_invoice_path);
        assert_eq!(
            inbox(&db, &finance, submitted_review_kind).await?,
            Vec::<Value>::new()
        );

        let paid_at = format_utc_millis(now_ms())?;
        let pay_req = random_uuid();
        rpc(
            &db,
            &finance,
            "record_invoice_payment",
            &[
                RpcArg::from(&invoice),
                RpcArg::from(20_i64),
                RpcArg::from(&paid_at),
                RpcArg::from(""),
                RpcArg::from(&pay_req),
            ],
        )
        .await?;
        let payment_receipts = inbox(&db, &lecturer, "payment_received").await?;
        let payment_receipt = payment_receipts
            .first()
            .ok_or_else(|| QaError::new("missing payment_received receipt"))?;
        assert_eq!(payment_receipt["href"], owner_invoice_path);
        assert_eq!(
            inbox(&db, &other, "payment_received").await?,
            Vec::<Value>::new()
        );
        assert_eq!(
            inbox(&db, &finance, "payment_received").await?,
            Vec::<Value>::new()
        );
        let paid_amount: f64 = db
            .sql(&format!(
                "select private.claim_paid_amount({})",
                q(&cancelled)
            ))
            .await?
            .trim()
            .parse()
            .map_err(|e| QaError::new(format!("parse claim_paid_amount: {e}")))?;
        assert!((paid_amount - 20.0).abs() < f64::EPSILON);
        assert_eq!(
            db.actor(
                &lecturer,
                &format!(
                    "select total_amount||'|'||stage from public.finance_earnings(false) where claim_id={}",
                    q(&cancelled)
                ),
            )
            .await?,
            "90.25|invoiced"
        );
        println!(
            "PASS cancelled settlement, executed contract scope, format-validated PDF, concurrent retries and exact due date, partial payment"
        );

        let partial_options = rpc(
            &db,
            &finance,
            "invoice_exception_options",
            &[RpcArg::from(&partial_review)],
        )
        .await?;
        let partial_contract_ids: Vec<String> = partial_options["contracts"]
            .as_array()
            .ok_or_else(|| QaError::new("partial_options.contracts missing"))?
            .iter()
            .map(|c| c["id"].as_str().unwrap_or_default().to_owned())
            .collect();
        assert_eq!(partial_contract_ids, vec![alternate.clone(), contract]);

        let stale_approval = approve(&partial_review, &alternate, 140.0)
            .await?
            .as_str()
            .ok_or_else(|| QaError::new("stale_approval must be string"))?
            .to_owned();
        db.sql(&format!(
            "update public.assignment_sessions set released_at=released_at+interval '1 minute' where id={}",
            q(&partial_released)
        ))
        .await?;
        assert_eq!(
            rpc(&db, &lecturer, "my_invoice_exceptions", &[]).await?,
            json!([])
        );
        let r5 = random_uuid();
        assert_rejects(
            rpc(
                &db,
                &lecturer,
                "submit_exception_invoice",
                &[
                    RpcArg::from(&stale_approval),
                    RpcArg::from("STALE-1"),
                    RpcArg::from(&replacement_pdf),
                    RpcArg::from(issue),
                    RpcArg::from(&r5),
                ],
            )
            .await,
            "PT409",
        );
        rpc(
            &db,
            &finance,
            "revoke_invoice_exception",
            &[
                RpcArg::from(&stale_approval),
                RpcArg::from("Updated assignment evidence has to be reviewed."),
            ],
        )
        .await?;
        assert_eq!(waiting().await?, json!([]));
        assert_eq!(inbox(&db, &finance, finance_review_kind).await?.len(), 1);
        assert_eq!(
            inbox(&db, &lecturer, available_kind).await?,
            Vec::<Value>::new()
        );
        assert_eq!(inbox(&db, &lecturer, revoked_kind).await?.len(), 1);
        assert_eq!(
            inbox(&db, &other, revoked_kind).await?,
            Vec::<Value>::new()
        );

        let partial_approval = approve(&partial_review, &alternate, 160.5)
            .await?
            .as_str()
            .ok_or_else(|| QaError::new("partial_approval must be string"))?
            .to_owned();
        let r6 = random_uuid();
        let first = rpc(
            &db,
            &lecturer,
            "submit_exception_invoice",
            &[
                RpcArg::from(&partial_approval),
                RpcArg::from("PARTIAL-1"),
                RpcArg::from(&replacement_pdf),
                RpcArg::from(issue),
                RpcArg::from(&r6),
            ],
        )
        .await?
        .as_str()
        .ok_or_else(|| QaError::new("first must be string"))?
        .to_owned();
        rpc(
            &db,
            &finance,
            "review_invoice",
            &[
                RpcArg::from(&first),
                RpcArg::from("rejected"),
                RpcArg::from("A corrected PDF is required."),
            ],
        )
        .await?;
        let r7 = random_uuid();
        let corrected = rpc(
            &db,
            &lecturer,
            "submit_exception_invoice",
            &[
                RpcArg::from(&partial_approval),
                RpcArg::from("PARTIAL-2"),
                RpcArg::from(&replacement_pdf),
                RpcArg::from(issue),
                RpcArg::from(&r7),
            ],
        )
        .await?
        .as_str()
        .ok_or_else(|| QaError::new("corrected must be string"))?
        .to_owned();
        assert_ne!(first, corrected);
        assert_eq!(
            db.sql(&format!(
                "select total_amount||'|'||currency from public.invoices where id={}",
                q(&corrected)
            ))
            .await?,
            "160.50|AUD"
        );
        rpc(
            &db,
            &finance,
            "review_invoice",
            &[
                RpcArg::from(&corrected),
                RpcArg::from("rejected"),
                RpcArg::from("Approval must be reconsidered."),
            ],
        )
        .await?;
        rpc(
            &db,
            &finance,
            "revoke_invoice_exception",
            &[
                RpcArg::from(&partial_approval),
                RpcArg::from("The underlying terms must be checked again."),
            ],
        )
        .await?;
        assert_rejects(
            rpc(
                &db,
                &finance,
                "review_invoice",
                &[
                    RpcArg::from(&first),
                    RpcArg::from("approved"),
                    RpcArg::from("Cannot reactivate revoked approval."),
                ],
            )
            .await,
            "PT409",
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.invoice_exception_approvals where claim_id={}",
                q(&partial)
            ))
            .await?,
            "2"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.invoice_items where claim_id={} and active",
                q(&partial)
            ))
            .await?,
            "0"
        );
        assert_eq!(
            db.sql("select count(*) from public.audit_events where action='invoice.exception_approved'")
                .await?,
            "3"
        );
        println!(
            "PASS partial settlement, changed-source block, finance correction and retained history after revocation"
        );
        Ok(())
    })
    .await
    .expect("db_invoice_exception failed");
}
