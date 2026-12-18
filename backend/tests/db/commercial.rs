//! Ported from `scripts/commercial-db-tests.mjs`.
//! Commercial permission and snapshot tests on actual PostgreSQL, in a disposable DB.

use std::collections::HashSet;
use std::future::Future;
use std::sync::Arc;

use serde_json::{Value, json};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::qa;
use crate::qa::contracts::assert_lms_response;
use crate::qa::db::{TestDatabase, TestDatabaseOptions, q, with_test_database};
use crate::qa::takeover::takeover_lecturer_fixtures;
use crate::qa::util::{QaError, random_uuid};

#[derive(Clone, Copy)]
enum SqlArg<'a> {
    Null,
    Bool(bool),
    Num(i64),
    Str(&'a str),
}

impl<'a> SqlArg<'a> {
    fn for_value(self) -> String {
        match self {
            Self::Null => "null".to_owned(),
            Self::Bool(b) => b.to_string(),
            Self::Num(n) => q(&n.to_string()),
            Self::Str(s) => q(s),
        }
    }

    fn for_rows(self) -> String {
        match self {
            Self::Null => "null".to_owned(),
            Self::Bool(b) => b.to_string(),
            Self::Num(n) => n.to_string(),
            Self::Str(s) => q(s),
        }
    }
}

