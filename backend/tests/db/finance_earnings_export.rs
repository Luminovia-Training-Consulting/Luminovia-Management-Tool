//! Ported from `scripts/finance-earnings-export-db-tests.mjs`,
//! `scripts/testing/earnings-http-fixture.mjs`, and
//! `scripts/testing/commission-http-fixture.mjs`.
//! Prove complete earnings exports under real PostgreSQL roles with fictional data only.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    routing::get,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::process::Command;

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{
    TestDatabase, TestDatabaseOptions, q, with_default_test_database, with_test_database,
};
use crate::qa::takeover::takeover_lecturer_fixtures;
use crate::qa::util::{random_uuid, repo_root};

fn json_to_string(val: &Value) -> String {
    match val {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        other => other.to_string(),
    }
}

fn json_to_f64(val: &Value) -> f64 {
    if let Some(n) = val.as_f64() {
        return n;
    }
    if let Some(s) = val.as_str() {
        return s.parse::<f64>().expect("numeric string");
    }
    panic!("expected numeric value, got {val}");
}

fn assert_approx(val: &Value, expected: f64, label: &str) {
    let actual = json_to_f64(val);
    assert!(
        (actual - expected).abs() < 1e-9,
        "{label}: expected {expected}, got {actual} ({val})"
    );
}

#[derive(Clone)]
struct StubAuthState {
    sessions: Arc<Mutex<BTreeMap<String, String>>>,
}

async fn stub_auth_user(
    State(state): State<StubAuthState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let apikey = headers.get("apikey").and_then(|v| v.to_str().ok());
    let auth = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok());
    let id = auth.and_then(|token| {
        state
            .sessions
            .lock()
            .expect("stub sessions lock")
            .get(token)
            .cloned()
    });
    if apikey != Some("sb_publishable_loopback") {
        return (StatusCode::UNAUTHORIZED, "private denial").into_response();
    }
    let Some(user_id) = id else {
        return (StatusCode::UNAUTHORIZED, "private denial").into_response();
    };
    (
        StatusCode::OK,
        Json(json!({
            "id": user_id,
            "role": "authenticated",
            "aud": "authenticated",
            "is_anonymous": false,
        })),
    )
        .into_response()
}

struct ProbeContext<'a> {
    db: &'a TestDatabase,
    owner: &'a str,
    other: &'a str,
    staff: &'a str,
    company: &'a str,
    old: &'a [Value],
    owned: &'a [Value],
    binary: &'a str,
}

struct HttpHarness {
    http: reqwest::Client,
    base_url: String,
    origin: String,
    session_ids: BTreeMap<String, String>,
    auth_state: StubAuthState,
}

impl HttpHarness {
    fn make_token(&self, id: &str, sub: &str, aal: &str) -> String {
        let exp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock")
            .as_secs()
            + 120;
        let claims = json!({
            "sub": sub,
            "role": "authenticated",
            "aud": "authenticated",
            "session_id": self.session_ids[id],
            "aal": aal,
            "exp": exp,
            "iss": format!("{}/auth/v1", self.origin),
        });
        let encoded = URL_SAFE_NO_PAD.encode(claims.to_string().as_bytes());
        let bearer = format!("Bearer fixture.{encoded}.{}", random_uuid());
        self.auth_state
            .sessions
            .lock()
            .expect("stub sessions lock")
            .insert(bearer.clone(), id.to_owned());
        bearer
    }

    async fn check(
        &self,
        authorization: &str,
        all: Option<bool>,
        expected_status: u16,
        expected_report: Option<&Value>,
        route: &str,
        extra: Value,
    ) -> Result<(), QaError> {
        let mut payload = extra.as_object().cloned().unwrap_or_default();
        if let Some(all_val) = all {
            payload.insert("p_all".to_owned(), Value::Bool(all_val));
        }
        let resp = self
            .http
            .post(format!("{}/rest/v1/rpc/{route}", self.base_url))
            .header("authorization", authorization)
            .header("content-type", "application/json")
            .json(&Value::Object(payload))
            .send()
            .await?;
        let actual_status = resp.status().as_u16();
        assert_eq!(
            actual_status, expected_status,
            "{route} status {actual_status}"
        );
        assert_eq!(
            resp.headers()
                .get("cache-control")
                .and_then(|v| v.to_str().ok()),
            Some("no-store")
        );
        let body: Value = resp.json().await?;
        if expected_status == 200 {
            assert_eq!(body, expected_report.cloned().unwrap_or(Value::Null));
        } else {
            let mut keys: Vec<String> = body
                .as_object()
                .expect("error body object")
                .keys()
                .cloned()
                .collect();
            keys.sort();
            assert_eq!(keys, vec!["code".to_owned(), "request_id".to_owned()]);
        }
        Ok(())
    }
}

async fn read_export(db: &TestDatabase, who: &str, all: bool) -> Result<Value, QaError> {
    db.actor_json(
        who,
        &format!("select public.finance_earnings_export({all})"),
    )
    .await
}

async fn read_snapshot(
    db: &TestDatabase,
    who: &str,
    all: bool,
    claim: Option<&str>,
) -> Result<Value, QaError> {
    let claim_sql = claim.map_or_else(|| "null".to_owned(), q);
    db.actor_json(
        who,
        &format!("select public.finance_earnings_snapshot({all}, {claim_sql})"),
    )
    .await
}

