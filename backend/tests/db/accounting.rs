//! Ported from `scripts/accounting-db-tests.mjs`.
//! Real PostgreSQL accounting invariants in a UUID database that the fixture
//! creates and drops; ordinary development/hosted records are never reset.

use std::collections::HashSet;
use std::future::Future;
use std::sync::Arc;
use std::time::Instant;

use serde_json::{Value, json};

use crate::qa;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::{QaError, random_uuid};

struct PdfFixture {
    id: String,
    version: String,
}

struct ClaimFixture {
    id: String,
    job: String,
}

#[derive(Default)]
struct SearchOpts<'a> {
    before: Option<&'a Value>,
    limit: i64,
    aal: &'a str,
}

impl<'a> SearchOpts<'a> {
    fn default_opts() -> Self {
        Self {
            before: None,
            limit: 40,
            aal: "aal1",
        }
    }
}

async fn check<F, Fut>(name: &str, checks: &mut usize, run: F) -> Result<(), QaError>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<(), QaError>>,
{
    run().await?;
    *checks += 1;
    println!("PASS {name}");
    Ok(())
}

async fn rpc(
    db: &TestDatabase,
    who: &str,
    name: &str,
    args: &[String],
    aal: &str,
) -> Result<Value, QaError> {
    let raw = db
        .actor_with_aal(
            who,
            aal,
            &format!("select public.{name}({})", args.join(",")),
        )
        .await?;
    Ok(serde_json::from_str(&raw)?)
}

async fn search_invoices(
    db: &TestDatabase,
    who: &str,
    source: &str,
    term: &str,
    opts: SearchOpts<'_>,
) -> Result<Value, QaError> {
    let before_at = match opts.before {
        Some(b) => q(b["created_at"]
            .as_str()
            .ok_or_else(|| QaError::new("before.created_at missing"))?),
        None => "null".to_owned(),
    };
    let before_id = match opts.before {
        Some(b) => q(b["id"]
            .as_str()
            .ok_or_else(|| QaError::new("before.id missing"))?),
        None => "null".to_owned(),
    };
    rpc(
        db,
        who,
        "accounting_invoice_search",
        &[
            q(source),
            q(term),
            before_at,
            before_id,
            opts.limit.to_string(),
        ],
        opts.aal,
    )
    .await
}

async fn pdf_fixture(
    db: &TestDatabase,
    owner: &str,
    kind: &str,
    clean: bool,
) -> Result<PdfFixture, QaError> {
    let id = random_uuid();
    let version = random_uuid();
    let key = random_uuid();
    let status = if clean { "clean" } else { "quarantined" };
    let hash = "c".repeat(64);
    db.sql(&format!(
        "insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id) values({},{},{},'personal',{},'Fictional accounting.pdf','application/pdf',100,{},{});insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,sha256,status) values({},{},{},{},1,{},'Fictional accounting.pdf','application/pdf',100,{},{});update public.documents set current_version_id={} where id={};",
        q(&id),
        q(owner),
        q(owner),
        q(kind),
        q(status),
        q(&key),
        q(&version),
        q(&id),
        q(owner),
        q(&key),
        q(&format!("{owner}/{version}")),
        q(&hash),
        q(status),
        q(&version),
        q(&id),
    ))
    .await?;
    Ok(PdfFixture { id, version })
}

async fn claim_fixture(
    db: &TestDatabase,
    teacher: &str,
    currency: &str,
    organisation: &str,
) -> Result<ClaimFixture, QaError> {
    let job = random_uuid();
    let id = random_uuid();
    db.sql(&format!(
        "insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms) values({},'Fictional accounting block','Fictional accounting customer','online','filled',100.01,100.01,{},'fixed_total','Fictional accepted terms');insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version) values({},{},{},{},100.01,100.01,{},'fixed_total','Fictional accepted terms',1);insert into private.claim_revenue_ledger(claim_id,job_id,organisation_id,lecturer_id,gross_amount,gross_total_amount,platform_percent,platform_total_amount,lecturer_net_amount,lecturer_net_total_amount,currency) values({},{},{},{},200.03,200.03,50,100.02,100.01,100.01,{});",
        q(&job),
        q(currency),
        q(&id),
        q(&job),
        q(teacher),
        q(&random_uuid()),
        q(currency),
        q(&id),
        q(&job),
        q(organisation),
        q(teacher),
        q(currency),
    ))
    .await?;
    Ok(ClaimFixture { id, job })
}

async fn own_export(
    db: &TestDatabase,
    who: &str,
    source: &str,
    ids: &[&str],
    key: &str,
    aal: &str,
) -> Result<Value, QaError> {
    let id_array = format!(
        "array[{}]::uuid[]",
        ids.iter().map(|id| q(id)).collect::<Vec<_>>().join(",")
    );
    rpc(
        db,
        who,
        "create_accounting_export",
        &[q(source), id_array, q(key)],
        aal,
    )
    .await
}

