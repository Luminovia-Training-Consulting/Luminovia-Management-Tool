//! Ported from `scripts/company-invoice-intake-db-tests.mjs`.
//! Exercises scoped company intake, frozen documents and actual ledger approval independently of hosted data.

use std::collections::HashSet;

use serde_json::{Value, json};

use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

fn json_arg(value: &Value) -> String {
    format!("{}::jsonb", q(&value.to_string()))
}

async fn rpc(db: &TestDatabase, who: &str, name: &str, args: &[String]) -> Result<Value, QaError> {
    db.actor_json(who, &format!("select public.{name}({})", args.join(",")))
        .await
}

async fn invoice_count(db: &TestDatabase) -> Result<String, QaError> {
    db.sql("select count(*) from private.accounting_customer_invoices")
        .await
}

async fn has_pdf(db: &TestDatabase, who: &str, id: &str) -> Result<String, QaError> {
    db.actor(
        who,
        &format!(
            "select count(*) from public.document_versions where id={}",
            q(id)
        ),
    )
    .await
}

struct PdfIds {
    id: String,
    version: String,
}

async fn pdf(db: &TestDatabase, owner: &str, clean: bool) -> Result<PdfIds, QaError> {
    let id = random_uuid();
    let version = random_uuid();
    let key = random_uuid();
    let status = if clean { "clean" } else { "quarantined" };
    db.sql(&format!(
        "insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)
      values ({},{},{},'personal','material','Fictional PDF','application/pdf',100,{},{});
      insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,sha256,status)
      values ({},{},{},{},1,{},'Fictional PDF','application/pdf',100,{},{});
      update public.documents set current_version_id={} where id={};",
        q(&id),
        q(owner),
        q(owner),
        q(status),
        q(&key),
        q(&version),
        q(&id),
        q(owner),
        q(&key),
        q(&format!("{owner}/{version}")),
        q(&"b".repeat(64)),
        q(status),
        q(&version),
        q(&id),
    ))
    .await?;
    Ok(PdfIds { id, version })
}

async fn agreement(
    db: &TestDatabase,
    org: &str,
    teacher: &str,
    currency: &str,
) -> Result<String, QaError> {
    let id = random_uuid();
    let job = random_uuid();
    db.sql(&format!(
        "insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms)
      values ({},'Fixture teaching agreement','Fixture invoice company','online','filled',100.01,100.01,{},'fixed_total','Accepted terms');
      insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version)
      values ({},{},{},{},100.01,100.01,{},'fixed_total','Accepted terms',1);
      insert into private.claim_revenue_ledger(claim_id,job_id,organisation_id,lecturer_id,gross_amount,gross_total_amount,platform_percent,platform_total_amount,lecturer_net_amount,lecturer_net_total_amount,currency)
      values ({},{},{},{},200.03,200.03,50,100.02,100.01,100.01,{});",
        q(&job),
        q(currency),
        q(&id),
        q(&job),
        q(teacher),
        q(&random_uuid()),
        q(currency),
        q(&id),
        q(&job),
        q(org),
        q(teacher),
        q(currency),
    ))
    .await?;
    Ok(id)
}

#[derive(Default)]
struct AgreementPageOpts<'a> {
    org: Option<&'a str>,
    search: Option<&'a str>,
    cursor: Option<(&'a str, &'a str)>,
    cursor_accepted_at: Option<&'a str>,
    cursor_claim_id: Option<&'a str>,
    selected: &'a [Option<&'a str>],
}