async fn read_commission_snapshot(
    db: &TestDatabase,
    who: &str,
    organisation: Option<&str>,
) -> Result<Value, QaError> {
    let org_sql = organisation.map_or_else(|| "null".to_owned(), q);
    db.actor_json(
        who,
        &format!("select public.commission_report_snapshot({org_sql})"),
    )
    .await
}

async fn amended_course(db: &TestDatabase, owner: &str, staff: &str) -> Result<String, QaError> {
    let claim_id = random_uuid();
    let claim = q(&claim_id);
    let job = q(&random_uuid());
    let archived = q(&random_uuid());
    let change = q(&random_uuid());
    let amendment = q(&random_uuid());
    db.sql(&format!(
        "\n insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms)\n values({job},'Fictional changed course','Fictional client','online','filled',100,100,'EUR','fixed_total','Test terms');\n insert into public.job_sessions(job_id,starts_at,ends_at) values({job},'2024-01-03T08:00Z','2024-01-03T12:00Z');\n insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,status,amount,total_amount,currency,rate_unit,terms,terms_version)\n values({claim},{job},{},gen_random_uuid(),'confirmed',100,100,'EUR','fixed_total','Test terms',1);\n insert into public.assignment_sessions(id,claim_id,lecturer_id,starts_at,ends_at,released_at)\n values({archived},{claim},{},'2024-01-02T08:00Z','2024-01-02T12:00Z',now()),\n (gen_random_uuid(),{claim},{},'2024-01-03T08:00Z','2024-01-03T12:00Z',null);\n insert into private.assignment_change_requests(id,claim_id,requester_id,lecturer_id,reason,status,original,proposed,source_hash)\n values({change},{claim},{},{},'Fictional replacement','applied','{{}}','{{}}','fixture');\n insert into private.assignment_amendments(id,claim_id,change_id,version,original,accepted,manager_id,lecturer_id)\n values({amendment},{claim},{change},1,'{{}}','{{\"amount\":5500.75,\"total_amount\":5500.75,\"rate_unit\":\"fixed_total\"}}',{},{});\n insert into private.assignment_session_supersessions(session_id,amendment_id) values({archived},{amendment});",
        q(owner),
        q(owner),
        q(owner),
        q(staff),
        q(owner),
        q(staff),
        q(owner),
    ))
    .await?;
    Ok(claim_id)
}

