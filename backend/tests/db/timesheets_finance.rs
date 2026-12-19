//! Ported from `scripts/timesheets-finance-db-tests.mjs`.
//! Real PostgreSQL evidence: hours, immutable fee facts and scoped operations.

use std::collections::BTreeSet;
use std::future::Future;

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::contracts::assert_lms_response;
use crate::qa::db::{TestDatabaseOptions, q, with_test_database};
use crate::qa::util::random_uuid;

#[derive(Clone)]
struct SessionFixture {
    claim: String,
    session: String,
    start: String,
    end: String,
}

#[tokio::test]
async fn db_timesheets_finance() {
    if !qa::require_portal_test_mode("db_timesheets_finance") {
        return;
    }

    with_test_database(
        "timesheets_finance",
        TestDatabaseOptions::migrations_through("20261116091017"),
        |db| async move {
            db.apply_password_only_permission_policy().await?;
            let teacher = random_uuid();
            let peer = random_uuid();
            let manager = random_uuid();
            let admin = random_uuid();

            let user_values = [&teacher, &peer, &manager, &admin]
                .into_iter()
                .map(|id| format!("({},{})", q(id), q(&format!("{id}@example.invalid"))))
                .collect::<Vec<_>>()
                .join(",");
            db.sql(&format!(
                "insert into auth.users(id, email) values {user_values};\n  insert into public.user_roles(user_id,role) values({t},'lecturer'),({p},'lecturer'),({m},'management'),({a},'admin');\n  update public.profiles set display_name='Fictional finance actor',time_zone='UTC';",
                t = q(&teacher),
                p = q(&peer),
                m = q(&manager),
                a = q(&admin),
            ))
            .await?;

            let rpc = |who: &str, name: &str, args: Vec<String>, aal: &str| {
                let db = db.clone();
                let who = who.to_owned();
                let aal = aal.to_owned();
                let stmt = format!("select public.{name}({})", args.join(","));
                async move {
                    let raw = db.actor_with_aal(&who, &aal, &stmt).await?;
                    Ok::<Value, QaError>(serde_json::from_str(&raw)?)
                }
            };
            let call = |who: &str, name: &str, args: Vec<String>, aal: &str| {
                let db = db.clone();
                let who = who.to_owned();
                let aal = aal.to_owned();
                let stmt = format!("select public.{name}({})", args.join(","));
                async move { db.actor_with_aal(&who, &aal, &stmt).await }
            };

            let range = || vec![q("2020-01-01"), q("2020-02-01")];
            let mut checks: usize = 0;

            async fn run_check<F, Fut>(checks: &mut usize, name: &str, run: F) -> Result<(), QaError>
            where
                F: FnOnce() -> Fut,
                Fut: Future<Output = Result<(), QaError>>,
            {
                run().await?;
                *checks += 1;
                println!("PASS {name}");
                Ok(())
            }

            let fixture = |who: &str, day: u8, currency: &str, amount: i64| {
                let db = db.clone();
                let who = who.to_owned();
                let currency = currency.to_owned();
                async move {
                    let job = random_uuid();
                    let claim = random_uuid();
                    let session = random_uuid();
                    let start = format!("2020-01-{day:02}T08:00:00Z");
                    let end = format!("2020-01-{day:02}T16:00:00Z");
                    db.sql(&format!(
                        "insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms) values({j},'Fictional time ledger course','Fictional academy','online','filled',{amount},{amount},{cur},'fixed_total','Immutable accepted compensation regardless of actual hours');\n   insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version) values({c},{j},{w},{idk},{amount},{amount},{cur},'fixed_total','Immutable accepted compensation regardless of actual hours',1);\n   insert into public.assignment_sessions(id,claim_id,lecturer_id,starts_at,ends_at) values({s},{c},{w},{st},{en});",
                        j = q(&job),
                        cur = q(&currency),
                        c = q(&claim),
                        w = q(&who),
                        idk = q(&random_uuid()),
                        s = q(&session),
                        st = q(&start),
                        en = q(&end),
                    ))
                    .await?;
                    Ok::<SessionFixture, QaError>(SessionFixture {
                        claim,
                        session,
                        start,
                        end,
                    })
                }
            };

            let first = fixture(&teacher, 3, "EUR", 300).await?;
            let foreign = fixture(&peer, 3, "AUD", 401).await?;

            let build_payload = |f: &SessionFixture, changes: Value| {
                let mut map = serde_json::Map::new();
                map.insert("session_id".to_owned(), json!(f.session));
                map.insert("starts_at".to_owned(), json!(f.start));
                map.insert("ends_at".to_owned(), json!(f.end));
                map.insert("break_minutes".to_owned(), json!(30));
                map.insert("note".to_owned(), json!("Fictional completed teaching"));
                if let Some(obj) = changes.as_object() {
                    for (k, v) in obj {
                        map.insert(k.clone(), v.clone());
                    }
                }
                Value::Object(map)
            };

            let save = |who: &str, id: &str, f: &SessionFixture, version: i64, changes: Value| {
                let body = build_payload(f, changes);
                rpc(
                    who,
                    "save_timesheet",
                    vec![q(id), q(&body.to_string()), version.to_string()],
                    "aal1",
                )
            };

            let manage = |who: &str,
                          id: &str,
                          action: &str,
                          version: i64,
                          key: &str,
                          reason: &str,
                          aal: &str| {
                rpc(
                    who,
                    "manage_timesheet",
                    vec![
                        q(id),
                        q(action),
                        version.to_string(),
                        q(key),
                        q(reason),
                    ],
                    aal,
                )
            };

            let invoice = |claims: &[&str]| {
                let db = db.clone();
                let teacher = teacher.clone();
                let claims: Vec<String> = claims.iter().map(|s| (*s).to_owned()).collect();
                async move {
                    let document = random_uuid();
                    let version = random_uuid();
                    let key = random_uuid();
                    let obj_path = format!("{teacher}/{document}/{version}");
                    let sha = "1".repeat(64);
                    db.sql(&format!(
                        "insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id) values({doc},{t},{t},'personal','invoice','Fictional time invoice.pdf','application/pdf',100,'clean',{k});\n   insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,sha256,status) values({ver},{doc},{t},{k},1,{obj},'Fictional time invoice.pdf','application/pdf',100,{sha_q},'clean');update public.documents set current_version_id={ver} where id={doc};",
                        doc = q(&document),
                        t = q(&teacher),
                        k = q(&key),
                        ver = q(&version),
                        obj = q(&obj_path),
                        sha_q = q(&sha),
                    ))
                    .await?;
                    let claims_arr = format!(
                        "array[{}]",
                        claims
                            .iter()
                            .map(|c| format!("{}::uuid", q(c)))
                            .collect::<Vec<_>>()
                            .join(",")
                    );
                    call(
                        &teacher,
                        "submit_invoice",
                        vec![
                            q(&format!("Fictional time {}", random_uuid())),
                            claims_arr,
                            q(&version),
                            "current_date".to_owned(),
                            "current_date+7".to_owned(),
                            q(&random_uuid()),
                        ],
                        "aal1",
                    )
                    .await
                }
            };

            let id = random_uuid();
            let mut current = Value::Null;

            run_check(
                &mut checks,
                "Only own completed accepted sessions accept exact time fields; future, foreign, nonfinite and invented authority are denied",
                || async {
                    for changes in [
                        json!({"ends_at": "infinity"}),
                        json!({"starts_at": "2019-12-31T00:00:00Z"}),
                        json!({"break_minutes": 480}),
                        json!({"break_minutes": 1.5}),
                        json!({"lecturer_id": peer}),
                        json!({"state": "approved"}),
                    ] {
                        let err = save(&teacher, &id, &first, 0, changes)
                            .await
                            .expect_err("expected 22023");
                        assert!(err.matches("22023"), "{err}");
                    }
                    let err = save(&peer, &id, &first, 0, json!({}))
                        .await
                        .expect_err("expected 42501");
                    assert!(err.matches("42501"), "{err}");
                    let err = save(&teacher, &random_uuid(), &foreign, 0, json!({}))
                        .await
                        .expect_err("expected 42501");
                    assert!(err.matches("42501"), "{err}");

                    current = save(&teacher, &id, &first, 0, json!({})).await?;
                    assert_eq!(current["minutes"], 450);
                    assert_eq!(current["version"], 1);
                    assert_eq!(current["state"], "draft");
                    assert_eq!(save(&teacher, &id, &first, 0, json!({})).await?, current);
                    let err = db
                        .actor_with_aal(&admin, "aal1", "select * from private.teaching_timesheets")
                        .await
                        .expect_err("expected permission denied");
                    assert!(err.matches("permission denied"), "{err}");
                    Ok(())
                },
            )
            .await?;

            run_check(
                &mut checks,
                "CAS edits have one real concurrent winner and cannot create a second timesheet for a session",
                || async {
                    let (r1, r2) = tokio::join!(
                        save(&teacher, &id, &first, 1, json!({"note": "Fictional edit A"})),
                        save(&teacher, &id, &first, 1, json!({"note": "Fictional edit B"})),
                    );
                    let (winner, err) = match (r1, r2) {
                        (Ok(v), Err(e)) | (Err(e), Ok(v)) => (v, e),
                        (Ok(_), Ok(_)) => panic!("expected exactly 1 fulfilled CAS edit, got 2"),
                        (Err(e1), Err(e2)) => {
                            panic!("expected exactly 1 fulfilled CAS edit, got 0:\n{e1}\n{e2}")
                        }
                    };
                    assert!(err.matches("40001"), "{err}");
                    current = winner;
                    assert_eq!(current["version"], 2);
                    let err = save(&teacher, &random_uuid(), &first, 0, json!({}))
                        .await
                        .expect_err("expected 23505");
                    assert!(err.matches("23505"), "{err}");
                    Ok(())
                },
            )
            .await?;

            run_check(
                &mut checks,
                "Submit/review require current actor/permission and exact version, with idempotent action receipts",
                || async {
                    let key = random_uuid();
                    let ver = current["version"].as_i64().expect("version");
                    current = manage(&teacher, &id, "submit", ver, &key, "", "aal1").await?;
                    assert_eq!(current["state"], "submitted");
                    assert_eq!(
                        manage(&teacher, &id, "submit", 2, &key, "", "aal1").await?,
                        current
                    );
                    let ver = current["version"].as_i64().expect("version");
                    let err = manage(&teacher, &id, "approve", ver, &random_uuid(), "", "aal1")
                        .await
                        .expect_err("expected 42501");
                    assert!(err.matches("42501"), "{err}");
                    let err = manage(&peer, &id, "submit", ver, &random_uuid(), "", "aal1")
                        .await
                        .expect_err("expected 42501");
                    assert!(err.matches("42501"), "{err}");

                    current = manage(
                        &manager,
                        &id,
                        "approve",
                        ver,
                        &random_uuid(),
                        "Fictional reviewed hours",
                        "aal1",
                    )
                    .await?;
                    assert_eq!(current["state"], "approved");
                    let ver = current["version"].as_i64().expect("version");
                    let err = save(
                        &teacher,
                        &id,
                        &first,
                        ver,
                        json!({"note": "Forbidden approved edit"}),
                    )
                    .await
                    .expect_err("expected 22023");
                    assert!(err.matches("22023"), "{err}");
                    let history = rpc(&teacher, "timesheet_history", vec![q(&id)], "aal1").await?;
                    let history_arr = history.as_array().expect("history array");
                    assert_eq!(
                        history_arr.iter().filter(|h| h["action"] == "submit").count(),
                        1
                    );
                    assert_eq!(
                        history_arr.last().expect("last history")["after_state"]["state"],
                        "approved"
                    );
                    Ok(())
                },
            )
            .await?;

            run_check(
                &mut checks,
                "Approved corrections require explicit finance reason and retain the original approval evidence",
                || async {
                    let approved = rpc(&teacher, "timesheet_history", vec![q(&id)], "aal1").await?;
                    let ver = current["version"].as_i64().expect("version");
                    let err = manage(
                        &manager,
                        &id,
                        "request_correction",
                        ver,
                        &random_uuid(),
                        "bad",
                        "aal1",
                    )
                    .await
                    .expect_err("expected 22023");
                    assert!(err.matches("22023"), "{err}");
                    current = manage(
                        &manager,
                        &id,
                        "request_correction",
                        ver,
                        &random_uuid(),
                        "Fictional documented correction required",
                        "aal1",
                    )
                    .await?;
                    assert_eq!(current["state"], "rejected");
                    let ver = current["version"].as_i64().expect("version");
                    current = save(
                        &teacher,
                        &id,
                        &first,
                        ver,
                        json!({
                            "break_minutes": 45,
                            "note": "Corrected actual break",
                        }),
                    )
                    .await?;
                    assert_eq!(current["minutes"], 435);
                    let history = rpc(&teacher, "timesheet_history", vec![q(&id)], "aal1").await?;
                    let history_approvals: Vec<&Value> = history
                        .as_array()
                        .expect("history array")
                        .iter()
                        .filter(|h| h["action"] == "approve")
                        .collect();
                    let approved_approvals: Vec<&Value> = approved
                        .as_array()
                        .expect("approved array")
                        .iter()
                        .filter(|h| h["action"] == "approve")
                        .collect();
                    assert_eq!(history_approvals, approved_approvals);
                    let err = rpc(&peer, "timesheet_history", vec![q(&id)], "aal1")
                        .await
                        .expect_err("expected 42501");
                    assert!(err.matches("42501"), "{err}");
                    Ok(())
                },
            )
            .await?;

            run_check(
                &mut checks,
                "Own and finance scopes stay separate; a saved time change never reprices accepted compensation",
                || async {
                    let mut own_args = range();
                    own_args.push("false".to_owned());
                    let own = rpc(&teacher, "timesheets", own_args.clone(), "aal1").await?;
                    assert_eq!(own["items"].as_array().expect("items").len(), 1);
                    assert_eq!(own["items"][0]["lecturer_id"], teacher);
                    assert_eq!(
                        rpc(&peer, "timesheets", own_args, "aal1").await?["items"]
                            .as_array()
                            .expect("items")
                            .len(),
                        0
                    );

                    let mut all_args = range();
                    all_args.push("true".to_owned());
                    let admin_all = rpc(&admin, "timesheets", all_args.clone(), "aal1").await?;
                    assert_eq!(admin_all["items"].as_array().expect("items").len(), 1);
                    let all = rpc(&manager, "timesheets", all_args, "aal1").await?;
                    assert_eq!(all["items"].as_array().expect("items").len(), 1);
                    assert_eq!(
                        db.sql(&format!(
                            "select total_amount from public.job_claims where id={}",
                            q(&first.claim)
                        ))
                        .await?,
                        "300.00"
                    );
                    assert!(!all.to_string().contains("platform_percent"));
                    Ok(())
                },
            )
            .await?;

            run_check(
                &mut checks,
                "Printable assignment and earnings facts are stable-hashed, owned and original-currency separated",
                || async {
                    let confirmation =
                        rpc(&teacher, "assignment_confirmation", vec![q(&first.claim)], "aal1")
                            .await?;
                    let hash = confirmation["hash"].as_str().expect("hash string");
                    assert!(
                        hash.len() == 64
                            && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
                        "expected 64-char hex hash, got {hash}"
                    );
                    assert_eq!(
                        rpc(&teacher, "assignment_confirmation", vec![q(&first.claim)], "aal1")
                            .await?,
                        confirmation
                    );
                    assert_eq!(confirmation["data"]["total_amount"].as_f64(), Some(300.0));
                    assert_eq!(
                        confirmation["data"]["sessions"]
                            .as_array()
                            .expect("sessions")
                            .len(),
                        1
                    );
                    let err = rpc(&peer, "assignment_confirmation", vec![q(&first.claim)], "aal1")
                        .await
                        .expect_err("expected 42501");
                    assert!(err.matches("42501"), "{err}");
                    assert_eq!(
                        rpc(&admin, "assignment_confirmation", vec![q(&first.claim)], "aal1")
                            .await?["hash"],
                        confirmation["hash"]
                    );
                    assert_eq!(
                        rpc(&admin, "assignment_confirmation", vec![q(&first.claim)], "aal1")
                            .await?["hash"],
                        confirmation["hash"]
                    );

                    let mut own_args = range();
                    own_args.push("false".to_owned());
                    let own = rpc(&teacher, "finance_statement", own_args.clone(), "aal1").await?;
                    assert_eq!(own["data"]["claims"].as_array().expect("claims").len(), 1);
                    assert_eq!(own["data"]["totals"][0]["currency"], "EUR");
                    assert!(!own.to_string().contains("gross"));
                    assert_eq!(
                        rpc(&teacher, "finance_statement", own_args, "aal1").await?,
                        own
                    );

                    let mut all_args = range();
                    all_args.push("true".to_owned());
                    let all = rpc(&manager, "finance_statement", all_args, "aal1").await?;
                    let currencies: BTreeSet<&str> = all["data"]["totals"]
                        .as_array()
                        .expect("totals")
                        .iter()
                        .map(|t| t["currency"].as_str().expect("currency"))
                        .collect();
                    assert_eq!(currencies, BTreeSet::from(["EUR", "AUD"]));
                    assert!(!all.to_string().contains("platform_percent"));
                    Ok(())
                },
            )
            .await?;

            run_check(
                &mut checks,
                "Invoiced work is frozen even after cancellation of the invoice, while approved summaries remain evidence only",
                || async {
                    let ver = current["version"].as_i64().expect("version");
                    current =
                        manage(&teacher, &id, "submit", ver, &random_uuid(), "", "aal1").await?;
                    let ver = current["version"].as_i64().expect("version");
                    current = manage(
                        &manager,
                        &id,
                        "approve",
                        ver,
                        &random_uuid(),
                        "Fictional corrected approval",
                        "aal1",
                    )
                    .await?;
                    let mut own_args = range();
                    own_args.push("false".to_owned());
                    let statement =
                        rpc(&teacher, "finance_statement", own_args.clone(), "aal1").await?;
                    assert_eq!(statement["data"]["approved_minutes"][0]["minutes"], 435);

                    let inv = invoice(&[&first.claim]).await?;
                    let ver = current["version"].as_i64().expect("version");
                    let err = manage(
                        &manager,
                        &id,
                        "request_correction",
                        ver,
                        &random_uuid(),
                        "Fictional too late correction",
                        "aal1",
                    )
                    .await
                    .expect_err("expected 22023");
                    assert!(err.matches("22023"), "{err}");

                    db.sql(&format!(
                        "update public.invoice_items set active=false where invoice_id={inv_q};update public.invoices set status='cancelled' where id={inv_q}",
                        inv_q = q(&inv),
                    ))
                    .await?;

                    let err = manage(
                        &manager,
                        &id,
                        "request_correction",
                        ver,
                        &random_uuid(),
                        "Still must not rewrite invoice history",
                        "aal1",
                    )
                    .await
                    .expect_err("expected 22023");
                    assert!(err.matches("22023"), "{err}");
                    assert_eq!(
                        rpc(&teacher, "timesheets", own_args, "aal1").await?["items"][0]["state"],
                        "approved"
                    );
                    Ok(())
                },
            )
            .await?;

            run_check(
                &mut checks,
                "Invoice payments allocate exact original-currency cents without rounding drift or hidden conversion",
                || async {
                    let (p0, p1, p2) = tokio::join!(
                        fixture(&teacher, 8, "EUR", 1),
                        fixture(&teacher, 9, "EUR", 1),
                        fixture(&teacher, 10, "EUR", 1),
                    );
                    let parts = [p0?, p1?, p2?];
                    let inv = invoice(&[&parts[0].claim, &parts[1].claim, &parts[2].claim]).await?;
                    call(
                        &manager,
                        "review_invoice",
                        vec![
                            q(&inv),
                            q("approved"),
                            q("Fictional original-currency approval"),
                        ],
                        "aal1",
                    )
                    .await?;
                    call(
                        &manager,
                        "record_invoice_payment",
                        vec![
                            q(&inv),
                            "0.01".to_owned(),
                            "now()".to_owned(),
                            q("Fictional one-cent partial payment"),
                            q(&random_uuid()),
                        ],
                        "aal1",
                    )
                    .await?;
                    let s0 = format!(
                        "select private.claim_paid_amount({})",
                        q(&parts[0].claim)
                    );
                    let s1 = format!(
                        "select private.claim_paid_amount({})",
                        q(&parts[1].claim)
                    );
                    let s2 = format!(
                        "select private.claim_paid_amount({})",
                        q(&parts[2].claim)
                    );
                    let (a0, a1, a2) = tokio::join!(db.sql(&s0), db.sql(&s1), db.sql(&s2));
                    let allocations = [a0?, a1?, a2?];
                    let parsed: Vec<f64> = allocations
                        .iter()
                        .map(|v| v.parse::<f64>().map_err(|e| QaError::new(e.to_string())))
                        .collect::<Result<Vec<_>, _>>()?;
                    let sum_cents: i64 = parsed.iter().map(|v| (v * 100.0).round() as i64).sum();
                    assert_eq!(sum_cents, 1);
                    assert!(parsed.iter().all(|v| *v == 0.0 || (*v - 0.01).abs() < 1e-12));

                    let mut own_args = range();
                    own_args.push("false".to_owned());
                    let statement = rpc(&teacher, "finance_statement", own_args, "aal1").await?;
                    let eur_total = statement["data"]["totals"]
                        .as_array()
                        .expect("totals")
                        .iter()
                        .find(|t| t["currency"] == "EUR")
                        .expect("EUR total");
                    assert_eq!(eur_total["paid"].as_f64(), Some(0.01));
                    Ok(())
                },
            )
            .await?;

            run_check(
                &mut checks,
                "Forecast requires finance permission, separates known costs/gross and labels lecturer payment records",
                || async {
                    let mut forecast_args = range();
                    forecast_args.push("0.5".to_owned());
                    let err = rpc(&teacher, "finance_forecast", forecast_args.clone(), "aal1")
                        .await
                        .expect_err("expected 42501");
                    assert!(err.matches("42501"), "{err}");

                    let normalize_forecast = |v: &Value| {
                        let mut c = v.clone();
                        if let Some(months) = c.get_mut("months").and_then(Value::as_array_mut) {
                            for m in months {
                                if let Some(obj) = m.as_object_mut() {
                                    obj.entry("pipeline_cost_unknown_positions")
                                        .or_insert_with(|| json!(0));
                                }
                            }
                        }
                        c
                    };
                    let admin_forecast =
                        rpc(&admin, "finance_forecast", forecast_args.clone(), "aal1").await?;
                    assert_lms_response("finance_forecast", &normalize_forecast(&admin_forecast))?;
                    assert_eq!(admin_forecast["gross_authorized"], true);

                    let limited =
                        rpc(&manager, "finance_forecast", forecast_args.clone(), "aal1").await?;
                    assert_lms_response("finance_forecast", &normalize_forecast(&limited))?;
                    assert_eq!(limited["gross_authorized"], false);
                    let limited_months = limited["months"].as_array().expect("months array");
                    assert!(!limited_months.is_empty());
                    assert!(limited_months.iter().all(|m| {
                        m["accepted_gross_known"].is_null()
                            && m["accepted_margin_known"].is_null()
                            && m["pipeline_gross_known"].is_null()
                            && m["unknown_gross_claims"].is_null()
                    }));
                    assert_eq!(limited["payment_basis"], "lecturer_invoice_payment_records");

                    let full = rpc(&admin, "finance_forecast", forecast_args, "aal1").await?;
                    assert_eq!(full["gross_authorized"], true);
                    let full_months = full["months"].as_array().expect("months array");
                    assert!(full_months.iter().any(|m| m["currency"] == "AUD"));
                    assert!(
                        full_months
                            .iter()
                            .any(|m| m["unknown_gross_claims"].as_i64().is_some_and(|n| n > 0))
                    );

                    for probability in ["-1".to_owned(), "2".to_owned(), q("NaN")] {
                        let mut bad_args = range();
                        bad_args.push(probability);
                        let err = rpc(&admin, "finance_forecast", bad_args, "aal1")
                            .await
                            .expect_err("expected 22023");
                        assert!(err.matches("22023"), "{err}");
                    }

                    let empty = rpc(
                        &admin,
                        "finance_forecast",
                        vec![q("2000-01-01"), q("2000-01-02")],
                        "aal1",
                    )
                    .await?;
                    assert_lms_response("finance_forecast", &empty)?;
                    assert_eq!(empty["pipeline_probability"].as_f64(), Some(0.0));
                    assert_eq!(empty["months"], json!([]));
                    Ok(())
                },
            )
            .await?;

            run_check(
                &mut checks,
                "Control Center uses current management scope and never bypasses private task/message ownership",
                || async {
                    let private_task = random_uuid();
                    let shared = random_uuid();
                    db.sql(&format!(
                        "insert into private.work_tasks(id,creator_id,assignee_id,scope,title,state,due_at,client_id,request_payload) values\n   ({pt},{p},{p},'private','PRIVATE peer calendar-derived task','open','2020-01-15T10:00:00Z',{c1},'{{}}'),\n   ({sh},{m},{m},'operations','Fictional shared overdue task','open','2020-01-15T10:00:00Z',{c2},'{{}}');",
                        pt = q(&private_task),
                        p = q(&peer),
                        c1 = q(&random_uuid()),
                        sh = q(&shared),
                        m = q(&manager),
                        c2 = q(&random_uuid()),
                    ))
                    .await?;
                    let err = rpc(&teacher, "control_center", range(), "aal1")
                        .await
                        .expect_err("expected 42501");
                    assert!(err.matches("42501"), "{err}");

                    let admin_center = rpc(&admin, "control_center", range(), "aal1").await?;
                    assert_lms_response("control_center", &admin_center)?;
                    assert!(admin_center["overdue_tasks"].is_array());
                    assert!(!admin_center.to_string().contains(&private_task));

                    let center = rpc(&manager, "control_center", range(), "aal1").await?;
                    assert_lms_response("control_center", &center)?;
                    assert!(
                        center["overdue_tasks"]
                            .as_array()
                            .expect("overdue_tasks")
                            .iter()
                            .any(|t| t["id"] == shared)
                    );
                    let center_str = center.to_string();
                    assert!(!center_str.contains(&private_task));
                    assert!(!center_str.contains("PRIVATE"));
                    assert!(center["preparation"].is_array());
                    assert!(center["quality"].is_array());
                    Ok(())
                },
            )
            .await?;

            run_check(
                &mut checks,
                "An independent database exclusion prevents overlapping hours even outside the RPC form",
                || async {
                    let other = fixture(&teacher, 5, "EUR", 300).await?;
                    let err = db
                        .sql(&format!(
                            "insert into private.teaching_timesheets(id,session_id,lecturer_id,starts_at,ends_at) values({},{},{},{},{})",
                            q(&random_uuid()),
                            q(&other.session),
                            q(&teacher),
                            q(&first.start),
                            q(&first.end),
                        ))
                        .await
                        .expect_err("expected 23P01");
                    assert!(err.matches("23P01"), "{err}");
                    Ok(())
                },
            )
            .await?;

            run_check(
                &mut checks,
                "Original-currency future scenario probability changes known open costs without inventing gross prices",
                || async {
                    let job = random_uuid();
                    db.sql(&format!(
                        "insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms) values({},'Fictional open scenario','Fictional client','online','published',201,201,'EUR','fixed_total','Fictional offer');insert into public.job_sessions(job_id,starts_at,ends_at) values({},now()+interval '7 days',now()+interval '7 days 6 hours')",
                        q(&job),
                        q(&job),
                    ))
                    .await?;
                    let d0 = q(&db.sql("select current_date::text").await?);
                    let d1 = q(&db.sql("select (current_date+30)::text").await?);
                    let zero = rpc(
                        &manager,
                        "finance_forecast",
                        vec![d0.clone(), d1.clone(), "0".to_owned()],
                        "aal1",
                    )
                    .await?;
                    let scenario = rpc(
                        &manager,
                        "finance_forecast",
                        vec![d0, d1, "0.25".to_owned()],
                        "aal1",
                    )
                    .await?;
                    let zero_sum: f64 = zero["months"]
                        .as_array()
                        .expect("months")
                        .iter()
                        .map(|m| {
                            m["pipeline_lecturer_cost_known"]
                                .as_f64()
                                .expect("pipeline_lecturer_cost_known")
                        })
                        .sum();
                    assert_eq!(zero_sum, 0.0);
                    let scenario_months = scenario["months"].as_array().expect("months");
                    let scenario_sum: f64 = scenario_months
                        .iter()
                        .map(|m| {
                            m["pipeline_lecturer_cost_known"]
                                .as_f64()
                                .expect("pipeline_lecturer_cost_known")
                        })
                        .sum();
                    assert_eq!(scenario_sum, 50.25);
                    assert!(
                        scenario_months
                            .iter()
                            .all(|m| m["pipeline_gross_known"].is_null())
                    );
                    Ok(())
                },
            )
            .await?;

            run_check(
                &mut checks,
                "Quality aggregates hide averages below three replies and never expose feedback text or identity",
                || async {
                    let template = random_uuid();
                    let run = random_uuid();
                    db.sql(&format!(
                        "insert into public.course_templates(id,title) values({tpl},'Fictional quality course');insert into public.course_runs(id,template_id) values({run_q},{tpl});insert into public.course_sessions(course_run_id,starts_at,ends_at) values({run_q},'2020-01-20T08:00:00Z','2020-01-20T16:00:00Z');\n          insert into private.course_feedback(run_id,user_id,kind,rating,comment) values({run_q},{t},'participant',4,'PRIVATE fictional feedback A'),({run_q},{p},'participant',4,'PRIVATE fictional feedback B');",
                        tpl = q(&template),
                        run_q = q(&run),
                        t = q(&teacher),
                        p = q(&peer),
                    ))
                    .await?;
                    let hidden_center = rpc(&manager, "control_center", range(), "aal1").await?;
                    let hidden = hidden_center["quality"]
                        .as_array()
                        .expect("quality")
                        .iter()
                        .find(|row| row["run_id"] == run)
                        .expect("hidden quality row");
                    assert_eq!(hidden["responses"], 2);
                    assert_eq!(hidden["average_rating"], Value::Null);

                    db.sql(&format!(
                        "insert into private.course_feedback(run_id,user_id,kind,rating,comment) values({}, {}, 'participant', 4, 'PRIVATE fictional feedback C')",
                        q(&run),
                        q(&admin),
                    ))
                    .await?;
                    let visible_center = rpc(&manager, "control_center", range(), "aal1").await?;
                    let visible = visible_center["quality"]
                        .as_array()
                        .expect("quality")
                        .iter()
                        .find(|row| row["run_id"] == run)
                        .expect("visible quality row");
                    assert_eq!(visible["average_rating"].as_f64(), Some(4.0));
                    let visible_str = visible.to_string();
                    assert!(!visible_str.contains("PRIVATE"));
                    assert!(!visible_str.contains(&teacher));
                    Ok(())
                },
            )
            .await?;

            run_check(
                &mut checks,
                "All financial periods are finite, exclusive and bounded; anonymous/inactive actors stay denied",
                || async {
                    for (d0, d1) in [
                        (q("2020-01-01"), q("2020-01-01")),
                        (q("-infinity"), q("2020-02-01")),
                        (q("2020-01-01"), q("2021-01-01")),
                    ] {
                        let err = rpc(
                            &teacher,
                            "finance_statement",
                            vec![d0, d1, "false".to_owned()],
                            "aal1",
                        )
                        .await
                        .expect_err("expected 22023");
                        assert!(err.matches("22023"), "{err}");
                    }
                    assert_eq!(
                        rpc(
                            &teacher,
                            "timesheets",
                            vec![q("2020-01-04"), q("2020-01-05"), "false".to_owned()],
                            "aal1",
                        )
                        .await?["items"]
                            .as_array()
                            .expect("items")
                            .len(),
                        0
                    );
                    assert_eq!(
                        db.sql("select has_function_privilege('anon','public.finance_statement(date,date,boolean)','execute')")
                            .await?,
                        "f"
                    );
                    db.sql(&format!(
                        "update public.profiles set active=false where id={}",
                        q(&teacher)
                    ))
                    .await?;
                    let mut own_args = range();
                    own_args.push("false".to_owned());
                    let err = rpc(&teacher, "finance_statement", own_args.clone(), "aal1")
                        .await
                        .expect_err("expected 42501");
                    assert!(err.matches("42501"), "{err}");
                    let err = rpc(&teacher, "timesheets", own_args, "aal1")
                        .await
                        .expect_err("expected 42501");
                    assert!(err.matches("42501"), "{err}");
                    Ok(())
                },
            )
            .await?;

            println!("{checks} timesheet/finance/control-center PostgreSQL groups passed.");
            Ok(())
        },
    )
    .await
    .expect("db_timesheets_finance failed");
}
