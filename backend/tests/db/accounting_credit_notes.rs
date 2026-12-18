//! Ported from `scripts/accounting-credit-notes-db-tests.mjs`.

use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::{AccountingEvidenceSeed, random_uuid, seed_accounting_evidence_document};
use serde_json::{Value, json};

async fn rpc(db: &TestDatabase, who: &str, name: &str, args: &[String]) -> Result<Value, QaError> {
    db.actor_json(who, &format!("select public.{name}({})", args.join(",")))
        .await
}

struct SeededInvoice {
    id: String,
    evidence: AccountingEvidenceSeed,
    claim: String,
}

async fn seed_invoice(
    db: &TestDatabase,
    finance: &str,
    teacher: &str,
    org: &str,
    number: &str,
) -> Result<SeededInvoice, QaError> {
    let job = random_uuid();
    let claim = random_uuid();
    let evidence = seed_accounting_evidence_document(db, finance, "clean", None).await?;
    db.sql(&format!(
        "insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms)
        values({job},'Fictional contract','Fictional credit note customer','online','filled',50.00,50.00,'AUD','fixed_total','Confirmed fictional terms');
      insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version)
        values({claim},{job},{teacher},{idem},50.00,50.00,'AUD','fixed_total','Confirmed fictional terms',1);
      insert into private.claim_revenue_ledger(claim_id,job_id,organisation_id,lecturer_id,gross_amount,gross_total_amount,platform_percent,
        platform_total_amount,lecturer_net_amount,lecturer_net_total_amount,currency)
        values({claim},{job},{org},{teacher},100.00,100.00,50,50.00,50.00,50.00,'AUD');",
        job = q(&job),
        claim = q(&claim),
        teacher = q(teacher),
        idem = q(&random_uuid()),
        org = q(org),
    ))
    .await?;

    let body = json!({
        "claim_ids": [claim],
        "number": number,
        "issued_on": "2020-02-01",
        "due_on": "2020-03-01",
        "currency": "AUD",
        "total_amount": "100.00",
        "document_version_id": evidence.version,
        "difference_reason": "",
    });
    let receipt = rpc(
        db,
        finance,
        "register_customer_invoice",
        &[q(&body.to_string()), q(&random_uuid())],
    )
    .await?;
    let id = receipt["id"]
        .as_str()
        .ok_or_else(|| QaError::new("register_customer_invoice missing id"))?
        .to_owned();
    Ok(SeededInvoice {
        id,
        evidence,
        claim,
    })
}

fn credit_payload(file: &AccountingEvidenceSeed, extra: Value) -> Value {
    let mut base = json!({
        "reference": "Fictional CR-01",
        "issued_on": "2020-03-20",
        "currency": "AUD",
        "amount": "12.03",
        "reason": "Fictional issued adjustment",
        "document_version_id": file.version,
        "issued_and_reviewed": true,
    });
    if let (Some(base_obj), Some(extra_obj)) = (base.as_object_mut(), extra.as_object()) {
        for (k, v) in extra_obj {
            base_obj.insert(k.clone(), v.clone());
        }
    }
    base
}