async fn compare_forecast(
    ctx: &ProbeContext<'_>,
    harness: &HttpHarness,
    org: &str,
    admin_tok: &str,
) -> Result<(), QaError> {
    let forecast_sql =
        std::fs::read_to_string(repo_root().join("deploy/hostinger/finance/forecast-reader.sql"))?;
    ctx.db.sql(&forecast_sql).await?;
    for view in ["forecast_claim_inputs", "forecast_payment_inputs"] {
        assert_eq!(
            ctx.db
                .actor(ctx.staff, &format!("select count(*) from private.{view}"))
                .await?,
            "0"
        );
    }

    let doc = random_uuid();
    let version = random_uuid();
    let key = random_uuid();
    let invoice = random_uuid();
    let sha = "1".repeat(64);
    ctx.db
        .sql(&format!(
            "\n update public.profiles set time_zone='Europe/Berlin' where id='{staff}';\n insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id) values('{doc}','{owner}','{owner}','personal','invoice','Sample.pdf','application/pdf',100,'clean','{key}');\n insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,sha256,status) values('{version}','{doc}','{owner}','{key}',1,'{owner}/{doc}/{version}','Sample.pdf','application/pdf',100,'{sha}','clean');\n insert into public.invoices(id,user_id,number,issued_on,due_on,currency,total_amount,document_version_id,client_id) values('{invoice}','{owner}','FORE-1','2042-06-01','2042-07-14','EUR',100,'{version}',gen_random_uuid());\n insert into public.payment_records(invoice_id,amount,currency,paid_at,recorded_by,client_id) values('{invoice}',14.16,'EUR','2042-06-30T22:00:00Z','{staff}',gen_random_uuid());\n ",
            staff = ctx.staff,
            owner = ctx.owner,
        ))
        .await?;

    let instructor = ctx.owner;
    let other = random_uuid();
    let template = random_uuid();
    let run = random_uuid();
    ctx.db
        .sql(&format!(
            "\n    insert into auth.users(id,email) values('{other}','{other}@example.invalid');\n    insert into public.user_roles(user_id,role) values('{other}','lecturer');\n    insert into public.course_templates(id,title) values('{template}','Internal sample');\n    insert into public.course_runs(id,template_id,organisation_id) values('{run}','{template}','{org}');\n    insert into private.client_course_requests(organisation_id,requested_by,client_id,payload)\n    values('{org}','{company}',gen_random_uuid(),'{{\"currency\":\"EUR\",\"gross_total_amount\":100.04,\"sessions\":[{{\"starts_at\":\"2042-07-01T10:00:00Z\"}},{{\"starts_at\":\"2042-06-01T10:00:00Z\"}}]}}');\n  ",
            company = ctx.company,
        ))
        .await?;

    let internal_job = random_uuid();
    let first_claim = "00000000-0000-4000-8000-000000000002";
    let second_claim = "00000000-0000-4000-8000-000000000001";
    ctx.db
        .sql(&format!(
            "begin;\n    alter table public.jobs disable trigger keep_single_lecturer_capacity;\n    set constraints all immediate;\n    insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,\n      amount,total_amount,currency,rate_unit,terms,company_internal,capacity,capacity_basis)\n      values({},{},'Fictional internal course','Fictional school','online','filled',\n        0,0,'EUR','fixed_total','Fictional retained placement',true,2,'per_position');\n    alter table public.jobs enable trigger keep_single_lecturer_capacity;\n    insert into private.company_lecturers(organisation_id,lecturer_id) values ({},{}),({},{});\n    alter table public.job_claims disable trigger claim_capacity_guard;\n    insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version)\n      values ({},{},{},{},0,0,'EUR','fixed_total','Fictional retained placement',1),\n        ({},{},{},{},0,0,'EUR','fixed_total','Fictional retained placement',1);\n    alter table public.job_claims enable trigger claim_capacity_guard;\n    insert into public.assignment_sessions(claim_id,lecturer_id,starts_at,ends_at)\n      values ({},{},'2042-06-11T08:00:00Z','2042-06-11T10:00:00Z'),\n        ({},{},'2042-07-12T08:00:00Z','2042-07-12T10:00:00Z');\n    insert into private.internal_course_revenue(job_id,amount) values ({},5250);\n    commit;",
            q(&internal_job),
            q(&run),
            q(org),
            q(instructor),
            q(org),
            q(&other),
            q(first_claim),
            q(&internal_job),
            q(instructor),
            q(&random_uuid()),
            q(second_claim),
            q(&internal_job),
            q(&other),
            q(&random_uuid()),
            q(first_claim),
            q(instructor),
            q(second_claim),
            q(&other),
            q(&internal_job),
        ))
        .await?;

    let staff_sql =
        std::fs::read_to_string(repo_root().join("deploy/hostinger/finance/staff-reader.sql"))?;
    ctx.db.sql(&staff_sql).await?;

    let mut staff_samples: Vec<(String, Value, Value)> = Vec::new();
    for id in [ctx.owner, other.as_str()] {
        for kind in ["report", "assignments"] {
            let route = format!("staff_lecturer_finance_{kind}");
            let args = json!({
                "p_lecturer_id": id,
                "p_from": "2042-06-01",
                "p_until": "2042-07-31",
            });
            let expected = ctx
                .db
                .actor_json(
                    ctx.staff,
                    &format!("select public.{route}({},'2042-06-01','2042-07-31')", q(id)),
                )
                .await?;
            staff_samples.push((route, args, expected));
        }
    }
    ctx.db
        .sql(
            "drop function public.staff_lecturer_finance_report(uuid,date,date);drop function public.staff_lecturer_finance_assignments(uuid,date,date,timestamptz,uuid);drop function public.staff_lecturer_finance_accounts(text)",
        )
        .await?;
    for (route, args, expected) in &staff_samples {
        harness
            .check(admin_tok, None, 200, Some(expected), route, args.clone())
            .await?;
    }

    let route = "finance_forecast";
    let mut samples: Vec<(Value, Value)> = Vec::new();
    for projection in ["confirmed", "browser_confirmed", "browser_payments", "full"] {
        let probability = if projection == "full" { 0.375 } else { 0.0 };
        let args = json!({
            "p_from": "2042-05-15",
            "p_until": "2042-08-01",
            "p_projection": projection,
            "p_pipeline_probability": probability,
        });
        let expected = ctx
            .db
            .actor_json(
                ctx.staff,
                &format!(
                    "select public.finance_forecast('2042-05-15','2042-08-01',{}::text,{probability})",
                    q(projection),
                ),
            )
            .await?;
        assert_approx(
            &expected["months"][1]["accepted_lecturer_cost"],
            960.3,
            "accepted_lecturer_cost",
        );
        let expected_payment = if projection == "browser_payments" || projection == "full" {
            14.16
        } else {
            0.0
        };
        assert_approx(
            &expected["months"][2]["lecturer_invoice_payments"],
            expected_payment,
            "lecturer_invoice_payments",
        );
        assert_eq!(expected["confirmed_course_count"], 2);
        assert_eq!(expected["confirmed_assignment_count"], 3);
        assert_approx(
            &expected["months"][1]["accepted_gross_known"],
            6484.56,
            "accepted_gross_known",
        );
        if projection == "full" {
            assert_approx(
                &expected["months"][1]["pipeline_margin_known"],
                102.85,
                "pipeline_margin_known",
            );
            assert_approx(
                &expected["months"][1]["pipeline_gross_known"],
                500.48,
                "pipeline_gross_known",
            );
        }
        samples.push((args, expected));
    }

    let july = json!({
        "p_from": "2042-07-01",
        "p_until": "2042-08-01",
        "p_projection": "confirmed",
    });
    let later = ctx
        .db
        .actor_json(
            ctx.staff,
            "select public.finance_forecast('2042-07-01','2042-08-01','confirmed'::text,0)",
        )
        .await?;
    assert_approx(
        &later["months"][0]["accepted_gross_known"],
        0.0,
        "july gross",
    );
    assert_eq!(later["confirmed_assignment_count"], 1);
    samples.push((july, later));

    ctx.db
        .sql(
            "drop function public.finance_forecast(date,date,text,numeric);drop function public.finance_forecast(date,date,numeric)",
        )
        .await?;
    for (args, expected) in &samples {
        harness
            .check(admin_tok, None, 200, Some(expected), route, args.clone())
            .await?;
    }
    let owner_tok = harness.make_token(ctx.owner, ctx.owner, "aal1");
    harness
        .check(&owner_tok, None, 403, None, route, samples[0].0.clone())
        .await?;
    println!(
        "PASS direct monthly costs, gross, margins and Berlin payment boundaries without forecast RPC"
    );
    Ok(())
}

