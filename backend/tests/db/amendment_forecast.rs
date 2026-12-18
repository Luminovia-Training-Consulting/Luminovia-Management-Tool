//! Ported from `scripts/amendment-forecast-db-tests.mjs`.
//! Forecast/accepted-amendment integration uses real RPCs in owned UUID databases.
//! Base replay verifies the independent module fallback. Optional exact local
//! Formal Amendments migration fixtures additionally exercise both install orders.

use std::collections::HashSet;
use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;

use serde_json::{Value, json};
use tokio::process::Command;

use crate::qa::QaError;
use crate::qa::db::{TestDatabase, TestDatabaseOptions, q, with_test_database};
use crate::qa::require_portal_test_mode;
use crate::qa::util::{collect_utf8, random_uuid, read_migration_text, sha256_hex};

const BRIDGE_FILE: &str = "20261116091032_amendment_aware_finance_forecast.sql";

struct MakeFixture {
    claim: String,
    total: f64,
}

struct ClaimFixtureOptions<'a> {
    currency: &'a str,
    commissioned: bool,
    day: u32,
    schedule_editable: bool,
}

fn json_f64(val: &Value) -> f64 {
    val.as_f64()
        .or_else(|| val.as_str().and_then(|s| s.parse::<f64>().ok()))
        .expect("expected numeric JSON value")
}

fn assert_rejects<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching '{pattern}'"));
    assert!(
        err.matches(pattern),
        "expected error matching '{pattern}', got: {err}"
    );
}

async fn call_sql(
    db: &TestDatabase,
    who: &str,
    expression: &str,
    aal: &str,
) -> Result<String, QaError> {
    db.actor_with_aal(who, aal, &format!("select {expression}"))
        .await
}

async fn call_json(
    db: &TestDatabase,
    who: &str,
    expression: &str,
    aal: &str,
) -> Result<Value, QaError> {
    let raw = call_sql(db, who, expression, aal).await?;
    Ok(serde_json::from_str(&raw)?)
}

async fn forecast(db: &TestDatabase, who: &str, aal: &str) -> Result<Value, QaError> {
    call_json(
        db,
        who,
        "public.finance_forecast('2058-01-01','2058-04-01',0.5)",
        aal,
    )
    .await
}

async fn original_snapshot(db: &TestDatabase, fixture: &MakeFixture) -> Result<String, QaError> {
    db.sql(&format!(
        "select jsonb_build_object('claim',(select to_jsonb(c)from public.job_claims c where id={}),'ledger',(select to_jsonb(l)from private.claim_revenue_ledger l where claim_id={}))",
        q(&fixture.claim),
        q(&fixture.claim),
    ))
    .await
}

async fn create_plpgsql_check_extension(db: &TestDatabase) -> Result<(), QaError> {
    let has_url = std::env::var("PORTAL_TEST_DATABASE_URL")
        .ok()
        .or_else(|| std::env::var("DATABASE_URL").ok())
        .is_some_and(|s| !s.trim().is_empty());
    if has_url {
        db.sql("create extension plpgsql_check with schema extensions")
            .await?;
        return Ok(());
    }
    let mut child = Command::new("docker")
        .args([
            "exec",
            db.container(),
            "psql",
            "-U",
            "supabase_admin",
            "-d",
            db.database(),
            "-X",
            "-qAt",
            "-v",
            "ON_ERROR_STOP=1",
            "-c",
            "create extension plpgsql_check with schema extensions",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| QaError::new("Failed to open docker stdout"))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| QaError::new("Failed to open docker stderr"))?;
    let (out_res, err_res, status_res) =
        tokio::join!(collect_utf8(stdout), collect_utf8(stderr), child.wait());
    let status = status_res?;
    let out = out_res?;
    let err = err_res?;
    if !status.success() {
        return Err(QaError::new(format!(
            "Failed to install plpgsql_check extension: {} {}",
            err.trim(),
            out.trim()
        )));
    }
    Ok(())
}

/// Seed a pre-existing agreement proposal before exercising its current review and settlement routes.
/// Ported from `scripts/testing/legacy-assignment-draft.mjs`.
async fn legacy_assignment_draft(
    db: &TestDatabase,
    claim: &str,
    requester: &str,
    reason: &str,
    changes: &Value,
) -> Result<String, QaError> {
    db.sql(&format!(
        "with source as (
    select private.assignment_change_source({}) as original
  )
  insert into private.assignment_change_requests (
    claim_id,requester_id,lecturer_id,reason,original,proposed,source_hash
  )
  select {},{},(original->>'lecturer_id')::uuid,{},original,
    private.assignment_change_normalize(original,{}::jsonb),md5(original::text)
  from source returning id",
        q(claim),
        q(claim),
        q(requester),
        q(reason),
        q(&changes.to_string()),
    ))
    .await
}

