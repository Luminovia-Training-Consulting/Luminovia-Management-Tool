//! Ported from `scripts/customer-settlement-db-tests.mjs`.
//! Verifies customer invoice credits, concurrent settlement, refunds,
//! reversals, append-only immutability, exports, and settlement journals.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::{random_uuid, seed_accounting_evidence_document};

async fn rpc(db: &TestDatabase, who: &str, name: &str, args: &[String]) -> Result<Value, QaError> {
    db.actor_json(who, &format!("select public.{name}({})", args.join(",")))
        .await
}

async fn rpc_with_id(
    db: &TestDatabase,
    who: &str,
    name: &str,
    invoice_id: &str,
    args: &[String],
) -> Result<Value, QaError> {
    let mut all = Vec::with_capacity(1 + args.len());
    all.push(q(invoice_id));
    all.extend(args.iter().cloned());
    rpc(db, who, name, &all).await
}

fn str_field<'a>(val: &'a Value, key: &str) -> Result<&'a str, QaError> {
    val[key]
        .as_str()
        .ok_or_else(|| QaError::new(format!("missing string field '{key}' in {val}")))
}

#[tokio::test]
async fn db_customer_settlement() {
    if !qa::require_portal_test_mode("db_customer_settlement") {
        return;
    }

    with_default_test_database("customer_settlement", |db| async move {
        let finance = random_uuid();
        let second_finance = random_uuid();
        let teacher = random_uuid();
        let manager = random_uuid();
        let customer = random_uuid();
        let org = random_uuid();

        let accounts = [
            (&finance, "admin"),
            (&second_finance, "admin"),
            (&teacher, "lecturer"),
            (&manager, "management"),
            (&customer, "client"),
        ];
        let users_sql = accounts
            .iter()
            .map(|(id, _)| format!("({},{})", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        let roles_sql = accounts
            .iter()
            .map(|(id, role)| format!("({},{})", q(id), q(role)))
            .collect::<Vec<_>>()
            .join(",");
        db.sql(&format!(
            "insert into auth.users(id,email) values {users_sql};
             insert into public.user_roles(user_id,role) values {roles_sql};
             insert into public.organisations(id,name) values({},'Fictional settlement customer');
             insert into public.client_organisation_memberships(user_id,organisation_id) values ({},{});",
            q(&org),
            q(&customer),
            q(&org),
        ))
        .await?;

        let make_invoice = |number: &str, currency: &str| {
            let db = db.clone();
            let finance = finance.clone();
            let teacher = teacher.clone();
            let org = org.clone();
            let number = number.to_owned();
            let currency = currency.to_owned();
            async move {
                let job = random_uuid();
                let claim = random_uuid();
                let evidence = seed_accounting_evidence_document(&db, &finance, "clean", None).await?;
                db.sql(&format!(
                    "insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms)
                       values({},'Fictional contract','Fictional settlement customer','online','filled',50.00,50.00,{},'fixed_total','Confirmed fictional terms');
                     insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version)
                       values({},{},{},{},50.00,50.00,{},'fixed_total','Confirmed fictional terms',1);
                     insert into private.claim_revenue_ledger(claim_id,job_id,organisation_id,lecturer_id,gross_amount,gross_total_amount,platform_percent,
                       platform_total_amount,lecturer_net_amount,lecturer_net_total_amount,currency)
                       values({},{},{},{},100.00,100.00,50,50.00,50.00,50.00,{});",
                    q(&job),
                    q(&currency),
                    q(&claim),
                    q(&job),
                    q(&teacher),
                    q(&random_uuid()),
                    q(&currency),
                    q(&claim),
                    q(&job),
                    q(&org),
                    q(&teacher),
                    q(&currency),
                ))
                .await?;
                let payload = json!({
                    "claim_ids": [claim],
                    "number": number,
                    "issued_on": "2020-02-01",
                    "due_on": "2020-03-01",
                    "currency": currency,
                    "total_amount": "100.00",
                    "document_version_id": evidence.version,
                    "difference_reason": "",
                });
                let receipt = rpc(
                    &db,
                    &finance,
                    "register_customer_invoice",
                    &[q(&payload.to_string()), q(&random_uuid())],
                )
                .await?;
                Ok::<Value, QaError>(receipt)
            }
        };

        let original = make_invoice("Fictional INV-A", "AUD").await?;
        let original_id = str_field(&original, "id")?.to_owned();
        let cancelled = make_invoice("Fictional INV-B", "EUR").await?;
        let cancelled_id = str_field(&cancelled, "id")?.to_owned();

        let foreign_customer = random_uuid();
        db.sql(&format!(
            "insert into auth.users(id,email) values({},'foreign-'||{}||'@example.invalid');
             insert into public.user_roles(user_id,role) values({},'client');",
            q(&foreign_customer),
            q(&foreign_customer),
            q(&foreign_customer),
        ))
        .await?;

        let read = |who: &str, invoice_id: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let invoice_id = invoice_id.to_owned();
            async move { rpc_with_id(&db, &who, "accounting_customer_settlement", &invoice_id, &[]).await }
        };
        let note = |reference: &str, amount: &str, invoice_id: &str, currency: &str| {
            let db = db.clone();
            let finance = finance.clone();
            let reference = reference.to_owned();
            let amount = amount.to_owned();
            let invoice_id = invoice_id.to_owned();
            let currency = currency.to_owned();
            async move {
                let evidence =
                    seed_accounting_evidence_document(&db, &finance, "clean", None).await?;
                let payload = json!({
                    "reference": reference,
                    "amount": amount,
                    "issued_on": "2020-02-05",
                    "currency": currency,
                    "document_version_id": evidence.version,
                    "issued_and_reviewed": true,
                    "reason": "Fictional external credit",
                });
                rpc_with_id(
                    &db,
                    &finance,
                    "register_customer_credit_note",
                    &invoice_id,
                    &[q(&payload.to_string()), q(&random_uuid())],
                )
                .await
            }
        };
        let apply = |who: &str, note_id: &str, key: &str, invoice_id: &str, reason: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let note_id = note_id.to_owned();
            let key = key.to_owned();
            let invoice_id = invoice_id.to_owned();
            let reason = reason.to_owned();
            async move {
                rpc_with_id(
                    &db,
                    &who,
                    "apply_customer_invoice_credit_note",
                    &invoice_id,
                    &[q(&note_id), q(&reason), q(&key)],
                )
                .await
            }
        };
        let reverse_credit = |application_id: &str, invoice_id: &str| {
            let db = db.clone();
            let finance = finance.clone();
            let application_id = application_id.to_owned();
            let invoice_id = invoice_id.to_owned();
            async move {
                rpc_with_id(
                    &db,
                    &finance,
                    "reverse_customer_invoice_credit_note",
                    &invoice_id,
                    &[
                        q(&application_id),
                        q("Fictional credit allocation correction"),
                        q(&random_uuid()),
                    ],
                )
                .await
            }
        };
        let payment = |amount: &str, reference: &str, invoice_id: &str, key: &str| {
            let db = db.clone();
            let finance = finance.clone();
            let amount = amount.to_owned();
            let reference = reference.to_owned();
            let invoice_id = invoice_id.to_owned();
            let key = key.to_owned();
            async move {
                rpc_with_id(
                    &db,
                    &finance,
                    "record_customer_invoice_payment",
                    &invoice_id,
                    &[
                        q(&amount),
                        q("2020-02-08T11:00:00Z"),
                        q(&reference),
                        q(&key),
                    ],
                )
                .await
            }
        };
        let reverse_payment = |payment_id: &str| {
            let db = db.clone();
            let finance = finance.clone();
            let original_id = original_id.clone();
            let payment_id = payment_id.to_owned();
            async move {
                rpc_with_id(
                    &db,
                    &finance,
                    "reverse_customer_invoice_payment",
                    &original_id,
                    &[
                        q(&payment_id),
                        q("Fictional payment booking correction"),
                        q(&random_uuid()),
                    ],
                )
                .await
            }
        };
        let refund = |who: &str,
                      amount: &str,
                      reference: &str,
                      key: &str,
                      invoice_id: &str,
                      at: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let amount = amount.to_owned();
            let reference = reference.to_owned();
            let key = key.to_owned();
            let invoice_id = invoice_id.to_owned();
            let at = at.to_owned();
            async move {
                rpc_with_id(
                    &db,
                    &who,
                    "record_customer_invoice_refund",
                    &invoice_id,
                    &[q(&amount), q(&at), q(&reference), q(&key)],
                )
                .await
            }
        };
        let reverse_refund = |refund_id: &str, key: &str, invoice_id: &str| {
            let db = db.clone();
            let finance = finance.clone();
            let refund_id = refund_id.to_owned();
            let key = key.to_owned();
            let invoice_id = invoice_id.to_owned();
            async move {
                rpc_with_id(
                    &db,
                    &finance,
                    "reverse_customer_invoice_refund",
                    &invoice_id,
                    &[
                        q(&refund_id),
                        q("Fictional refund journal correction"),
                        q(&key),
                    ],
                )
                .await
            }
        };
        let export_invoice = || {
            let db = db.clone();
            let finance = finance.clone();
            let original_id = original_id.clone();
            async move {
                rpc(
                    &db,
                    &finance,
                    "create_accounting_export",
                    &[
                        q("customer"),
                        format!("array[{}]::uuid[]", q(&original_id)),
                        q(&random_uuid()),
                    ],
                )
                .await
            }
        };

        for denied in [&teacher, &manager, &foreign_customer] {
            let err = read(denied, &original_id)
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
        }
        let masked = read(&customer, &original_id).await?;
        assert_eq!(masked["can_manage"], false);
        assert_eq!(masked["credit_applications"], Value::Null);
        assert_eq!(masked["refunds"], Value::Null);
        assert_eq!(masked["outstanding_total"], "100.00");
        assert_eq!(masked["status"], "open");

        let credit = note("Fictional CR-01", "20.01", &original_id, "AUD").await?;
        let credit_id = str_field(&credit, "id")?.to_owned();
        assert_eq!(read(&finance, &original_id).await?["credit_total"], "0.00");

        let err = apply(
            &customer,
            &credit_id,
            &random_uuid(),
            &original_id,
            "Fictional reviewed credit",
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        let err = refund(
            &customer,
            "1.00",
            "Fictional leaked reference",
            &random_uuid(),
            &original_id,
            "2020-02-09T23:30:00Z",
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        let err = apply(
            &finance,
            &credit_id,
            &random_uuid(),
            &cancelled_id,
            "Fictional reviewed credit",
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        let err = db
            .actor(&customer, "select * from private.accounting_customer_refunds")
            .await
            .expect_err("expected permission denied");
        assert!(err.matches("permission denied"), "{err}");
        println!("PASS explicitly applied scoped credits and restricted audit disclosures");

        let first_payment = payment(
            "30.00",
            "Fictional first deposit",
            &original_id,
            &random_uuid(),
        )
        .await?;
        let first_payment_id = str_field(&first_payment, "id")?.to_owned();
        let early_export = export_invoice().await?;

        let key1 = random_uuid();
        let key2 = random_uuid();
        let (r1, r2) = tokio::join!(
            apply(
                &finance,
                &credit_id,
                &key1,
                &original_id,
                "Fictional reviewed credit"
            ),
            apply(
                &second_finance,
                &credit_id,
                &key2,
                &original_id,
                "Fictional reviewed credit"
            ),
        );
        let (winner_who, winner_key, application) = match (r1, r2) {
            (Ok(app), Err(err)) => {
                assert!(err.matches("PT409"), "expected PT409, got {err}");
                (finance.clone(), key1, app)
            }
            (Err(err), Ok(app)) => {
                assert!(err.matches("PT409"), "expected PT409, got {err}");
                (second_finance.clone(), key2, app)
            }
            (Ok(_), Ok(_)) => return Err(QaError::new("expected only 1 fulfilled credit apply")),
            (Err(e1), Err(e2)) => {
                return Err(QaError::new(format!(
                    "expected 1 fulfilled credit apply, got two errors: {e1}; {e2}"
                )));
            }
        };
        let application_id = str_field(&application, "id")?.to_owned();
        assert_eq!(
            apply(
                &winner_who,
                &credit_id,
                &winner_key,
                &original_id,
                "Fictional reviewed credit"
            )
            .await?,
            application
        );
        let err = apply(
            &winner_who,
            &credit_id,
            &winner_key,
            &original_id,
            "Fictional different approval reason",
        )
        .await
        .expect_err("expected request key conflict");
        assert!(err.matches("request key conflict"), "{err}");

        let partial = read(&finance, &original_id).await?;
        assert_eq!(
            json!([
                partial["status"],
                partial["credit_total"],
                partial["net_total"],
                partial["received_total"],
                partial["outstanding_total"],
            ]),
            json!(["partially_paid", "20.01", "79.99", "30.00", "49.99"])
        );
        assert_eq!(export_invoice().await?, early_export);
        println!(
            "PASS concurrent exact credit application, partial net amount and stable accounting/1 export"
        );

        let paid_key = random_uuid();
        let last_payment = payment(
            "70.00",
            "Fictional actual late transfer",
            &original_id,
            &paid_key,
        )
        .await?;
        assert_eq!(
            payment(
                "70.00",
                "Fictional actual late transfer",
                &original_id,
                &paid_key,
            )
            .await?,
            last_payment
        );
        let err = payment(
            "0.01",
            "Fictional excess receipt",
            &original_id,
            &random_uuid(),
        )
        .await
        .expect_err("expected exceeds error");
        assert!(err.matches("exceeds the recorded invoice total"), "{err}");

        let paid_export = export_invoice().await?;
        let overpaid = read(&finance, &original_id).await?;
        assert_eq!(
            json!([
                overpaid["status"],
                overpaid["received_total"],
                overpaid["refund_due_total"],
                overpaid["outstanding_total"],
            ]),
            json!(["refund_due", "100.00", "20.01", "0.00"])
        );
        assert_eq!(paid_export["invoices"][0]["paid_total"], "100.00");
        assert_eq!(paid_export["invoices"][0]["outstanding_total"], "0.00");
        assert_eq!(
            paid_export["invoices"][0]["credit_note_reference"],
            Value::Null
        );
        println!("PASS actual late cash receipts create a refundable surplus after a credit");

        let err = refund(
            &finance,
            "0.00",
            "Fictional zero refund",
            &random_uuid(),
            &original_id,
            "2020-02-09T23:30:00Z",
        )
        .await
        .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");

        let err = refund(
            &finance,
            "0.01",
            "Fictional future refund",
            &random_uuid(),
            &original_id,
            "2999-01-01T00:00:00Z",
        )
        .await
        .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");

        let err = refund(
            &finance,
            "20.02",
            "Fictional refund too large",
            &random_uuid(),
            &original_id,
            "2020-02-09T23:30:00Z",
        )
        .await
        .expect_err("expected PT409");
        assert!(err.matches("PT409"), "{err}");

        let ref0_key = random_uuid();
        let ref1_key = random_uuid();
        let ref0_name = "Fictional bank refund 0";
        let ref1_name = "Fictional bank refund 1";
        let (rr1, rr2) = tokio::join!(
            refund(
                &finance,
                "12.00",
                ref0_name,
                &ref0_key,
                &original_id,
                "2020-02-09T23:30:00Z"
            ),
            refund(
                &second_finance,
                "12.00",
                ref1_name,
                &ref1_key,
                &original_id,
                "2020-02-09T23:30:00Z"
            ),
        );
        let (made_who, made_key, made_ref, made_receipt) = match (rr1, rr2) {
            (Ok(receipt), Err(err)) => {
                assert!(err.matches("PT409"), "expected PT409, got {err}");
                (finance.clone(), ref0_key, ref0_name.to_owned(), receipt)
            }
            (Err(err), Ok(receipt)) => {
                assert!(err.matches("PT409"), "expected PT409, got {err}");
                (
                    second_finance.clone(),
                    ref1_key,
                    ref1_name.to_owned(),
                    receipt,
                )
            }
            (Ok(_), Ok(_)) => return Err(QaError::new("expected only 1 fulfilled refund")),
            (Err(e1), Err(e2)) => {
                return Err(QaError::new(format!(
                    "expected 1 fulfilled refund, got two errors: {e1}; {e2}"
                )));
            }
        };
        let made_receipt_id = str_field(&made_receipt, "id")?.to_owned();
        assert_eq!(
            refund(
                &made_who,
                "12.00",
                &made_ref,
                &made_key,
                &original_id,
                "2020-02-09T23:30:00Z"
            )
            .await?,
            made_receipt
        );
        let err = refund(
            &finance,
            "0.01",
            &made_ref.to_uppercase(),
            &random_uuid(),
            &original_id,
            "2020-02-09T23:30:00Z",
        )
        .await
        .expect_err("expected already recorded");
        assert!(err.matches("already recorded"), "{err}");

        let err = reverse_credit(&application_id, &original_id)
            .await
            .expect_err("expected invalidate refund");
        assert!(err.matches("invalidate a recorded refund"), "{err}");

        let err = reverse_payment(&first_payment_id)
            .await
            .expect_err("expected invalidate refund");
        assert!(err.matches("invalidate a recorded refund"), "{err}");

        let final_refund = refund(
            &finance,
            "8.01",
            "Fictional final refund",
            &random_uuid(),
            &original_id,
            "2020-02-09T23:30:00Z",
        )
        .await?;
        let final_refund_id = str_field(&final_refund, "id")?.to_owned();

        let closed = read(&finance, &original_id).await?;
        assert_eq!(
            json!([
                closed["status"],
                closed["refunded_total"],
                closed["retained_total"],
                closed["refund_due_total"],
            ]),
            json!(["refunded", "20.01", "79.99", "0.00"])
        );
        let customer_closed = read(&customer, &original_id).await?;
        assert_eq!(customer_closed["refunded_total"], "20.01");
        assert_eq!(customer_closed["credit_applications"], Value::Null);
        assert_eq!(customer_closed["refunds"], Value::Null);
        assert_eq!(export_invoice().await?, paid_export);
        println!("PASS concurrent refunds stay within actual surplus and block incompatible reversals");

        let correction_key = random_uuid();
        let correction = reverse_refund(&final_refund_id, &correction_key, &original_id).await?;
        let correction_id = str_field(&correction, "id")?.to_owned();
        assert_eq!(
            reverse_refund(&final_refund_id, &correction_key, &original_id).await?,
            correction
        );
        let err = reverse_refund(&final_refund_id, &random_uuid(), &original_id)
            .await
            .expect_err("expected already reversed");
        assert!(err.matches("already reversed"), "{err}");

        let err = reverse_refund(&made_receipt_id, &random_uuid(), &cancelled_id)
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        assert_eq!(
            read(&finance, &original_id).await?["refund_due_total"],
            "8.01"
        );
        let corrected = refund(
            &finance,
            "8.01",
            "Fictional final refund",
            &random_uuid(),
            &original_id,
            "2020-02-09T23:30:00Z",
        )
        .await?;
        let corrected_id = str_field(&corrected, "id")?.to_owned();
        reverse_refund(&corrected_id, &random_uuid(), &original_id).await?;
        reverse_refund(&made_receipt_id, &random_uuid(), &original_id).await?;
        let reversed_application = reverse_credit(&application_id, &original_id).await?;
        let reversed_application_id = str_field(&reversed_application, "id")?.to_owned();
        assert_eq!(read(&finance, &original_id).await?["credit_total"], "0.00");
        reverse_payment(&first_payment_id).await?;
        assert_eq!(
            read(&finance, &original_id).await?["outstanding_total"],
            "30.00"
        );

        let err = db
            .sql(&format!(
                "update private.accounting_customer_credit_applications set reason='mutated' where id={}",
                q(&reversed_application_id)
            ))
            .await
            .expect_err("expected immutable");
        assert!(err.matches("immutable"), "{err}");

        let err = db
            .sql(&format!(
                "delete from private.accounting_customer_refunds where id={}",
                q(&final_refund_id)
            ))
            .await
            .expect_err("expected immutable");
        assert!(err.matches("immutable"), "{err}");

        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.audit_events where action='accounting.customer_refund_recorded' and resource_id={}",
                q(&made_receipt_id)
            ))
            .await?,
            "1"
        );
        println!(
            "PASS append-only exact refund and credit corrections restore the applicable net balance"
        );

        let full = note("Fictional full cancellation", "100.00", &cancelled_id, "EUR").await?;
        let full_id = str_field(&full, "id")?.to_owned();
        apply(
            &finance,
            &full_id,
            &random_uuid(),
            &cancelled_id,
            "Fictional reviewed credit",
        )
        .await?;
        let credit_closed = read(&finance, &cancelled_id).await?;
        assert_eq!(
            json!([
                credit_closed["status"],
                credit_closed["net_total"],
                credit_closed["received_total"],
                credit_closed["outstanding_total"],
                credit_closed["refund_due_total"],
            ]),
            json!(["fully_credited", "0.00", "0.00", "0.00", "0.00"])
        );
        let err = refund(
            &finance,
            "0.01",
            "Fictional unpaid cancellation",
            &random_uuid(),
            &cancelled_id,
            "2020-02-09T23:30:00Z",
        )
        .await
        .expect_err("expected refundable overpayment");
        assert!(err.matches("refundable overpayment"), "{err}");

        payment(
            "100.00",
            "Fictional full payment sent before credit acknowledgement",
            &cancelled_id,
            &random_uuid(),
        )
        .await?;
        let full_refund = refund(
            &finance,
            "100.00",
            "Fictional full refund",
            &random_uuid(),
            &cancelled_id,
            "2020-02-09T23:30:00Z",
        )
        .await?;
        let full_refund_id = str_field(&full_refund, "id")?.to_owned();
        assert_eq!(read(&finance, &cancelled_id).await?["status"], "refunded");

        db.sql(&format!(
            "delete from public.client_organisation_memberships where user_id={} and organisation_id={}",
            q(&customer),
            q(&org)
        ))
        .await?;
        let err = read(&customer, &original_id)
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");
        println!(
            "PASS full credit closes an unpaid invoice, allows a later full refund after real cash and revokes customer visibility"
        );

        let journal = |who: &str, from: &str, to: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let from = from.to_owned();
            let to = to.to_owned();
            async move { rpc(&db, &who, "accounting_settlement_journal", &[q(&from), q(&to)]).await }
        };

        let recorded = journal(&finance, "2020-02-09", "2020-02-09").await?;
        assert_eq!(
            recorded["schema_version"],
            "luminovia.settlement-journal/1"
        );
        assert_eq!(recorded["scopes"], json!(["customer", "lecturer"]));
        assert_eq!(
            recorded["totals"],
            json!([
                {
                    "kind": "customer_refund",
                    "currency": "AUD",
                    "recorded": "28.02",
                    "reversed": "0.00",
                    "net": "28.02",
                },
                {
                    "kind": "customer_refund",
                    "currency": "EUR",
                    "recorded": "100.00",
                    "reversed": "0.00",
                    "net": "100.00",
                },
            ])
        );
        let recorded_items = recorded["items"]
            .as_array()
            .ok_or_else(|| QaError::new("recorded.items missing"))?;
        assert_eq!(recorded_items.len(), 4);
        assert!(recorded_items.iter().all(|item| {
            item["effective_on"] == "2020-02-09" && item["reverses_id"].is_null()
        }));
        assert!(recorded_items.iter().any(|item| {
            item["id"] == full_refund_id && item["subject_id"] == cancelled_id
        }));
        assert_eq!(
            journal(&finance, "2020-02-10", "2020-02-10").await?["items"],
            json!([])
        );
        let from_other_zone = db
            .actor_json(
                &finance,
                "set local timezone='Australia/Brisbane';
                 select public.accounting_settlement_journal('2020-02-09', '2020-02-09')",
            )
            .await?;
        assert_eq!(from_other_zone["items"], recorded["items"]);
        let mgr_journal = journal(&manager, "2020-02-09", "2020-02-09").await?;
        assert_eq!(mgr_journal["scopes"], json!(["lecturer"]));
        assert_eq!(mgr_journal["items"], json!([]));

        for account in [&customer, &teacher, &foreign_customer] {
            let err = journal(account, "2020-02-09", "2020-02-09")
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
        }
        let err = db
            .sql("begin; set local role anon; select public.accounting_settlement_journal('2020-02-09','2020-02-09')")
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        for (from, to) in [
            ("2020-02-10", "2020-02-09"),
            ("2020-02-09", "2021-02-09"),
            ("infinity", "infinity"),
        ] {
            let err = journal(&finance, from, to).await.expect_err("expected 22023");
            assert!(err.matches("22023"), "{err}");
        }
        assert_eq!(
            journal(&finance, "2019-01-01", "2020-01-01").await?["items"],
            json!([])
        );

        let posting_period = db
            .sql_json(
                "select jsonb_build_array(min(posted), max(posted))
                 from (
                   select (created_at at time zone 'UTC')::date as posted
                   from private.accounting_customer_credit_applications
                   union all
                   select (created_at at time zone 'UTC')::date
                   from private.accounting_customer_refunds
                   where reverses_id is not null
                 ) dates",
            )
            .await?;
        let p_from = posting_period[0]
            .as_str()
            .ok_or_else(|| QaError::new("posting_period[0] missing"))?;
        let p_to = posting_period[1]
            .as_str()
            .ok_or_else(|| QaError::new("posting_period[1] missing"))?;
        let posted = journal(&finance, p_from, p_to).await?;
        assert_eq!(
            posted["totals"],
            json!([
                {
                    "kind": "customer_credit",
                    "currency": "AUD",
                    "recorded": "20.01",
                    "reversed": "20.01",
                    "net": "0.00",
                },
                {
                    "kind": "customer_refund",
                    "currency": "AUD",
                    "recorded": "0.00",
                    "reversed": "28.02",
                    "net": "-28.02",
                },
                {
                    "kind": "customer_credit",
                    "currency": "EUR",
                    "recorded": "100.00",
                    "reversed": "0.00",
                    "net": "100.00",
                },
            ])
        );
        let posted_items = posted["items"]
            .as_array()
            .ok_or_else(|| QaError::new("posted.items missing"))?;
        let correction_item = posted_items
            .iter()
            .find(|item| item["id"] == correction_id)
            .ok_or_else(|| QaError::new("missing correction item"))?;
        assert_eq!(correction_item["reference"], "Fictional final refund");
        let reversed_app_item = posted_items
            .iter()
            .find(|item| item["id"] == reversed_application_id)
            .ok_or_else(|| QaError::new("missing reversed_application item"))?;
        assert_eq!(reversed_app_item["reverses_id"], application_id);
        assert!(posted_items.iter().all(|item| {
            item.get("reason").is_none() && item.get("recorded_by").is_none()
        }));

        let paid_export_id = str_field(&paid_export, "id")?;
        let unchanged = rpc(&db, &finance, "accounting_export", &[q(paid_export_id)]).await?;
        assert_eq!(unchanged, paid_export);

        for currency in ["USD", "CHF"] {
            let entry = make_invoice(&format!("Fictional {currency} invoice"), currency).await?;
            let entry_id = str_field(&entry, "id")?.to_owned();
            let entry_credit =
                note(&format!("Fictional {currency} credit"), "10.00", &entry_id, currency).await?;
            let entry_credit_id = str_field(&entry_credit, "id")?;
            apply(
                &finance,
                entry_credit_id,
                &random_uuid(),
                &entry_id,
                "Fictional reviewed credit",
            )
            .await?;
            payment(
                "21.25",
                &format!("Fictional {currency} payment"),
                &entry_id,
                &random_uuid(),
            )
            .await?;
            let balance = read(&finance, &entry_id).await?;
            assert_eq!(balance["currency"], currency);
            assert_eq!(balance["credit_total"], "10.00");
            assert_eq!(balance["received_total"], "21.25");
            assert_eq!(balance["outstanding_total"], "68.75");
        }

        // Saturate an independent fixture date to verify the cap without silently discarding rows.
        db.sql(&format!(
            "insert into private.accounting_customer_credit_applications(invoice_id,credit_note_id,reason,recorded_by,created_at)
             select {},{},'Fictional report-cap fixture',{},'2020-02-12T00:00:00Z'
             from generate_series(1,5001)",
            q(&original_id),
            q(&credit_id),
            q(&finance),
        ))
        .await?;
        let err = journal(&finance, "2020-02-12", "2020-02-12")
            .await
            .expect_err("expected PT413");
        assert!(err.matches("PT413"), "{err}");

        db.sql(&format!(
            "update public.profiles set active=false where id={}",
            q(&second_finance)
        ))
        .await?;
        let err = journal(&second_finance, "2020-02-09", "2020-02-09")
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");
        println!(
            "PASS original-currency report, UTC boundaries, later reversals, retained exports, scope, deactivation and complete-result limit"
        );
        Ok(())
    })
    .await
    .expect("db_customer_settlement failed");
}