async fn compare_commission(
    ctx: &ProbeContext<'_>,
    harness: &HttpHarness,
    admin_tok: &str,
) -> Result<(), QaError> {
    let comm_sql = std::fs::read_to_string(
        repo_root().join("deploy/hostinger/finance/commission-reader.sql"),
    )?;
    ctx.db.sql(&comm_sql).await?;
    for view in ["commission_claim_inputs", "commission_slot_inputs"] {
        assert_eq!(
            ctx.db
                .sql(&format!(
                    "select has_table_privilege('anon','private.{view}','select')"
                ))
                .await?,
            "f"
        );
    }

    let report = "commission_report_snapshot";
    let detail = "job_commission_report";
    let org = random_uuid();
    ctx.db
        .sql(&format!(
            "insert into public.organisations(id,name) values({},'Fictional commission customer')",
            q(&org)
        ))
        .await?;

    let course = json!({
        "title": "Fictional daily split",
        "description": "Fictional schedule",
        "time_zone": "Europe/Berlin",
        "delivery_type": "online",
        "gross_amount": 1234.56,
        "gross_total_amount": 1234.56,
        "currency": "EUR",
        "rate_unit": "fixed_total",
        "status": "published",
        "terms": "Fictional contract",
        "requires_contract": false,
        "topic_ids": [],
        "platform_share_per_teaching_day": 137.13,
        "sessions": [
            {
                "starts_at": "2042-06-07T08:00:00+02:00",
                "ends_at": "2042-06-07T10:00:00+02:00",
            },
            {
                "starts_at": "2042-06-07T23:30:00+02:00",
                "ends_at": "2042-06-08T00:00:00+02:00",
            },
            {
                "starts_at": "2042-06-09T08:00:00+02:00",
                "ends_at": "2042-06-09T10:00:00+02:00",
            },
        ],
    });

    let job = ctx
        .db
        .actor(
            ctx.staff,
            &format!(
                "select public.create_capacity_job({}::jsonb,1,{},{},null)",
                q(&course.to_string()),
                q(&random_uuid()),
                q(&org),
            ),
        )
        .await?;
    let args = json!({ "p_job_id": job });

    let check_commission_state = |accepted: bool| {
        let db = ctx.db;
        let org = org.clone();
        let owner = ctx.owner;
        let staff = ctx.staff;
        let args = args.clone();
        async move {
            let expected = read_commission_snapshot(db, staff, Some(&org)).await?;
            let rows = expected.as_array().expect("commission array");
            assert_eq!(rows.len(), 1);
            assert_approx(&rows[0]["platform_total_amount"], 274.26, "platform_total");
            assert_approx(
                &rows[0]["lecturer_net_total_amount"],
                960.3,
                "lecturer_net_total",
            );
            assert_eq!(
                rows[0]["lecturer_id"],
                if accepted { json!(owner) } else { Value::Null }
            );
            harness
                .check(admin_tok, None, 200, Some(&expected), detail, args.clone())
                .await?;
            harness
                .check(
                    admin_tok,
                    None,
                    200,
                    Some(&expected),
                    &format!("{detail}?order=claim_id.asc"),
                    args.clone(),
                )
                .await?;
            harness
                .check(
                    admin_tok,
                    None,
                    400,
                    None,
                    &format!("{detail}?order=claim_id.desc"),
                    args,
                )
                .await?;
            harness
                .check(
                    admin_tok,
                    None,
                    200,
                    Some(&expected),
                    report,
                    json!({ "p_organisation_id": org }),
                )
                .await
        }
    };

    check_commission_state(false).await?;
    let all_snap = read_commission_snapshot(ctx.db, ctx.staff, None).await?;
    harness
        .check(admin_tok, None, 200, Some(&all_snap), report, json!({}))
        .await?;
    harness
        .check(
            admin_tok,
            None,
            200,
            Some(&json!([])),
            detail,
            json!({ "p_job_id": random_uuid() }),
        )
        .await?;
    harness
        .check(
            admin_tok,
            None,
            400,
            None,
            detail,
            json!({ "p_job_id": null }),
        )
        .await?;
    harness
        .check(admin_tok, Some(true), 400, None, report, json!({}))
        .await?;

    takeover_lecturer_fixtures(ctx.db, &[ctx.owner], true).await?;
    let offer = ctx
        .db
        .actor_json(ctx.owner, &format!("select public.job_detail({})", q(&job)))
        .await?;
    ctx.db
        .actor(
            ctx.owner,
            &format!(
                "select public.claim_job({},{},{})",
                q(&job),
                q(&random_uuid()),
                offer["terms_version"],
            ),
        )
        .await?;
    check_commission_state(true).await?;

    let mut open = course.clone();
    open["title"] = json!("Future unassigned course");
    ctx.db
        .actor(
            ctx.staff,
            &format!(
                "select public.create_capacity_job({}::jsonb,1,{},{},null)",
                q(&open.to_string()),
                q(&random_uuid()),
                q(&org),
            ),
        )
        .await?;

    compare_forecast(ctx, harness, &org, admin_tok).await?;

    ctx.db
        .sql(&format!(
            "insert into public.client_organisation_memberships(user_id,organisation_id) values({},{})",
            q(ctx.company),
            q(&org),
        ))
        .await?;
    assert_eq!(
        ctx.db
            .actor(
                ctx.company,
                "select count(*) from private.dashboard_company_inputs"
            )
            .await?,
        "0"
    );
    assert_eq!(
        ctx.db
            .actor(
                ctx.company,
                "select count(*) from private.dashboard_memberships"
            )
            .await?,
        "0"
    );

    let mut samples: BTreeMap<&str, Value> = BTreeMap::new();
    for id in [ctx.owner, ctx.staff, ctx.company] {
        let summary = ctx
            .db
            .actor_json(
                id,
                "select coalesce(jsonb_agg(x),'[]') from public.dashboard_financial_summary() x",
            )
            .await?;
        let eur = summary
            .as_array()
            .expect("summary array")
            .iter()
            .find(|row| row["currency"].as_str() == Some("EUR"))
            .expect("EUR summary row");
        let expected_eur = if id == ctx.owner {
            960.3
        } else if id == ctx.staff {
            274.26
        } else {
            1234.56
        };
        assert_approx(&eur["amount"], expected_eur, "dashboard EUR amount");
        samples.insert(id, summary);
    }

    ctx.db
        .sql(
            "drop function if exists public.dashboard_financial_summary(text);drop function public.dashboard_financial_summary();drop function public.commission_access()",
        )
        .await?;
    for (&id, expected) in &samples {
        let auth = if id == ctx.staff {
            admin_tok.to_owned()
        } else {
            harness.make_token(id, id, "aal1")
        };
        harness
            .check(
                &auth,
                None,
                200,
                Some(expected),
                "dashboard_financial_summary",
                json!({ "p_projection": "inputs" }),
            )
            .await?;
    }

    let dashboard = "dashboard_financial_summary";
    let company_tok = harness.make_token(ctx.company, ctx.company, "aal1");
    ctx.db
        .sql(&format!(
            "update public.organisations set archived_at=now() where id={}",
            q(&org)
        ))
        .await?;
    harness
        .check(
            &company_tok,
            None,
            200,
            Some(&json!([])),
            dashboard,
            json!({}),
        )
        .await?;
    ctx.db
        .sql(&format!(
            "update public.organisations set archived_at=null where id={}",
            q(&org)
        ))
        .await?;
    harness
        .check(
            &company_tok,
            None,
            200,
            Some(&samples[ctx.company]),
            dashboard,
            json!({}),
        )
        .await?;
    ctx.db
        .sql(&format!(
            "update public.client_organisation_memberships set removed_at=now() where user_id={}",
            q(ctx.company)
        ))
        .await?;
    harness
        .check(
            &company_tok,
            None,
            200,
            Some(&json!([])),
            dashboard,
            json!({}),
        )
        .await?;

    let owner_tok = harness.make_token(ctx.owner, ctx.owner, "aal1");
    ctx.db
        .sql(&format!(
            "insert into public.user_roles(user_id,role) values({},'client');\n    insert into public.client_organisation_memberships(user_id,organisation_id) values({},{})",
            q(ctx.owner),
            q(ctx.owner),
            q(&org),
        ))
        .await?;
    harness
        .check(
            &owner_tok,
            None,
            200,
            Some(&samples[ctx.company]),
            dashboard,
            json!({}),
        )
        .await?;
    ctx.db
        .sql(&format!(
            "update public.client_organisation_memberships set removed_at=now() where user_id={}",
            q(ctx.owner)
        ))
        .await?;
    harness
        .check(
            &owner_tok,
            None,
            200,
            Some(&samples[ctx.owner]),
            dashboard,
            json!({}),
        )
        .await?;
    println!(
        "PASS direct role totals without dashboard and commission settings RPCs, including dual roles and revocations"
    );

    for id in [ctx.owner, ctx.company] {
        let tok = harness.make_token(id, id, "aal1");
        harness
            .check(&tok, None, 403, None, detail, args.clone())
            .await?;
        harness
            .check(&tok, None, 403, None, report, json!({}))
            .await?;
        assert_eq!(
            ctx.db
                .actor(id, "select count(*) from private.commission_claim_inputs")
                .await?,
            "0"
        );
        assert_eq!(
            ctx.db
                .actor(id, "select count(*) from private.commission_slot_inputs")
                .await?,
            "0"
        );
    }
    println!(
        "PASS gross report, accepted ledger, open daily offer, midnight, hidden gross and legacy net-only rows"
    );
    Ok(())
}