struct FileFixture {
    id: String,
    version: String,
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

async fn value(
    db: &TestDatabase,
    id: &str,
    fn_name: &str,
    args: &[SqlArg<'_>],
    aal: &str,
) -> Result<String, QaError> {
    let rendered = args
        .iter()
        .map(|arg| arg.for_value())
        .collect::<Vec<_>>()
        .join(",");
    let result = db
        .actor_with_aal(id, aal, &format!("select public.{fn_name}({rendered})"))
        .await?;
    if fn_name == "record_invoice_payment" {
        assert_lms_response(fn_name, &Value::String(result.clone()))?;
    }
    Ok(result)
}

async fn rows(
    db: &TestDatabase,
    id: &str,
    fn_name: &str,
    args: &[SqlArg<'_>],
    aal: &str,
) -> Result<Value, QaError> {
    let rendered = args
        .iter()
        .map(|arg| arg.for_rows())
        .collect::<Vec<_>>()
        .join(",");
    let raw = db
        .actor_with_aal(
            id,
            aal,
            &format!("select coalesce(json_agg(x),'[]') from public.{fn_name}({rendered}) x"),
        )
        .await?;
    let result: Value = serde_json::from_str(&raw)?;
    if matches!(
        fn_name,
        "contract_records" | "invoice_records" | "invoice_record" | "invoice_payments"
    ) {
        assert_lms_response(fn_name, &result)?;
    }
    Ok(result)
}

async fn create_file(
    db: &TestDatabase,
    admin: &str,
    sha: &str,
    owner: &str,
    kind: &str,
    clean: bool,
) -> Result<FileFixture, QaError> {
    let id = random_uuid();
    let version = random_uuid();
    let client = random_uuid();
    let uploader = if kind == "contract" { admin } else { owner };
    let status = if clean { "clean" } else { "quarantined" };
    db.sql(&format!(
        "insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id) values('{id}','{owner}','{uploader}','personal','{kind}','Fictional.pdf','application/pdf',100,'{status}','{client}');insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,sha256,status) values('{version}','{id}','{uploader}','{client}',1,'{owner}/{id}/{version}','Fictional.pdf','application/pdf',100,'{sha}','{status}');update public.documents set current_version_id='{version}' where id='{id}'"
    ))
    .await?;
    Ok(FileFixture { id, version })
}

#[allow(clippy::too_many_arguments)]
async fn register_contract(
    db: &TestDatabase,
    admin: &str,
    effective: &str,
    owner: &str,
    document: &FileFixture,
    title: &str,
    kind: &str,
    parent: Option<&str>,
    ends: &str,
    key: &str,
    aal: &str,
) -> Result<String, QaError> {
    let parent_arg = match parent {
        Some(p) => SqlArg::Str(p),
        None => SqlArg::Null,
    };
    value(
        db,
        admin,
        "register_executed_contract",
        &[
            SqlArg::Str(owner),
            SqlArg::Str(title),
            SqlArg::Str(&document.version),
            SqlArg::Str(effective),
            SqlArg::Str(ends),
            SqlArg::Str(kind),
            parent_arg,
            SqlArg::Str(key),
        ],
        aal,
    )
    .await
}

async fn create_job(
    db: &TestDatabase,
    admin: &str,
    start_ms: i64,
    day: i64,
    fee: i64,
    currency: &str,
    requires: bool,
) -> Result<String, QaError> {
    let begins_ms = start_ms + day * 86_400_000;
    let ends_ms = begins_ms + 3_600_000;
    let begins_iso = qa::academy::format_utc_millis(begins_ms)?;
    let ends_iso = qa::academy::format_utc_millis(ends_ms)?;
    let payload = json!({
        "title": format!("Fictional commercial job {day}"),
        "customer_name": "Fictional finance customer",
        "description": "test",
        "delivery_type": "online",
        "time_zone": "Europe/Berlin",
        "status": "published",
        "amount": fee,
        "total_amount": fee,
        "currency": currency,
        "rate_unit": "fixed_total",
        "terms": "Immutable commercial fixture",
        "requires_contract": requires,
        "sessions": [
            { "starts_at": begins_iso, "ends_at": ends_iso },
        ],
        "topic_ids": [],
    });
    db.actor_with_aal(
        admin,
        "aal1",
        &format!(
            "select public.create_job({}::jsonb)",
            q(&payload.to_string())
        ),
    )
    .await
}

async fn claim_job(db: &TestDatabase, who: &str, id: &str) -> Result<Value, QaError> {
    let key = random_uuid();
    let raw = value(
        db,
        who,
        "claim_job",
        &[SqlArg::Str(id), SqlArg::Str(&key), SqlArg::Num(1)],
        "aal1",
    )
    .await?;
    Ok(serde_json::from_str(&raw)?)
}

fn json_num(v: &Value) -> f64 {
    v.as_f64()
        .or_else(|| v.as_str().and_then(|s| s.parse::<f64>().ok()))
        .unwrap_or_else(|| panic!("expected numeric value, got {v}"))
}

fn parse_ms(raw: &str) -> i64 {
    let dt = OffsetDateTime::parse(raw, &Rfc3339)
        .unwrap_or_else(|e| panic!("invalid RFC3339 timestamp '{raw}': {e}"));
    (dt.unix_timestamp_nanos() / 1_000_000) as i64
}

fn assert_rows_eq(actual: &Value, expected: &[Value]) {
    let arr = actual.as_array().expect("expected JSON array");
    assert_eq!(arr.as_slice(), expected);
}

#[tokio::test]
async fn db_commercial() {
    if !qa::require_portal_test_mode("db_commercial") {
        return;
    }

    with_test_database(
        "commercial_test",
        TestDatabaseOptions::default().verbose(false),
        |db: Arc<TestDatabase>| async move {
            let a = random_uuid();
            let b = random_uuid();
            let admin = random_uuid();
            let admin2 = random_uuid();
            let participant = random_uuid();
            let mut checks = 0_usize;

            let now_ms = qa::academy::now_ms();
            let start_ms = now_ms + 90 * 86_400_000;
            let expiry = qa::academy::format_utc_millis(now_ms + 365 * 86_400_000)?;
            let effective = "2026-01-01T00:00:00Z";
            let sha = "1".repeat(64);

            db.sql(&format!(
                "insert into auth.users(id,email_confirmed_at) values('{a}',now()),('{b}',now()),('{admin}',now()),('{admin2}',now()),('{participant}',now());insert into public.user_roles(user_id,role) values('{a}','lecturer'),('{b}','senior_lecturer'),('{admin}','admin'),('{admin2}','admin'),('{participant}','participant');update public.profiles set display_name='Fictional commercial user'"
            ))
            .await?;
            takeover_lecturer_fixtures(&db, &[&a], false).await?;

            let mut master = String::new();
            let mut master_file = FileFixture {
                id: String::new(),
                version: String::new(),
            };
            let mut addendum = String::new();
            let mut claim1 = String::new();
            let mut claim2 = String::new();
            let mut claim_aud = String::new();
            let mut other_claim = String::new();
            let mut invoice = String::new();
            let mut invoice_file = FileFixture {
                id: String::new(),
                version: String::new(),
            };

            check(
                "Executed agreement registration requires management permission and a clean PDF of the correct owner",
                &mut checks,
                || async {
                    master_file = create_file(&db, &admin, &sha, &a, "contract", true).await?;
                    let err = register_contract(
                        &db,
                        &admin,
                        effective,
                        &b,
                        &master_file,
                        "Executed fictional contract",
                        "master",
                        None,
                        &expiry,
                        &random_uuid(),
                        "aal1",
                    )
                    .await
                    .expect_err("expected wrong-owner rejection");
                    assert!(err.matches("owned by the lecturer"), "{err}");

                    let quarantine = create_file(&db, &admin, &sha, &a, "contract", false).await?;
                    let err = register_contract(
                        &db,
                        &admin,
                        effective,
                        &a,
                        &quarantine,
                        "Executed fictional contract",
                        "master",
                        None,
                        &expiry,
                        &random_uuid(),
                        "aal1",
                    )
                    .await
                    .expect_err("expected quarantined rejection");
                    assert!(err.matches("clean executed-contract"), "{err}");

                    let key = random_uuid();
                    master = register_contract(
                        &db,
                        &admin,
                        effective,
                        &a,
                        &master_file,
                        "Executed master",
                        "master",
                        None,
                        &expiry,
                        &key,
                        "aal1",
                    )
                    .await?;
                    assert_eq!(
                        register_contract(
                            &db,
                            &admin,
                            effective,
                            &a,
                            &master_file,
                            "Executed master",
                            "master",
                            None,
                            &expiry,
                            &key,
                            "aal1",
                        )
                        .await?,
                        master
                    );
                    let recs = rows(&db, &a, "contract_records", &[], "aal1").await?;
                    assert_eq!(recs[0]["sha256"], sha);
                    Ok(())
                },
            )
            .await?;

            check(
                "Other lecturers, seniors and AAL1 managers cannot read personal contracts or forge receipt signatures",
                &mut checks,
                || async {
                    assert_eq!(rows(&db, &b, "contract_records", &[], "aal1").await?, json!([]));
                    let err = rows(&db, &b, "contract_records", &[SqlArg::Bool(true)], "aal1")
                        .await
                        .expect_err("expected management denial");
                    assert!(err.message.to_ascii_lowercase().contains("required"), "{err}");

                    let admin_recs =
                        rows(&db, &admin, "contract_records", &[SqlArg::Bool(true)], "aal1")
                            .await?;
                    assert_eq!(admin_recs.as_array().map_or(0, Vec::len), 1);

                    let k1 = random_uuid();
                    let err = value(
                        &db,
                        &b,
                        "acknowledge_contract",
                        &[SqlArg::Str(&master), SqlArg::Str(&sha), SqlArg::Str(&k1)],
                        "aal1",
                    )
                    .await
                    .expect_err("expected foreign acknowledge denial");
                    assert!(err.matches("exact contract"), "{err}");

                    let bad_sha = "0".repeat(64);
                    let k2 = random_uuid();
                    let err = value(
                        &db,
                        &a,
                        "acknowledge_contract",
                        &[SqlArg::Str(&master), SqlArg::Str(&bad_sha), SqlArg::Str(&k2)],
                        "aal1",
                    )
                    .await
                    .expect_err("expected sha mismatch denial");
                    assert!(err.matches("exact contract"), "{err}");
                    Ok(())
                },
            )
            .await?;

            check(
                "Receipt acknowledgement is exact-version, immutable and idempotent, not a legal signature record",
                &mut checks,
                || async {
                    let key = random_uuid();
                    let id = value(
                        &db,
                        &a,
                        "acknowledge_contract",
                        &[SqlArg::Str(&master), SqlArg::Str(&sha), SqlArg::Str(&key)],
                        "aal1",
                    )
                    .await?;
                    assert_eq!(
                        value(
                            &db,
                            &a,
                            "acknowledge_contract",
                            &[SqlArg::Str(&master), SqlArg::Str(&sha), SqlArg::Str(&key)],
                            "aal1",
                        )
                        .await?,
                        id
                    );
                    assert_eq!(
                        db.sql(&format!(
                            "select kind from public.contract_acceptances where id='{id}'"
                        ))
                        .await?,
                        "receipt_acknowledgement"
                    );
                    let bad_sha = "2".repeat(64);
                    let err = db
                        .sql(&format!(
                            "update public.contract_acceptances set document_sha256='{bad_sha}' where id='{id}'"
                        ))
                        .await
                        .expect_err("expected immutable contract_acceptances");
                    assert!(err.matches("immutable"), "{err}");

                    let err = db
                        .sql(&format!(
                            "update public.contracts set document_sha256='{bad_sha}' where id='{master}'"
                        ))
                        .await
                        .expect_err("expected immutable contracts");
                    assert!(err.matches("immutable"), "{err}");
                    Ok(())
                },
            )
            .await?;

            check(
                "Newest expired replacement never falls back to an older active contract",
                &mut checks,
                || async {
                    let short = create_file(&db, &admin, &sha, &a, "contract", true).await?;
                    let short_ends = qa::academy::format_utc_millis(now_ms + 30 * 86_400_000)?;
                    register_contract(
                        &db,
                        &admin,
                        effective,
                        &a,
                        &short,
                        "Shorter replacement",
                        "master",
                        None,
                        &short_ends,
                        &random_uuid(),
                        "aal1",
                    )
                    .await?;
                    let j = create_job(&db, &admin, start_ms, 0, 100, "EUR", true).await?;
                    assert_eq!(claim_job(&db, &a, &j).await?["status"], "prerequisite_missing");

                    master_file = create_file(&db, &admin, &sha, &a, "contract", true).await?;
                    master = register_contract(
                        &db,
                        &admin,
                        effective,
                        &a,
                        &master_file,
                        "Renewed executed master",
                        "master",
                        None,
                        &expiry,
                        &random_uuid(),
                        "aal1",
                    )
                    .await?;
                    let amendment_file =
                        create_file(&db, &admin, &sha, &a, "contract", true).await?;
                    addendum = register_contract(
                        &db,
                        &admin,
                        effective,
                        &a,
                        &amendment_file,
                        "Executed addendum",
                        "addendum",
                        Some(&master),
                        &expiry,
                        &random_uuid(),
                        "aal1",
                    )
                    .await?;
                    let result = claim_job(&db, &a, &j).await?;
                    assert_eq!(result["status"], "confirmed");
                    claim1 = result["claim_id"]
                        .as_str()
                        .ok_or_else(|| QaError::new("missing claim_id"))?
                        .to_owned();
                    assert_eq!(
                        db.sql(&format!(
                            "select contract_id from public.job_claims where id='{claim1}'"
                        ))
                        .await?,
                        addendum
                    );
                    Ok(())
                },
            )
            .await?;

            check(
                "Explicit parent revocation blocks addenda without changing previously accepted assignments",
                &mut checks,
                || async {
                    value(
                        &db,
                        &admin,
                        "set_contract_status",
                        &[SqlArg::Str(&master), SqlArg::Str("expired")],
                        "aal1",
                    )
                    .await?;
                    let next = create_job(&db, &admin, start_ms, 1, 200, "EUR", true).await?;
                    assert_eq!(
                        claim_job(&db, &a, &next).await?["status"],
                        "prerequisite_missing"
                    );
                    value(
                        &db,
                        &admin,
                        "set_contract_status",
                        &[SqlArg::Str(&master), SqlArg::Str("active")],
                        "aal1",
                    )
                    .await?;
                    let c2 = claim_job(&db, &a, &next).await?;
                    claim2 = c2["claim_id"]
                        .as_str()
                        .filter(|s| !s.is_empty())
                        .ok_or_else(|| QaError::new("expected claim2"))?
                        .to_owned();
                    assert_eq!(
                        db.sql(&format!(
                            "select contract_id from public.job_claims where id='{claim1}'"
                        ))
                        .await?,
                        addendum
                    );
                    let aud_job = create_job(&db, &admin, start_ms, 2, 300, "AUD", false).await?;
                    claim_aud = claim_job(&db, &a, &aud_job).await?["claim_id"]
                        .as_str()
                        .ok_or_else(|| QaError::new("expected claim_aud"))?
                        .to_owned();
                    takeover_lecturer_fixtures(&db, &[&b], true).await?;
                    let other_job = create_job(&db, &admin, start_ms, 3, 900, "EUR", false).await?;
                    other_claim = claim_job(&db, &b, &other_job).await?["claim_id"]
                        .as_str()
                        .ok_or_else(|| QaError::new("expected other_claim"))?
                        .to_owned();
                    Ok(())
                },
            )
            .await?;

            check(
                "Personal earnings preserve original EUR/AUD snapshots and derive expected/completed states",
                &mut checks,
                || async {
                    let records = rows(&db, &a, "finance_earnings", &[], "aal1").await?;
                    let arr = records.as_array().expect("earnings array");
                    assert_eq!(arr.len(), 3);
                    assert!(arr.iter().all(|r| r["stage"] == "expected"));
                    let currencies: HashSet<&str> = arr
                        .iter()
                        .filter_map(|r| r["currency"].as_str())
                        .collect();
                    assert_eq!(currencies, HashSet::from(["EUR", "AUD"]));

                    db.sql(&format!(
                        "update public.assignment_sessions set starts_at=now()-interval '2 days',ends_at=now()-interval '1 day' where claim_id='{claim1}'"
                    ))
                    .await?;
                    let records = rows(&db, &a, "finance_earnings", &[], "aal1").await?;
                    let completed_rec = records
                        .as_array()
                        .expect("earnings array")
                        .iter()
                        .find(|r| r["claim_id"] == claim1.as_str())
                        .expect("claim1 earning");
                    assert_eq!(completed_rec["stage"], "completed");

                    let err = rows(&db, &b, "finance_earnings", &[SqlArg::Bool(true)], "aal1")
                        .await
                        .expect_err("expected management denial");
                    assert!(err.message.to_ascii_lowercase().contains("required"), "{err}");

                    assert_eq!(
                        rows(&db, &b, "finance_earnings", &[], "aal1")
                            .await?
                            .as_array()
                            .map_or(0, Vec::len),
                        1
                    );
                    assert_eq!(
                        rows(&db, &admin, "finance_earnings", &[SqlArg::Bool(true)], "aal1")
                            .await?
                            .as_array()
                            .map_or(0, Vec::len),
                        4
                    );
                    Ok(())
                },
            )
            .await?;

            check(
                "Invoice submission rejects mixed currencies, someone else’s claims and unscanned/wrong-owner PDFs",
                &mut checks,
                || async {
                    // Keep the earlier future/complete earnings witness intact, then
                    // finish the remaining fictional blocks before invoice checks.
                    db.sql(&format!(
                        "update public.assignment_sessions set starts_at=now()-interval '4 days',
                ends_at=now()-interval '3 days' where claim_id='{claim_aud}';
                update public.assignment_sessions set starts_at=now()-interval '6 days',
                ends_at=now()-interval '5 days' where claim_id='{claim2}';"
                    ))
                    .await?;
                    invoice_file = create_file(&db, &admin, &sha, &a, "invoice", true).await?;
                    let today = "2026-11-15";
                    let due = "2026-12-15";

                    let mixed_claims = format!("{{{claim1},{claim_aud}}}");
                    let k1 = random_uuid();
                    let err = value(
                        &db,
                        &a,
                        "submit_invoice",
                        &[
                            SqlArg::Str("Mixed"),
                            SqlArg::Str(&mixed_claims),
                            SqlArg::Str(&invoice_file.version),
                            SqlArg::Str(today),
                            SqlArg::Str(due),
                            SqlArg::Str(&k1),
                        ],
                        "aal1",
                    )
                    .await
                    .expect_err("expected mixed currency rejection");
                    assert!(err.matches("one original currency"), "{err}");

                    let foreign_claims = format!("{{{other_claim}}}");
                    let k2 = random_uuid();
                    let err = value(
                        &db,
                        &a,
                        "submit_invoice",
                        &[
                            SqlArg::Str("Foreign"),
                            SqlArg::Str(&foreign_claims),
                            SqlArg::Str(&invoice_file.version),
                            SqlArg::Str(today),
                            SqlArg::Str(due),
                            SqlArg::Str(&k2),
                        ],
                        "aal1",
                    )
                    .await
                    .expect_err("expected foreign claim rejection");
                    assert!(err.matches("Only own accepted"), "{err}");

                    let wrong = create_file(&db, &admin, &sha, &b, "invoice", true).await?;
                    let own_claims = format!("{{{claim1}}}");
                    let k3 = random_uuid();
                    let err = value(
                        &db,
                        &a,
                        "submit_invoice",
                        &[
                            SqlArg::Str("Wrong PDF"),
                            SqlArg::Str(&own_claims),
                            SqlArg::Str(&wrong.version),
                            SqlArg::Str(today),
                            SqlArg::Str(due),
                            SqlArg::Str(&k3),
                        ],
                        "aal1",
                    )
                    .await
                    .expect_err("expected wrong-owner PDF rejection");
                    assert!(err.matches("Own clean invoice"), "{err}");

                    let dirty = create_file(&db, &admin, &sha, &a, "invoice", false).await?;
                    let k4 = random_uuid();
                    let err = value(
                        &db,
                        &a,
                        "submit_invoice",
                        &[
                            SqlArg::Str("Dirty PDF"),
                            SqlArg::Str(&own_claims),
                            SqlArg::Str(&dirty.version),
                            SqlArg::Str(today),
                            SqlArg::Str(due),
                            SqlArg::Str(&k4),
                        ],
                        "aal1",
                    )
                    .await
                    .expect_err("expected dirty PDF rejection");
                    assert!(err.matches("Own clean invoice"), "{err}");
                    Ok(())
                },
            )
            .await?;

            check(
                "Amounts derive from immutable accepted claims and retries cannot duplicate an active invoice",
                &mut checks,
                || async {
                    let key = random_uuid();
                    let claims = format!("{{{claim1},{claim2}}}");
                    let args = [
                        SqlArg::Str("INV-001"),
                        SqlArg::Str(&claims),
                        SqlArg::Str(&invoice_file.version),
                        SqlArg::Str("2026-11-15"),
                        SqlArg::Str("2026-12-15"),
                        SqlArg::Str(&key),
                    ];
                    invoice = value(&db, &a, "submit_invoice", &args, "aal1").await?;
                    assert_eq!(
                        value(&db, &a, "submit_invoice", &args, "aal1").await?,
                        invoice
                    );
                    let recs = rows(&db, &a, "invoice_records", &[], "aal1").await?;
                    assert_eq!(json_num(&recs[0]["total_amount"]), 300.0);
                    assert_eq!(recs[0]["currency"], "EUR");
                    assert_eq!(json_num(&recs[0]["paid_amount"]), 0.0);
                    assert!(recs[0]["paid_at"].is_null());

                    let dup_claims = format!("{{{claim1}}}");
                    let dup_key = random_uuid();
                    let err = value(
                        &db,
                        &a,
                        "submit_invoice",
                        &[
                            SqlArg::Str("Duplicate"),
                            SqlArg::Str(&dup_claims),
                            SqlArg::Str(&invoice_file.version),
                            SqlArg::Str("2026-11-15"),
                            SqlArg::Str("2026-12-15"),
                            SqlArg::Str(&dup_key),
                        ],
                        "aal1",
                    )
                    .await
                    .expect_err("expected duplicate active invoice rejection");
                    assert!(err.matches("active invoice"), "{err}");

                    db.sql(&format!(
                        "update public.jobs set total_amount=999,amount=999 where id in (select job_id from public.job_claims where id in ('{claim1}','{claim2}'))"
                    ))
                    .await?;
                    let recs = rows(&db, &a, "invoice_records", &[], "aal1").await?;
                    assert_eq!(json_num(&recs[0]["total_amount"]), 300.0);

                    let err = db
                        .sql(&format!(
                            "update public.invoices set total_amount=999 where id='{invoice}'"
                        ))
                        .await
                        .expect_err("expected immutable invoices");
                    assert!(err.matches("immutable"), "{err}");
                    Ok(())
                },
            )
            .await?;

            check(
                "Invoice RLS and management exports deny horizontal access and forged direct writes",
                &mut checks,
                || async {
                    assert_eq!(rows(&db, &b, "invoice_records", &[], "aal1").await?, json!([]));
                    let err = rows(&db, &b, "invoice_records", &[SqlArg::Bool(true)], "aal1")
                        .await
                        .expect_err("expected management denial");
                    assert!(err.message.to_ascii_lowercase().contains("required"), "{err}");

                    assert_eq!(
                        db.actor(
                            &b,
                            &format!("select count(*) from public.invoices where id='{invoice}'")
                        )
                        .await?,
                        "0"
                    );
                    let err = rows(&db, &b, "invoice_payments", &[SqlArg::Str(&invoice)], "aal1")
                        .await
                        .expect_err("expected invoice_payments denial");
                    assert!(err.matches("access denied"), "{err}");

                    let err = db
                        .actor(
                            &a,
                            &format!("update public.invoices set status='paid' where id='{invoice}'"),
                        )
                        .await
                        .expect_err("expected permission denied on direct write");
                    assert!(err.matches("permission denied"), "{err}");

                    assert_eq!(
                        rows(&db, &admin, "invoice_records", &[SqlArg::Bool(true)], "aal1")
                            .await?
                            .as_array()
                            .map_or(0, Vec::len),
                        1
                    );
                    Ok(())
                },
            )
            .await?;

            check(
                "permission review and partial payment ledger derive paid status without overpayment or duplicate records",
                &mut checks,
                || async {
                    value(
                        &db,
                        &admin,
                        "review_invoice",
                        &[
                            SqlArg::Str(&invoice),
                            SqlArg::Str("approved"),
                            SqlArg::Str("Reviewed"),
                        ],
                        "aal1",
                    )
                    .await?;
                    let paid_at_ms = qa::academy::now_ms() - 1_000;
                    let paid_at = qa::academy::format_utc_millis(paid_at_ms)?;
                    let earlier_paid_at =
                        qa::academy::format_utc_millis(paid_at_ms - 60_000)?;
                    let key = random_uuid();
                    let payment = value(
                        &db,
                        &admin,
                        "record_invoice_payment",
                        &[
                            SqlArg::Str(&invoice),
                            SqlArg::Num(100),
                            SqlArg::Str(&paid_at),
                            SqlArg::Str("Payment reference"),
                            SqlArg::Str(&key),
                        ],
                        "aal1",
                    )
                    .await?;
                    assert_eq!(
                        value(
                            &db,
                            &admin,
                            "record_invoice_payment",
                            &[
                                SqlArg::Str(&invoice),
                                SqlArg::Num(100),
                                SqlArg::Str(&paid_at),
                                SqlArg::Str("Payment reference"),
                                SqlArg::Str(&key),
                            ],
                            "aal1",
                        )
                        .await?,
                        payment
                    );

                    let recs = rows(&db, &a, "invoice_records", &[], "aal1").await?;
                    assert_eq!(json_num(&recs[0]["paid_amount"]), 100.0);
                    assert_eq!(
                        parse_ms(recs[0]["paid_at"].as_str().expect("paid_at")),
                        parse_ms(&paid_at)
                    );
                    assert_eq!(recs[0]["status"], "approved");

                    let over_key = random_uuid();
                    let err = value(
                        &db,
                        &admin,
                        "record_invoice_payment",
                        &[
                            SqlArg::Str(&invoice),
                            SqlArg::Num(201),
                            SqlArg::Str(&paid_at),
                            SqlArg::Str("Overpaid"),
                            SqlArg::Str(&over_key),
                        ],
                        "aal1",
                    )
                    .await
                    .expect_err("expected overpayment rejection");
                    assert!(err.matches("exceed"), "{err}");

                    let err = value(
                        &db,
                        &admin,
                        "review_invoice",
                        &[
                            SqlArg::Str(&invoice),
                            SqlArg::Str("cancelled"),
                            SqlArg::Str("Cannot erase paid work"),
                        ],
                        "aal1",
                    )
                    .await
                    .expect_err("expected partially paid cancel rejection");
                    assert!(err.matches("partially paid"), "{err}");

                    let final_key = random_uuid();
                    value(
                        &db,
                        &admin,
                        "record_invoice_payment",
                        &[
                            SqlArg::Str(&invoice),
                            SqlArg::Num(200),
                            SqlArg::Str(&earlier_paid_at),
                            SqlArg::Str("Final payment"),
                            SqlArg::Str(&final_key),
                        ],
                        "aal1",
                    )
                    .await?;
                    let recs = rows(&db, &a, "invoice_records", &[], "aal1").await?;
                    assert_eq!(recs[0]["status"], "paid");
                    assert_eq!(json_num(&recs[0]["paid_amount"]), 300.0);
                    assert_eq!(
                        parse_ms(recs[0]["paid_at"].as_str().expect("paid_at")),
                        parse_ms(&paid_at)
                    );
                    let earnings = rows(&db, &a, "finance_earnings", &[], "aal1").await?;
                    let paid_earning = earnings
                        .as_array()
                        .expect("earnings array")
                        .iter()
                        .find(|r| r["claim_id"] == claim1.as_str())
                        .expect("claim1 earning");
                    assert_eq!(paid_earning["stage"], "paid");

                    let err = db
                        .sql(&format!(
                            "update public.payment_records set amount=2 where id='{payment}'"
                        ))
                        .await
                        .expect_err("expected immutable payment_records");
                    assert!(err.matches("immutable"), "{err}");

                    value(
                        &db,
                        &admin,
                        "void_invoice_payment",
                        &[
                            SqlArg::Str(&payment),
                            SqlArg::Str("Corrected tracking entry"),
                        ],
                        "aal1",
                    )
                    .await?;
                    let recs = rows(&db, &a, "invoice_records", &[], "aal1").await?;
                    assert_eq!(recs[0]["status"], "approved");
                    assert_eq!(json_num(&recs[0]["paid_amount"]), 200.0);
                    assert_eq!(
                        parse_ms(recs[0]["paid_at"].as_str().expect("paid_at")),
                        parse_ms(&earlier_paid_at)
                    );
                    let payments =
                        rows(&db, &a, "invoice_payments", &[SqlArg::Str(&invoice)], "aal1")
                            .await?;
                    let voided_count = payments
                        .as_array()
                        .expect("payments array")
                        .iter()
                        .filter(|r| !r["voided_at"].is_null())
                        .count();
                    assert_eq!(voided_count, 1);
                    Ok(())
                },
            )
            .await?;

            check(
                "Invoice pages preserve stable order and scopes beyond the REST cap",
                &mut checks,
                || async {
                    let pdf = create_file(&db, &admin, &sha, &b, "invoice", true).await?;
                    db.sql(&format!(
                        "insert into public.invoices(user_id,number,issued_on,due_on,currency,total_amount,document_version_id,client_id,created_at)
                 select '{b}', 'FICT-PAGED-'||seq, '2026-11-01', '2026-12-01', 'EUR', 100, '{}',
                   gen_random_uuid(), '2026-11-15T14:30:00.123456Z'
                 from generate_series(1,1001) seq;",
                        pdf.version
                    ))
                    .await?;
                    let legacy = rows(&db, &b, "invoice_records", &[], "aal1").await?;
                    let legacy_arr = legacy.as_array().expect("legacy array");
                    assert_eq!(legacy_arr.len(), 1001);

                    let mut received: Vec<Value> = Vec::new();
                    let mut cursor: Option<Value> = None;
                    for page in 0..5 {
                        let cursor_created = cursor
                            .as_ref()
                            .and_then(|c| c["created_at"].as_str())
                            .map(SqlArg::Str)
                            .unwrap_or(SqlArg::Null);
                        let cursor_id = cursor
                            .as_ref()
                            .and_then(|c| c["id"].as_str())
                            .map(SqlArg::Str)
                            .unwrap_or(SqlArg::Null);
                        let batch = rows(
                            &db,
                            &b,
                            "invoice_records",
                            &[SqlArg::Bool(false), SqlArg::Num(250), cursor_created, cursor_id],
                            "aal1",
                        )
                        .await?;
                        let batch_arr = batch.as_array().expect("batch array");
                        assert_eq!(batch_arr.len(), if page == 4 { 1 } else { 250 });
                        received.extend(batch_arr.iter().cloned());
                        cursor = batch_arr.last().cloned();
                    }
                    assert_eq!(received.as_slice(), legacy_arr.as_slice());

                    let last_receipt = legacy_arr.last().expect("last receipt");
                    let last_id = last_receipt["id"].as_str().expect("last receipt id");
                    assert_rows_eq(
                        &rows(&db, &b, "invoice_record", &[SqlArg::Str(last_id)], "aal1").await?,
                        std::slice::from_ref(last_receipt),
                    );
                    assert_eq!(
                        rows(&db, &a, "invoice_record", &[SqlArg::Str(last_id)], "aal1").await?,
                        json!([])
                    );
                    assert_eq!(
                        rows(&db, &admin, "invoice_record", &[SqlArg::Str(last_id)], "aal1")
                            .await?,
                        json!([])
                    );
                    assert_rows_eq(
                        &rows(
                            &db,
                            &admin,
                            "invoice_record",
                            &[SqlArg::Str(last_id), SqlArg::Bool(true)],
                            "aal1",
                        )
                        .await?,
                        std::slice::from_ref(last_receipt),
                    );

                    let err = rows(
                        &db,
                        &a,
                        "invoice_record",
                        &[SqlArg::Str(last_id), SqlArg::Bool(true)],
                        "aal1",
                    )
                    .await
                    .expect_err("expected finance management denial");
                    assert!(err.matches("finance management"), "{err}");

                    let missing_id = random_uuid();
                    assert_eq!(
                        rows(&db, &b, "invoice_record", &[SqlArg::Str(&missing_id)], "aal1")
                            .await?,
                        json!([])
                    );
                    assert_eq!(
                        rows(&db, &b, "invoice_record", &[SqlArg::Null], "aal1").await?,
                        json!([])
                    );
                    assert_eq!(
                        db.sql("select has_function_privilege('anon','public.invoice_record(uuid,boolean)','execute')")
                            .await?,
                        "f"
                    );

                    let cursor_val = cursor.expect("final cursor");
                    let cur_created = cursor_val["created_at"].as_str().expect("cursor created_at");
                    let cur_id = cursor_val["id"].as_str().expect("cursor id");
                    assert_eq!(
                        rows(
                            &db,
                            &b,
                            "invoice_records",
                            &[
                                SqlArg::Bool(false),
                                SqlArg::Num(250),
                                SqlArg::Str(cur_created),
                                SqlArg::Str(cur_id),
                            ],
                            "aal1",
                        )
                        .await?,
                        json!([])
                    );
                    assert_eq!(
                        rows(
                            &db,
                            &a,
                            "invoice_records",
                            &[SqlArg::Bool(false), SqlArg::Num(250)],
                            "aal1",
                        )
                        .await?
                        .as_array()
                        .map_or(0, Vec::len),
                        1
                    );
                    assert_eq!(
                        rows(
                            &db,
                            &admin,
                            "invoice_records",
                            &[SqlArg::Bool(true), SqlArg::Num(250)],
                            "aal1",
                        )
                        .await?
                        .as_array()
                        .map_or(0, Vec::len),
                        250
                    );
                    let err = rows(
                        &db,
                        &b,
                        "invoice_records",
                        &[SqlArg::Bool(true), SqlArg::Num(250)],
                        "aal1",
                    )
                    .await
                    .expect_err("expected management denial");
                    assert!(err.message.to_ascii_lowercase().contains("required"), "{err}");

                    for args in [
                        vec![SqlArg::Bool(false), SqlArg::Null],
                        vec![SqlArg::Bool(false), SqlArg::Num(0)],
                        vec![SqlArg::Bool(false), SqlArg::Num(251)],
                        vec![
                            SqlArg::Bool(false),
                            SqlArg::Num(10),
                            SqlArg::Str(cur_created),
                            SqlArg::Null,
                        ],
                        vec![
                            SqlArg::Bool(false),
                            SqlArg::Num(10),
                            SqlArg::Null,
                            SqlArg::Str(cur_id),
                        ],
                    ] {
                        let err = rows(&db, &b, "invoice_records", &args, "aal1")
                            .await
                            .expect_err("expected invalid invoice page error");
                        assert!(err.matches("Invalid invoice page"), "{err}");
                    }
                    Ok(())
                },
            )
            .await?;

            check(
                "Commercial file references retain the exact original version while replacements remain independent",
                &mut checks,
                || async {
                    let err = value(
                        &db,
                        &a,
                        "rename_document",
                        &[
                            SqlArg::Str(&invoice_file.id),
                            SqlArg::Str("Deleted.pdf"),
                            SqlArg::Bool(true),
                        ],
                        "aal1",
                    )
                    .await
                    .expect_err("expected invoice file retention rejection");
                    assert!(err.matches("retained by a contract or invoice"), "{err}");

                    let err = value(
                        &db,
                        &a,
                        "rename_document",
                        &[
                            SqlArg::Str(&master_file.id),
                            SqlArg::Str("Deleted.pdf"),
                            SqlArg::Bool(true),
                        ],
                        "aal1",
                    )
                    .await
                    .expect_err("expected master file retention rejection");
                    assert!(err.matches("retained by a contract or invoice"), "{err}");

                    let bad_sha = "2".repeat(64);
                    let err = db
                        .sql(&format!(
                            "update public.document_versions set sha256='{bad_sha}' where id='{}'",
                            invoice_file.version
                        ))
                        .await
                        .expect_err("expected immutable document_versions");
                    assert!(err.matches("immutable"), "{err}");

                    let new_version = random_uuid();
                    let new_client = random_uuid();
                    db.sql(&format!(
                        "insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status) values('{new_version}','{}','{a}','{new_client}',2,'replacement/{new_version}','Replacement.pdf','application/pdf',100,'quarantined');update public.documents set current_version_id='{new_version}',status='quarantined' where id='{}'",
                        invoice_file.id, invoice_file.id
                    ))
                    .await?;
                    let recs = rows(&db, &a, "invoice_records", &[], "aal1").await?;
                    assert_eq!(recs[0]["document_version_id"], invoice_file.version);
                    Ok(())
                },
            )
            .await?;

            check(
                "Rejected invoices release claims; restoring cannot double invoice claims already re-submitted elsewhere",
                &mut checks,
                || async {
                    let pdf = create_file(&db, &admin, &sha, &a, "invoice", true).await?;
                    let aud_claims = format!("{{{claim_aud}}}");
                    let k1 = random_uuid();
                    let rejected = value(
                        &db,
                        &a,
                        "submit_invoice",
                        &[
                            SqlArg::Str("AUD-001"),
                            SqlArg::Str(&aud_claims),
                            SqlArg::Str(&pdf.version),
                            SqlArg::Str("2026-11-15"),
                            SqlArg::Str("2026-12-15"),
                            SqlArg::Str(&k1),
                        ],
                        "aal1",
                    )
                    .await?;
                    value(
                        &db,
                        &admin,
                        "review_invoice",
                        &[
                            SqlArg::Str(&rejected),
                            SqlArg::Str("rejected"),
                            SqlArg::Str("Needs review"),
                        ],
                        "aal1",
                    )
                    .await?;
                    let earnings = rows(&db, &a, "finance_earnings", &[], "aal1").await?;
                    let aud_earning = earnings
                        .as_array()
                        .expect("earnings array")
                        .iter()
                        .find(|r| r["claim_id"] == claim_aud.as_str())
                        .expect("claim_aud earning");
                    assert_eq!(aud_earning["stage"], "completed");

                    let k2 = random_uuid();
                    let another = value(
                        &db,
                        &a,
                        "submit_invoice",
                        &[
                            SqlArg::Str("AUD-002"),
                            SqlArg::Str(&aud_claims),
                            SqlArg::Str(&pdf.version),
                            SqlArg::Str("2026-11-15"),
                            SqlArg::Str("2026-12-15"),
                            SqlArg::Str(&k2),
                        ],
                        "aal1",
                    )
                    .await?;
                    assert!(!another.is_empty());

                    let err = value(
                        &db,
                        &admin,
                        "review_invoice",
                        &[
                            SqlArg::Str(&rejected),
                            SqlArg::Str("approved"),
                            SqlArg::Str("Cannot duplicate"),
                        ],
                        "aal1",
                    )
                    .await
                    .expect_err("expected duplicate key / unique rejection");
                    assert!(
                        err.matches("duplicate key") || err.matches("unique"),
                        "{err}"
                    );
                    Ok(())
                },
            )
            .await?;

            check(
                "Two independent finance managers cannot race into duplicate full payments",
                &mut checks,
                || async {
                    let recs = rows(&db, &a, "invoice_records", &[], "aal1").await?;
                    let target = recs
                        .as_array()
                        .expect("invoice records")
                        .iter()
                        .find(|i| i["number"] == "AUD-002")
                        .expect("AUD-002 invoice")
                        .clone();
                    let target_id = target["id"].as_str().expect("target id");
                    value(
                        &db,
                        &admin,
                        "review_invoice",
                        &[
                            SqlArg::Str(target_id),
                            SqlArg::Str("approved"),
                            SqlArg::Str("Ready"),
                        ],
                        "aal1",
                    )
                    .await?;
                    let date = qa::academy::format_utc_millis(qa::academy::now_ms() - 1_000)?;
                    let k_a = random_uuid();
                    let k_b = random_uuid();
                    let args_a = [
                        SqlArg::Str(target_id),
                        SqlArg::Num(300),
                        SqlArg::Str(&date),
                        SqlArg::Str("A"),
                        SqlArg::Str(&k_a),
                    ];
                    let args_b = [
                        SqlArg::Str(target_id),
                        SqlArg::Num(300),
                        SqlArg::Str(&date),
                        SqlArg::Str("B"),
                        SqlArg::Str(&k_b),
                    ];
                    let (r1, r2) = tokio::join!(
                        value(&db, &admin, "record_invoice_payment", &args_a, "aal1"),
                        value(&db, &admin2, "record_invoice_payment", &args_b, "aal1"),
                    );
                    let results = [r1, r2];
                    assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
                    assert_eq!(results.iter().filter(|r| r.is_err()).count(), 1);

                    let after = rows(&db, &a, "invoice_records", &[], "aal1").await?;
                    let updated = after
                        .as_array()
                        .expect("invoice records")
                        .iter()
                        .find(|i| i["id"] == target_id)
                        .expect("updated target");
                    assert_eq!(json_num(&updated["paid_amount"]), 300.0);
                    Ok(())
                },
            )
            .await?;

            check(
                "Suspended and anonymous actors lose all personal commercial access immediately",
                &mut checks,
                || async {
                    db.sql(&format!(
                        "update public.profiles set active=false where id='{a}'"
                    ))
                    .await?;
                    let err = rows(&db, &a, "contract_records", &[], "aal1")
                        .await
                        .expect_err("expected active login error");
                    assert!(err.matches("Active login"), "{err}");

                    let err = rows(&db, &a, "invoice_records", &[], "aal1")
                        .await
                        .expect_err("expected required error");
                    assert!(err.message.to_ascii_lowercase().contains("required"), "{err}");

                    assert_eq!(
                        db.actor(&a, "select count(*) from public.invoices").await?,
                        "0"
                    );
                    assert_eq!(
                        db.actor(&a, "select count(*) from public.contract_acceptances")
                            .await?,
                        "0"
                    );
                    let err = db
                        .sql("set role anon;select public.finance_earnings(false)")
                        .await
                        .expect_err("expected anon permission denied");
                    assert!(err.matches("permission denied"), "{err}");
                    Ok(())
                },
            )
            .await?;

            println!(
                "\n{checks} commercial PostgreSQL checks passed (executed version receipts, invoice snapshots and payment races)."
            );
            Ok(())
        },
    )
    .await
    .expect("db_commercial failed");
}