#[tokio::test]
async fn db_company_invoice_intake() {
    if !crate::qa::require_portal_test_mode("db_company_invoice_intake") {
        return;
    }

    with_default_test_database("company_invoice_intake", |db| async move {
        let teacher = random_uuid();
        let company = random_uuid();
        let colleague = random_uuid();
        let foreign = random_uuid();
        let manager = random_uuid();
        let admin = random_uuid();
        let unrelated = random_uuid();

        let organisation = random_uuid();
        let other = random_uuid();

        let roles = [
            (&teacher, "lecturer"),
            (&company, "client"),
            (&colleague, "client"),
            (&foreign, "client"),
            (&manager, "management"),
            (&admin, "admin"),
            (&unrelated, "lecturer"),
        ];

        let users_values = roles
            .iter()
            .map(|(id, _)| format!("({},{})", q(id), q(&format!("{id}@invoice-intake.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        let roles_values = roles
            .iter()
            .map(|(id, role)| format!("({},{})", q(id), q(role)))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "insert into auth.users(id,email) values {users_values};
    insert into public.user_roles(user_id,role) values {roles_values};
    insert into public.organisations(id,name) values ({},'Fixture invoice company'),({},'Fixture unrelated company');
    insert into public.client_organisation_memberships(user_id,organisation_id)
    values ({},{}),({},{}),({},{});",
            q(&organisation),
            q(&other),
            q(&company),
            q(&organisation),
            q(&colleague),
            q(&organisation),
            q(&foreign),
            q(&other),
        ))
        .await?;

        let file = pdf(&db, &company, true).await?;
        let other_file = pdf(&db, &foreign, true).await?;
        let unclean = pdf(&db, &company, false).await?;
        let agreement_id = agreement(&db, &organisation, &teacher, "EUR").await?;
        let second_agreement = agreement(&db, &organisation, &teacher, "EUR").await?;
        let foreign_agreement = agreement(&db, &other, &teacher, "EUR").await?;

        let candidate = json!({
            "claim_ids": [agreement_id],
            "number": "FICTIONAL-001",
            "issued_on": "2001-01-01",
            "due_on": "2001-02-01",
            "currency": "EUR",
            "total_amount": "200.03",
            "document_version_id": file.version,
            "difference_reason": "",
        });

        let submit = |payload: &Value, key: &str, who: &str, org: &str| {
            let db = db.clone();
            let args = vec![q(org), q(key), json_arg(payload)];
            let who = who.to_owned();
            async move { rpc(&db, &who, "submit_company_invoice_intake", &args).await }
        };
        let review = |id: &str, version: i64, action: &str, reason: &str, key: &str, who: &str| {
            let db = db.clone();
            let args = vec![
                q(id),
                version.to_string(),
                q(action),
                q(reason),
                q(key),
            ];
            let who = who.to_owned();
            async move { rpc(&db, &who, "review_company_invoice_intake", &args).await }
        };
        let list = |who: &str, org: Option<&str>, status: Option<&str>| {
            let db = db.clone();
            let args = vec![
                org.map_or_else(|| "null".to_owned(), q),
                status.map_or_else(|| "null".to_owned(), q),
            ];
            let who = who.to_owned();
            async move { rpc(&db, &who, "company_invoice_intakes", &args).await }
        };
        let candidates = |who: &str, org: &str| {
            let db = db.clone();
            let args = vec![q(org)];
            let who = who.to_owned();
            async move { rpc(&db, &who, "company_invoice_intake_candidates", &args).await }
        };
        let agreement_page = |who: &str, opts: AgreementPageOpts<'_>| {
            let db = db.clone();
            let org_sql = opts.org.map_or_else(|| "null".to_owned(), q);
            let search_sql = opts.search.map_or_else(|| "null".to_owned(), q);
            let accepted_at = opts
                .cursor
                .map(|(a, _)| a)
                .or(opts.cursor_accepted_at)
                .map_or_else(|| "null".to_owned(), q);
            let claim_id = opts
                .cursor
                .map(|(_, c)| c)
                .or(opts.cursor_claim_id)
                .map_or_else(|| "null".to_owned(), q);
            let selected_elems = opts
                .selected
                .iter()
                .map(|id| id.map_or_else(|| "null".to_owned(), q))
                .collect::<Vec<_>>()
                .join(",");
            let args = vec![
                org_sql,
                search_sql,
                accepted_at,
                claim_id,
                format!("array[{selected_elems}]::uuid[]"),
            ];
            let who = who.to_owned();
            async move { rpc(&db, &who, "company_invoice_intake_candidates_page", &args).await }
        };

        let company_candidates = candidates(&company, &organisation).await?;
        let claim_ids: HashSet<String> = company_candidates
            .as_array()
            .expect("candidates array")
            .iter()
            .map(|row| row["claim_id"].as_str().expect("claim_id").to_owned())
            .collect();
        assert_eq!(
            claim_ids,
            HashSet::from([agreement_id.clone(), second_agreement.clone()])
        );
        assert!(
            company_candidates
                .as_array()
                .expect("candidates array")
                .iter()
                .all(|row| row["accepted_charge"] == "200.03")
        );

        for denied in [
            candidates(&foreign, &organisation).await,
            candidates(&manager, &organisation).await,
        ] {
            let err = denied.expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
        }

        let sel_two = [Some(agreement_id.as_str()), Some(foreign_agreement.as_str())];
        let first_agreement_page = agreement_page(
            &company,
            AgreementPageOpts {
                org: Some(&organisation),
                search: Some(""),
                selected: &sel_two,
                ..Default::default()
            },
        )
        .await?;
        assert_eq!(first_agreement_page["items"], company_candidates);
        let expected_selected: Vec<Value> = first_agreement_page["items"]
            .as_array()
            .expect("items")
            .iter()
            .filter(|item| item["claim_id"] == agreement_id)
            .cloned()
            .collect();
        assert_eq!(first_agreement_page["selected"], Value::Array(expected_selected));
        assert_eq!(first_agreement_page["next_cursor"], Value::Null);

        for who in [&foreign, &manager, &admin, &unrelated] {
            let err = agreement_page(
                who,
                AgreementPageOpts {
                    org: Some(&organisation),
                    search: Some(""),
                    ..Default::default()
                },
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
        }

        let err = list(&company, None, None).await.expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        let mut bad_claim = candidate.clone();
        bad_claim["claim_ids"] = json!([foreign_agreement]);
        let mut bad_other_file = candidate.clone();
        bad_other_file["document_version_id"] = json!(other_file.version);
        let mut bad_unclean = candidate.clone();
        bad_unclean["document_version_id"] = json!(unclean.version);
        let mut bad_currency = candidate.clone();
        bad_currency["currency"] = json!("CHF");

        for payload in [bad_claim, bad_other_file, bad_unclean, bad_currency] {
            let err = submit(&payload, &random_uuid(), &company, &organisation)
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
        }

        let mut bad_number = candidate.clone();
        bad_number["number"] = json!("");
        bad_number["total_amount"] = json!("200.030");
        let err = submit(&bad_number, &random_uuid(), &company, &organisation)
            .await
            .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");

        assert_eq!(invoice_count(&db).await?, "0");
        println!(
            "PASS Company intake candidates and submitted evidence stay tenant and original-currency scoped"
        );

        let submission_key = random_uuid();
        let submitted = submit(&candidate, &submission_key, &company, &organisation).await?;
        let submitted_id = submitted["id"].as_str().expect("submitted id").to_owned();
        assert_eq!(submitted["status"], "pending");

        let sel_one = [Some(agreement_id.as_str())];
        let reserved = agreement_page(
            &company,
            AgreementPageOpts {
                org: Some(&organisation),
                search: Some(""),
                selected: &sel_one,
                ..Default::default()
            },
        )
        .await?;
        let reserved_ids: Vec<&str> = reserved["items"]
            .as_array()
            .expect("items")
            .iter()
            .map(|r| r["claim_id"].as_str().expect("claim_id"))
            .collect();
        assert_eq!(reserved_ids, vec![second_agreement.as_str()]);
        assert_eq!(reserved["selected"], json!([]));
        assert_eq!(submitted["accepted_amount"], "200.03");
        assert_eq!(submitted["agreements"][0]["claim_id"], agreement_id);
        assert_eq!(submitted["agreements"][0]["accepted_charge"], "200.03");
        assert_eq!(submitted["pdf_name"], "Fictional PDF");
        assert_eq!(submitted["document_id"], file.id);
        assert_eq!(
            submit(&candidate, &submission_key, &company, &organisation).await?,
            submitted
        );

        let mut conflict_payload = candidate.clone();
        conflict_payload["number"] = json!("FICTIONAL-CONFLICT");
        let err = submit(&conflict_payload, &submission_key, &company, &organisation)
            .await
            .expect_err("expected PT409");
        assert!(err.matches("PT409"), "{err}");

        let err = submit(&candidate, &random_uuid(), &company, &organisation)
            .await
            .expect_err("expected PT409");
        assert!(err.matches("PT409"), "{err}");

        assert_eq!(invoice_count(&db).await?, "0");
        assert_eq!(has_pdf(&db, &company, &file.version).await?, "1");
        assert_eq!(has_pdf(&db, &manager, &file.version).await?, "1");
        assert_eq!(has_pdf(&db, &foreign, &file.version).await?, "0");
        assert_eq!(has_pdf(&db, &unrelated, &file.version).await?, "0");
        assert_eq!(
            list(&colleague, Some(&organisation), None).await?[0]["id"],
            submitted["id"]
        );

        let err = list(&foreign, Some(&organisation), None)
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");
        assert_eq!(list(&foreign, Some(&other), None).await?, json!([]));

        let err = db
            .sql(&format!(
                "update public.documents set original_name='changed' where id={}",
                q(&file.id)
            ))
            .await
            .expect_err("expected 23514");
        assert!(err.matches("23514"), "{err}");

        let err = db
            .sql(&format!(
                "delete from public.document_versions where id={}",
                q(&file.version)
            ))
            .await
            .expect_err("expected 23514");
        assert!(err.matches("23514"), "{err}");

        let preview = db
            .sql_json(&format!(
                "select private.deletion_snapshot('document',{})",
                q(&file.id)
            ))
            .await?;
        assert!(
            preview["blockers"]
                .as_array()
                .expect("blockers")
                .iter()
                .any(|b| b["kind"] == "private.company_invoice_intakes")
        );

        let admin_file = pdf(&db, &admin, true).await?;
        let mut admin_candidate = candidate.clone();
        admin_candidate["document_version_id"] = json!(admin_file.version);
        let err = rpc(
            &db,
            &admin,
            "register_customer_invoice",
            &[json_arg(&admin_candidate), q(&random_uuid())],
        )
        .await
        .expect_err("expected PT409");
        assert!(err.matches("PT409"), "{err}");
        println!(
            "PASS Pending intake is retryable, reserves the accepted claim, and freezes exactly the associated PDF"
        );

        let management_access = rpc(&db, &manager, "accounting_access", &[]).await?;
        assert_eq!(
            management_access["can_review_company_invoice_intakes"],
            true
        );
        assert_eq!(management_access["can_manage_customer_invoices"], false);

        let err = rpc(
            &db,
            &manager,
            "register_customer_invoice",
            &[json_arg(&candidate), q(&random_uuid())],
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        let err = review(&submitted_id, 1, "approve", "", &random_uuid(), &company)
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        let err = review(&submitted_id, 2, "approve", "", &random_uuid(), &manager)
            .await
            .expect_err("expected PT409");
        assert!(err.matches("PT409"), "{err}");

        let approval_key = random_uuid();
        let approved = review(&submitted_id, 1, "approve", "", &approval_key, &manager).await?;
        assert_eq!(approved["status"], "approved");
        assert_eq!(approved["version"], 2);
        assert_eq!(approved["agreements"], submitted["agreements"]);
        assert_eq!(
            review(&submitted_id, 1, "approve", "", &approval_key, &manager).await?,
            approved
        );

        let err = review(&submitted_id, 1, "approve", "", &random_uuid(), &admin)
            .await
            .expect_err("expected PT409");
        assert!(err.matches("PT409"), "{err}");

        assert_eq!(invoice_count(&db).await?, "1");
        let invoice_id = approved["invoice_id"].as_str().expect("invoice_id");
        assert_eq!(
            db.sql(&format!(
                "select total_amount::text from private.accounting_customer_invoices where id={}",
                q(invoice_id)
            ))
            .await?,
            "200.03"
        );
        assert_eq!(
            db.sql(&format!(
                "select kind from public.documents where id={}",
                q(&file.id)
            ))
            .await?,
            "invoice"
        );
        assert_eq!(
            db.sql(&format!(
                "select gross_total_amount::text from private.claim_revenue_ledger where claim_id={}",
                q(&agreement_id)
            ))
            .await?,
            "200.03"
        );
        assert_eq!(has_pdf(&db, &manager, &file.version).await?, "1");

        db.sql(&format!(
            "update public.client_organisation_memberships set removed_at=now() where user_id={} and organisation_id={}",
            q(&company),
            q(&organisation)
        ))
        .await?;
        let err = list(&company, Some(&organisation), None)
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");
        assert_eq!(has_pdf(&db, &company, &file.version).await?, "0");
        println!(
            "PASS Only current Management can approve an exact version once without broad gross finance permission"
        );

        let for_rejection = pdf(&db, &colleague, true).await?;
        let mut reject_input = candidate.clone();
        reject_input["claim_ids"] = json!([second_agreement]);
        reject_input["number"] = json!("FICTIONAL-002");
        reject_input["total_amount"] = json!("199.99");
        reject_input["document_version_id"] = json!(for_rejection.version);

        let review_case = submit(&reject_input, &random_uuid(), &colleague, &organisation).await?;
        let review_case_id = review_case["id"].as_str().expect("review_case id").to_owned();

        let err = review(&review_case_id, 1, "approve", "", &random_uuid(), &manager)
            .await
            .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");

        let err = review(&review_case_id, 1, "reject", "x", &random_uuid(), &manager)
            .await
            .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");

        let reject_key = random_uuid();
        let rejected = review(
            &review_case_id,
            1,
            "reject",
            "Fictional evidence differs",
            &reject_key,
            &manager,
        )
        .await?;
        assert_eq!(rejected["status"], "rejected");
        assert_eq!(rejected["document_id"], Value::Null);
        assert_eq!(rejected["document_version_id"], Value::Null);
        assert_eq!(
            review(
                &review_case_id,
                1,
                "reject",
                "Fictional evidence differs",
                &reject_key,
                &manager,
            )
            .await?,
            rejected
        );
        assert_eq!(has_pdf(&db, &manager, &for_rejection.version).await?, "0");
        assert_eq!(has_pdf(&db, &colleague, &for_rejection.version).await?, "1");
        assert_eq!(invoice_count(&db).await?, "1");
        assert!(
            candidates(&colleague, &organisation)
                .await?
                .as_array()
                .expect("candidates")
                .iter()
                .any(|c| c["claim_id"] == second_agreement)
        );
        assert_eq!(
            db.sql("select count(*) from public.audit_events where action='accounting.company_invoice_rejected'")
                .await?,
            "1"
        );

        let activity = rpc(
            &db,
            &manager,
            "admin_audit_events",
            &[
                "null".to_owned(),
                "null".to_owned(),
                q("accounting.company_invoice_rejected"),
            ],
        )
        .await?;
        assert_eq!(activity["items"][0]["resource_id"], review_case_id);
        let items_str = activity["items"].to_string();
        assert!(!items_str.contains("FICTIONAL-002"));
        assert!(!items_str.contains("Fictional evidence differs"));
        assert_eq!(
            db.sql("select has_function_privilege('authenticated','private.register_customer_invoice_for_intake(jsonb,uuid,uuid)','execute')")
                .await?,
            "f"
        );
        println!(
            "PASS Rejection requires a reason, releases the claim and PDF, and records no financial effect"
        );

        let mut concurrent_input = reject_input.clone();
        concurrent_input["total_amount"] = json!("200.03");
        let concurrent_case =
            submit(&concurrent_input, &random_uuid(), &colleague, &organisation).await?;
        let concurrent_id = concurrent_case["id"].as_str().expect("concurrent id");

        let (d1, d2) = tokio::join!(
            review(concurrent_id, 1, "approve", "", &random_uuid(), &manager),
            review(concurrent_id, 1, "approve", "", &random_uuid(), &admin),
        );
        let decisions = [d1, d2];
        assert_eq!(decisions.iter().filter(|r| r.is_ok()).count(), 1);
        let rejected_decision = decisions
            .iter()
            .find(|r| r.is_err())
            .expect("one rejection")
            .as_ref()
            .expect_err("err");
        assert!(rejected_decision.matches("PT409"), "{rejected_decision}");
        assert_eq!(invoice_count(&db).await?, "2");
        println!("PASS Concurrent independent reviewers cannot record the same intake twice");

        // Use tied timestamps across the page boundary and a large older history
        // to verify that the cursor never skips or repeats an invoice.
        db.sql(&format!(
            "insert into private.company_invoice_intakes (
      organisation_id,submitted_by,submission_key,submission_fingerprint,number,issued_on,due_on,
      currency,total_amount,accepted_amount,difference_reason,status,submitted_at,reviewed_at)
    select organisation,{},gen_random_uuid(),'fixture','Fictional history '||entry,
        '2000-01-01','2000-01-31','EUR',200.03,200.03,'','rejected','2000-01-02T00:00:00Z','2000-01-03T00:00:00Z'
    from (values ({}::uuid),({}::uuid)) tenant(organisation)
    cross join generate_series(1,121) entry;",
            q(&company),
            q(&organisation),
            q(&other),
        ))
        .await?;

        let page = |who: &str, scope: Option<&str>, status: Option<&str>, cursor: Option<&Value>| {
            let db = db.clone();
            let args = vec![
                scope.map_or_else(|| "null".to_owned(), q),
                status.map_or_else(|| "null".to_owned(), q),
                cursor
                    .and_then(|c| c["submitted_at"].as_str())
                    .map_or_else(|| "null".to_owned(), q),
                cursor
                    .and_then(|c| c["id"].as_str())
                    .map_or_else(|| "null".to_owned(), q),
            ];
            let who = who.to_owned();
            async move { rpc(&db, &who, "company_invoice_intakes", &args).await }
        };

        let legacy = rpc(
            &db,
            &colleague,
            "company_invoice_intakes",
            &[q(&organisation), q("rejected")],
        )
        .await?;
        assert_eq!(legacy.as_array().expect("legacy").len(), 100);

        let mut fetched: Vec<Value> = Vec::new();
        let mut cursor: Option<Value> = None;
        loop {
            let batch = page(&colleague, Some(&organisation), Some("rejected"), cursor.as_ref()).await?;
            let items = batch["items"].as_array().expect("items");
            assert!(items.len() <= 25);
            assert!(
                items
                    .iter()
                    .all(|item| item["organisation_id"] == organisation && item["status"] == "rejected")
            );
            fetched.extend(items.iter().cloned());
            let next = batch["next_cursor"].clone();
            if next.is_null() {
                break;
            }
            cursor = Some(next);
        }
        assert_eq!(
            fetched
                .iter()
                .filter(|item| item["number"]
                    .as_str()
                    .is_some_and(|s| s.starts_with("Fictional history ")))
                .count(),
            121
        );
        let fetched_ids: HashSet<&str> = fetched
            .iter()
            .map(|item| item["id"].as_str().expect("id"))
            .collect();
        assert_eq!(fetched_ids.len(), fetched.len());
        assert_eq!(
            &fetched[..100],
            legacy.as_array().expect("legacy").as_slice()
        );

        let reviewer_page = page(&manager, None, Some("rejected"), None).await?;
        assert_eq!(reviewer_page["items"].as_array().expect("items").len(), 25);

        let err = page(
            &foreign,
            Some(&organisation),
            Some("rejected"),
            Some(&reviewer_page["next_cursor"]),
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        let err = page(
            &company,
            Some(&organisation),
            Some("rejected"),
            Some(&reviewer_page["next_cursor"]),
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        let err = page(&colleague, None, Some("rejected"), None)
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        let err = rpc(
            &db,
            &manager,
            "company_invoice_intakes",
            &[
                "null".to_owned(),
                "null".to_owned(),
                "null".to_owned(),
                q(&random_uuid()),
            ],
        )
        .await
        .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");
        println!(
            "PASS Cursor pages retain legacy order and current company and review scope beyond 100 tied rows"
        );

        // These historical agreements deliberately exceed the old picker ceiling.
        // Most share one accepted timestamp and the literal title belongs to the last row.
        db.sql(&format!(
            "with fixture as materialized (
      select entry,gen_random_uuid() job_id,gen_random_uuid() claim_id from generate_series(1,212) entry
    ), jobs as (
      insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms)
      select f.job_id,case when f.entry=1 then 'Fictional 100%_Special agreement' else 'Fictional 100XXSpecial agreement '||f.entry end,
        'Fictional company','online','filled',100.01,100.01,'EUR','fixed_total','Accepted terms'
      from fixture f returning id
    ), claims as (
      insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version)
      select f.claim_id,f.job_id,{},gen_random_uuid(),100.01,100.01,'EUR','fixed_total','Accepted terms',1
      from fixture f join jobs j on j.id=f.job_id returning id,job_id
    )
    insert into private.claim_revenue_ledger(claim_id,job_id,organisation_id,lecturer_id,gross_amount,gross_total_amount,
      platform_percent,platform_total_amount,lecturer_net_amount,lecturer_net_total_amount,currency,accepted_at)
    select c.id,c.job_id,{},{},200.03,200.03,50,100.02,100.01,100.01,'EUR',
      case when f.entry=1 then '2000-01-01T00:00:00Z'::timestamptz else '2000-01-02T00:00:00Z'::timestamptz end
    from claims c join fixture f on f.claim_id=c.id;",
            q(&teacher),
            q(&organisation),
            q(&teacher),
        ))
        .await?;

        let legacy_agreements = candidates(&colleague, &organisation).await?;
        assert_eq!(legacy_agreements.as_array().expect("legacy").len(), 200);

        let mut all_agreements: Vec<Value> = Vec::new();
        let mut before: Option<Value> = None;
        for _ in 0..10 {
            let cursor_pair = before.as_ref().map(|b| {
                (
                    b["accepted_at"].as_str().expect("accepted_at"),
                    b["claim_id"].as_str().expect("claim_id"),
                )
            });
            let current = agreement_page(
                &colleague,
                AgreementPageOpts {
                    org: Some(&organisation),
                    search: Some(""),
                    cursor: cursor_pair,
                    ..Default::default()
                },
            )
            .await?;
            let items = current["items"].as_array().expect("items");
            assert!(items.len() <= 25);
            all_agreements.extend(items.iter().cloned());
            let next = current["next_cursor"].clone();
            if next.is_null() {
                before = None;
                break;
            }
            assert_eq!(next["claim_id"], items.last().expect("last")["claim_id"]);
            before = Some(next);
        }
        assert!(before.is_none());
        assert_eq!(all_agreements.len(), 212);
        let all_claim_ids: HashSet<&str> = all_agreements
            .iter()
            .map(|r| r["claim_id"].as_str().expect("claim_id"))
            .collect();
        assert_eq!(all_claim_ids.len(), 212);
        assert_eq!(
            &all_agreements[..200],
            legacy_agreements.as_array().expect("legacy").as_slice()
        );

        let older = all_agreements.last().expect("older").clone();
        assert_eq!(older["title"], "Fictional 100%_Special agreement");

        let literal = agreement_page(
            &colleague,
            AgreementPageOpts {
                org: Some(&organisation),
                search: Some("  100%_sPeCiAl  "),
                ..Default::default()
            },
        )
        .await?;
        assert_eq!(
            literal,
            json!({ "items": [older], "next_cursor": null, "selected": [] })
        );

        let older_claim_id = older["claim_id"].as_str().expect("claim_id");
        let sel_three = [
            Some(older_claim_id),
            Some(foreign_agreement.as_str()),
            Some(agreement_id.as_str()),
        ];
        let selected = agreement_page(
            &colleague,
            AgreementPageOpts {
                org: Some(&organisation),
                search: Some("Nothing matches this filter"),
                selected: &sel_three,
                ..Default::default()
            },
        )
        .await?;
        assert_eq!(
            selected,
            json!({ "items": [], "next_cursor": null, "selected": [older] })
        );

        let sel_older = [Some(older_claim_id)];
        let err = agreement_page(
            &company,
            AgreementPageOpts {
                org: Some(&organisation),
                search: Some(""),
                selected: &sel_older,
                ..Default::default()
            },
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        let err = agreement_page(
            &colleague,
            AgreementPageOpts {
                org: Some(&organisation),
                search: Some(""),
                cursor_claim_id: Some(older_claim_id),
                ..Default::default()
            },
        )
        .await
        .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");

        let err = agreement_page(
            &colleague,
            AgreementPageOpts {
                org: Some(&organisation),
                search: Some(""),
                cursor: Some(("infinity", older_claim_id)),
                ..Default::default()
            },
        )
        .await
        .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");

        let long_search = "x".repeat(101);
        let err = agreement_page(
            &colleague,
            AgreementPageOpts {
                org: Some(&organisation),
                search: Some(&long_search),
                ..Default::default()
            },
        )
        .await
        .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");

        let sel_null = [None];
        let err = agreement_page(
            &colleague,
            AgreementPageOpts {
                org: Some(&organisation),
                search: Some(""),
                selected: &sel_null,
                ..Default::default()
            },
        )
        .await
        .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");

        let fifty_one: Vec<String> = (0..51).map(|_| random_uuid()).collect();
        let fifty_one_refs: Vec<Option<&str>> =
            fifty_one.iter().map(|s| Some(s.as_str())).collect();
        let err = agreement_page(
            &colleague,
            AgreementPageOpts {
                org: Some(&organisation),
                search: Some(""),
                selected: &fifty_one_refs,
                ..Default::default()
            },
        )
        .await
        .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");

        assert_eq!(
            db.sql("select has_function_privilege('authenticated',
    'private.company_invoice_intake_candidate_rows(uuid,text,timestamptz,uuid,uuid[],integer)','execute')")
                .await?,
            "f"
        );
        for role in ["anon", "service_role"] {
            assert_eq!(
                db.sql(&format!(
                    "select has_function_privilege({},
      'public.company_invoice_intake_candidates_page(uuid,text,timestamptz,uuid,uuid[])','execute')",
                    q(role)
                ))
                .await?,
                "f"
            );
        }
        println!(
            "PASS Agreement pages search beyond 200, preserve tied order and recheck selected financial records"
        );

        Ok(())
    })
    .await
    .expect("db_company_invoice_intake failed");
}