async fn compare_earnings(ctx: ProbeContext<'_>) -> Result<(), QaError> {
    let database = ctx.db.database();
    let suffix = database
        .strip_prefix("finance_earnings_export_")
        .filter(|hex| {
            hex.len() == 32 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        })
        .ok_or_else(|| QaError::new(format!("Unexpected database name: {database}")))?;
    let socket = std::env::var("PORTAL_INVOICE_DB_SOCKET")
        .map_err(|_| QaError::new("PORTAL_INVOICE_DB_SOCKET is required"))?;
    if !socket.starts_with('/') {
        return Err(QaError::new(
            "PORTAL_INVOICE_DB_SOCKET must be an absolute Unix socket path",
        ));
    }

    let root = repo_root();
    let earnings_sql =
        std::fs::read_to_string(root.join("deploy/hostinger/finance/earnings-reader.sql"))?;
    ctx.db.sql(&earnings_sql).await?;
    assert_eq!(
        ctx.db
            .actor(
                ctx.other,
                "select count(*) from private.earning_claim_inputs"
            )
            .await?,
        "1"
    );
    assert_eq!(
        ctx.db
            .actor(
                ctx.company,
                "select count(*) from private.earning_claim_inputs"
            )
            .await?,
        "0"
    );
    assert_eq!(
        ctx.db
            .sql("select has_table_privilege('anon','private.earning_claim_inputs','select')")
            .await?,
        "f"
    );

    let role = format!("reader_{suffix}");
    ctx.db
        .sql(&format!(
            "create role {role} login noinherit nosuperuser nocreatedb nocreaterole noreplication nobypassrls"
        ))
        .await?;

    let inner_res = compare_earnings_inner(&ctx, &role, &socket).await;
    let drop_res = ctx.db.sql(&format!("drop role {role}")).await;
    inner_res?;
    drop_res?;
    Ok(())
}