#[tokio::test]
async fn db_accounting_credit_notes() {
    if !crate::qa::require_portal_test_mode("db_accounting_credit_notes") {
        return;
    }

    with_default_test_database("accounting_credit_notes", |db| async move {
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
        let users_values = accounts
            .iter()
            .map(|(id, _)| format!("({},{})", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        let roles_values = accounts
            .iter()
            .map(|(id, role)| format!("({},{})", q(id), q(role)))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "insert into auth.users(id,email) values {users_values};
    insert into public.user_roles(user_id,role) values {roles_values};
    insert into public.organisations(id,name) values({org},'Fictional credit note customer');
    insert into public.client_organisation_memberships(user_id,organisation_id) values ({customer},{org});",
            org = q(&org),
            customer = q(&customer),
        ))
        .await?;

        let original = seed_invoice(&db, &finance, &teacher, &org, "Fictional INV-01").await?;
        let other = seed_invoice(&db, &finance, &teacher, &org, "Fictional INV-02").await?;

        let register = |who: &str, input: Value, key: String, id: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let id = id.to_owned();
            async move {
                rpc(
                    &db,
                    &who,
                    "register_customer_credit_note",
                    &[q(&id), q(&input.to_string()), q(&key)],
                )
                .await
            }
        };
        let history = |who: &str, id: &str, cursor: [String; 3]| {
            let db = db.clone();
            let who = who.to_owned();
            let id = id.to_owned();
            async move {
                rpc(
                    &db,
                    &who,
                    "accounting_customer_credit_notes",
                    &[q(&id), cursor[0].clone(), cursor[1].clone(), cursor[2].clone()],
                )
                .await
            }
        };
        let default_cursor = || ["null".to_owned(), "null".to_owned(), "40".to_owned()];

        let get_export = || {
            let db = db.clone();
            let finance = finance.clone();
            let orig_id = original.id.clone();
            async move {
                rpc(
                    &db,
                    &finance,
                    "create_accounting_export",
                    &[
                        q("customer"),
                        format!("array[{}]::uuid[]", q(&orig_id)),
                        q(&random_uuid()),
                    ],
                )
                .await
            }
        };
        let accepted_charge = || {
            let db = db.clone();
            let claim = original.claim.clone();
            async move {
                db.sql(&format!(
                    "select to_jsonb(ledger) from private.claim_revenue_ledger ledger where claim_id={}",
                    q(&claim),
                ))
                .await
            }
        };

        let private_pdf = seed_accounting_evidence_document(&db, &finance, "clean", None).await?;
        for who in [&teacher, &manager, &customer] {
            let err = history(who, &original.id, default_cursor())
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "expected 42501, got {err}");
            let err = register(
                who,
                credit_payload(&private_pdf, json!({})),
                random_uuid(),
                &original.id,
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "expected 42501, got {err}");
        }
        let err = history(&finance, &random_uuid(), default_cursor())
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        assert_eq!(
            db.sql("select has_function_privilege('anon','public.register_customer_credit_note(uuid,jsonb,uuid)','execute')")
                .await?,
            "f"
        );
        assert_eq!(
            db.sql("select relrowsecurity from pg_class where oid='private.accounting_customer_credit_notes'::regclass")
                .await?,
            "t"
        );
        let err = db
            .actor(&teacher, "select * from private.accounting_customer_credit_notes")
            .await
            .expect_err("expected permission denied");
        assert!(
            err.matches("permission denied"),
            "expected permission denied, got {err}"
        );
        println!("PASS invoice and PDF evidence commands require current gross-finance authority");

        for invalid in [
            json!({ "issued_and_reviewed": false }),
            json!({ "amount": "0.00" }),
            json!({ "amount": "12.034" }),
            json!({ "amount": 12.03 }),
            json!({ "currency": "EUR" }),
            json!({ "issued_on": "2019-12-01" }),
            json!({ "issued_on": "2020-02-31" }),
            json!({ "issued_on": "2999-01-01" }),
            json!({ "reason": "" }),
            json!({ "document_version_id": "wrong" }),
            json!({ "bank_ref": "must not be accepted" }),
        ] {
            let err = register(
                &finance,
                credit_payload(&private_pdf, invalid),
                random_uuid(),
                &original.id,
            )
            .await
            .expect_err("expected 22023");
            assert!(err.matches("22023"), "expected 22023, got {err}");
        }

        let quarantined = seed_accounting_evidence_document(&db, &finance, "quarantined", None).await?;
        let err = register(
            &finance,
            credit_payload(&quarantined, json!({})),
            random_uuid(),
            &original.id,
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        let second_doc = seed_accounting_evidence_document(&db, &second_finance, "clean", None).await?;
        let err = register(
            &finance,
            credit_payload(&second_doc, json!({})),
            random_uuid(),
            &original.id,
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        let err = register(
            &finance,
            credit_payload(&original.evidence, json!({})),
            random_uuid(),
            &original.id,
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        let same_sha =
            seed_accounting_evidence_document(&db, &finance, "clean", Some(&original.evidence.sha))
                .await?;
        let err = register(
            &finance,
            credit_payload(&same_sha, json!({})),
            random_uuid(),
            &original.id,
        )
        .await
        .expect_err("expected cannot be reused");
        assert!(
            err.matches("cannot be reused"),
            "expected cannot be reused, got {err}"
        );

        let attached = seed_accounting_evidence_document(&db, &finance, "clean", None).await?;
        let course = random_uuid();
        let template = random_uuid();
        db.sql(&format!(
            "insert into public.course_templates(id,title) values({template},'Fictional booklet');
    insert into public.course_runs(id,template_id,organisation_id) values({course},{template},{org});
    insert into private.course_resources(run_id,version_id,audience,category,created_by)
      values({course},{ver},'all','material',{finance});",
            template = q(&template),
            course = q(&course),
            org = q(&org),
            ver = q(&attached.version),
            finance = q(&finance),
        ))
        .await?;

        let err = register(
            &finance,
            credit_payload(&attached, json!({})),
            random_uuid(),
            &original.id,
        )
        .await
        .expect_err("expected previous attachments");
        assert!(
            err.matches("previous attachments"),
            "expected previous attachments, got {err}"
        );
        println!("PASS only positive original-currency evidence with an exact dedicated clean PDF is registerable");

        rpc(
            &db,
            &finance,
            "record_customer_invoice_payment",
            &[
                q(&original.id),
                q("100.00"),
                q("2020-03-01T00:00:00Z"),
                q("Fictional payment"),
                q(&random_uuid()),
            ],
        )
        .await?;
        let before = get_export().await?;
        let accepted = accepted_charge().await?;
        let key = random_uuid();
        let first = register(
            &finance,
            credit_payload(&private_pdf, json!({})),
            key.clone(),
            &original.id,
        )
        .await?;
        assert_eq!(
            register(
                &finance,
                credit_payload(&private_pdf, json!({})),
                key.clone(),
                &original.id,
            )
            .await?,
            first
        );
        let err = register(
            &finance,
            credit_payload(&private_pdf, json!({ "reason": "A different filed reason" })),
            key.clone(),
            &original.id,
        )
        .await
        .expect_err("expected request key conflict");
        assert!(
            err.matches("request key conflict"),
            "expected request key conflict, got {err}"
        );

        let record = &history(&second_finance, &original.id, default_cursor()).await?["items"][0];
        assert_eq!(record["id"], first["id"]);
        assert_eq!(record["invoice_id"], original.id);
        assert_eq!(record["currency"], "AUD");
        assert_eq!(record["amount"], "12.03");
        assert_eq!(record["document_version_id"], private_pdf.version);
        assert_eq!(record["document_sha256"], private_pdf.sha);
        assert_eq!(accepted_charge().await?, accepted);
        assert_eq!(get_export().await?, before);
        assert_eq!(before["invoices"][0]["paid_total"], "100.00");
        assert_eq!(before["invoices"][0]["outstanding_total"], "0.00");
        assert_eq!(before["invoices"][0]["credit_note_reference"], Value::Null);

        let first_id = first["id"]
            .as_str()
            .ok_or_else(|| QaError::new("Missing credit note id"))?;
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.audit_events where action='accounting.customer_credit_note_registered' and resource_id={}",
                q(first_id),
            ))
            .await?,
            "1"
        );
        println!("PASS evidence can link a paid invoice without changing balances, exports, taxes or accepted charges");

        let dup_doc = seed_accounting_evidence_document(&db, &finance, "clean", None).await?;
        let err = register(
            &finance,
            credit_payload(&dup_doc, json!({ "reference": "fictional cr-01" })),
            random_uuid(),
            &other.id,
        )
        .await
        .expect_err("expected 23505");
        assert!(err.matches("23505"), "expected 23505, got {err}");

        let (job0, job1) = tokio::join!(
            seed_accounting_evidence_document(&db, &finance, "clean", None),
            seed_accounting_evidence_document(&db, &second_finance, "clean", None),
        );
        let job0 = job0?;
        let job1 = job1?;
        let (attempt0, attempt1) = tokio::join!(
            register(
                &finance,
                credit_payload(
                    &job0,
                    json!({ "reference": "Fictional concurrent 0", "amount": "60.00" }),
                ),
                random_uuid(),
                &original.id,
            ),
            register(
                &second_finance,
                credit_payload(
                    &job1,
                    json!({ "reference": "Fictional concurrent 1", "amount": "60.00" }),
                ),
                random_uuid(),
                &original.id,
            ),
        );
        let attempts = [attempt0, attempt1];
        let ok_count = attempts.iter().filter(|r| r.is_ok()).count();
        assert_eq!(ok_count, 1, "expected exactly 1 concurrent credit to succeed");
        let rej_err = attempts
            .iter()
            .find_map(|r| r.as_ref().err())
            .expect("expected 1 concurrent credit to fail");
        assert!(
            rej_err.matches("exceed the original"),
            "expected exceed the original, got {rej_err}"
        );

        let page = history(
            &finance,
            &original.id,
            ["null".to_owned(), "null".to_owned(), "1".to_owned()],
        )
        .await?;
        assert_eq!(page["has_more"], true);
        let page_created_at = page["items"][0]["created_at"]
            .as_str()
            .ok_or_else(|| QaError::new("Missing page item created_at"))?;
        let page_id = page["items"][0]["id"]
            .as_str()
            .ok_or_else(|| QaError::new("Missing page item id"))?;
        let next = history(
            &finance,
            &original.id,
            [q(page_created_at), q(page_id), "1".to_owned()],
        )
        .await?;
        assert_eq!(next["items"][0]["id"], first["id"]);
        assert_eq!(next["has_more"], false);

        let err = history(
            &finance,
            &original.id,
            ["null".to_owned(), q(first_id), "1".to_owned()],
        )
        .await
        .expect_err("expected Invalid customer credit note page cursor");
        assert!(
            err.matches("Invalid customer credit note page cursor"),
            "expected Invalid customer credit note page cursor, got {err}"
        );
        println!("PASS concurrent credits cannot exceed the invoice total and reference/cursor boundaries hold");

        assert_eq!(
            db.actor(
                &second_finance,
                &format!(
                    "select count(*) from public.document_versions where id={}",
                    q(&private_pdf.version),
                ),
            )
            .await?,
            "1"
        );
        for who in [&teacher, &manager, &customer] {
            assert_eq!(
                db.actor(
                    who,
                    &format!(
                        "select count(*) from public.document_versions where id={}",
                        q(&private_pdf.version),
                    ),
                )
                .await?,
                "0"
            );
        }

        let err = db
            .sql(&format!(
                "update public.documents set original_name='changed.pdf' where id={}",
                q(&private_pdf.document),
            ))
            .await
            .expect_err("expected immutable");
        assert!(err.matches("immutable"), "expected immutable, got {err}");

        let err = db
            .sql(&format!(
                "update public.document_versions set sha256={} where id={}",
                q(&"b".repeat(64)),
                q(&private_pdf.version),
            ))
            .await
            .expect_err("expected immutable");
        assert!(err.matches("immutable"), "expected immutable, got {err}");

        let err = db
            .sql(&format!(
                "delete from private.accounting_customer_credit_notes where id={}",
                q(first_id),
            ))
            .await
            .expect_err("expected immutable");
        assert!(err.matches("immutable"), "expected immutable, got {err}");

        assert_eq!(
            db.sql(&format!(
                "select private.course_document_is_dedicated({})",
                q(&private_pdf.document),
            ))
            .await?,
            "t"
        );

        db.sql(&format!(
            "delete from public.user_roles where user_id={} and role='admin'",
            q(&finance),
        ))
        .await?;

        assert_eq!(
            db.actor(
                &finance,
                &format!(
                    "select count(*) from public.document_versions where id={}",
                    q(&private_pdf.version),
                ),
            )
            .await?,
            "0"
        );
        let err = register(
            &finance,
            credit_payload(&private_pdf, json!({})),
            key,
            &original.id,
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "expected 42501, got {err}");
        let err = history(&finance, &original.id, default_cursor())
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "expected 42501, got {err}");
        println!("PASS current permission, exact-version ACL and immutable receipts prevent document reassignment");

        Ok(())
    })
    .await
    .expect("db_accounting_credit_notes failed");
}