async fn make_claim_fixture(
    db: &TestDatabase,
    admin: &str,
    teacher: &str,
    org: &str,
    opts: ClaimFixtureOptions<'_>,
) -> Result<MakeFixture, QaError> {
    let ClaimFixtureOptions {
        currency,
        commissioned,
        day,
        schedule_editable,
    } = opts;
    let sessions: Vec<Value> = [0_u32, 1]
        .iter()
        .map(|offset| {
            let d = day + offset;
            json!({
                "starts_at": format!("2058-01-{d:02}T08:00:00.000Z"),
                "ends_at": format!("2058-01-{d:02}T09:00:00.000Z"),
            })
        })
        .collect();

    let mut payload = json!({
        "title": "Fictional forecast amendment",
        "description": "Fictional teaching scope",
        "delivery_type": "online",
        "location": "https://example.invalid/original",
        "time_zone": "UTC",
        "currency": currency,
        "rate_unit": "per_day",
        "terms": "Fictional immutable original agreement",
        "requires_contract": false,
        "sessions": sessions,
        "topic_ids": [],
    });
    if let Some(obj) = payload.as_object_mut() {
        if commissioned {
            obj.insert("gross_amount".to_owned(), json!(100));
            obj.insert("gross_total_amount".to_owned(), json!(200));
        } else {
            obj.insert("amount".to_owned(), json!(100));
            obj.insert("total_amount".to_owned(), json!(200));
            obj.insert("status".to_owned(), json!("published"));
            obj.insert(
                "customer_name".to_owned(),
                json!("Fictional no-ledger customer"),
            );
        }
    }

    let job = if schedule_editable {
        let template = random_uuid();
        let run = random_uuid();
        let job = random_uuid();
        let title = payload["title"].as_str().unwrap();
        let terms = payload["terms"].as_str().unwrap();
        let sessions_json = serde_json::to_string(&payload["sessions"])?;
        db.sql(&format!(
            "
                      insert into public.course_templates(id,title) values({},{});
                      insert into public.course_runs(id,template_id,organisation_id,time_zone)
                        values({},{},{},'UTC');
                      insert into public.course_sessions(course_run_id,starts_at,ends_at)
                        select {},session.starts_at,session.ends_at
                        from jsonb_to_recordset({}::jsonb)
                          session(starts_at timestamptz, ends_at timestamptz);
                      insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,
                        time_zone,amount,total_amount,currency,rate_unit,terms,requires_contract)
                        values({},{},{},'Fictional academy','online','published',
                          'UTC',100,200,{},'per_day',{},false);
                      insert into public.job_sessions(job_id,course_session_id,starts_at,ends_at)
                        select {},id,starts_at,ends_at from public.course_sessions where course_run_id={};
                    ",
            q(&template),
            q(title),
            q(&run),
            q(&template),
            q(org),
            q(&run),
            q(&sessions_json),
            q(&job),
            q(&run),
            q(title),
            q(currency),
            q(terms),
            q(&job),
            q(&run),
        ))
        .await?;
        call_sql(
            db,
            admin,
            &format!("public.set_job_commission({},100,200,null)", q(&job)),
            "aal1",
        )
        .await?;
        job
    } else {
        let payload_json = payload.to_string();
        let expr = if commissioned {
            format!(
                "public.create_capacity_job({},1,{},{},null)",
                q(&payload_json),
                q(&random_uuid()),
                q(org),
            )
        } else {
            format!("public.create_job({})", q(&payload_json))
        };
        call_sql(db, admin, &expr, "aal1").await?
    };

    let offers = call_json(db, teacher, "public.job_offers()", "aal1").await?;
    let quote = offers
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"].as_str() == Some(job.as_str()))
        .expect("expected matching job offer quote");
    let terms_version = quote["terms_version"]
        .as_i64()
        .expect("terms_version integer");
    let claim = call_json(
        db,
        teacher,
        &format!(
            "public.claim_job({},{},{terms_version})",
            q(&job),
            q(&random_uuid()),
        ),
        "aal1",
    )
    .await?;
    assert_eq!(claim["status"], "confirmed");
    Ok(MakeFixture {
        claim: claim["claim_id"].as_str().unwrap().to_owned(),
        total: json_f64(&quote["total_amount"]),
    })
}