async fn compare_earnings_inner(
    ctx: &ProbeContext<'_>,
    role: &str,
    socket: &str,
) -> Result<(), QaError> {
    ctx.db
        .sql(&format!("grant authenticated to {role} with inherit false"))
        .await?;
    let dashboard_sql =
        std::fs::read_to_string(repo_root().join("deploy/hostinger/finance/dashboard-reader.sql"))?;
    ctx.db
        .sql(&dashboard_sql.replace(":'finance_reader'", &q(role)))
        .await?;

    let session_ids: BTreeMap<String, String> = [ctx.owner, ctx.other, ctx.staff, ctx.company]
        .into_iter()
        .map(|id| (id.to_owned(), random_uuid()))
        .collect();

    let credentials = tempfile::tempdir()?;
    let password_path = credentials.path().join("password");
    std::fs::write(&password_path, random_uuid())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&password_path, std::fs::Permissions::from_mode(0o600))?;
    }

    let auth_state = StubAuthState {
        sessions: Arc::new(Mutex::new(BTreeMap::new())),
    };
    let app = Router::new()
        .route("/backend/auth/v1/user", get(stub_auth_user))
        .with_state(auth_state.clone());
    let auth_listener = TcpListener::bind("127.0.0.1:0").await?;
    let auth_addr = auth_listener.local_addr()?;
    let auth_task = tokio::spawn(async move {
        let _ = axum::serve(auth_listener, app).await;
    });
    let origin = format!("http://{auth_addr}/backend");

    let reserved = TcpListener::bind("127.0.0.1:0").await?;
    let api_addr = reserved.local_addr()?.to_string();
    drop(reserved);

    let mut child = Command::new(ctx.binary)
        .env_clear()
        .env("LUMINOVIA_API_BIND", &api_addr)
        .env("LUMINOVIA_AUTH_CACHE_MS", "0")
        .env("LUMINOVIA_DASHBOARD_SQLX", "1")
        .env("LUMINOVIA_FINANCE_SUPABASE_URL", &origin)
        .env(
            "LUMINOVIA_FINANCE_PUBLISHABLE_KEY",
            "sb_publishable_loopback",
        )
        .env("LUMINOVIA_INVOICE_DB_SOCKET", socket)
        .env("LUMINOVIA_INVOICE_DB_DATABASE", ctx.db.database())
        .env("LUMINOVIA_INVOICE_DB_LOGIN", role)
        .env("LUMINOVIA_INVOICE_DB_PASSWORD_FILE", &password_path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::inherit())
        .kill_on_drop(true)
        .spawn()?;

    let exercise_res = async {
        let base_url = format!("http://{api_addr}");
        let http = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_millis(6500))
            .build()?;

        for _ in 0..100 {
            if let Some(status) = child.try_wait()? {
                return Err(QaError::new(format!("invoice process exited: {status}")));
            }
            if let Ok(resp) = http
                .get(format!("{base_url}/health/live"))
                .timeout(Duration::from_secs(1))
                .send()
                .await
                && resp.status().is_success()
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }

        let harness = HttpHarness {
            http,
            base_url,
            origin,
            session_ids,
            auth_state,
        };

        let full = "finance_earnings_snapshot";
        let csv = "finance_earnings_export";
        let last_old = ctx.old.last().expect("non-empty old");
        let exact = json!({ "p_claim_id": last_old["claim_id"] });
        let admin_tok = harness.make_token(ctx.staff, ctx.staff, "aal2");
        let owner_tok = harness.make_token(ctx.owner, ctx.owner, "aal1");
        let other_tok = harness.make_token(ctx.other, ctx.other, "aal1");
        let company_tok = harness.make_token(ctx.company, ctx.company, "aal1");

        harness
            .check(
                &owner_tok,
                Some(false),
                200,
                Some(&json!([last_old])),
                full,
                exact.clone(),
            )
            .await?;
        harness
            .check(&other_tok, Some(false), 200, Some(&json!([])), full, exact.clone())
            .await?;
        harness
            .check(
                &owner_tok,
                Some(false),
                200,
                Some(&Value::Array(ctx.old.to_vec())),
                full,
                json!({}),
            )
            .await?;
        harness
            .check(
                &owner_tok,
                Some(false),
                200,
                Some(&Value::Array(ctx.owned.to_vec())),
                csv,
                json!({}),
            )
            .await?;
        let staff_snap = read_snapshot(ctx.db, ctx.staff, true, None).await?;
        harness
            .check(&admin_tok, Some(true), 200, Some(&staff_snap), full, json!({}))
            .await?;
        let staff_csv = read_export(ctx.db, ctx.staff, true).await?;
        harness
            .check(&admin_tok, Some(true), 200, Some(&staff_csv), csv, json!({}))
            .await?;
        harness
            .check(&company_tok, Some(false), 403, None, full, json!({}))
            .await?;
        harness
            .check(&owner_tok, Some(true), 403, None, csv, json!({}))
            .await?;
        harness
            .check(&owner_tok, Some(false), 400, None, csv, exact)
            .await?;
        harness
            .check(
                &owner_tok,
                Some(false),
                400,
                None,
                full,
                json!({ "p_claim_id": "bad" }),
            )
            .await?;

        let claim = amended_course(ctx.db, ctx.owner, ctx.staff).await?;
        let compare_amended = |stage: &str, reason: Option<&str>| {
            let claim = claim.clone();
            let owner_tok = owner_tok.clone();
            let harness = &harness;
            let stage = stage.to_owned();
            let reason = reason.map(str::to_owned);
            async move {
                let rows_val = read_snapshot(ctx.db, ctx.owner, false, Some(&claim)).await?;
                let rows = rows_val.as_array().expect("snapshot rows");
                assert_eq!(rows[0]["stage"].as_str(), Some(stage.as_str()));
                assert_eq!(rows[0]["invoice_review_reason"].as_str(), reason.as_deref());
                assert_approx(&rows[0]["total_amount"], 5500.75, "amended total_amount");
                harness
                    .check(
                        &owner_tok,
                        Some(false),
                        200,
                        Some(&rows_val),
                        full,
                        json!({ "p_claim_id": claim }),
                    )
                    .await
            }
        };
        compare_amended("completed", None).await?;
        ctx.db
            .sql(&format!(
                "update public.assignment_sessions set released_at=now() where claim_id={} and released_at is null",
                q(&claim)
            ))
            .await?;
        compare_amended("review", Some("partial_delivery")).await?;

        compare_commission(ctx, &harness, &admin_tok).await?;

        ctx.db
            .sql(&format!(
                "update public.profiles set active=false where id={}",
                q(ctx.staff)
            ))
            .await?;
        harness
            .check(&admin_tok, Some(true), 403, None, full, json!({}))
            .await?;
        println!(
            "PASS SQLx earnings and compact exports, personal and staff scopes, denied roles and exact claim"
        );
        Ok::<(), QaError>(())
    }
    .await;

    let _ = child.kill().await;
    let _ = child.wait().await;
    auth_task.abort();
    exercise_res
}