fn is_sha256_hex(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

#[tokio::test]
async fn db_accounting() {
    if !qa::require_portal_test_mode("db_accounting") {
        return;
    }

    with_default_test_database("accounting", |db: Arc<TestDatabase>| async move {
        let teacher = random_uuid();
        let peer = random_uuid();
        let admin = random_uuid();
        let manager = random_uuid();
        let client = random_uuid();
        let outsider = random_uuid();
        let dual_role = random_uuid();
        let org = random_uuid();
        let other_org = random_uuid();

        let users_sql = [
            &teacher, &peer, &admin, &manager, &client, &outsider, &dual_role,
        ]
        .iter()
        .map(|id| format!("({},{})", q(id), q(&format!("{id}@example.invalid"))))
        .collect::<Vec<_>>()
        .join(",");

        db.sql(&format!(
            "insert into auth.users(id,email) values {users_sql};insert into public.user_roles(user_id,role) values({},'lecturer'),({},'lecturer'),({},'admin'),({},'management'),({},'client'),({},'client'),({},'admin'),({},'client');insert into public.organisations(id,name) values({},'Fictional accounting customer'),({},'Fictional isolated customer');insert into public.client_organisation_memberships(user_id,organisation_id) values({},{}),({},{}),({},{});",
            q(&teacher),
            q(&peer),
            q(&admin),
            q(&manager),
            q(&client),
            q(&outsider),
            q(&dual_role),
            q(&dual_role),
            q(&org),
            q(&other_org),
            q(&client),
            q(&org),
            q(&outsider),
            q(&other_org),
            q(&dual_role),
            q(&org),
        ))
        .await?;

        let mut checks = 0usize;

        let accepted = claim_fixture(&db, &teacher, "AUD", &org).await?;
        let foreign_accepted = claim_fixture(&db, &teacher, "AUD", &other_org).await?;
        let euro = claim_fixture(&db, &teacher, "EUR", &org).await?;

        let invoice = random_uuid();
        let file = pdf_fixture(&db, &teacher, "invoice", true).await?;
        db.sql(&format!(
            "insert into public.invoices(id,user_id,number,issued_on,due_on,currency,total_amount,document_version_id,client_id,status) values({},{},'=FICTIONAL-001','2001-01-01','2001-02-01','AUD',100.01,{},{},'approved');insert into public.invoice_items(invoice_id,claim_id) values({},{});",
            q(&invoice),
            q(&teacher),
            q(&file.version),
            q(&random_uuid()),
            q(&invoice),
            q(&accepted.id),
        ))
        .await?;

        let original = db
            .sql(&format!(
                "select to_jsonb(c)::text from public.job_claims c where id={}",
                q(&accepted.id)
            ))
            .await?;

        check(
            "Private table and fallback ACL bypass denied; own original-currency invoices only",
            &mut checks,
            || async {
                for table in [
                    "accounting_customer_invoices",
                    "accounting_customer_items",
                    "accounting_customer_payments",
                    "accounting_exports",
                    "accounting_operations",
                ] {
                    assert_eq!(
                        db.sql(&format!(
                            "select relrowsecurity from pg_class where oid='private.{table}'::regclass"
                        ))
                        .await?,
                        "t"
                    );
                    let err = db
                        .actor(&teacher, &format!("select * from private.{table}"))
                        .await
                        .expect_err("expected permission denied");
                    assert!(err.matches("permission denied"), "{err}");
                }
                assert_eq!(
                    db.sql("select has_function_privilege('authenticated','private.accounting_document_access_fallback(uuid)','execute')").await?,
                    "f"
                );
                assert_eq!(
                    db.sql("select has_function_privilege('anon','public.accounting_export(uuid)','execute')").await?,
                    "f"
                );
                let rows = rpc(&db, &teacher, "accounting_invoices", &[], "aal1").await?;
                assert_eq!(rows["items"][0]["recorded_total"], "100.01");
                assert_eq!(rows["items"][0]["currency"], "AUD");
                assert_eq!(rows["items"][0]["tax"]["gross"], Value::Null);
                assert_eq!(
                    rpc(&db, &peer, "accounting_invoices", &[], "aal1").await?["items"]
                        .as_array()
                        .expect("items array")
                        .len(),
                    0
                );
                let err = own_export(&db, &peer, "own", &[&invoice], &random_uuid(), "aal1")
                    .await
                    .expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");
                assert_eq!(
                    own_export(
                        &db,
                        &manager,
                        "lecturer_all",
                        &[&invoice],
                        &random_uuid(),
                        "aal1"
                    )
                    .await?["invoices"][0]["id"],
                    invoice
                );
                Ok(())
            },
        )
        .await?;

        check(
            "Invoice search validates its parameters and keeps own and staff scopes",
            &mut checks,
            || async {
                let empty = json!({ "items": [], "has_more": false });
                let own = rpc(&db, &teacher, "accounting_invoices", &[], "aal1").await?;
                let staff = rpc(
                    &db,
                    &manager,
                    "accounting_invoices",
                    &[q("lecturer_all")],
                    "aal1",
                )
                .await?;
                assert_eq!(
                    search_invoices(&db, &teacher, "own", "", SearchOpts::default_opts()).await?,
                    own
                );
                assert_eq!(
                    search_invoices(
                        &db,
                        &teacher,
                        "own",
                        " FICTIONAL-001 ",
                        SearchOpts::default_opts()
                    )
                    .await?,
                    own
                );
                assert_eq!(
                    search_invoices(
                        &db,
                        &manager,
                        "lecturer_all",
                        "=fictional",
                        SearchOpts::default_opts()
                    )
                    .await?,
                    staff
                );
                assert_eq!(
                    search_invoices(
                        &db,
                        &teacher,
                        "own",
                        "Fictional accounting customer",
                        SearchOpts::default_opts()
                    )
                    .await?,
                    empty
                );
                assert_eq!(
                    search_invoices(
                        &db,
                        &peer,
                        "own",
                        "FICTIONAL-001",
                        SearchOpts::default_opts()
                    )
                    .await?,
                    empty
                );
                let err = search_invoices(
                    &db,
                    &teacher,
                    "lecturer_all",
                    "FICTIONAL-001",
                    SearchOpts::default_opts(),
                )
                .await
                .expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");

                let own_created_at = own["items"][0]["created_at"]
                    .as_str()
                    .expect("own created_at");
                let invalid_cases = vec![
                    vec![q("unknown"), q("")],
                    vec![q("own"), "null".to_owned()],
                    vec![q("own"), q(&"x".repeat(101))],
                    vec![q("own"), q(""), q(own_created_at)],
                    vec![q("own"), q(""), q("infinity"), q(&invoice)],
                    vec![
                        q("own"),
                        q(""),
                        "null".to_owned(),
                        "null".to_owned(),
                        "0".to_owned(),
                    ],
                    vec![
                        q("own"),
                        q(""),
                        "null".to_owned(),
                        "null".to_owned(),
                        "101".to_owned(),
                    ],
                ];
                for args in invalid_cases {
                    let err = rpc(&db, &teacher, "accounting_invoice_search", &args, "aal1")
                        .await
                        .expect_err("expected 22023");
                    assert!(err.matches("22023"), "{err}");
                }
                for role in ["anon", "service_role", "authenticated"] {
                    for schema in ["private", "public"] {
                        let expected = if role == "authenticated" { "t" } else { "f" };
                        assert_eq!(
                            db.sql(&format!(
                                "select has_function_privilege({},'{schema}.accounting_invoice_search(text,text,timestamptz,uuid,integer)','execute')",
                                q(role),
                            ))
                            .await?,
                            expected
                        );
                    }
                }
                Ok(())
            },
        )
        .await?;

        let mut snapshot = Value::Null;
        check(
            "Immutable exact-decimal snapshot, content deduplication and idempotent response-loss retry",
            &mut checks,
            || async {
                let key = random_uuid();
                snapshot = own_export(&db, &teacher, "own", &[&invoice], &key, "aal1").await?;
                assert_eq!(snapshot["schema_version"], "luminovia.accounting/1");
                assert_eq!(snapshot["invoices"][0]["paid_total"], "0.00");
                assert_eq!(snapshot["invoices"][0]["outstanding_total"], "100.01");
                assert!(
                    is_sha256_hex(snapshot["sha256"].as_str().unwrap_or_default()),
                    "expected 64-char hex sha256"
                );
                assert_eq!(
                    own_export(&db, &teacher, "own", &[&invoice], &key, "aal1").await?,
                    snapshot
                );
                assert_eq!(
                    own_export(&db, &teacher, "own", &[&invoice], &random_uuid(), "aal1").await?
                        ["id"],
                    snapshot["id"]
                );
                let err = own_export(&db, &teacher, "lecturer_all", &[&invoice], &key, "aal1")
                    .await
                    .expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");
                let err = own_export(
                    &db,
                    &teacher,
                    "own",
                    &[&invoice, &invoice],
                    &random_uuid(),
                    "aal1",
                )
                .await
                .expect_err("expected 22023");
                assert!(err.matches("22023"), "{err}");
                let snap_id = snapshot["id"].as_str().expect("snapshot id");
                let err = db
                    .sql(&format!(
                        "update private.accounting_exports set records='[]' where id={}",
                        q(snap_id)
                    ))
                    .await
                    .expect_err("expected 55000");
                assert!(err.matches("55000"), "{err}");
                Ok(())
            },
        )
        .await?;

        let snapshot_id = snapshot["id"].as_str().expect("snapshot id").to_owned();

        check(
            "Payment changes produce new export while old snapshots remain truthful and authorized",
            &mut checks,
            || async {
                db.actor_with_aal(
                    &admin,
                    "aal2",
                    &format!(
                        "select public.record_invoice_payment({},33.34,'2001-01-02T12:00:00Z','Fictional payment',{})",
                        q(&invoice),
                        q(&random_uuid()),
                    ),
                )
                .await?;
                let updated =
                    own_export(&db, &teacher, "own", &[&invoice], &random_uuid(), "aal1").await?;
                assert_ne!(updated["id"], snapshot["id"]);
                assert_eq!(updated["invoices"][0]["paid_total"], "33.34");
                assert_eq!(updated["invoices"][0]["outstanding_total"], "66.67");
                assert_eq!(
                    rpc(
                        &db,
                        &teacher,
                        "accounting_export",
                        &[q(&snapshot_id)],
                        "aal1"
                    )
                    .await?["invoices"][0]["paid_total"],
                    "0.00"
                );
                let err = rpc(&db, &peer, "accounting_export", &[q(&snapshot_id)], "aal1")
                    .await
                    .expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");
                Ok(())
            },
        )
        .await?;

        let customer_file = pdf_fixture(&db, &admin, "material", true).await?;
        let bad_file = pdf_fixture(&db, &admin, "material", false).await?;
        let payload = json!({
            "claim_ids": [accepted.id],
            "number": "FICTIONAL-CUSTOMER-001",
            "issued_on": "2001-01-01",
            "due_on": "2001-02-01",
            "currency": "AUD",
            "total_amount": "200.03",
            "document_version_id": customer_file.version,
            "difference_reason": "",
        });
        let register = {
            let db = db.clone();
            move |p: Value, who: String, key: String, aal: &'static str| {
                let db = db.clone();
                async move {
                    rpc(
                        &db,
                        &who,
                        "register_customer_invoice",
                        &[format!("{}::jsonb", q(&p.to_string())), q(&key)],
                        aal,
                    )
                    .await
                }
            }
        };

        let mut customer_invoice = String::new();
        check(
            "External customer invoices require gross authority, authentic accepted references and clean PDF",
            &mut checks,
            || async {
                let invalid_payloads = [
                    {
                        let mut p = payload.clone();
                        p["total_amount"] = json!("200.001");
                        p
                    },
                    {
                        let mut p = payload.clone();
                        p["total_amount"] = json!("0.00");
                        p
                    },
                    {
                        let mut p = payload.clone();
                        p["total_amount"] = json!("250.00");
                        p
                    },
                    {
                        let mut p = payload.clone();
                        p["claim_ids"] = json!([accepted.id, foreign_accepted.id]);
                        p
                    },
                    {
                        let mut p = payload.clone();
                        p["claim_ids"] = json!([accepted.id, euro.id]);
                        p
                    },
                    {
                        let mut p = payload.clone();
                        p["document_version_id"] = json!(bad_file.version);
                        p
                    },
                ];
                for p in invalid_payloads {
                    let err = register(p, admin.clone(), random_uuid(), "aal2")
                        .await
                        .expect_err("expected 22023|42501");
                    assert!(err.matches("22023") || err.matches("42501"), "{err}");
                }
                let err = register(payload.clone(), manager.clone(), random_uuid(), "aal2")
                    .await
                    .expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");
                let err = register(payload.clone(), client.clone(), random_uuid(), "aal2")
                    .await
                    .expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");
                assert_eq!(
                    db.actor_with_aal(
                        &manager,
                        "aal2",
                        &format!("select private.can_access_document({})", q(&customer_file.id)),
                    )
                    .await?,
                    "f"
                );
                let key = random_uuid();
                customer_invoice = register(payload.clone(), admin.clone(), key.clone(), "aal1")
                    .await?["id"]
                    .as_str()
                    .expect("customer invoice id")
                    .to_owned();
                assert_eq!(
                    register(payload.clone(), admin.clone(), key, "aal2").await?["id"],
                    customer_invoice
                );
                let mut dup = payload.clone();
                dup["number"] = json!("DUPLICATE");
                let err = register(dup, admin.clone(), random_uuid(), "aal2")
                    .await
                    .expect_err("expected 23505");
                assert!(err.matches("23505"), "{err}");
                assert_eq!(
                    db.sql(&format!(
                        "select kind from public.documents where id={}",
                        q(&customer_file.id)
                    ))
                    .await?,
                    "invoice"
                );
                Ok(())
            },
        )
        .await?;

        check(
            "Registered PDF ACL precedes net-finance access, preserves ordinary files and freezes evidence",
            &mut checks,
            || async {
                assert_eq!(
                    db.actor(&client, &format!("select private.can_access_document({})", q(&customer_file.id))).await?,
                    "t"
                );
                assert_eq!(
                    db.actor(&outsider, &format!("select private.can_access_document({})", q(&customer_file.id))).await?,
                    "f"
                );
                assert_eq!(
                    db.actor_with_aal(&manager, "aal2", &format!("select private.can_access_document({})", q(&customer_file.id))).await?,
                    "f"
                );
                assert_eq!(
                    db.actor(&admin, &format!("select private.can_access_document({})", q(&customer_file.id))).await?,
                    "t"
                );
                assert_eq!(
                    db.actor(&teacher, &format!("select private.can_access_document({})", q(&file.id))).await?,
                    "t"
                );
                let err = db
                    .sql(&format!(
                        "update public.documents set original_name='Rewritten.pdf' where id={}",
                        q(&customer_file.id)
                    ))
                    .await
                    .expect_err("expected 23514");
                assert!(err.matches("23514"), "{err}");
                let err = db
                    .sql(&format!(
                        "update public.document_versions set sha256={} where id={}",
                        q(&"d".repeat(64)),
                        q(&customer_file.version)
                    ))
                    .await
                    .expect_err("expected 23514");
                assert!(err.matches("23514"), "{err}");
                let err = db
                    .sql(&format!(
                        "insert into public.invoices(user_id,number,issued_on,due_on,currency,total_amount,document_version_id,client_id) values({},'FORBIDDEN','2001-01-01','2001-02-01','AUD',200.03,{},{})",
                        q(&admin),
                        q(&customer_file.version),
                        q(&random_uuid()),
                    ))
                    .await
                    .expect_err("expected 23514");
                assert!(err.matches("23514"), "{err}");
                Ok(())
            },
        )
        .await?;

        check(
            "Customer exports isolate organisations and redact internal accepted-charge/claim details",
            &mut checks,
            || async {
                let exported = own_export(
                    &db,
                    &client,
                    "customer",
                    &[&customer_invoice],
                    &random_uuid(),
                    "aal1",
                )
                .await?;
                assert_eq!(exported["invoices"][0]["kind"], "customer_invoice");
                assert_eq!(exported["invoices"][0]["recorded_total"], "200.03");
                assert_eq!(exported["invoices"][0]["accepted_charge_total"], Value::Null);
                assert_eq!(
                    exported["invoices"][0]["assignments"][0]["claim_id"],
                    Value::Null
                );
                assert_eq!(exported["invoices"][0]["tax"]["net"], Value::Null);
                assert_eq!(
                    rpc(
                        &db,
                        &outsider,
                        "accounting_invoices",
                        &[q("customer")],
                        "aal1"
                    )
                    .await?["items"]
                        .as_array()
                        .expect("items array")
                        .len(),
                    0
                );
                let err = own_export(
                    &db,
                    &outsider,
                    "customer",
                    &[&customer_invoice],
                    &random_uuid(),
                    "aal1",
                )
                .await
                .expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");
                let err = own_export(
                    &db,
                    &manager,
                    "customer",
                    &[&customer_invoice],
                    &random_uuid(),
                    "aal2",
                )
                .await
                .expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");
                Ok(())
            },
        )
        .await?;

        let mut payment = String::new();
        check(
            "Customer payment retries, exact rounding, concurrency, overpayment and immutable reversal",
            &mut checks,
            || async {
                let args = [
                    q(&customer_invoice),
                    q("33.34"),
                    q("2001-01-02T12:00:00Z"),
                    q("Fictional remittance"),
                    q(&random_uuid()),
                ];
                payment = rpc(&db, &admin, "record_customer_invoice_payment", &args, "aal2")
                    .await?["id"]
                    .as_str()
                    .expect("payment id")
                    .to_owned();
                assert_eq!(
                    rpc(&db, &admin, "record_customer_invoice_payment", &args, "aal2").await?["id"],
                    payment
                );
                let audit = |viewer: &str| {
                    let viewer = viewer.to_owned();
                    let db = db.clone();
                    let payment_id = payment.clone();
                    async move {
                        rpc(
                            &db,
                            &viewer,
                            "admin_audit_events",
                            &[
                                "null".to_owned(),
                                "null".to_owned(),
                                q("accounting.customer_payment_recorded"),
                                q(&payment_id),
                            ],
                            "aal1",
                        )
                        .await
                    }
                };
                let visible = audit(&admin).await?;
                assert_eq!(
                    visible["items"][0]["payment"],
                    json!({ "amount": "33.34", "currency": "AUD" })
                );
                assert!(!visible.to_string().contains("Fictional remittance"));
                let restricted = audit(&manager).await?;
                assert_eq!(restricted["items"][0]["resource_id"], payment);
                assert!(
                    !restricted["items"][0]
                        .as_object()
                        .expect("restricted item object")
                        .contains_key("payment")
                );

                let call_args_1 = [
                    q(&customer_invoice),
                    q("166.69"),
                    q("2001-01-03T12:00:00Z"),
                    q("Fictional remaining payment"),
                    q(&random_uuid()),
                ];
                let call_args_2 = [
                    q(&customer_invoice),
                    q("166.69"),
                    q("2001-01-03T12:00:00Z"),
                    q("Fictional remaining payment"),
                    q(&random_uuid()),
                ];
                let (c1, c2) = tokio::join!(
                    rpc(&db, &admin, "record_customer_invoice_payment", &call_args_1, "aal2"),
                    rpc(&db, &admin, "record_customer_invoice_payment", &call_args_2, "aal2"),
                );
                let fulfilled = [c1.is_ok(), c2.is_ok()].into_iter().filter(|ok| *ok).count();
                assert_eq!(fulfilled, 1);

                let paid = own_export(
                    &db,
                    &admin,
                    "customer",
                    &[&customer_invoice],
                    &random_uuid(),
                    "aal2",
                )
                .await?;
                assert_eq!(paid["invoices"][0]["paid_total"], "200.03");
                assert_eq!(paid["invoices"][0]["outstanding_total"], "0.00");

                rpc(
                    &db,
                    &admin,
                    "reverse_customer_invoice_payment",
                    &[
                        q(&customer_invoice),
                        q(&payment),
                        q("Corrected fictional payment reference"),
                        q(&random_uuid()),
                    ],
                    "aal2",
                )
                .await?;

                let partial = own_export(
                    &db,
                    &admin,
                    "customer",
                    &[&customer_invoice],
                    &random_uuid(),
                    "aal2",
                )
                .await?;
                assert_eq!(partial["invoices"][0]["paid_total"], "166.69");
                assert_eq!(partial["invoices"][0]["outstanding_total"], "33.34");
                assert_eq!(
                    partial["invoices"][0]["payments"]
                        .as_array()
                        .expect("payments array")
                        .len(),
                    3
                );

                let err = db
                    .sql(&format!(
                        "update private.accounting_customer_payments set amount=1 where id={}",
                        q(&payment)
                    ))
                    .await
                    .expect_err("expected 55000");
                assert!(err.matches("55000"), "{err}");

                let err = rpc(
                    &db,
                    &admin,
                    "reverse_customer_invoice_payment",
                    &[
                        q(&customer_invoice),
                        q(&payment),
                        q("Duplicate reversal denied"),
                        q(&random_uuid()),
                    ],
                    "aal2",
                )
                .await
                .expect_err("expected 22023");
                assert!(err.matches("22023"), "{err}");
                Ok(())
            },
        )
        .await?;

        check(
            "Current customer membership, manager privilege and active-account status gate saved exports",
            &mut checks,
            || async {
                let client_export = own_export(
                    &db,
                    &client,
                    "customer",
                    &[&customer_invoice],
                    &random_uuid(),
                    "aal1",
                )
                .await?;
                let managed = own_export(
                    &db,
                    &manager,
                    "lecturer_all",
                    &[&invoice],
                    &random_uuid(),
                    "aal2",
                )
                .await?;
                db.sql(&format!(
                    "update public.client_organisation_memberships set removed_at=now() where user_id={};delete from public.user_roles where user_id={};",
                    q(&client),
                    q(&manager),
                ))
                .await?;

                let client_export_id = client_export["id"].as_str().expect("client export id");
                let managed_id = managed["id"].as_str().expect("managed export id");

                let err = rpc(
                    &db,
                    &client,
                    "accounting_export",
                    &[q(client_export_id)],
                    "aal1",
                )
                .await
                .expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");

                let err = rpc(&db, &manager, "accounting_export", &[q(managed_id)], "aal2")
                    .await
                    .expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");

                db.sql(&format!(
                    "update public.profiles set active=false where id={}",
                    q(&teacher)
                ))
                .await?;

                let err = search_invoices(
                    &db,
                    &teacher,
                    "own",
                    "=FICTIONAL",
                    SearchOpts::default_opts(),
                )
                .await
                .expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");

                let err = rpc(
                    &db,
                    &teacher,
                    "accounting_export",
                    &[q(&snapshot_id)],
                    "aal1",
                )
                .await
                .expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");

                assert_eq!(
                    db.sql(&format!(
                        "select to_jsonb(c)::text from public.job_claims c where id={}",
                        q(&accepted.id)
                    ))
                    .await?,
                    original
                );
                Ok(())
            },
        )
        .await?;

        check(
            "Company accounting uses the current company and safe projection for a dual-role account",
            &mut checks,
            || async {
                let own_claim = claim_fixture(&db, &teacher, "AUD", &org).await?;
                let own_file = pdf_fixture(&db, &admin, "material", true).await?;
                let foreign_file = pdf_fixture(&db, &admin, "material", true).await?;
                let difference = "Fictional one-cent invoice adjustment";

                let mut own_payload = payload.clone();
                own_payload["claim_ids"] = json!([own_claim.id]);
                own_payload["number"] = json!("FICTIONAL-COMPANY-SCOPED");
                own_payload["total_amount"] = json!("200.04");
                own_payload["difference_reason"] = json!(difference);
                own_payload["document_version_id"] = json!(own_file.version);
                let own = register(own_payload, admin.clone(), random_uuid(), "aal2").await?["id"]
                    .as_str()
                    .expect("own invoice id")
                    .to_owned();

                let mut foreign_payload = payload.clone();
                foreign_payload["claim_ids"] = json!([foreign_accepted.id]);
                foreign_payload["number"] = json!("FICTIONAL-COMPANY-FOREIGN");
                foreign_payload["document_version_id"] = json!(foreign_file.version);
                let foreign = register(foreign_payload, admin.clone(), random_uuid(), "aal2")
                    .await?["id"]
                    .as_str()
                    .expect("foreign invoice id")
                    .to_owned();

                let read = |name: &'static str, args: Vec<String>| {
                    let db = db.clone();
                    let dual_role = dual_role.clone();
                    async move { rpc(&db, &dual_role, name, &args, "aal2").await }
                };
                let assert_safe = |inv: &Value| {
                    assert_eq!(inv["organisation_id"], org);
                    assert_eq!(inv["accepted_charge_total"], Value::Null);
                    assert_eq!(inv["difference_reason"], Value::Null);
                    assert_eq!(inv["assignments"][0]["claim_id"], Value::Null);
                };

                let company = read("accounting_invoices", vec![q("company")]).await?;
                let company_items = company["items"].as_array().expect("company items");
                let company_ids: HashSet<String> = company_items
                    .iter()
                    .map(|item| item["id"].as_str().expect("id").to_owned())
                    .collect();
                assert_eq!(
                    company_ids,
                    HashSet::from([own.clone(), customer_invoice.clone()])
                );
                for item in company_items {
                    assert_safe(item);
                }

                let staff = read("accounting_invoices", vec![q("customer")]).await?;
                let staff_items = staff["items"].as_array().expect("staff items");
                assert!(staff_items.iter().any(|item| item["id"] == foreign));
                let staff_invoice = staff_items
                    .iter()
                    .find(|item| item["id"] == own)
                    .expect("staff invoice");
                assert_eq!(staff_invoice["accepted_charge_total"], "200.03");
                assert_eq!(staff_invoice["difference_reason"], difference);
                assert_eq!(staff_invoice["assignments"][0]["claim_id"], own_claim.id);

                assert_eq!(
                    search_invoices(
                        &db,
                        &dual_role,
                        "company",
                        " FICTIONAL ACCOUNTING CUSTOMER ",
                        SearchOpts {
                            aal: "aal2",
                            ..SearchOpts::default_opts()
                        },
                    )
                    .await?,
                    company
                );
                assert_eq!(
                    search_invoices(
                        &db,
                        &dual_role,
                        "company",
                        "company-foreign",
                        SearchOpts {
                            aal: "aal2",
                            ..SearchOpts::default_opts()
                        },
                    )
                    .await?,
                    json!({ "items": [], "has_more": false })
                );
                let filtered_staff: Vec<Value> = staff_items
                    .iter()
                    .filter(|item| item["id"] == foreign)
                    .cloned()
                    .collect();
                assert_eq!(
                    search_invoices(
                        &db,
                        &dual_role,
                        "customer",
                        "ISOLATED CUSTOMER",
                        SearchOpts {
                            aal: "aal2",
                            ..SearchOpts::default_opts()
                        },
                    )
                    .await?,
                    json!({ "items": filtered_staff, "has_more": false })
                );

                let outsider_search = search_invoices(
                    &db,
                    &outsider,
                    "company",
                    "COMPANY-FOREIGN",
                    SearchOpts::default_opts(),
                )
                .await?;
                let outsider_ids: Vec<&str> = outsider_search["items"]
                    .as_array()
                    .expect("outsider items")
                    .iter()
                    .map(|item| item["id"].as_str().expect("id"))
                    .collect();
                assert_eq!(outsider_ids, vec![foreign.as_str()]);
                assert_eq!(
                    outsider_search["items"][0]["accepted_charge_total"],
                    Value::Null
                );
                assert_eq!(
                    rpc(&db, &admin, "accounting_invoices", &[q("company")], "aal2").await?["items"],
                    json!([])
                );

                let export_for = |source: &'static str, ids: Vec<String>, key: String| {
                    let db = db.clone();
                    let dual_role = dual_role.clone();
                    async move {
                        let refs: Vec<&str> = ids.iter().map(String::as_str).collect();
                        own_export(&db, &dual_role, source, &refs, &key, "aal2").await
                    }
                };
                let key = random_uuid();
                let snap = export_for("company", vec![own.clone()], key.clone()).await?;
                assert_eq!(snap["schema_version"], "luminovia.accounting/1");
                assert_eq!(snap["source"], "customer");
                assert_safe(&snap["invoices"][0]);
                assert_eq!(
                    export_for("company", vec![own.clone()], key.clone()).await?,
                    snap
                );
                let snap_id = snap["id"].as_str().expect("snap id").to_owned();
                assert_eq!(
                    read("accounting_export", vec![q(&snap_id)]).await?,
                    snap
                );
                let err = export_for("customer", vec![own.clone()], key.clone())
                    .await
                    .expect_err("expected 22023");
                assert!(err.matches("22023"), "{err}");
                let err = export_for(
                    "company",
                    vec![own.clone(), foreign.clone()],
                    random_uuid(),
                )
                .await
                .expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");
                let platform = export_for(
                    "customer",
                    vec![own.clone(), foreign.clone()],
                    random_uuid(),
                )
                .await?;
                assert!(
                    platform["invoices"]
                        .as_array()
                        .expect("platform invoices")
                        .iter()
                        .any(|item| item["id"] == foreign)
                );

                // Compare the narrow company view and the staff journal after two native
                // writes. The exact history must agree with the balance in the same read.
                let pay_res = read(
                    "record_customer_invoice_payment",
                    vec![
                        q(&own),
                        q("33.34"),
                        q("2001-02-04T12:00Z"),
                        q("Fictional bank receipt"),
                        q(&random_uuid()),
                    ],
                )
                .await?;
                let pay_id = pay_res["id"].as_str().expect("payment id").to_owned();
                let booked = read("accounting_customer_settlement", vec![q(&own)]).await?;
                assert_eq!(booked["invoice_number"], staff_invoice["number"]);
                assert_eq!(
                    booked["invoice_pdf"],
                    json!({
                        "document_id": staff_invoice["document_id"],
                        "document_version_id": staff_invoice["document_version_id"],
                    })
                );
                assert_eq!(booked["received_total"], "33.34");
                let booked_payment_ids: Vec<&str> = booked["payments"]
                    .as_array()
                    .expect("booked payments")
                    .iter()
                    .map(|p| p["id"].as_str().expect("id"))
                    .collect();
                assert_eq!(booked_payment_ids, vec![pay_id.as_str()]);

                let reversal = read(
                    "reverse_customer_invoice_payment",
                    vec![
                        q(&own),
                        q(&pay_id),
                        q("Fictional correction reason"),
                        q(&random_uuid()),
                    ],
                )
                .await?;
                let reversal_id = reversal["id"].as_str().expect("reversal id").to_owned();

                let scoped_settlement =
                    read("accounting_company_settlement", vec![q(&own)]).await?;
                assert_eq!(scoped_settlement["original_total"], "200.04");
                assert_eq!(scoped_settlement["can_manage"], false);
                assert_eq!(scoped_settlement["credit_applications"], Value::Null);
                assert_eq!(scoped_settlement["refunds"], Value::Null);
                let scoped_obj = scoped_settlement
                    .as_object()
                    .expect("scoped settlement object");
                assert!(!scoped_obj.contains_key("payments"));
                assert!(!scoped_obj.contains_key("invoice_number"));
                assert!(!scoped_obj.contains_key("invoice_pdf"));

                let err = rpc(
                    &db,
                    &client,
                    "accounting_customer_settlement",
                    &[q(&own)],
                    "aal1",
                )
                .await
                .expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");

                let active_company_contact = rpc(
                    &db,
                    &outsider,
                    "accounting_customer_settlement",
                    &[q(&foreign)],
                    "aal1",
                )
                .await?;
                assert_eq!(active_company_contact["can_manage"], false);
                let active_obj = active_company_contact
                    .as_object()
                    .expect("active company contact object");
                assert!(!active_obj.contains_key("payments"));
                assert!(!active_obj.contains_key("invoice_pdf"));

                let staff_settlement =
                    read("accounting_customer_settlement", vec![q(&own)]).await?;
                assert_eq!(
                    staff_settlement["original_total"],
                    scoped_settlement["original_total"]
                );
                assert_eq!(staff_settlement["can_manage"], true);
                assert_eq!(staff_settlement["credit_applications"], json!([]));
                assert_eq!(staff_settlement["refunds"], json!([]));
                assert_eq!(staff_settlement["received_total"], "0.00");
                assert_eq!(scoped_settlement["received_total"], "0.00");
                let projected_payments: Vec<Value> = staff_settlement["payments"]
                    .as_array()
                    .expect("staff payments")
                    .iter()
                    .map(|p| {
                        json!({
                            "id": p["id"],
                            "amount": p["amount"],
                            "reference": p["reference"],
                            "reverses_id": p["reverses_id"],
                        })
                    })
                    .collect();
                assert_eq!(
                    projected_payments,
                    vec![
                        json!({
                            "id": pay_id,
                            "amount": "33.34",
                            "reference": "Fictional bank receipt",
                            "reverses_id": Value::Null,
                        }),
                        json!({
                            "id": reversal_id,
                            "amount": "33.34",
                            "reference": "Fictional correction reason",
                            "reverses_id": pay_id,
                        }),
                    ]
                );
                assert_eq!(
                    read("accounting_customer_settlement", vec![q(&foreign)]).await?["payments"],
                    json!([])
                );
                let err = read("accounting_company_settlement", vec![q(&foreign)])
                    .await
                    .expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");

                db.sql(&format!(
                    "update public.client_organisation_memberships set removed_at=now() where user_id={} and organisation_id={}",
                    q(&dual_role),
                    q(&org),
                ))
                .await?;
                assert_eq!(
                    read("accounting_invoices", vec![q("company")]).await?["items"],
                    json!([])
                );
                assert_eq!(
                    search_invoices(
                        &db,
                        &dual_role,
                        "company",
                        "accounting customer",
                        SearchOpts {
                            aal: "aal2",
                            ..SearchOpts::default_opts()
                        },
                    )
                    .await?,
                    json!({ "items": [], "has_more": false })
                );
                let err = export_for("company", vec![own.clone()], key)
                    .await
                    .expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");
                let err = read("accounting_export", vec![q(&snap_id)])
                    .await
                    .expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");
                let err = read("accounting_company_settlement", vec![q(&own)])
                    .await
                    .expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");

                let platform_id = platform["id"].as_str().expect("platform id");
                assert_eq!(
                    read("accounting_export", vec![q(platform_id)]).await?,
                    platform
                );
                assert_eq!(
                    read("accounting_customer_settlement", vec![q(&own)]).await?,
                    staff_settlement
                );
                Ok(())
            },
        )
        .await?;

        check(
            "A narrower later client role cannot retrieve an earlier gross-finance export",
            &mut checks,
            || async {
                let gross = own_export(
                    &db,
                    &admin,
                    "customer",
                    &[&customer_invoice],
                    &random_uuid(),
                    "aal2",
                )
                .await?;
                db.sql(&format!(
                    "delete from public.user_roles where user_id={};insert into public.user_roles(user_id,role) values({},'client');insert into public.client_organisation_memberships(user_id,organisation_id) values({},{});",
                    q(&admin),
                    q(&admin),
                    q(&admin),
                    q(&org),
                ))
                .await?;
                let gross_id = gross["id"].as_str().expect("gross id");
                let err = rpc(&db, &admin, "accounting_export", &[q(gross_id)], "aal1")
                    .await
                    .expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");
                let redacted = own_export(
                    &db,
                    &admin,
                    "customer",
                    &[&customer_invoice],
                    &random_uuid(),
                    "aal1",
                )
                .await?;
                assert_eq!(redacted["invoices"][0]["accepted_charge_total"], Value::Null);
                assert_eq!(
                    redacted["invoices"][0]["assignments"][0]["claim_id"],
                    Value::Null
                );
                Ok(())
            },
        )
        .await?;

        check(
            "Malformed historical invoice evidence fails on the server before minting an export",
            &mut checks,
            || async {
                db.sql(&format!(
                    "update public.profiles set active=true where id={}",
                    q(&teacher)
                ))
                .await?;
                let broken = pdf_fixture(&db, &teacher, "invoice", true).await?;
                let id = random_uuid();
                db.sql(&format!(
                    "update public.document_versions set sha256=null where id={};insert into public.invoices(id,user_id,number,issued_on,due_on,currency,total_amount,document_version_id,client_id) values({},{},'FICTIONAL-BROKEN','2001-01-01','2001-02-01','AUD',1,{},{});",
                    q(&broken.version),
                    q(&id),
                    q(&teacher),
                    q(&broken.version),
                    q(&random_uuid()),
                ))
                .await?;
                let err = own_export(&db, &teacher, "own", &[&id], &random_uuid(), "aal1")
                    .await
                    .expect_err("expected 22023");
                assert!(err.matches("22023"), "{err}");
                Ok(())
            },
        )
        .await?;

        check(
            "Staff agreement search is bounded, literal, permission-scoped and keeps the legacy projection",
            &mut checks,
            || async {
                // A deliberately tied acceptance timestamp proves that the UUID cursor
                // reaches every matching row exactly once, including deep in the ledger.
                let fully_released = claim_fixture(&db, &teacher, "EUR", &org).await?;
                db.sql(&format!(
                    "
                    insert into private.emergency_assignment_days(job_id,source_claim_id,teaching_date,released_count,released_gross)
                    values ({},{},'2040-04-04',1,200.03),
                      ({},{},'2040-04-04',1,75.03);
                    insert into public.user_roles(user_id,role) values({},'management');
                    with fixture as materialized (
                      select n, gen_random_uuid() job, gen_random_uuid() claim, gen_random_uuid() request
                      from generate_series(1,1200) n
                    ), jobs as (
                      insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms)
                      select job,
                        case when n=1200 then 'Fictional 100% complete_!' else 'Fictional high-volume agreement ' || n end,
                        'Fictional bulk company','online','filled',100.01,100.01,'AUD','fixed_total','Fictional accepted terms'
                      from fixture returning id
                    ), claims as (
                      insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version)
                      select fixture.claim,jobs.id,{},fixture.request,100.01,100.01,'AUD','fixed_total','Fictional terms',1
                      from fixture join jobs on jobs.id=fixture.job returning id,job_id
                    )
                    insert into private.claim_revenue_ledger(claim_id,job_id,organisation_id,lecturer_id,gross_amount,gross_total_amount,platform_percent,platform_total_amount,lecturer_net_amount,lecturer_net_total_amount,currency,accepted_at)
                    select id,job_id,{},{},200.03,200.03,50,100.02,100.01,100.01,'AUD','2040-04-04T10:00Z'
                    from claims;
                    ",
                    q(&accepted.job),
                    q(&fully_released.id),
                    q(&foreign_accepted.job),
                    q(&euro.id),
                    q(&manager),
                    q(&teacher),
                    q(&org),
                    q(&teacher),
                ))
                .await?;

                let endpoint = "accounting_customer_claims_page";
                let list = |search: &str, at: String, id: String, limit: i64| {
                    let db = db.clone();
                    let dual_role = dual_role.clone();
                    let search_q = q(search);
                    async move {
                        rpc(
                            &db,
                            &dual_role,
                            endpoint,
                            &[search_q, at, id, limit.to_string()],
                            "aal1",
                        )
                        .await
                    }
                };

                let first = list("", "null".to_owned(), "null".to_owned(), 40).await?;
                let first_items = first["items"].as_array().expect("first items");
                assert_eq!(first_items.len(), 40);
                assert_eq!(first["has_more"], true);

                let old = rpc(&db, &dual_role, "accounting_customer_claims", &[], "aal1").await?;
                let old_arr = old.as_array().expect("old array");
                assert!(old_arr.len() >= 1200);
                assert!(!old_arr.iter().any(|entry| entry["claim_id"] == accepted.id));

                let mut old_by_id = std::collections::HashMap::new();
                for entry in old_arr {
                    if let Some(cid) = entry["claim_id"].as_str() {
                        old_by_id.insert(cid.to_owned(), entry);
                    }
                }
                for item in first_items {
                    let accepted_at = item["accepted_at"].as_str().expect("accepted_at");
                    assert!(
                        accepted_at.starts_with("2040-04-04T10:00:00"),
                        "unexpected accepted_at: {accepted_at}"
                    );
                    let mut legacy_shape = item.clone();
                    legacy_shape
                        .as_object_mut()
                        .expect("item object")
                        .remove("accepted_at");
                    let cid = legacy_shape["claim_id"].as_str().expect("claim_id");
                    assert_eq!(old_by_id.get(cid).copied(), Some(&legacy_shape));
                }

                let mut fixture_ids: Vec<String> = Vec::new();
                let mut cursor: Option<Value> = None;
                loop {
                    let at_arg = match cursor.as_ref() {
                        Some(c) => q(c["accepted_at"].as_str().expect("cursor accepted_at")),
                        None => "null".to_owned(),
                    };
                    let id_arg = match cursor.as_ref() {
                        Some(c) => q(c["claim_id"].as_str().expect("cursor claim_id")),
                        None => "null".to_owned(),
                    };
                    let page = list(" HIGH-VOLUME AGREEMENT ", at_arg, id_arg, 80).await?;
                    let items = page["items"].as_array().expect("page items");
                    assert!(items.len() <= 80);
                    for item in items {
                        fixture_ids.push(item["claim_id"].as_str().expect("claim_id").to_owned());
                    }
                    if page["has_more"] != true {
                        break;
                    }
                    cursor = items.last().cloned();
                }
                assert_eq!(fixture_ids.len(), 1199);
                let unique_ids: HashSet<&String> = fixture_ids.iter().collect();
                assert_eq!(unique_ids.len(), 1199);
                let mut expected_sorted = fixture_ids.clone();
                expected_sorted.sort();
                expected_sorted.reverse();
                assert_eq!(fixture_ids, expected_sorted);

                assert_eq!(
                    list("100% COMPLETE_!", "null".to_owned(), "null".to_owned(), 40).await?["items"]
                        .as_array()
                        .expect("items")
                        .len(),
                    1
                );
                assert_eq!(
                    list("%_!", "null".to_owned(), "null".to_owned(), 40).await?["items"]
                        .as_array()
                        .expect("items")
                        .len(),
                    0
                );
                assert!(
                    !list(
                        "Fictional accounting customer",
                        "null".to_owned(),
                        "null".to_owned(),
                        40,
                    )
                    .await?["items"]
                        .as_array()
                        .expect("items")
                        .is_empty()
                );

                let older = list("accounting block", "null".to_owned(), "null".to_owned(), 40).await?;
                let older_items = older["items"].as_array().expect("older items");
                assert!(
                    older_items
                        .iter()
                        .all(|item| item["claim_id"] != fully_released.id)
                );
                let euro_entry = older_items
                    .iter()
                    .find(|item| item["claim_id"] == euro.id)
                    .expect("euro entry");
                assert_eq!(euro_entry["accepted_charge"], "200.03");

                for who in [&teacher, &manager, &outsider] {
                    let err = rpc(&db, who, endpoint, &[], "aal1")
                        .await
                        .expect_err("expected 42501");
                    assert!(err.matches("42501"), "{err}");
                }

                let first_accepted_at = first_items[0]["accepted_at"].as_str().expect("accepted_at");
                let first_claim_id = first_items[0]["claim_id"].as_str().expect("claim_id");
                for invalid in [
                    list(&"a".repeat(101), "null".to_owned(), "null".to_owned(), 40).await,
                    list("", q(first_accepted_at), "null".to_owned(), 40).await,
                    list("", q("infinity"), q(first_claim_id), 40).await,
                    list("", "null".to_owned(), "null".to_owned(), 81).await,
                ] {
                    let err = invalid.expect_err("expected 22023");
                    assert!(err.matches("22023"), "{err}");
                }

                assert_eq!(
                    db.sql(&format!(
                        "select has_function_privilege('anon','public.{endpoint}(text,timestamptz,uuid,integer)','execute')"
                    ))
                    .await?,
                    "f"
                );
                let page_bytes = first.to_string().len();
                let legacy_bytes = old.to_string().len();
                assert!(page_bytes * 20 < legacy_bytes);
                println!(
                    "Fixture payload: {} agreements / {} bytes paged versus {} / {} bytes legacy",
                    first_items.len(),
                    page_bytes,
                    old_arr.len(),
                    legacy_bytes
                );
                Ok(())
            },
        )
        .await?;

        check(
            "Invoice search reaches older literal matches and preserves full-precision page boundaries",
            &mut checks,
            || async {
                let target = random_uuid();
                let peer_file = pdf_fixture(&db, &peer, "invoice", true).await?;
                let tied_at = "2042-06-05T08:30:00.123456Z";
                let older_at = "2042-06-05T08:30:00.123455Z";
                db.sql(&format!(
                    "
                    insert into public.invoices(id,user_id,number,issued_on,due_on,currency,total_amount,document_version_id,client_id,created_at)
                    select ('64000000-0000-4000-8000-' || lpad(n::text,12,'0'))::uuid,{},
                      'Fictional high-volume invoice ' || n,'2001-01-01','2001-02-01','AUD',100.01,{},gen_random_uuid(),{}
                    from generate_series(1,1200) n;
                    insert into public.invoices(id,user_id,number,issued_on,due_on,currency,total_amount,document_version_id,client_id,created_at)
                    values ({},{},'Fictional 100% complete_! target','2001-01-01','2001-02-01','AUD',100.01,{},gen_random_uuid(),{}),
                      (gen_random_uuid(),{},'Fictional 100% complete_! target','2001-01-01','2001-02-01','AUD',100.01,{},gen_random_uuid(),{});
                    ",
                    q(&teacher),
                    q(&file.version),
                    q(tied_at),
                    q(&target),
                    q(&teacher),
                    q(&file.version),
                    q(older_at),
                    q(&peer),
                    q(&peer_file.version),
                    q(tied_at),
                ))
                .await?;

                let start = Instant::now();
                let old = rpc(&db, &teacher, "accounting_invoices", &[], "aal1").await?;
                let legacy_elapsed = start.elapsed().as_secs_f64() * 1000.0;
                let search_start = Instant::now();
                let exact = search_invoices(
                    &db,
                    &teacher,
                    "own",
                    " 100% COMPLETE_! ",
                    SearchOpts::default_opts(),
                )
                .await?;
                let search_elapsed = search_start.elapsed().as_secs_f64() * 1000.0;

                let old_items = old["items"].as_array().expect("old items");
                assert!(old_items.iter().all(|item| item["id"] != target));
                assert_eq!(old_items.len(), 40);
                assert_eq!(old["has_more"], true);
                let exact_items = exact["items"].as_array().expect("exact items");
                let exact_ids: Vec<&str> = exact_items
                    .iter()
                    .map(|item| item["id"].as_str().expect("id"))
                    .collect();
                assert_eq!(exact_ids, vec![target.as_str()]);
                assert_eq!(exact["has_more"], false);
                assert_eq!(
                    search_invoices(&db, &teacher, "own", "%_!", SearchOpts::default_opts())
                        .await?,
                    json!({ "items": [], "has_more": false })
                );
                assert_eq!(
                    search_invoices(&db, &teacher, "own", "", SearchOpts::default_opts()).await?,
                    old
                );

                let first = search_invoices(
                    &db,
                    &teacher,
                    "own",
                    "high-volume invoice",
                    SearchOpts {
                        limit: 100,
                        ..SearchOpts::default_opts()
                    },
                )
                .await?;
                let first_last = first["items"]
                    .as_array()
                    .expect("first items")
                    .last()
                    .cloned()
                    .expect("first last");
                let next = search_invoices(
                    &db,
                    &teacher,
                    "own",
                    "high-volume invoice",
                    SearchOpts {
                        before: Some(&first_last),
                        limit: 100,
                        aal: "aal1",
                    },
                )
                .await?;
                for (page, high) in [(&first, 1200_i64), (&next, 1100_i64)] {
                    assert_eq!(page["has_more"], true);
                    let page_items = page["items"].as_array().expect("page items");
                    let nums: Vec<i64> = page_items
                        .iter()
                        .map(|item| {
                            let id_str = item["id"].as_str().expect("id");
                            id_str[id_str.len() - 12..]
                                .parse::<i64>()
                                .expect("numeric uuid suffix")
                        })
                        .collect();
                    let expected_nums: Vec<i64> = (0..100).map(|i| high - i).collect();
                    assert_eq!(nums, expected_nums);
                    assert!(page_items.iter().all(|item| {
                        item["created_at"]
                            .as_str()
                            .is_some_and(|ts| ts.starts_with("2042-06-05T08:30:00.123456"))
                    }));
                }

                let synthetic_cursor = json!({
                    "created_at": first["items"][0]["created_at"],
                    "id": "64000000-0000-4000-8000-000000000001",
                });
                let older = search_invoices(
                    &db,
                    &teacher,
                    "own",
                    "",
                    SearchOpts {
                        before: Some(&synthetic_cursor),
                        limit: 1,
                        aal: "aal1",
                    },
                )
                .await?;
                assert_eq!(older["items"], exact["items"]);
                assert_eq!(older["has_more"], true);

                let legacy_bytes = old.to_string().len();
                let search_bytes = exact.to_string().len();
                assert!(search_bytes * 20 < legacy_bytes);
                println!(
                    "Fixture invoice page: {}/1201 own fixture rows, {} bytes in {:.1} ms unfiltered, exact older search {} bytes in {:.1} ms",
                    old_items.len(),
                    legacy_bytes,
                    legacy_elapsed,
                    search_bytes,
                    search_elapsed
                );
                Ok(())
            },
        )
        .await?;

        check(
            "An unreadable sentinel does not affect a page but still fails when selected",
            &mut checks,
            || async {
                let bad_evidence = pdf_fixture(&db, &teacher, "invoice", true).await?;
                let good = random_uuid();
                db.sql(&format!(
                    "
                    update public.document_versions set sha256=null where id={};
                    insert into public.invoices(id,user_id,number,issued_on,due_on,currency,total_amount,document_version_id,client_id,created_at)
                    values ({},{},'Fictional sentinel first','2001-01-01','2001-02-01','AUD',100.01,{},gen_random_uuid(),'2045-01-01T10:00:00.000002Z'),
                      (gen_random_uuid(),{},'Fictional sentinel bad','2001-01-01','2001-02-01','AUD',100.01,{},gen_random_uuid(),'2045-01-01T10:00:00.000001Z');
                    ",
                    q(&bad_evidence.version),
                    q(&good),
                    q(&teacher),
                    q(&file.version),
                    q(&teacher),
                    q(&bad_evidence.version),
                ))
                .await?;
                let first = search_invoices(
                    &db,
                    &teacher,
                    "own",
                    "fictional sentinel",
                    SearchOpts {
                        limit: 1,
                        ..SearchOpts::default_opts()
                    },
                )
                .await?;
                let first_ids: Vec<&str> = first["items"]
                    .as_array()
                    .expect("items")
                    .iter()
                    .map(|item| item["id"].as_str().expect("id"))
                    .collect();
                assert_eq!(first_ids, vec![good.as_str()]);
                assert_eq!(first["has_more"], true);
                assert_eq!(
                    rpc(
                        &db,
                        &teacher,
                        "accounting_invoices",
                        &[q("own"), "null".to_owned(), "null".to_owned(), "1".to_owned()],
                        "aal1",
                    )
                    .await?,
                    first
                );
                let first_item = first["items"][0].clone();
                let err = search_invoices(
                    &db,
                    &teacher,
                    "own",
                    "fictional sentinel",
                    SearchOpts {
                        before: Some(&first_item),
                        limit: 1,
                        aal: "aal1",
                    },
                )
                .await
                .expect_err("expected 22023");
                assert!(err.matches("22023"), "{err}");
                Ok(())
            },
        )
        .await?;

        println!("PASS {checks} real accounting PostgreSQL groups");
        Ok(())
    })
    .await
    .expect("db_accounting failed");
}