fn load_fixture_modules() -> Result<(Vec<&'static str>, Vec<String>), QaError> {
    let mut modes = vec!["current_source"];
    let mut modules = Vec::new();
    if let Ok(fixture_dir) = std::env::var("PORTAL_FORECAST_AMENDMENT_FIXTURES")
        && !fixture_dir.is_empty()
    {
        let dir = Path::new(&fixture_dir).canonicalize()?;
        let mut filenames = Vec::new();
        for entry in std::fs::read_dir(&dir)? {
            let entry = entry?;
            if let Ok(name) = entry.file_name().into_string() {
                filenames.push(name);
            }
        }
        for suffix in [
            "_formal_change_requests.sql",
            "_commissioned_and_customer_amendments.sql",
        ] {
            let matches: Vec<&String> = filenames
                .iter()
                .filter(|file| {
                    file.len() > 14
                        && file[..14].bytes().all(|b| b.is_ascii_digit())
                        && file.as_bytes()[14] == b'_'
                        && file.ends_with(suffix)
                })
                .collect();
            assert_eq!(
                matches.len(),
                1,
                "One exact actual module required: {suffix}"
            );
            let name = matches[0];
            let source = std::fs::read_to_string(dir.join(name))?;
            println!("SOURCE {name} sha256={}", sha256_hex(source.as_bytes()));
            modules.push(source);
        }
        modes.push("amendments_first");
        modes.push("forecast_first");
    }
    Ok((modes, modules))
}