async fn run_finance_earnings_export(upgrade: bool) -> Result<(), QaError> {
    let run = move |db: Arc<TestDatabase>| async move {
        let owner = random_uuid();
        let other = random_uuid();
        let staff = random_uuid();
        let company = random_uuid();

        let user_rows = [&owner, &other, &staff, &company]
            .into_iter()
            .map(|id| format!("({},{})", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "\n    insert into auth.users(id,email) values\n      {user_rows};\n    insert into public.user_roles(user_id,role) values\n      ({},'lecturer'),({},'lecturer'),({},'admin'),({},'client');\n    update public.profiles set display_name='Fictional export lecturer' where id={};\n    with fixtures as materialized (\n      select seq, gen_random_uuid() job, gen_random_uuid() claim, gen_random_uuid() request\n      from generate_series(1,1202) seq\n    ), jobs as (\n      insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms)\n      select job, 'Fictional export assignment '||seq, 'Fictional export customer',\n        'online','filled',120.09,120.09,'CHF','fixed_total','Fictional accepted terms'\n      from fixtures returning id\n    )\n    insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,status,\n      amount,total_amount,currency,rate_unit,terms,terms_version,created_at)\n    select fixtures.claim,jobs.id,\n      case when fixtures.seq=1202 then {}::uuid else {}::uuid end,\n      fixtures.request,'cancelled',120.09,120.09,'CHF','fixed_total','Fictional accepted terms',1,\n      '2026-11-15T14:30:00Z'::timestamptz + fixtures.seq * interval '1 second'\n    from fixtures join jobs on jobs.id=fixtures.job;\n  ",
            q(&owner),
            q(&other),
            q(&staff),
            q(&company),
            q(&owner),
            q(&other),
            q(&owner),
        ))
        .await?;

        let old_val = db
            .actor_json(
                &owner,
                "select jsonb_agg(to_jsonb(row) - 'ordinality'\n    order by row.ordinality)\n    from public.finance_earnings(false) with ordinality row",
            )
            .await?;

        if upgrade {
            db.upgrade_to_latest().await?;
            assert_eq!(read_snapshot(&db, &owner, false, None).await?, old_val);
        }

        let owned_val = read_export(&db, &owner, false).await?;
        assert_eq!(read_snapshot(&db, &owner, false, None).await?, old_val);

        let old_arr = old_val.as_array().expect("old array");
        let last_old = old_arr.last().expect("non-empty old");
        let last_claim_id = last_old["claim_id"].as_str().expect("claim_id");

        assert_eq!(
            read_snapshot(&db, &owner, false, Some(last_claim_id)).await?,
            json!([last_old])
        );
        assert_eq!(
            read_snapshot(&db, &other, false, Some(last_claim_id)).await?,
            json!([])
        );
        let mut staff_expected_row = last_old.clone();
        staff_expected_row["customer_name"] = json!("Fictional export customer");
        assert_eq!(
            read_snapshot(&db, &staff, true, Some(last_claim_id)).await?,
            json!([staff_expected_row])
        );
        assert_eq!(
            read_snapshot(&db, &staff, true, None)
                .await?
                .as_array()
                .expect("staff snapshot")
                .len(),
            1202
        );

        for denied in [
            read_snapshot(&db, &owner, true, Some(last_claim_id)).await,
            read_snapshot(&db, &company, false, Some(last_claim_id)).await,
        ] {
            let err = denied.expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
        }

        let owned_arr = owned_val.as_array().expect("owned array");
        assert_eq!(owned_arr.len(), 1201);
        assert_eq!(
            owned_arr[0]["title"].as_str(),
            Some("Fictional export assignment 1201")
        );
        assert_eq!(
            owned_arr.last().expect("non-empty")["title"].as_str(),
            Some("Fictional export assignment 1")
        );
        assert_eq!(owned_arr[0]["total_amount"].as_str(), Some("120.09"));
        assert_eq!(owned_arr[0]["currency"].as_str(), Some("CHF"));
        assert_eq!(owned_arr[0]["stage"].as_str(), Some("review"));
        assert!(owned_arr[0]["starts_at"].is_null());

        let compact_old: Vec<Value> = old_arr
            .iter()
            .map(|row| {
                json!({
                    "title": row["title"],
                    "lecturer_name": row["lecturer_name"],
                    "customer_name": row["customer_name"],
                    "starts_at": row["starts_at"],
                    "total_amount": json_to_string(&row["total_amount"]),
                    "currency": row["currency"],
                    "stage": row["stage"],
                })
            })
            .collect();
        assert_eq!(owned_arr, &compact_old);

        assert_eq!(read_export(&db, &staff, false).await?, json!([]));
        assert_eq!(
            read_export(&db, &staff, true)
                .await?
                .as_array()
                .expect("staff export")
                .len(),
            1202
        );
        let other_export = read_export(&db, &other, false).await?;
        let other_titles: Vec<&str> = other_export
            .as_array()
            .expect("other export")
            .iter()
            .map(|row| row["title"].as_str().expect("title"))
            .collect();
        assert_eq!(other_titles, vec!["Fictional export assignment 1202"]);

        for denied in [
            read_export(&db, &owner, true).await,
            read_export(&db, &company, false).await,
        ] {
            let err = denied.expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
        }

        let legacy_commission = db
            .actor_json(
                &staff,
                "\n    select jsonb_agg(row order by row.job_id,row.claim_id)\n    from public.commission_report(null) row\n  ",
            )
            .await?;
        assert_eq!(
            legacy_commission
                .as_array()
                .expect("legacy commission")
                .len(),
            1202
        );
        assert_eq!(
            read_commission_snapshot(&db, &staff, None).await?,
            legacy_commission
        );
        assert_eq!(
            read_commission_snapshot(&db, &staff, Some(&random_uuid())).await?,
            json!([])
        );
        let err = read_commission_snapshot(&db, &owner, None)
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        if let Ok(binary) = std::env::var("PORTAL_INVOICE_HTTP_PROBE")
            && !binary.is_empty()
        {
            compare_earnings(ProbeContext {
                db: &db,
                owner: &owner,
                other: &other,
                staff: &staff,
                company: &company,
                old: old_arr,
                owned: owned_arr,
                binary: &binary,
            })
            .await?;
        }

        db.sql(&format!(
            "update public.profiles set active=false where id={}",
            q(&staff)
        ))
        .await?;
        for denied in [
            read_export(&db, &staff, true).await,
            read_snapshot(&db, &staff, true, Some(last_claim_id)).await,
            read_commission_snapshot(&db, &staff, None).await,
        ] {
            let err = denied.expect_err("expected 42501 after profile deactivation");
            assert!(err.matches("42501"), "{err}");
        }

        assert_eq!(
            db.sql(
                "select proretset or has_function_privilege(\n    'anon','public.finance_earnings_export(boolean)','execute'\n  ) from pg_proc where oid='public.finance_earnings_export(boolean)'::regprocedure",
            )
            .await?,
            "f"
        );
        assert_eq!(
            db.sql(
                "select proretset or has_function_privilege(\n    'anon','public.finance_earnings_snapshot(boolean,uuid)','execute'\n  ) from pg_proc where oid='public.finance_earnings_snapshot(boolean,uuid)'::regprocedure",
            )
            .await?,
            "f"
        );

        let previous_bytes = serde_json::to_string(&old_val)?.len();
        let export_bytes = serde_json::to_string(&owned_val)?.len();
        assert!(export_bytes * 2 < previous_bytes);
        println!(
            "PASS {} complete ordered earnings, exact original amounts, personal/staff isolation, revoked access, scalar response; compact {export_bytes} bytes versus {previous_bytes} legacy bytes",
            owned_arr.len(),
        );
        Ok(())
    };

    if upgrade {
        with_test_database(
            "finance_earnings_export",
            TestDatabaseOptions::migrations_through("20261213161000"),
            run,
        )
        .await
    } else {
        with_default_test_database("finance_earnings_export", run).await
    }
}

#[tokio::test]
async fn db_finance_earnings_export() {
    if !qa::require_portal_test_mode("db_finance_earnings_export") {
        return;
    }
    run_finance_earnings_export(false)
        .await
        .expect("db_finance_earnings_export failed");
}

#[tokio::test]
async fn db_finance_earnings_export_from_kvm_baseline() {
    if !qa::require_portal_test_mode("db_finance_earnings_export_from_kvm_baseline") {
        return;
    }
    run_finance_earnings_export(true)
        .await
        .expect("db_finance_earnings_export_from_kvm_baseline failed");
}
