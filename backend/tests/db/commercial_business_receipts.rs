//! Ported from `scripts/commercial-business-receipts-db-tests.mjs`.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::academy::{format_utc_millis, now_ms};
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::takeover::takeover_lecturer_fixtures;
use crate::qa::util::{random_uuid, seed_accounting_evidence_document};

fn assert_rejected_both<T: std::fmt::Debug>(res: Result<T, QaError>, code: &str, fragment: &str) {
    let err = res.expect_err(&format!("expected failure matching {code} / {fragment}"));
    assert!(
        err.matches(code) && err.matches(fragment),
        "expected {code} and {fragment}, got {err}"
    );
}

fn assert_rejected<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching {pattern}"));
    assert!(err.matches(pattern), "expected {pattern}, got {err}");
}

async fn rpc_tz(
    db: &TestDatabase,
    who: &str,
    name: &str,
    args: &[String],
    zone: &str,
) -> Result<Value, QaError> {
    db.actor_json(
        who,
        &format!(
            "set local timezone={}; select to_jsonb(public.{name}({}))",
            q(zone),
            args.join(",")
        ),
    )
    .await
}

async fn rpc(db: &TestDatabase, who: &str, name: &str, args: &[String]) -> Result<Value, QaError> {
    rpc_tz(db, who, name, args, "UTC").await
}

async fn pdf(db: &TestDatabase, owner: &str) -> Result<String, QaError> {
    let seed = seed_accounting_evidence_document(db, owner, "clean", None).await?;
    Ok(seed.version)
}

async fn offer_for(db: &TestDatabase, who: &str, job: &str) -> Result<Value, QaError> {
    let offers = rpc(db, who, "job_offers", &[]).await?;
    let offer = offers
        .as_array()
        .expect("job_offers array")
        .iter()
        .find(|row| row["id"] == job)
        .cloned()
        .expect("matching job offer");
    Ok(offer)
}

async fn claim(db: &TestDatabase, who: &str, job: &str) -> Result<String, QaError> {
    let offer = offer_for(db, who, job).await?;
    let terms_version = offer["terms_version"]
        .as_i64()
        .expect("offer.terms_version")
        .to_string();
    let result = rpc(
        db,
        who,
        "claim_job",
        &[q(job), q(&random_uuid()), terms_version],
    )
    .await?;
    assert_eq!(result["status"], "confirmed");
    Ok(result["claim_id"]
        .as_str()
        .expect("claim_id string")
        .to_owned())
}

async fn cancel(db: &TestDatabase, finance: &str, claim_id: &str) -> Result<Value, QaError> {
    rpc(
        db,
        finance,
        "cancel_job_assignment",
        &[
            q(claim_id),
            q("Fictional staffing change before delivery"),
            q(&random_uuid()),
        ],
    )
    .await
}

async fn invoice_args(
    db: &TestDatabase,
    finance: &str,
    claim_ids: &[&str],
    number: &str,
) -> Result<Vec<String>, QaError> {
    let evidence = pdf(db, finance).await?;
    let difference_reason = if claim_ids.len() == 1 {
        ""
    } else {
        "Fictional grouped invoice"
    };
    let payload = json!({
        "claim_ids": claim_ids,
        "number": number,
        "issued_on": "2020-02-01",
        "due_on": "2020-03-01",
        "currency": "EUR",
        "total_amount": "100.00",
        "document_version_id": evidence,
        "difference_reason": difference_reason,
    })
    .to_string();
    Ok(vec![q(&payload), q(&random_uuid())])
}