async fn run_mode(mode: &str, bridge: &str, modules: &[String]) -> Result<(), QaError> {
    let mode_owned = mode.to_owned();
    let bridge_owned = bridge.to_owned();
    let modules_owned = modules.to_vec();
    let options = if mode == "current_source" {
        TestDatabaseOptions::default()
    } else {
        TestDatabaseOptions::migrations_through("20261116091030")
    };

    with_test_database("amendment_forecast", options, |db: Arc<TestDatabase>| async move {
        let mode = mode_owned.as_str();
        if mode == "amendments_first" {
            for source in &modules_owned {
                db.sql(source).await?;
            }
            db.sql(&bridge_owned).await?;
        } else if mode == "forecast_first" {
            db.sql(&bridge_owned).await?;
            assert_eq!(
                db.sql("select to_regprocedure('private.effective_assignment(uuid)') is null")
                    .await?,
                "t"
            );
        }

        let mut has_amendments = db
            .sql("select to_regprocedure('private.effective_assignment(uuid)') is not null")
            .await?
            == "t";

        let admin = random_uuid();
        let manager = random_uuid();
        let teacher = random_uuid();
        let outsider = random_uuid();
        let org = random_uuid();

        let users_sql = [&admin, &manager, &teacher, &outsider]
            .iter()
            .map(|id| format!("({},{})", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "insert into auth.users(id,email)values{users_sql};
insert into public.user_roles(user_id,role)values({},'admin'),({},'management'),({},'lecturer'),({},'lecturer');
insert into public.organisations(id,name)values({},'Fictional effective forecast academy');update public.profiles set display_name='Fictional forecast actor',time_zone='UTC';",
            q(&admin),
            q(&manager),
            q(&teacher),
            q(&outsider),
            q(&org),
        ))
        .await?;

        let mut checks = 0_usize;

        call_sql(&db, &admin, "public.configure_compensation_policy(37,61,0)", "aal1").await?;
        call_sql(
            &db,
            &admin,
            &format!(
                "public.save_lecturer_compensation({},'percent',37,200,'AUD',1)",
                q(&teacher),
            ),
            "aal1",
        )
        .await?;

        let cv_document = random_uuid();
        let cv_version = random_uuid();
        let cv_client = random_uuid();
        let contract = random_uuid();
        db.sql(&format!(
            "
              insert into public.documents(
                id,owner_id,uploaded_by,scope,kind,original_name,mime_type,
                size_bytes,status,client_id
              ) values (
                {},{},{},'personal','cv',
                'Fictional verified lecturer CV.pdf','application/pdf',1,'clean',
                {}
              );
              insert into public.document_versions(
                id,document_id,uploaded_by,client_id,version,object_path,
                original_name,mime_type,size_bytes,status,sha256,scanner_version
              ) values (
                {},{},{},{},1,
                {},
                'Fictional verified lecturer CV.pdf','application/pdf',1,'clean',
                repeat('a',64),'isolated-database-fixture'
              );
              update public.documents set current_version_id={}
                where id={};
              insert into public.contracts(
                id,user_id,status,effective_from,expires_at,version,title
              ) values (
                {},{},'active','2050-01-01T00:00:00Z',
                '2099-01-01T00:00:00Z',1,'Fictional amendment forecast test agreement'
              );
            ",
            q(&cv_document),
            q(&teacher),
            q(&teacher),
            q(&cv_client),
            q(&cv_version),
            q(&cv_document),
            q(&teacher),
            q(&cv_client),
            q(&format!("test-fixtures/cv/{cv_version}.pdf")),
            q(&cv_version),
            q(&cv_document),
            q(&contract),
            q(&teacher),
        ))
        .await?;

        let fixture = make_claim_fixture(
            &db,
            &admin,
            &teacher,
            &org,
            ClaimFixtureOptions {
                currency: "AUD",
                commissioned: true,
                day: 5,
                schedule_editable: mode == "current_source",
            },
        )
        .await?;
        let immutable_before = original_snapshot(&db, &fixture).await?;

        // Group 1 (current_source only)
        if mode == "current_source" {
            let open = random_uuid();
            db.sql(&format!(
                "insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms)
                        values({},'Fictional pipeline','Fictional organisation','online','published',40,40,'USD','fixed_total','Fictional terms');
                      insert into public.job_sessions(job_id,starts_at,ends_at)
                        values({},'2058-02-01T10:00:00Z','2058-02-01T11:00:00Z');",
                q(&open),
                q(&open),
            ))
            .await?;
            let legacy = forecast(&db, &admin, "aal1").await?;
            assert!(
                legacy["months"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|m| m["currency"] == "USD")
            );
            let received = call_json(
                &db,
                &admin,
                "public.finance_forecast('2058-01-01','2058-04-01','confirmed'::text)",
                "aal1",
            )
            .await?;
            let received_months = received["months"].as_array().unwrap();
            let mut seen_currencies = HashSet::new();
            let mut distinct_currencies = Vec::new();
            for m in received_months {
                let c = m["currency"].as_str().unwrap().to_owned();
                if seen_currencies.insert(c.clone()) {
                    distinct_currencies.push(c);
                }
            }
            assert_eq!(distinct_currencies, vec!["AUD"]);
            assert_eq!(json_f64(&received_months[0]["accepted_lecturer_cost"]), 74.0);
            assert_eq!(json_f64(&received_months[0]["accepted_gross_known"]), 200.0);
            assert_eq!(
                json_f64(&received_months[0]["pipeline_lecturer_cost_known"]),
                0.0
            );
            assert!(
                !received_months[0]
                    .as_object()
                    .unwrap()
                    .contains_key("priced_lecturer_cost")
            );
            let received_currencies: Vec<&str> = received_months
                .iter()
                .map(|m| m["currency"].as_str().unwrap())
                .collect();

            for projection in ["browser_confirmed", "browser_payments"] {
                let args = format!("'2058-01-01','2058-04-01',{}::text", q(projection));
                let browser =
                    call_json(&db, &admin, &format!("public.finance_forecast({args})"), "aal1")
                        .await?;
                let browser_months = browser["months"].as_array().unwrap();
                let browser_currencies: Vec<&str> = browser_months
                    .iter()
                    .map(|m| m["currency"].as_str().unwrap())
                    .collect();
                assert_eq!(browser_currencies, received_currencies);
                for (index, m) in browser_months.iter().enumerate() {
                    assert!(m["accepted_margin_known"].is_null());
                    let computed =
                        json_f64(&m["accepted_gross_known"]) - json_f64(&m["priced_lecturer_cost"]);
                    let expected = json_f64(&received_months[index]["accepted_margin_known"]);
                    assert!(
                        (computed - expected).abs() < 1e-9,
                        "expected {expected}, got {computed}"
                    );
                }
                let restricted = call_json(
                    &db,
                    &manager,
                    &format!("public.finance_forecast({args})"),
                    "aal1",
                )
                .await?;
                assert_eq!(restricted["gross_authorized"], false);
                let restricted_months = restricted["months"].as_array().unwrap();
                assert_eq!(restricted_months.len(), browser_months.len());
                assert!(restricted_months.iter().all(|m| {
                    m["accepted_margin_known"].is_null()
                        && m["accepted_gross_known"].is_null()
                        && m["priced_lecturer_cost"].is_null()
                }));
                assert_rejects(
                    call_json(
                        &db,
                        &teacher,
                        &format!("public.finance_forecast({args})"),
                        "aal1",
                    )
                    .await,
                    "42501",
                );
                assert_rejects(
                    call_json(
                        &db,
                        &admin,
                        &format!("public.finance_forecast({args},0.5)"),
                        "aal1",
                    )
                    .await,
                    "22023",
                );
            }
            assert_rejects(
                call_json(
                    &db,
                    &teacher,
                    "public.finance_forecast('2058-01-01','2058-04-01','confirmed'::text)",
                    "aal1",
                )
                .await,
                "42501",
            );
            db.sql(&format!(
                "delete from public.job_sessions where job_id={}; delete from public.jobs where id={}",
                q(&open),
                q(&open),
            ))
            .await?;
            checks += 1;
            println!("PASS {mode}: the confirmed view keeps accepted currencies and skips pipeline-only amounts");
        }

        // Group 2
        {
            let result = forecast(&db, &admin, "aal1").await?;
            let january = result["months"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["month"] == "2058-01-01" && row["currency"] == "AUD")
                .expect("expected January AUD row");
            assert_eq!(json_f64(&january["accepted_lecturer_cost"]), 74.0);
            assert_eq!(json_f64(&january["accepted_gross_known"]), 200.0);
            assert_eq!(json_f64(&january["accepted_margin_known"]), 126.0);
            assert_eq!(result["payment_basis"], "lecturer_invoice_payment_records");
            assert_eq!(original_snapshot(&db, &fixture).await?, immutable_before);
            checks += 1;
            println!("PASS {mode}: original accepted fee, currency and original customer charge remain the fallback");
        }

        // Group 3
        {
            assert_rejects(forecast(&db, &teacher, "aal1").await, "42501");
            let admin_result = forecast(&db, &admin, "aal1").await?;
            let admin_row = admin_result["months"]
                .as_array()
                .unwrap()
                .iter()
                .find(|item| item["currency"] == "AUD")
                .expect("expected AUD row for admin");
            assert_eq!(admin_result["gross_authorized"], true);
            assert_eq!(json_f64(&admin_row["accepted_gross_known"]), 200.0);
            assert_eq!(json_f64(&admin_row["accepted_margin_known"]), 126.0);
            let result = forecast(&db, &manager, "aal1").await?;
            let row = result["months"]
                .as_array()
                .unwrap()
                .iter()
                .find(|item| item["currency"] == "AUD")
                .expect("expected AUD row for manager");
            assert_eq!(result["gross_authorized"], false);
            assert_eq!(json_f64(&row["accepted_lecturer_cost"]), 74.0);
            assert!(row["accepted_gross_known"].is_null());
            assert!(row["accepted_margin_known"].is_null());
            for role in ["anon", "authenticated", "service_role"] {
                assert_eq!(
                    db.sql(&format!(
                        "select has_function_privilege({},'private.forecast_assignment_total(uuid)','EXECUTE')",
                        q(role),
                    ))
                    .await?,
                    "f"
                );
            }
            assert_rejects(
                call_sql(
                    &db,
                    &outsider,
                    &format!("private.forecast_assignment_total({})", q(&fixture.claim)),
                    "aal1",
                )
                .await,
                "42501",
            );
            checks += 1;
            println!("PASS {mode}: current permission finance boundary and internal helper grants prevent a net oracle");
        }

        // Group 4
        {
            create_plpgsql_check_extension(&db).await?;
            let forecast_sig = if mode == "current_source" {
                "private.finance_forecast(date,date,text,numeric)"
            } else {
                "private.finance_forecast(date,date,numeric)"
            };
            for signature in ["private.forecast_assignment_total(uuid)", forecast_sig] {
                let diag = db
                    .sql_json(&format!(
                        "select coalesce(jsonb_agg(to_jsonb(t)),'[]'::jsonb)from extensions.plpgsql_check_function_tb({}::regprocedure)t",
                        q(signature),
                    ))
                    .await?;
                assert_eq!(diag, json!([]), "{signature}");
            }
            checks += 1;
            println!("PASS {mode}: strict diagnostics validate both bridge functions with optional module SQL");
        }

        if mode == "forecast_first" {
            for source in &modules_owned {
                db.sql(source).await?;
            }
            has_amendments = true;
        }

        if has_amendments {
            let view = |id: String| {
                let db = Arc::clone(&db);
                let admin = admin.clone();
                async move {
                    let arr = call_json(
                        &db,
                        &admin,
                        &format!("public.assignment_changes({})", q(&id)),
                        "aal1",
                    )
                    .await?;
                    Ok::<Value, QaError>(arr[0].clone())
                }
            };

            let amend = |target_claim: String, changes: Value| {
                let db = Arc::clone(&db);
                let admin = admin.clone();
                let teacher = teacher.clone();
                let mode_s = mode.to_owned();
                async move {
                    let reason = "Fictional explicitly agreed forecast change";
                    let id = if mode_s == "current_source" {
                        legacy_assignment_draft(&db, &target_claim, &admin, reason, &changes).await?
                    } else {
                        let arg_json = json!({ "reason": reason, "changes": changes }).to_string();
                        call_sql(
                            &db,
                            &admin,
                            &format!(
                                "public.save_assignment_change(null,{},{},0,{})",
                                q(&target_claim),
                                q(&arg_json),
                                q(&random_uuid()),
                            ),
                            "aal1",
                        )
                        .await?
                    };
                    let do_action = |kind: &str, who: &str| {
                        let db = Arc::clone(&db);
                        let id = id.clone();
                        let kind = kind.to_owned();
                        let who = who.to_owned();
                        async move {
                            let cur_ver = view(id.clone()).await?["version"].as_i64().unwrap();
                            call_sql(
                                &db,
                                &who,
                                &format!(
                                    "public.assignment_change_action({},{},{cur_ver},'',{})",
                                    q(&id),
                                    q(&kind),
                                    q(&random_uuid()),
                                ),
                                "aal1",
                            )
                            .await
                        }
                    };
                    do_action("submit", &admin).await?;
                    do_action("accept", &admin).await?;
                    do_action("accept", &teacher).await?;
                    assert_eq!(view(id.clone()).await?["status"], "accepted");
                    do_action("apply", &admin).await?;
                    assert_eq!(view(id.clone()).await?["status"], "applied");
                    Ok::<(), QaError>(())
                }
            };

            // Amendment check 1
            {
                let old_sessions = db
                    .sql(&format!(
                        "select jsonb_agg(to_jsonb(s)order by id)from public.assignment_sessions s where claim_id={}",
                        q(&fixture.claim),
                    ))
                    .await?;
                let new_sessions: Vec<Value> = [5_u32, 6]
                    .iter()
                    .map(|day| {
                        json!({
                            "starts_at": format!("2058-02-{day:02}T08:00:00Z"),
                            "ends_at": format!("2058-02-{day:02}T09:00:00Z"),
                        })
                    })
                    .collect();
                amend(
                    fixture.claim.clone(),
                    json!({
                        "amount": 41.23,
                        "total_amount": 82.46,
                        "sessions": new_sessions,
                    }),
                )
                .await?;
                let result = forecast(&db, &admin, "aal1").await?;
                let months = result["months"].as_array().unwrap();
                let february = months
                    .iter()
                    .find(|row| row["month"] == "2058-02-01" && row["currency"] == "AUD")
                    .expect("expected February AUD row");
                let january = months
                    .iter()
                    .find(|row| row["month"] == "2058-01-01" && row["currency"] == "AUD");
                if mode == "current_source" {
                    assert!(
                        january.is_some(),
                        "Current forecast includes empty calendar months"
                    );
                }
                assert_eq!(
                    january
                        .and_then(|r| r.get("accepted_lecturer_cost"))
                        .filter(|v| !v.is_null())
                        .map(json_f64)
                        .unwrap_or(0.0),
                    0.0
                );
                assert_eq!(
                    january
                        .and_then(|r| r.get("accepted_gross_known"))
                        .filter(|v| !v.is_null())
                        .map(json_f64)
                        .unwrap_or(0.0),
                    0.0
                );
                assert_eq!(
                    january
                        .and_then(|r| r.get("accepted_margin_known"))
                        .filter(|v| !v.is_null())
                        .map(json_f64)
                        .unwrap_or(0.0),
                    0.0
                );
                assert_eq!(
                    january
                        .and_then(|r| r.get("unknown_gross_claims"))
                        .filter(|v| !v.is_null())
                        .map(json_f64)
                        .unwrap_or(0.0),
                    0.0
                );
                assert_eq!(json_f64(&february["accepted_lecturer_cost"]), 82.46);
                assert_eq!(json_f64(&february["accepted_gross_known"]), 200.0);
                assert_eq!(json_f64(&february["accepted_margin_known"]), 117.54);
                assert_eq!(original_snapshot(&db, &fixture).await?, immutable_before);
                let financial = db
                    .sql_json(&format!(
                        "select to_jsonb(a)from private.assignment_financial_amendments a where claim_id={}",
                        q(&fixture.claim),
                    ))
                    .await?;
                assert_eq!(json_f64(&financial["lecturer_net_total_amount"]), 82.46);
                assert_eq!(json_f64(&financial["gross_total_amount"]), 200.0);
                assert_eq!(json_f64(&financial["platform_total_amount"]), 117.54);
                assert_eq!(
                    db.sql(&format!(
                        "select jsonb_agg(to_jsonb(s)-'released_at'order by id)from public.assignment_sessions s where claim_id={}and released_at is not null",
                        q(&fixture.claim),
                    ))
                    .await?,
                    db.sql(&format!(
                        "select jsonb_agg(value-'released_at'order by value->>'id')from jsonb_array_elements({}::jsonb)",
                        q(&old_sessions),
                    ))
                    .await?,
                );
                assert_eq!(
                    db.sql(&format!(
                        "select count(*)from public.assignment_sessions where claim_id={}and released_at is null",
                        q(&fixture.claim),
                    ))
                    .await?,
                    "2"
                );
                checks += 1;
                println!("PASS {mode}: accepted price plus schedule amendment moves cost and margin to the active month without rewriting evidence");
            }

            // Amendment check 2
            {
                amend(
                    fixture.claim.clone(),
                    json!({ "amount": 45.67, "total_amount": 91.34 }),
                )
                .await?;
                let result = forecast(&db, &admin, "aal1").await?;
                let row = result["months"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|item| item["month"] == "2058-02-01" && item["currency"] == "AUD")
                    .expect("expected February AUD row");
                assert_eq!(json_f64(&row["accepted_lecturer_cost"]), 91.34);
                assert_eq!(json_f64(&row["accepted_gross_known"]), 200.0);
                assert_eq!(json_f64(&row["accepted_margin_known"]), 108.66);
                assert_eq!(
                    db.sql(&format!(
                        "select count(*)from private.assignment_amendments where claim_id={}",
                        q(&fixture.claim),
                    ))
                    .await?,
                    "2"
                );
                assert_eq!(original_snapshot(&db, &fixture).await?, immutable_before);
                checks += 1;
                println!("PASS {mode}: the latest accepted amendment supersedes its predecessor without changing original revenue");
            }

            // Amendment check 3
            {
                let plain = make_claim_fixture(
                    &db,
                    &admin,
                    &teacher,
                    &org,
                    ClaimFixtureOptions {
                        currency: "EUR",
                        commissioned: false,
                        day: 15,
                        schedule_editable: false,
                    },
                )
                .await?;
                let before = original_snapshot(&db, &plain).await?;
                amend(
                    plain.claim.clone(),
                    json!({ "amount": 135.79, "total_amount": 271.58 }),
                )
                .await?;
                let result = forecast(&db, &admin, "aal1").await?;
                let row = result["months"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|item| item["month"] == "2058-01-01" && item["currency"] == "EUR")
                    .expect("expected January EUR row");
                assert_eq!(json_f64(&row["accepted_lecturer_cost"]), 271.58);
                assert_eq!(json_f64(&row["unknown_gross_claims"]), 1.0);
                assert_eq!(json_f64(&row["accepted_gross_known"]), 0.0);
                assert_eq!(json_f64(&row["accepted_margin_known"]), 0.0);
                assert_eq!(original_snapshot(&db, &plain).await?, before);
                checks += 1;
                println!("PASS {mode}: uncommissioned effective net remains separate in its original currency with unknown gross");
            }
        } else {
            println!("INFO {mode}: actual Formal Amendments absent; fallback verified, explicit local module fixtures enable both-order integration");
        }

        // Zero regular share check
        {
            let before_res = forecast(&db, &admin, "aal1").await?;
            let before = before_res["months"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["month"] == "2058-01-01" && row["currency"] == "AUD")
                .cloned();
            call_sql(&db, &admin, "public.configure_compensation_policy(0,61,1)", "aal1").await?;
            call_sql(
                &db,
                &admin,
                &format!(
                    "public.save_lecturer_compensation({},'percent',0,200,'AUD',2)",
                    q(&teacher),
                ),
                "aal1",
            )
            .await?;
            let zero = make_claim_fixture(
                &db,
                &admin,
                &teacher,
                &org,
                ClaimFixtureOptions {
                    currency: "AUD",
                    commissioned: true,
                    day: 25,
                    schedule_editable: false,
                },
            )
            .await?;
            assert_eq!(zero.total, 0.0);
            let captured = original_snapshot(&db, &zero).await?;
            assert_eq!(
                db.sql(&format!(
                    "select total_amount from public.job_claims where id={}",
                    q(&zero.claim),
                ))
                .await?,
                "0.00"
            );
            assert_eq!(
                db.sql(&format!(
                    "select lecturer_net_total_amount from private.claim_revenue_ledger where claim_id={}",
                    q(&zero.claim),
                ))
                .await?,
                "0.00"
            );
            let after_res = forecast(&db, &admin, "aal1").await?;
            let row = after_res["months"]
                .as_array()
                .unwrap()
                .iter()
                .find(|item| item["month"] == "2058-01-01" && item["currency"] == "AUD")
                .expect("expected January AUD row");
            let before_cost = before
                .as_ref()
                .and_then(|r| r.get("accepted_lecturer_cost"))
                .filter(|v| !v.is_null())
                .map(json_f64)
                .unwrap_or(0.0);
            let before_gross = before
                .as_ref()
                .and_then(|r| r.get("accepted_gross_known"))
                .filter(|v| !v.is_null())
                .map(json_f64)
                .unwrap_or(0.0);
            let before_margin = before
                .as_ref()
                .and_then(|r| r.get("accepted_margin_known"))
                .filter(|v| !v.is_null())
                .map(json_f64)
                .unwrap_or(0.0);
            assert_eq!(json_f64(&row["accepted_lecturer_cost"]), before_cost);
            assert_eq!(json_f64(&row["accepted_gross_known"]), before_gross + 200.0);
            assert_eq!(json_f64(&row["accepted_margin_known"]), before_margin + 200.0);
            assert_eq!(original_snapshot(&db, &zero).await?, captured);
            checks += 1;
            println!("PASS {mode}: a captured zero regular share confirms online and forecasts zero accepted net with unchanged gross");
        }

        // Fault injection check
        {
            let definition = || async {
                db.sql(
                    "select coalesce(pg_get_functiondef(to_regprocedure('private.effective_assignment(uuid)')),'ABSENT')",
                )
                .await
            };
            let before = definition().await?;
            for value in [
                Value::Null,
                json!(-0.01),
                json!("NaN"),
                json!("Infinity"),
                json!("-Infinity"),
            ] {
                let payload = json!({ "total_amount": value }).to_string();
                assert_rejects(
                    db.sql(&format!(
                        "begin;create or replace function private.effective_assignment(p_claim uuid)returns jsonb language sql stable security definer set search_path=''as $fault$select {}::jsonb$fault$;select private.forecast_assignment_total({});rollback;",
                        q(&payload),
                        q(&fixture.claim),
                    ))
                    .await,
                    "55000",
                );
            }
            assert_eq!(definition().await?, before);
            assert_eq!(original_snapshot(&db, &fixture).await?, immutable_before);
            checks += 1;
            println!("PASS {mode}: null, negative and nonfinite optional snapshots fail closed without changing the actual installed helper");
        }

        println!("Verified {checks} forecast groups ({mode}); owned disposable database cleanup follows.");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn db_amendment_forecast() {
    if !require_portal_test_mode("db_amendment_forecast") {
        return;
    }

    let bridge = read_migration_text(BRIDGE_FILE).expect("bridge migration text must load");
    let (modes, modules) = load_fixture_modules().expect("load fixture modules");
    for mode in modes {
        run_mode(mode, bridge, &modules)
            .await
            .unwrap_or_else(|err| panic!("db_amendment_forecast ({mode}) failed: {err}"));
    }
}