#[tokio::test]
async fn db_commercial_business_receipts() {
    if !qa::require_portal_test_mode("db_commercial_business_receipts") {
        return;
    }

    with_default_test_database("commercial_business_receipts", |db| async move {
        let finance = random_uuid();
        let second_finance = random_uuid();
        let teacher = random_uuid();
        let customer = random_uuid();
        let org = random_uuid();

        let accounts = [
            (&finance, "admin"),
            (&second_finance, "admin"),
            (&teacher, "lecturer"),
            (&customer, "client"),
        ];
        let users_vals = accounts
            .iter()
            .map(|(id, _)| format!("({},{})", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        let roles_vals = accounts
            .iter()
            .map(|(id, role)| format!("({},{})", q(id), q(role)))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "
    insert into auth.users(id,email) values {users_vals};
    insert into public.user_roles(user_id,role) values {roles_vals};
    insert into public.organisations(id,name) values({},'Fictional settlement customer');
    insert into public.client_organisation_memberships(user_id,organisation_id) values ({},{});
  ",
            q(&org),
            q(&customer),
            q(&org),
        ))
        .await?;

        let successor = random_uuid();
        db.sql(&format!(
            "insert into auth.users(id,email) values({},'successor@example.invalid');
    insert into public.user_roles(user_id,role) values({},'lecturer')",
            q(&successor),
            q(&successor),
        ))
        .await?;
        takeover_lecturer_fixtures(&db, &[&teacher, &successor], true).await?;
        rpc(
            &db,
            &finance,
            "configure_compensation_policy",
            &["50".to_owned(), "75".to_owned(), "0".to_owned()],
        )
        .await?;

        let base_day_ms = (now_ms() + 21 * 86_400_000) / 86_400_000 * 86_400_000;
        let start_ms = base_day_ms + 10 * 3_600_000;
        let end_ms = start_ms + 3_600_000;
        let start_iso = format_utc_millis(start_ms)?;
        let end_iso = format_utc_millis(end_ms)?;

        let draft = json!({
            "title": "Fictional 1-block original order",
            "description": "Fictional delivery",
            "delivery_type": "online",
            "location": "",
            "time_zone": "Europe/Berlin",
            "gross_amount": 100,
            "gross_total_amount": 100,
            "currency": "EUR",
            "rate_unit": "fixed_total",
            "requires_contract": false,
            "terms": "Fictional accepted terms",
            "sessions": [
                { "starts_at": start_iso, "ends_at": end_iso },
            ],
            "topic_ids": [],
        });

        let create_job = |payload: &Value, key: &str| {
            let db = db.clone();
            let finance = finance.clone();
            let org = org.clone();
            let args = vec![
                q(&org),
                q(&payload.to_string()),
                "null".to_owned(),
                q(key),
            ];
            async move { rpc(&db, &finance, "create_commission_job", &args).await }
        };

        let job_key = random_uuid();
        let job_val = create_job(&draft, &job_key).await?;
        let job = job_val.as_str().expect("job uuid").to_owned();
        let first_claim = claim(&db, &teacher, &job).await?;
        assert_eq!(create_job(&draft, &job_key).await?, job_val);
        assert_eq!(
            db.sql(&format!("select status from public.jobs where id={}", q(&job)))
                .await?,
            "filled"
        );
        let mut diff_draft = draft.clone();
        diff_draft["title"] = json!("Different order");
        assert_rejected(create_job(&diff_draft, &job_key).await, "22023");

        let invoice_input = invoice_args(&db, &finance, &[&first_claim], "Fictional INV-One").await?;
        let invoice = rpc(&db, &finance, "register_customer_invoice", &invoice_input).await?;
        assert_eq!(cancel(&db, &finance, &first_claim).await?, first_claim);
        let replacement = claim(&db, &successor, &job).await?;
        assert_eq!(
            rpc(&db, &finance, "register_customer_invoice", &invoice_input).await?,
            invoice
        );
        let customer_claims = rpc(&db, &finance, "accounting_customer_claims", &[]).await?;
        assert!(
            !customer_claims
                .as_array()
                .expect("customer claims array")
                .iter()
                .any(|row| row["claim_id"] == replacement)
        );
        let candidates = rpc(
            &db,
            &finance,
            "accounting_customer_claims_page",
            &[q(draft["title"].as_str().expect("draft.title"))],
        )
        .await?;
        assert_eq!(candidates["items"], json!([]));
        let inv_two = invoice_args(&db, &finance, &[&replacement], "Fictional INV-Two").await?;
        assert_rejected_both(
            rpc(&db, &finance, "register_customer_invoice", &inv_two).await,
            "PT409",
            "customer_staffing_already_billed",
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) || '|' || sum(invoice.total_amount)
    from private.accounting_customer_items item
    join private.claim_revenue_ledger accepted on accepted.claim_id = item.claim_id
    join private.accounting_customer_invoices invoice on invoice.id=item.invoice_id
    where accepted.job_id={}",
                q(&job),
            ))
            .await?,
            "1|100.00"
        );
        println!(
            "PASS Job creation and the original invoice retain their receipts through a staffing change"
        );

        let mut second_draft = draft.clone();
        second_draft["title"] = json!("Fictional outstanding customer order");
        let second_job_val = create_job(&second_draft, &random_uuid()).await?;
        let second_job = second_job_val.as_str().expect("second_job uuid").to_owned();
        let previous = claim(&db, &teacher, &second_job).await?;
        cancel(&db, &finance, &previous).await?;
        cancel(&db, &finance, &replacement).await?;
        let second_replacement = claim(&db, &successor, &second_job).await?;
        let single_pos = invoice_args(
            &db,
            &finance,
            &[&previous, &second_replacement],
            "Fictional Single Position",
        )
        .await?;
        assert_rejected_both(
            rpc(&db, &finance, "register_customer_invoice", &single_pos).await,
            "PT409",
            "customer_staffing_already_billed",
        );
        let diff_order = invoice_args(
            &db,
            &finance,
            &[&second_replacement],
            "Fictional Different Customer Order",
        )
        .await?;
        rpc(&db, &finance, "register_customer_invoice", &diff_order).await?;
        let legacy_alloc =
            invoice_args(&db, &finance, &[&previous], "Fictional Legacy Allocation").await?;
        assert_rejected_both(
            rpc(&db, &finance, "register_customer_invoice", &legacy_alloc).await,
            "PT409",
            "customer_staffing_already_billed",
        );
        println!(
            "PASS Reverse-order and combined customer invoice attempts keep one billed position"
        );

        let amount = "30.00";
        let paid_at = "2020-02-03T08:30:00Z";
        let reference = "Bank T-103";
        let invoice_id = invoice["id"].as_str().expect("invoice.id");
        let payment_input = vec![
            q(invoice_id),
            q(amount),
            q(paid_at),
            q(reference),
            q(&random_uuid()),
        ];
        let receipt = rpc(&db, &finance, "record_customer_invoice_payment", &payment_input).await?;
        assert_rejected_both(
            rpc(
                &db,
                &second_finance,
                "record_customer_invoice_payment",
                &[
                    payment_input[0].clone(),
                    payment_input[1].clone(),
                    payment_input[2].clone(),
                    q(" BANK t-103 "),
                    q(&random_uuid()),
                ],
            )
            .await,
            "PT409",
            "payment_already_recorded",
        );
        assert_eq!(
            rpc_tz(
                &db,
                &finance,
                "record_customer_invoice_payment",
                &payment_input,
                "Australia/Brisbane",
            )
            .await?,
            receipt
        );

        let legacy_key = random_uuid();
        let legacy_op_payload = json!({
            "action": "customer_payment",
            "invoice_id": invoice_id,
            "amount": amount,
            "paid_at": "2020-02-03T18:30:00+10:00",
            "reference": reference,
            "reverses_id": Value::Null,
        })
        .to_string();
        db.sql(&format!(
            "insert into private.accounting_operations(actor_id,request_id,payload,result)
    values({},{},{}::jsonb,{}::jsonb)",
            q(&finance),
            q(&legacy_key),
            q(&legacy_op_payload),
            q(&receipt.to_string()),
        ))
        .await?;
        assert_eq!(
            rpc(
                &db,
                &finance,
                "record_customer_invoice_payment",
                &[
                    payment_input[0].clone(),
                    payment_input[1].clone(),
                    payment_input[2].clone(),
                    payment_input[3].clone(),
                    q(&legacy_key),
                ],
            )
            .await?,
            receipt
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.accounting_customer_payments where invoice_id={}",
                q(invoice_id),
            ))
            .await?,
            "1"
        );
        let receipt_id = receipt["id"].as_str().expect("receipt.id");
        rpc(
            &db,
            &finance,
            "reverse_customer_invoice_payment",
            &[
                q(invoice_id),
                q(receipt_id),
                q("Reviewed bank correction"),
                q(&random_uuid()),
            ],
        )
        .await?;
        assert_ne!(
            rpc(
                &db,
                &second_finance,
                "record_customer_invoice_payment",
                &[
                    payment_input[0].clone(),
                    payment_input[1].clone(),
                    payment_input[2].clone(),
                    payment_input[3].clone(),
                    q(&random_uuid()),
                ],
            )
            .await?,
            receipt
        );
        println!(
            "PASS Ordinary payment duplicates are rejected while exact and corrected receipts remain available"
        );

        let later_start_ms = start_ms + 86_400_000;
        let later_end_ms = later_start_ms + 5_400_000;
        let mut unit_draft = draft.clone();
        unit_draft["title"] = json!("Fictional two-unit course");
        unit_draft["rate_unit"] = json!("per_teaching_unit");
        unit_draft["gross_total_amount"] = json!(200);
        unit_draft["sessions"] = json!([
            {
                "starts_at": format_utc_millis(later_start_ms)?,
                "ends_at": format_utc_millis(later_end_ms)?,
            }
        ]);
        let unit_job_val = create_job(&unit_draft, &random_uuid()).await?;
        let unit_job = unit_job_val.as_str().expect("unit_job uuid").to_owned();

        for (teacher_id, daily) in [(&teacher, 150_i64), (&successor, 160_i64)] {
            let settings = rpc(&db, &finance, "lecturer_compensation", &[q(teacher_id)]).await?;
            let version = settings["version"]
                .as_i64()
                .expect("settings.version")
                .to_string();
            rpc(
                &db,
                &finance,
                "save_lecturer_compensation",
                &[
                    q(teacher_id),
                    q("daily"),
                    "50".to_owned(),
                    daily.to_string(),
                    q("EUR"),
                    version,
                ],
            )
            .await?;
            let offer = offer_for(&db, teacher_id, &unit_job).await?;
            assert_eq!(offer["rate_unit"], "per_teaching_unit");
            assert_eq!(offer["amount"].as_f64(), Some((daily / 2) as f64));
            assert_eq!(offer["total_amount"].as_f64(), Some(daily as f64));
        }

        let accepted = claim(&db, &teacher, &unit_job).await?;
        let claim_row = db
            .sql_json(&format!(
                "select jsonb_build_array(rate_unit,amount,total_amount)
    from public.job_claims where id={}",
                q(&accepted),
            ))
            .await?;
        assert_eq!(claim_row[0], "per_teaching_unit");
        assert_eq!(claim_row[1].as_f64(), Some(75.0));
        assert_eq!(claim_row[2].as_f64(), Some(150.0));
        println!("PASS A daily quote uses two agreed teaching units for a 90-minute block");

        let mut request_data = draft.as_object().expect("draft object").clone();
        let requires_contract = request_data
            .remove("requires_contract")
            .expect("requires_contract");
        let terms = request_data.remove("terms").expect("terms");
        let request_data = Value::Object(request_data);

        let brief = json!({
            "teaching_units": 1,
            "unit_minutes": 45,
            "instructions": "Fictional preparation",
        });
        let request_id = random_uuid();
        let submit = |payload: &Value, key: &str, zone: &str| {
            let db = db.clone();
            let customer = customer.clone();
            let org = org.clone();
            let brief_str = brief.to_string();
            let args = vec![q(&org), q(&payload.to_string()), q(key), q(&brief_str)];
            let zone = zone.to_owned();
            async move {
                rpc_tz(
                    &db,
                    &customer,
                    "create_client_request_with_brief",
                    &args,
                    &zone,
                )
                .await
            }
        };

        let request_val = submit(&request_data, &request_id, "Australia/Brisbane").await?;
        let request = request_val.as_str().expect("request uuid").to_owned();
        assert_eq!(submit(&request_data, &request_id, "UTC").await?, request_val);

        let mut changes = request_data.clone();
        changes["sessions"][0]["starts_at"] = json!(format_utc_millis(start_ms + 1000)?);
        assert_rejected_both(
            submit(&changes, &request_id, "UTC").await,
            "22023",
            "idempotency conflict",
        );

        let mut no_offset = request_data.clone();
        let no_z = &start_iso[..start_iso.len() - 1];
        no_offset["sessions"][0]["starts_at"] = json!(no_z);
        assert_rejected_both(
            submit(&no_offset, &random_uuid(), "UTC").await,
            "22023",
            "explicit session time offset",
        );

        let legacy_request = random_uuid();
        let legacy_request_key = random_uuid();
        let mut legacy_payload = request_data.clone();
        legacy_payload["title"] = json!("Fictional retained customer request");
        legacy_payload["sessions"] = json!([
            {
                "starts_at": "2020-03-02T18:00:00+10:00",
                "ends_at": "2020-03-02T19:00:00+10:00",
            }
        ]);
        db.sql(&format!(
            "insert into private.client_course_requests(id, organisation_id, requested_by, client_id, payload)
    values({},{},{},{},{}::jsonb)",
            q(&legacy_request),
            q(&org),
            q(&customer),
            q(&legacy_request_key),
            q(&legacy_payload.to_string()),
        ))
        .await?;

        let retry_legacy = |sessions: Value| {
            let db = db.clone();
            let customer = customer.clone();
            let org = org.clone();
            let legacy_request_key = legacy_request_key.clone();
            let mut body = legacy_payload.clone();
            body["sessions"] = sessions;
            let args = vec![q(&org), q(&body.to_string()), q(&legacy_request_key)];
            async move { rpc(&db, &customer, "create_client_request", &args).await }
        };
        assert_eq!(
            retry_legacy(json!([
                {
                    "starts_at": "2020-03-02T08:00:00Z",
                    "ends_at": "2020-03-02T09:00:00Z",
                }
            ]))
            .await?,
            legacy_request
        );
        assert_eq!(
            retry_legacy(json!([
                {
                    "starts_at": "2020-03-02T18:00:00",
                    "ends_at": "2020-03-02T19:00:00",
                }
            ]))
            .await?,
            legacy_request
        );

        let publication = vec![
            q(&request),
            "null".to_owned(),
            q(terms.as_str().expect("terms str")),
            requires_contract
                .as_bool()
                .expect("requires_contract bool")
                .to_string(),
            q(&format_utc_millis(start_ms - 3_600_000)?),
        ];
        assert_rejected_both(
            rpc(
                &db,
                &finance,
                "publish_client_request",
                &[
                    publication[0].clone(),
                    publication[1].clone(),
                    publication[2].clone(),
                    publication[3].clone(),
                    q(&end_iso),
                ],
            )
            .await,
            "22023",
            "Deadline must precede",
        );

        let published_job_val =
            rpc(&db, &finance, "publish_client_request", &publication).await?;
        let published_job = published_job_val
            .as_str()
            .expect("published_job uuid")
            .to_owned();
        let revision = db
            .sql(&format!(
                "select lifecycle_version from public.jobs where id={}",
                q(&published_job),
            ))
            .await?;
        rpc(
            &db,
            &finance,
            "manage_job_offer",
            &[
                q(&published_job),
                q("edit"),
                revision,
                q(&random_uuid()),
                q(&json!({ "terms": "Fictional updated terms" }).to_string()),
            ],
        )
        .await?;
        assert_eq!(
            rpc_tz(
                &db,
                &finance,
                "publish_client_request",
                &publication,
                "Australia/Brisbane",
            )
            .await?,
            published_job_val
        );
        assert_rejected_both(
            rpc(
                &db,
                &finance,
                "publish_client_request",
                &[
                    publication[0].clone(),
                    "25".to_owned(),
                    publication[2].clone(),
                    publication[3].clone(),
                    publication[4].clone(),
                ],
            )
            .await,
            "22023",
            "Publication idempotency conflict",
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.client_request_revisions where request_id={} and event='published'",
                q(&request),
            ))
            .await?,
            "1"
        );
        println!("PASS Customer request instants and original publication options survive exact retries");
        Ok(())
    })
    .await
    .expect("db_commercial_business_receipts failed");
}
