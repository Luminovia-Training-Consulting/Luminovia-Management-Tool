//! Ported from `scripts/commission-db-tests.mjs`.
//! Commission/client isolation on a disposable real PostgreSQL database.

use std::collections::HashSet;
use std::sync::Arc;

use serde_json::{Value, json};
use tokio::task::JoinSet;

use crate::qa::QaError;
use crate::qa::academy::{format_utc_millis, now_ms};
use crate::qa::contracts::rpc_response;
use crate::qa::db::{TestDatabase, TestDatabaseOptions, q, with_test_database};
use crate::qa::takeover::takeover_lecturer_fixtures;
use crate::qa::util::random_uuid;

#[derive(Clone)]
enum SqlArg {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
}

impl From<&str> for SqlArg {
    fn from(v: &str) -> Self {
        Self::Str(v.to_owned())
    }
}

impl From<&String> for SqlArg {
    fn from(v: &String) -> Self {
        Self::Str(v.clone())
    }
}

impl From<String> for SqlArg {
    fn from(v: String) -> Self {
        Self::Str(v)
    }
}

impl From<bool> for SqlArg {
    fn from(v: bool) -> Self {
        Self::Bool(v)
    }
}

impl From<i64> for SqlArg {
    fn from(v: i64) -> Self {
        Self::Int(v)
    }
}

impl From<f64> for SqlArg {
    fn from(v: f64) -> Self {
        Self::Float(v)
    }
}

impl SqlArg {
    fn format_value_arg(&self) -> String {
        match self {
            Self::Null => "null".to_owned(),
            Self::Bool(b) => b.to_string(),
            Self::Int(i) => q(&i.to_string()),
            Self::Float(f) => q(&f.to_string()),
            Self::Str(s) => q(s),
        }
    }

    fn format_rows_arg(&self) -> String {
        match self {
            Self::Null => "null".to_owned(),
            Self::Bool(b) => b.to_string(),
            Self::Int(i) => i.to_string(),
            Self::Float(f) => f.to_string(),
            Self::Str(s) => q(s),
        }
    }
}

fn json_deep_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(na), Value::Number(nb)) => {
            if na == nb {
                return true;
            }
            match (na.as_f64(), nb.as_f64()) {
                (Some(fa), Some(fb)) => fa == fb,
                _ => false,
            }
        }
        (Value::Array(aa), Value::Array(ab)) => {
            aa.len() == ab.len() && aa.iter().zip(ab.iter()).all(|(x, y)| json_deep_eq(x, y))
        }
        (Value::Object(oa), Value::Object(ob)) => {
            oa.len() == ob.len()
                && oa
                    .iter()
                    .all(|(k, v)| ob.get(k).is_some_and(|vb| json_deep_eq(v, vb)))
        }
        _ => a == b,
    }
}

fn assert_json_deep_eq(left: &Value, right: &Value) {
    assert!(
        json_deep_eq(left, right),
        "JSON values differ:\n  left:  {left}\n  right: {right}"
    );
}

fn as_f64_field(v: &Value, key: &str) -> f64 {
    v.get(key)
        .and_then(|val| {
            val.as_f64()
                .or_else(|| val.as_str().and_then(|s| s.parse::<f64>().ok()))
        })
        .unwrap_or_else(|| panic!("expected numeric field '{key}' in {v}"))
}

fn assert_num_eq(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-9,
        "expected {expected}, got {actual}"
    );
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn parse_commission_access(raw: &str) -> Result<Value, QaError> {
    let val: Value = serde_json::from_str(raw)?;
    rpc_response("commission_access", 200, &val)?;
    Ok(val)
}

fn parse_commercial_access(raw: &str) -> Result<Value, QaError> {
    let val: Value = serde_json::from_str(raw)?;
    rpc_response("commercial_access", 200, &val)?;
    Ok(val)
}

fn parse_offer_policy(raw: &str) -> Result<Value, QaError> {
    let val: Value = serde_json::from_str(raw)?;
    rpc_response("commission_offer_policy", 200, &val)?;
    Ok(val)
}

fn parse_spend(val: &Value) -> Result<Vec<Value>, QaError> {
    rpc_response("client_spend_summary", 200, val)?;
    val.as_array()
        .cloned()
        .ok_or_else(|| QaError::new("client_spend_summary expected array"))
}

fn parse_dashboard_finance_str(raw: &str) -> Result<Vec<Value>, QaError> {
    let val: Value = serde_json::from_str(raw)?;
    rpc_response("dashboard_financial_summary", 200, &val)?;
    val.as_array()
        .cloned()
        .ok_or_else(|| QaError::new("dashboard_financial_summary expected array"))
}

fn parse_dashboard_finance_val(val: &Value) -> Result<Vec<Value>, QaError> {
    rpc_response("dashboard_financial_summary", 200, val)?;
    val.as_array()
        .cloned()
        .ok_or_else(|| QaError::new("dashboard_financial_summary expected array"))
}

async fn rpc_value(
    db: &TestDatabase,
    id: &str,
    fn_name: &str,
    args: &[SqlArg],
    aal: &str,
) -> Result<String, QaError> {
    let joined = args
        .iter()
        .map(SqlArg::format_value_arg)
        .collect::<Vec<_>>()
        .join(",");
    db.actor_with_aal(id, aal, &format!("select public.{fn_name}({joined})"))
        .await
}

async fn rpc_rows(
    db: &TestDatabase,
    id: &str,
    fn_name: &str,
    args: &[SqlArg],
    aal: &str,
) -> Result<Vec<Value>, QaError> {
    let joined = args
        .iter()
        .map(SqlArg::format_rows_arg)
        .collect::<Vec<_>>()
        .join(",");
    let raw = db
        .actor_with_aal(
            id,
            aal,
            &format!("select coalesce(json_agg(x),'[]') from public.{fn_name}({joined}) x"),
        )
        .await?;
    let parsed: Value = serde_json::from_str(&raw)?;
    parsed
        .as_array()
        .cloned()
        .ok_or_else(|| QaError::new("expected JSON array from rpc_rows"))
}

fn payload(now: i64, day: i64, gross: f64, currency: &str) -> Result<Value, QaError> {
    let day_ms = 86_400_000_i64;
    let start_ms = now + (90 + day) * day_ms;
    let end_ms = start_ms + 3_600_000;
    Ok(json!({
        "title": format!("Fictional commissioned course {day}"),
        "description": "Safe authored course text",
        "delivery_type": "online",
        "location": "",
        "time_zone": "Europe/Berlin",
        "gross_amount": gross,
        "gross_total_amount": gross,
        "currency": currency,
        "rate_unit": "fixed_total",
        "sessions": [
            {
                "starts_at": format_utc_millis(start_ms)?,
                "ends_at": format_utc_millis(end_ms)?,
            }
        ],
        "topic_ids": [],
    }))
}

async fn submit_request(
    db: &TestDatabase,
    who: &str,
    organisation: &str,
    body: &Value,
    key: Option<&str>,
) -> Result<String, QaError> {
    let key_owned = key.map_or_else(random_uuid, str::to_owned);
    rpc_value(
        db,
        who,
        "create_client_request",
        &[
            SqlArg::from(organisation),
            SqlArg::from(body.to_string()),
            SqlArg::from(key_owned),
        ],
        "aal1",
    )
    .await
}

struct CommissionEnv<'a> {
    db: &'a TestDatabase,
    now: i64,
    org: &'a str,
    who: &'a str,
}

async fn commission_job(
    env: &CommissionEnv<'_>,
    day: i64,
    gross: f64,
    currency: &str,
    extra: Option<Value>,
) -> Result<String, QaError> {
    let mut body = payload(env.now, day, gross, currency)?;
    let obj = body.as_object_mut().expect("payload object");
    obj.insert("terms".to_owned(), json!("Immutable net compensation"));
    obj.insert("requires_contract".to_owned(), json!(false));
    if let Some(Value::Object(extra_map)) = extra {
        for (k, v) in extra_map {
            obj.insert(k, v);
        }
    }
    rpc_value(
        env.db,
        env.who,
        "create_commission_job",
        &[
            SqlArg::from(env.org),
            SqlArg::from(body.to_string()),
            SqlArg::Null,
            SqlArg::from(random_uuid()),
        ],
        "aal1",
    )
    .await
}

async fn quote_offer(db: &TestDatabase, who: &str, job: &str) -> Result<Option<Value>, QaError> {
    let raw = rpc_value(db, who, "job_offers", &[], "aal1").await?;
    let rows: Vec<Value> = serde_json::from_str(&raw)?;
    Ok(rows
        .into_iter()
        .find(|row| row.get("id").and_then(Value::as_str) == Some(job)))
}

async fn reviewed_offer(db: &TestDatabase, who: &str, job: &str) -> Result<Value, QaError> {
    let offer = quote_offer(db, who, job)
        .await?
        .expect("A current authorised offer must supply its consent");
    assert_eq!(offer.get("id").and_then(Value::as_str), Some(job));
    let tv = offer
        .get("terms_version")
        .and_then(Value::as_i64)
        .expect("A visible offer must supply a positive integer consent version");
    assert!(
        tv > 0,
        "A visible offer must supply a positive integer consent version"
    );
    Ok(offer)
}

async fn claim(
    db: &TestDatabase,
    who: &str,
    job: &str,
    version: Option<i64>,
) -> Result<Value, QaError> {
    let ver = match version {
        Some(v) => v,
        None => reviewed_offer(db, who, job).await?["terms_version"]
            .as_i64()
            .expect("terms_version"),
    };
    let raw = rpc_value(
        db,
        who,
        "claim_job",
        &[
            SqlArg::from(job),
            SqlArg::from(random_uuid()),
            SqlArg::Int(ver),
        ],
        "aal1",
    )
    .await?;
    Ok(serde_json::from_str(&raw)?)
}

#[tokio::test]
async fn db_commission() {
    if !crate::qa::require_portal_test_mode("db_commission") {
        return;
    }

    with_test_database(
        "commission_test",
        TestDatabaseOptions::default().verbose(false),
        |db: Arc<TestDatabase>| async move {
            let now = now_ms();
            let admin = random_uuid();
            let peer_admin = random_uuid();
            let management = random_uuid();
            let client = random_uuid();
            let other_client = random_uuid();
            let lecturer = random_uuid();
            let custom_lecturer = random_uuid();
            let senior = random_uuid();
            let org = random_uuid();
            let other_org = random_uuid();
            let candidates: Vec<String> = (0..10).map(|_| random_uuid()).collect();
            let env = CommissionEnv {
                db: &db,
                now,
                org: &org,
                who: &admin,
            };

            let mut checks = 0_usize;

            let all_users = [
                admin.as_str(),
                peer_admin.as_str(),
                management.as_str(),
                client.as_str(),
                other_client.as_str(),
                lecturer.as_str(),
                custom_lecturer.as_str(),
                senior.as_str(),
            ]
            .into_iter()
            .chain(candidates.iter().map(String::as_str))
            .map(|id| format!("('{id}',now())"))
            .collect::<Vec<_>>()
            .join(",");
            let candidate_roles = candidates
                .iter()
                .map(|id| format!("('{id}','lecturer')"))
                .collect::<Vec<_>>()
                .join(",");

            db.sql(&format!(
                "insert into auth.users(id,email_confirmed_at) values {all_users};\
                 insert into public.user_roles(user_id,role) values\
                 ('{admin}','admin'),('{peer_admin}','admin'),('{management}','management'),\
                 ('{client}','client'),('{other_client}','client'),('{lecturer}','lecturer'),\
                 ('{custom_lecturer}','lecturer'),('{senior}','senior_lecturer'),{candidate_roles};\
                 insert into public.organisations(id,name) values\
                 ('{org}','Fictional customer A'),('{other_org}','Fictional customer B');\
                 update public.profiles set display_name='Fictional safe name';"
            ))
            .await?;

            let initial_access =
                parse_commission_access(&rpc_value(&db, &admin, "commission_access", &[], "aal1").await?)?;
            assert_json_deep_eq(
                &initial_access,
                &json!({
                    "can_manage_gross": true,
                    "can_manage_client_memberships": true,
                    "can_request": true,
                    "policy_configured": false,
                    "regular_lecturer_percent": null,
                    "senior_lecturer_percent": null,
                    "policy_version": 0,
                }),
            );
            let missing_policy = parse_offer_policy(
                &db.actor(
                    &admin,
                    &format!(
                        "select coalesce(public.commission_offer_policy({}), 'null'::jsonb)",
                        q(&random_uuid())
                    ),
                )
                .await?,
            )?;
            assert_eq!(missing_policy, Value::Null);

            rpc_value(
                &db,
                &admin,
                "configure_compensation_policy",
                &[SqlArg::Int(31), SqlArg::Int(73), SqlArg::Int(0)],
                "aal1",
            )
            .await?;

            // Check 1: Administrators retain private gross access while management and senior lecturers are denied
            {
                for who in [&admin, &peer_admin] {
                    let permissions: Vec<String> = serde_json::from_str(
                        &db.actor_with_aal(who, "aal1", "select to_json(public.get_my_permissions())")
                            .await?,
                    )?;
                    assert!(permissions.iter().any(|p| p == "finance.gross.read"));
                    assert!(permissions.iter().any(|p| p == "users.roles.manage"));
                    let access = parse_commission_access(
                        &rpc_value(&db, who, "commission_access", &[], "aal1").await?,
                    )?;
                    assert_eq!(access["policy_configured"], true);
                    assert_num_eq(as_f64_field(&access, "regular_lecturer_percent"), 31.0);
                    assert_num_eq(as_f64_field(&access, "senior_lecturer_percent"), 73.0);
                }
                for who in [&management, &senior, &lecturer] {
                    let access = parse_commission_access(
                        &rpc_value(&db, who, "commission_access", &[], "aal1").await?,
                    )?;
                    assert_eq!(access["can_manage_gross"], false);
                }
                let err = rpc_rows(&db, &management, "commission_report", &[], "aal1")
                    .await
                    .expect_err("expected Gross finance permission error");
                assert!(err.matches("Gross finance permission"), "{err}");
                checks += 1;
                println!(
                    "PASS Administrators retain private gross access while management and senior lecturers are denied"
                );
            }

            // Check 2: Client memberships are permission-managed and freshly scoped by active role/organisation
            {
                let err = rpc_value(
                    &db,
                    &management,
                    "manage_client_organisation",
                    &[SqlArg::from(&admin), SqlArg::from(&org), SqlArg::Bool(false)],
                    "aal1",
                )
                .await
                .expect_err("expected Only subordinate client memberships error");
                assert!(err.matches("Only subordinate client memberships"), "{err}");

                rpc_value(
                    &db,
                    &admin,
                    "manage_client_organisation",
                    &[SqlArg::from(&client), SqlArg::from(&org), SqlArg::Bool(false)],
                    "aal1",
                )
                .await?;
                rpc_value(
                    &db,
                    &peer_admin,
                    "manage_client_organisation",
                    &[
                        SqlArg::from(&other_client),
                        SqlArg::from(&other_org),
                        SqlArg::Bool(false),
                    ],
                    "aal1",
                )
                .await?;

                let client_orgs: Vec<String> = rpc_rows(&db, &client, "client_organisations", &[], "aal1")
                    .await?
                    .into_iter()
                    .map(|x| x["id"].as_str().unwrap().to_owned())
                    .collect();
                assert_eq!(client_orgs, vec![org.clone()]);

                let other_orgs: Vec<String> =
                    rpc_rows(&db, &other_client, "client_organisations", &[], "aal1")
                        .await?
                        .into_iter()
                        .map(|x| x["id"].as_str().unwrap().to_owned())
                        .collect();
                assert_eq!(other_orgs, vec![other_org.clone()]);

                assert!(
                    rpc_rows(&db, &lecturer, "client_organisations", &[], "aal1")
                        .await?
                        .is_empty()
                );

                let err = db
                    .actor(
                        &client,
                        &format!(
                            "insert into public.client_organisation_memberships(user_id,organisation_id) values('{client}','{other_org}')"
                        ),
                    )
                    .await
                    .expect_err("expected permission denied");
                assert!(err.matches("permission denied"), "{err}");

                checks += 1;
                println!(
                    "PASS Client memberships are permission-managed and freshly scoped by active role/organisation"
                );
            }

            // Check 3: Clients submit only own-org gross course requests, retries persist once and no public job exists before publication
            let r: String;
            {
                let body = payload(now, 0, 100.01, "EUR")?;
                let key = random_uuid();
                r = submit_request(&db, &client, &org, &body, Some(&key)).await?;
                assert_eq!(
                    submit_request(&db, &client, &org, &body, Some(&key)).await?,
                    r
                );
                assert_eq!(
                    rpc_rows(&db, &client, "client_requests", &[], "aal1")
                        .await?
                        .len(),
                    1
                );
                assert!(
                    rpc_rows(
                        &db,
                        &other_client,
                        "client_requests",
                        &[SqlArg::from(&org)],
                        "aal1",
                    )
                    .await?
                    .is_empty()
                );
                for who in [&lecturer, &management] {
                    assert!(
                        rpc_rows(&db, who, "client_requests", &[SqlArg::from(&org)], "aal1")
                            .await?
                            .is_empty()
                    );
                    let err = submit_request(&db, who, &org, &body, None)
                        .await
                        .expect_err("expected Organisation access required");
                    assert!(err.matches("Organisation access required"), "{err}");
                }
                let err = submit_request(&db, &client, &other_org, &body, None)
                    .await
                    .expect_err("expected Organisation access required");
                assert!(err.matches("Organisation access required"), "{err}");

                let mut conflicting_body = body.clone();
                conflicting_body["gross_total_amount"] = json!(200);
                let err = submit_request(&db, &client, &org, &conflicting_body, Some(&key))
                    .await
                    .expect_err("expected fee/idempotency error");
                assert!(
                    err.matches("Invalid original-currency fee")
                        || err.matches("idempotency conflict"),
                    "{err}"
                );

                assert_eq!(
                    db.actor(&client, "select count(*) from public.jobs").await?,
                    "0"
                );
                let err = rpc_value(
                    &db,
                    &client,
                    "publish_client_request",
                    &[
                        SqlArg::from(&r),
                        SqlArg::Null,
                        SqlArg::from("Terms"),
                        SqlArg::Bool(false),
                        SqlArg::Null,
                    ],
                    "aal1",
                )
                .await
                .expect_err("expected Gross finance permission");
                assert!(err.matches("Gross finance permission"), "{err}");

                checks += 1;
                println!(
                    "PASS Clients submit only own-org gross course requests, retries persist once and no public job exists before publication"
                );
            }

            // Check 4: Exact request reads preserve tenant isolation and reach records outside the bounded list
            {
                let exact = rpc_rows(
                    &db,
                    &client,
                    "client_requests",
                    &[SqlArg::from(&org), SqlArg::from(&r)],
                    "aal1",
                )
                .await?;
                assert_json_deep_eq(
                    &Value::Array(exact.clone()),
                    &Value::Array(
                        rpc_rows(
                            &db,
                            &client,
                            "client_requests",
                            &[SqlArg::from(&org)],
                            "aal1",
                        )
                        .await?,
                    ),
                );
                assert_json_deep_eq(
                    &Value::Array(
                        rpc_rows(
                            &db,
                            &client,
                            "client_requests",
                            &[SqlArg::Null, SqlArg::from(&r)],
                            "aal1",
                        )
                        .await?,
                    ),
                    &Value::Array(exact.clone()),
                );
                assert_json_deep_eq(
                    &Value::Array(
                        rpc_rows(
                            &db,
                            &admin,
                            "client_requests",
                            &[SqlArg::from(&org), SqlArg::from(&r)],
                            "aal1",
                        )
                        .await?,
                    ),
                    &Value::Array(exact),
                );
                assert!(
                    rpc_rows(
                        &db,
                        &client,
                        "client_requests",
                        &[SqlArg::from(&other_org), SqlArg::from(&r)],
                        "aal1",
                    )
                    .await?
                    .is_empty()
                );
                assert!(
                    rpc_rows(
                        &db,
                        &other_client,
                        "client_requests",
                        &[SqlArg::from(&org), SqlArg::from(&r)],
                        "aal1",
                    )
                    .await?
                    .is_empty()
                );
                assert!(
                    rpc_rows(
                        &db,
                        &lecturer,
                        "client_requests",
                        &[SqlArg::from(&org), SqlArg::from(&r)],
                        "aal1",
                    )
                    .await?
                    .is_empty()
                );
                assert!(
                    rpc_rows(
                        &db,
                        &client,
                        "client_requests",
                        &[SqlArg::from(&org), SqlArg::from(random_uuid())],
                        "aal1",
                    )
                    .await?
                    .is_empty()
                );
                assert!(
                    rpc_rows(
                        &db,
                        &client,
                        "client_requests",
                        &[SqlArg::from(&org), SqlArg::Null],
                        "aal1",
                    )
                    .await?
                    .is_empty()
                );

                let err = db
                    .sql(&format!(
                        "begin; set local role anon; select * from public.client_requests('{org}', '{r}'); rollback;"
                    ))
                    .await
                    .expect_err("expected permission denied for anon");
                assert!(err.matches("permission denied"), "{err}");

                let claims = json!({
                    "sub": client,
                    "aal": "aal1",
                    "role": "authenticated",
                })
                .to_string();
                let capped = db
                    .sql_json(&format!(
                        "begin;\
                         insert into private.client_course_requests (\
                             organisation_id, requested_by, client_id, payload, status, created_at\
                         )\
                         select r.organisation_id, r.requested_by, gen_random_uuid(), r.payload,\
                                'cancelled', r.created_at + interval '1 hour'\
                         from private.client_course_requests r cross join generate_series(1, 500)\
                         where r.id = '{r}';\
                         set local role authenticated;\
                         set local request.jwt.claims = {};\
                         select json_build_object(\
                             'list_count', (select count(*) from public.client_requests('{org}')),\
                             'list_contains_exact', exists(\
                                 select 1 from public.client_requests('{org}') where id = '{r}'\
                             ),\
                             'exact_count', (select count(*) from public.client_requests('{org}', '{r}'))\
                         );\
                         rollback;",
                        q(&claims)
                    ))
                    .await?;
                assert_json_deep_eq(
                    &capped,
                    &json!({
                        "list_count": 500,
                        "list_contains_exact": false,
                        "exact_count": 1,
                    }),
                );

                checks += 1;
                println!(
                    "PASS Exact request reads preserve tenant isolation and reach records outside the bounded list"
                );
            }

            // Check 5: Request validators reject hidden commercial/status fields, fractional cents, mixed currency and overlapping sessions
            {
                let base = payload(now, 0, 100.01, "EUR")?;
                let mut inv_amount = base.clone();
                inv_amount["amount"] = json!(999);
                let mut inv_status = base.clone();
                inv_status["status"] = json!("published");
                let mut inv_frac = base.clone();
                inv_frac["gross_amount"] = json!(100.001);
                inv_frac["gross_total_amount"] = json!(100.001);
                let mut inv_currency = base.clone();
                inv_currency["currency"] = json!("GBP");
                let mut inv_overlap = base.clone();
                let s0 = base["sessions"][0].clone();
                inv_overlap["sessions"] = json!([s0.clone(), s0]);

                for invalid in [
                    inv_amount,
                    inv_status,
                    inv_frac,
                    inv_currency,
                    inv_overlap,
                ] {
                    let err = submit_request(&db, &client, &org, &invalid, None)
                        .await
                        .expect_err("expected request validator rejection");
                    assert!(
                        err.matches("Unsupported")
                            || err.matches("Invalid")
                            || err.matches("Overlapping"),
                        "{err}"
                    );
                }

                checks += 1;
                println!(
                    "PASS Request validators reject hidden commercial/status fields, fractional cents, mixed currency and overlapping sessions"
                );
            }

            // Check 6: Publication applies the fixture’s private 31 percent rate and residual-conserving rounding without readable public rates
            let job: String;
            {
                job = rpc_value(
                    &db,
                    &admin,
                    "publish_client_request",
                    &[
                        SqlArg::from(&r),
                        SqlArg::Null,
                        SqlArg::from("Immutable net compensation"),
                        SqlArg::Bool(false),
                        SqlArg::Null,
                    ],
                    "aal1",
                )
                .await?;
                assert_eq!(
                    rpc_value(
                        &db,
                        &admin,
                        "publish_client_request",
                        &[
                            SqlArg::from(&r),
                            SqlArg::Null,
                            SqlArg::from("Immutable net compensation"),
                            SqlArg::Bool(false),
                            SqlArg::Null,
                        ],
                        "aal1",
                    )
                    .await?,
                    job
                );
                assert_eq!(
                    db.actor(
                        &lecturer,
                        &format!("select count(*) from public.jobs where id='{job}'")
                    )
                    .await?,
                    "0"
                );
                let public_job: Value = serde_json::from_str(
                    &rpc_value(&db, &lecturer, "job_detail", &[SqlArg::from(&job)], "aal1")
                        .await?,
                )?;
                assert_num_eq(as_f64_field(&public_job, "amount"), 31.0);
                assert_num_eq(as_f64_field(&public_job, "total_amount"), 31.0);
                assert_eq!(public_job["customer_hidden"], true);
                let offer = quote_offer(&db, &lecturer, &job)
                    .await?
                    .expect("offer visible to lecturer");
                assert_num_eq(as_f64_field(&offer, "total_amount"), 31.0);
                let has_sensitive_key = public_job
                    .as_object()
                    .expect("public_job object")
                    .keys()
                    .any(|k| {
                        k.contains("gross") || k.contains("commission") || k.contains("platform")
                    });
                assert!(!has_sensitive_key);

                let report_rows = rpc_rows(&db, &peer_admin, "commission_report", &[], "aal1").await?;
                let report = report_rows
                    .iter()
                    .find(|x| x.get("job_id").and_then(Value::as_str) == Some(job.as_str()))
                    .expect("commission_report row for job");
                assert_num_eq(as_f64_field(report, "gross_total_amount"), 100.01);
                assert_num_eq(as_f64_field(report, "platform_total_amount"), 69.01);
                assert_num_eq(as_f64_field(report, "lecturer_net_total_amount"), 31.0);

                for who in [&client, &other_client, &lecturer, &senior, &management] {
                    let err = rpc_rows(&db, who, "commission_report", &[], "aal1")
                        .await
                        .expect_err("expected Gross finance permission");
                    assert!(err.matches("Gross finance permission"), "{err}");
                }
                let err = db
                    .actor(&lecturer, "select * from private.job_commission_offers")
                    .await
                    .expect_err("expected permission denied");
                assert!(err.matches("permission denied"), "{err}");
                assert_eq!(
                    db.actor(
                        &client,
                        &format!("select count(*) from public.jobs where id='{job}'")
                    )
                    .await?,
                    "0"
                );

                checks += 1;
                println!(
                    "PASS Publication applies the fixture’s private 31 percent rate and residual-conserving rounding without readable public rates"
                );
            }

            // Check 7: Authorized job detail and marketplace offers honor an individual lecturer percentage ahead of the role snapshot
            {
                rpc_value(
                    &db,
                    &admin,
                    "save_lecturer_compensation",
                    &[
                        SqlArg::from(&custom_lecturer),
                        SqlArg::from("percent"),
                        SqlArg::Int(30),
                        SqlArg::Int(200),
                        SqlArg::from("EUR"),
                        SqlArg::Int(1),
                    ],
                    "aal1",
                )
                .await?;
                let offer = quote_offer(&db, &custom_lecturer, &job)
                    .await?
                    .expect("offer visible to customLecturer");
                assert_num_eq(as_f64_field(&offer, "total_amount"), 30.0);
                let detail: Value = serde_json::from_str(
                    &rpc_value(
                        &db,
                        &custom_lecturer,
                        "job_detail",
                        &[SqlArg::from(&job)],
                        "aal1",
                    )
                    .await?,
                )?;
                assert_num_eq(as_f64_field(&detail, "total_amount"), 30.0);
                assert_eq!(detail["customer_hidden"], true);

                checks += 1;
                println!(
                    "PASS Authorized job detail and marketplace offers honor an individual lecturer percentage ahead of the role snapshot"
                );
            }

            // Check 8: Commission changes before acceptance require fresh terms and clients see final own-org gross only
            {
                rpc_value(
                    &db,
                    &peer_admin,
                    "set_job_commission",
                    &[
                        SqlArg::from(&job),
                        SqlArg::Int(120),
                        SqlArg::Int(120),
                        SqlArg::Null,
                    ],
                    "aal1",
                )
                .await?;
                assert_eq!(
                    claim(&db, &lecturer, &job, Some(2)).await?["status"],
                    "terms_changed"
                );
                let client_reqs = rpc_rows(&db, &client, "client_requests", &[], "aal1").await?;
                assert_num_eq(as_f64_field(&client_reqs[0], "gross_total_amount"), 120.0);

                let mut fixture_lecturers: Vec<&str> = vec![&lecturer, &senior];
                fixture_lecturers.extend(candidates.iter().map(String::as_str));
                takeover_lecturer_fixtures(&db, &fixture_lecturers, true).await?;

                let result = claim(&db, &lecturer, &job, None).await?;
                assert_eq!(result["status"], "confirmed");
                let accepted = result["claim_id"].as_str().unwrap().to_owned();
                assert_eq!(
                    db.sql(&format!(
                        "select total_amount from public.job_claims where id='{accepted}'"
                    ))
                    .await?,
                    "37.20"
                );

                let err = rpc_value(
                    &db,
                    &admin,
                    "set_job_commission",
                    &[
                        SqlArg::from(&job),
                        SqlArg::Int(500),
                        SqlArg::Int(500),
                        SqlArg::Null,
                    ],
                    "aal1",
                )
                .await
                .expect_err("expected Only unaccepted error");
                assert!(err.matches("Only unaccepted"), "{err}");

                let err = db
                    .sql(&format!(
                        "update private.claim_revenue_ledger set gross_total_amount=999 where claim_id='{accepted}'"
                    ))
                    .await
                    .expect_err("expected immutable error");
                assert!(err.matches("immutable"), "{err}");

                checks += 1;
                println!(
                    "PASS Commission changes before acceptance require fresh terms and clients see final own-org gross only"
                );
            }

            // Check 9: Filled offers disappear for late readers while captured consent preserves accepted snapshots
            {
                let mut sessions = payload(now, 30, 100.01, "EUR")?["sessions"]
                    .as_array()
                    .unwrap()
                    .clone();
                sessions.extend(
                    payload(now, 31, 100.01, "EUR")?["sessions"]
                        .as_array()
                        .unwrap()
                        .clone(),
                );
                let sessions_len = sessions.len();
                let filled_job = commission_job(
                    &env,
                    30,
                    300.0,
                    "EUR",
                    Some(json!({ "sessions": sessions })),
                )
                .await?;

                let first = &candidates[0];
                let late = &candidates[1];
                let (first_res, late_res) = tokio::join!(
                    reviewed_offer(&db, first, &filled_job),
                    reviewed_offer(&db, late, &filled_job),
                );
                let first_offer = first_res?;
                let late_offer = late_res?;

                let confirmed = claim(
                    &db,
                    first,
                    &filled_job,
                    Some(first_offer["terms_version"].as_i64().unwrap()),
                )
                .await?;
                assert_eq!(confirmed["status"], "confirmed");
                assert_eq!(quote_offer(&db, late, &filled_job).await?, None);

                let snapshot_sql = format!(
                    "select jsonb_build_object(\
                        'job',(select to_jsonb(j) from public.jobs j where j.id={job_q}),\
                        'claims',(select coalesce(jsonb_agg(to_jsonb(c) order by c.id),'[]'::jsonb) from public.job_claims c where c.job_id={job_q}),\
                        'revenue',(select coalesce(jsonb_agg(to_jsonb(r) order by r.claim_id),'[]'::jsonb) from private.claim_revenue_ledger r where r.job_id={job_q}),\
                        'allocations',(select coalesce(jsonb_agg(to_jsonb(a) order by a.id),'[]'::jsonb) from public.assignment_sessions a join public.job_claims c on c.id=a.claim_id where c.job_id={job_q})\
                    )::text",
                    job_q = q(&filled_job),
                );
                let before = db.sql_json(&snapshot_sql).await?;
                assert_eq!(before["job"]["status"], "filled");
                let claims_arr = before["claims"].as_array().unwrap();
                assert_eq!(claims_arr.len(), 1);
                assert_eq!(claims_arr[0]["id"], confirmed["claim_id"]);
                assert_eq!(claims_arr[0]["lecturer_id"], *first);
                assert_num_eq(as_f64_field(&claims_arr[0], "total_amount"), 93.0);
                assert_eq!(claims_arr[0]["terms"], "Immutable net compensation");
                let rev_arr = before["revenue"].as_array().unwrap();
                assert_eq!(rev_arr.len(), 1);
                assert_num_eq(as_f64_field(&rev_arr[0], "gross_total_amount"), 300.0);
                assert_num_eq(as_f64_field(&rev_arr[0], "lecturer_net_total_amount"), 93.0);
                assert_num_eq(as_f64_field(&rev_arr[0], "platform_total_amount"), 207.0);
                assert_eq!(rev_arr[0]["currency"], "EUR");
                assert_eq!(before["allocations"].as_array().unwrap().len(), sessions_len);

                assert_eq!(
                    db.sql(&format!(
                        "select count(*) from (\
                            select starts_at,ends_at from public.job_sessions where job_id={job_q}\
                            except all\
                            select a.starts_at,a.ends_at from public.assignment_sessions a join public.job_claims c on c.id=a.claim_id where c.job_id={job_q}\
                        ) missing",
                        job_q = q(&filled_job),
                    ))
                    .await?,
                    "0"
                );
                assert_eq!(
                    claim(
                        &db,
                        late,
                        &filled_job,
                        Some(late_offer["terms_version"].as_i64().unwrap()),
                    )
                    .await?["status"],
                    "filled"
                );
                assert_json_deep_eq(&db.sql_json(&snapshot_sql).await?, &before);
                assert_eq!(quote_offer(&db, late, &filled_job).await?, None);

                checks += 1;
                println!(
                    "PASS Filled offers disappear for late readers while captured consent preserves accepted snapshots"
                );
            }

            // Check 10: Concurrent instant claims create exactly one immutable revenue snapshot and complete allocation
            let winner: String;
            {
                let concurrent_job = commission_job(&env, 1, 300.0, "EUR", None).await?;

                let mut quote_set = JoinSet::new();
                for (idx, id) in candidates.iter().enumerate() {
                    let db = db.clone();
                    let id = id.clone();
                    let job_id = concurrent_job.clone();
                    quote_set.spawn(async move {
                        let offer = reviewed_offer(&db, &id, &job_id).await?;
                        Ok::<(usize, Value), QaError>((idx, offer))
                    });
                }
                let mut reviewed_quotes = vec![Value::Null; candidates.len()];
                while let Some(res) = quote_set.join_next().await {
                    let (idx, offer) = res.map_err(|e| QaError::new(e.to_string()))??;
                    reviewed_quotes[idx] = offer;
                }

                let mut claim_set = JoinSet::new();
                for (idx, id) in candidates.iter().enumerate() {
                    let db = db.clone();
                    let id = id.clone();
                    let job_id = concurrent_job.clone();
                    let tv = reviewed_quotes[idx]["terms_version"].as_i64().unwrap();
                    claim_set.spawn(async move {
                        let res = claim(&db, &id, &job_id, Some(tv)).await?;
                        Ok::<(usize, Value), QaError>((idx, res))
                    });
                }
                let mut results = vec![Value::Null; candidates.len()];
                while let Some(res) = claim_set.join_next().await {
                    let (idx, val) = res.map_err(|e| QaError::new(e.to_string()))??;
                    results[idx] = val;
                }

                assert_eq!(
                    results.iter().filter(|x| x["status"] == "confirmed").count(),
                    1
                );
                assert_eq!(results.iter().filter(|x| x["status"] == "filled").count(), 9);

                let winner_idx = results
                    .iter()
                    .position(|x| x["status"] == "confirmed")
                    .expect("winner index");
                winner = candidates[winner_idx].clone();

                let losing_idx = results
                    .iter()
                    .position(|x| x["status"] == "filled")
                    .expect("losing index");
                let loser = &candidates[losing_idx];
                let loser_offers: Vec<Value> = serde_json::from_str(
                    &rpc_value(&db, loser, "job_offers", &[], "aal1").await?,
                )?;
                assert!(
                    !loser_offers
                        .iter()
                        .any(|offer| offer["id"].as_str() == Some(concurrent_job.as_str())),
                    "A losing actor no longer sees the filled offer in a later list read"
                );
                assert_eq!(
                    claim(
                        &db,
                        loser,
                        &concurrent_job,
                        Some(reviewed_quotes[losing_idx]["terms_version"].as_i64().unwrap()),
                    )
                    .await?["status"],
                    "filled",
                    "Previously reviewed consent reaches the server after visibility changes"
                );
                assert_eq!(
                    db.sql(&format!(
                        "select count(*) from private.claim_revenue_ledger where job_id='{concurrent_job}'"
                    ))
                    .await?,
                    "1"
                );
                assert_eq!(
                    db.sql(&format!(
                        "select count(*) from public.assignment_sessions a join public.job_claims c on c.id=a.claim_id where c.job_id='{concurrent_job}'"
                    ))
                    .await?,
                    "1"
                );

                let conflicting = commission_job(&env, 1, 300.0, "EUR", None).await?;
                assert_eq!(
                    claim(&db, &winner, &conflicting, None).await?["status"],
                    "conflict"
                );
                assert_eq!(
                    db.sql(&format!(
                        "select count(*) from private.claim_revenue_ledger where job_id='{conflicting}'"
                    ))
                    .await?,
                    "0"
                );

                checks += 1;
                println!(
                    "PASS Concurrent instant claims create exactly one immutable revenue snapshot and complete allocation"
                );
            }

            // Check 11: Spend and assigned-teacher summaries keep original currencies and cross-organisation privacy
            {
                let aud = commission_job(&env, 2, 200.0, "AUD", None).await?;
                let aud_policy = parse_offer_policy(
                    &rpc_value(
                        &db,
                        &admin,
                        "commission_offer_policy",
                        &[SqlArg::from(&aud)],
                        "aal1",
                    )
                    .await?,
                )?;
                assert_json_deep_eq(
                    &aud_policy,
                    &json!({
                        "regular_lecturer_percent": 31,
                        "senior_lecturer_percent": 73,
                        "policy_version": 1,
                    }),
                );
                let err = rpc_value(
                    &db,
                    &client,
                    "commission_offer_policy",
                    &[SqlArg::from(&aud)],
                    "aal1",
                )
                .await
                .expect_err("expected Gross finance permission");
                assert!(err.matches("Gross finance permission"), "{err}");

                assert_eq!(claim(&db, &senior, &aud, None).await?["status"], "confirmed");

                let spend_rows = rpc_rows(&db, &client, "client_spend_summary", &[], "aal1").await?;
                let summary = parse_spend(&Value::Array(spend_rows))?;
                let currencies: HashSet<String> = summary
                    .iter()
                    .map(|x| x["currency"].as_str().unwrap().to_owned())
                    .collect();
                assert_eq!(
                    currencies,
                    HashSet::from(["EUR".to_owned(), "AUD".to_owned()])
                );
                assert!(
                    summary
                        .iter()
                        .all(|x| x["organisation_id"].as_str() == Some(org.as_str()))
                );
                let eur_row = summary
                    .iter()
                    .find(|x| x["currency"] == "EUR")
                    .expect("EUR summary row");
                assert!(
                    eur_row["teachers"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|t| t["id"].as_str() == Some(lecturer.as_str()))
                );
                assert!(
                    rpc_rows(&db, &other_client, "client_spend_summary", &[], "aal1")
                        .await?
                        .is_empty()
                );

                let mut expected_client_dash = summary.clone();
                expected_client_dash.sort_by(|a, b| {
                    a["currency"]
                        .as_str()
                        .unwrap()
                        .cmp(b["currency"].as_str().unwrap())
                });
                let expected_client_dash: Vec<Value> = expected_client_dash
                    .into_iter()
                    .map(|row| {
                        json!({
                            "kind": "client",
                            "organisation_id": row["organisation_id"],
                            "organisation_name": row["organisation_name"],
                            "currency": row["currency"],
                            "amount": row["gross_assigned_amount"],
                            "accepted_gross": null,
                        })
                    })
                    .collect();
                assert_json_deep_eq(
                    &Value::Array(
                        rpc_rows(&db, &client, "dashboard_financial_summary", &[], "aal1").await?,
                    ),
                    &Value::Array(expected_client_dash),
                );
                for who in [&other_client, &management] {
                    assert!(
                        rpc_rows(&db, who, "dashboard_financial_summary", &[], "aal1")
                            .await?
                            .is_empty()
                    );
                }

                let report = rpc_rows(&db, &peer_admin, "commission_report", &[], "aal1").await?;
                for who in [
                    &peer_admin,
                    &client,
                    &senior,
                    &lecturer,
                    &management,
                    &other_client,
                ] {
                    let expected =
                        rpc_rows(&db, who, "dashboard_financial_summary", &[], "aal1").await?;
                    let input = parse_dashboard_finance_str(
                        &rpc_value(
                            &db,
                            who,
                            "dashboard_financial_summary",
                            &[SqlArg::from("inputs")],
                            "aal1",
                        )
                        .await?,
                    )?;
                    let mut groups: Vec<(String, Value)> = Vec::new();
                    for row in &input {
                        let key = format!(
                            "{}:{}:{}",
                            row["kind"].as_str().unwrap(),
                            row["organisation_id"].as_str().unwrap_or(""),
                            row["currency"].as_str().unwrap(),
                        );
                        if let Some((_, total)) = groups.iter_mut().find(|(k, _)| k == &key) {
                            let new_amt = round2(
                                as_f64_field(total, "amount") + as_f64_field(row, "amount"),
                            );
                            total["amount"] = json!(new_amt);
                            if row["kind"] == "platform" {
                                let new_gross = round2(
                                    as_f64_field(total, "accepted_gross")
                                        + as_f64_field(row, "accepted_gross"),
                                );
                                total["accepted_gross"] = json!(new_gross);
                            }
                        } else {
                            let mut init = row.clone();
                            init["amount"] = json!(round2(as_f64_field(row, "amount")));
                            init["accepted_gross"] = if row["kind"] == "platform" {
                                json!(round2(as_f64_field(row, "accepted_gross")))
                            } else {
                                Value::Null
                            };
                            groups.push((key, init));
                        }
                    }
                    let grouped: Vec<Value> = groups.into_iter().map(|(_, v)| v).collect();
                    assert_json_deep_eq(&Value::Array(grouped), &Value::Array(expected.clone()));
                    if who == &client {
                        assert_json_deep_eq(&Value::Array(input), &Value::Array(expected));
                    }
                }

                let err = rpc_value(
                    &db,
                    &peer_admin,
                    "dashboard_financial_summary",
                    &[SqlArg::from("invalid")],
                    "aal1",
                )
                .await
                .expect_err("expected Unsupported dashboard projection");
                assert!(err.matches("Unsupported dashboard projection"), "{err}");

                let gross = parse_dashboard_finance_val(&Value::Array(
                    rpc_rows(&db, &peer_admin, "dashboard_financial_summary", &[], "aal1")
                        .await?,
                ))?;
                let mut report_currencies: Vec<String> = report
                    .iter()
                    .map(|r| r["currency"].as_str().unwrap().to_owned())
                    .collect::<HashSet<_>>()
                    .into_iter()
                    .collect();
                report_currencies.sort();
                let gross_currencies: Vec<String> = gross
                    .iter()
                    .map(|r| r["currency"].as_str().unwrap().to_owned())
                    .collect();
                assert_eq!(gross_currencies, report_currencies);

                for row in &gross {
                    let currency = row["currency"].as_str().unwrap();
                    let known: Vec<&Value> = report
                        .iter()
                        .filter(|r| {
                            r["currency"].as_str() == Some(currency)
                                && r["claim_id"].as_str().is_some_and(|s| !s.is_empty())
                                && !r["gross_total_amount"].is_null()
                                && !r["platform_total_amount"].is_null()
                        })
                        .collect();
                    let platform_cents: i64 = known
                        .iter()
                        .map(|r| (as_f64_field(r, "platform_total_amount") * 100.0).round() as i64)
                        .sum();
                    let gross_cents: i64 = known
                        .iter()
                        .map(|r| (as_f64_field(r, "gross_total_amount") * 100.0).round() as i64)
                        .sum();
                    assert_json_deep_eq(
                        row,
                        &json!({
                            "kind": "platform",
                            "currency": currency,
                            "amount": (platform_cents as f64) / 100.0,
                            "accepted_gross": (gross_cents as f64) / 100.0,
                            "organisation_id": null,
                            "organisation_name": null,
                        }),
                    );
                }
                assert!(
                    Value::Array(gross).to_string().len() < Value::Array(report).to_string().len()
                );

                for who in [&senior, &lecturer] {
                    let earnings =
                        rpc_rows(&db, who, "finance_earnings", &[SqlArg::Bool(false)], "aal1")
                            .await?;
                    let totals =
                        rpc_rows(&db, who, "dashboard_financial_summary", &[], "aal1").await?;
                    let mut earning_currencies: Vec<String> = earnings
                        .iter()
                        .map(|r| r["currency"].as_str().unwrap().to_owned())
                        .collect::<HashSet<_>>()
                        .into_iter()
                        .collect();
                    earning_currencies.sort();
                    let total_currencies: Vec<String> = totals
                        .iter()
                        .map(|r| r["currency"].as_str().unwrap().to_owned())
                        .collect();
                    assert_eq!(total_currencies, earning_currencies);

                    for row in &totals {
                        let currency = row["currency"].as_str().unwrap();
                        let cents: i64 = earnings
                            .iter()
                            .filter(|r| {
                                r["currency"].as_str() == Some(currency)
                                    && r["stage"].as_str() != Some("review")
                            })
                            .map(|r| (as_f64_field(r, "total_amount") * 100.0).round() as i64)
                            .sum();
                        assert_json_deep_eq(
                            row,
                            &json!({
                                "kind": "lecturer",
                                "currency": currency,
                                "amount": (cents as f64) / 100.0,
                                "accepted_gross": null,
                                "organisation_id": null,
                                "organisation_name": null,
                            }),
                        );
                    }
                }

                let err = db
                    .actor(&management, "select details from public.audit_events")
                    .await
                    .expect_err("expected permission denied for table audit_events");
                assert!(err.matches("permission denied for table audit_events"), "{err}");

                let audit_raw = db
                    .actor(
                        &management,
                        &format!("select public.admin_audit_events(p_search=>{})", q(&aud)),
                    )
                    .await?;
                let audit_json: Value = serde_json::from_str(&audit_raw)?;
                assert!(
                    audit_json["items"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|item| item["resource_id"].as_str() == Some(aud.as_str()))
                );
                assert!(
                    !audit_raw.contains("gross_amount")
                        && !audit_raw.contains("gross_total_amount")
                        && !audit_raw.contains("platform_percent")
                        && !audit_raw.contains("platform_total")
                );

                checks += 1;
                println!(
                    "PASS Spend and assigned-teacher summaries keep original currencies and cross-organisation privacy"
                );
            }

            // Check 12: Legacy net jobs and accepted snapshots receive no fabricated commission or retroactive repricing
            {
                let mut legacy_payload = payload(now, 3, 100.01, "EUR")?;
                let obj = legacy_payload.as_object_mut().unwrap();
                obj.insert("amount".to_owned(), json!(375));
                obj.insert("total_amount".to_owned(), json!(375));
                obj.insert("customer_name".to_owned(), json!("Legacy net customer"));
                obj.insert("terms".to_owned(), json!("Legacy net terms"));
                obj.insert("status".to_owned(), json!("published"));

                let legacy = rpc_value(
                    &db,
                    &admin,
                    "create_job",
                    &[SqlArg::from(legacy_payload.to_string())],
                    "aal1",
                )
                .await?;
                let result = claim(&db, &lecturer, &legacy, Some(1)).await?;
                assert_eq!(result["status"], "confirmed");
                let claim_id = result["claim_id"].as_str().unwrap();
                assert_eq!(
                    db.sql(&format!(
                        "select total_amount from public.job_claims where id='{claim_id}'"
                    ))
                    .await?,
                    "375.00"
                );
                assert_eq!(
                    db.sql(&format!(
                        "select count(*) from private.claim_revenue_ledger where claim_id='{claim_id}'"
                    ))
                    .await?,
                    "0"
                );
                let err = rpc_value(
                    &db,
                    &admin,
                    "set_job_commission",
                    &[
                        SqlArg::from(&legacy),
                        SqlArg::Int(750),
                        SqlArg::Int(750),
                        SqlArg::Null,
                    ],
                    "aal1",
                )
                .await
                .expect_err("expected Only unaccepted error");
                assert!(err.matches("Only unaccepted"), "{err}");

                checks += 1;
                println!(
                    "PASS Legacy net jobs and accepted snapshots receive no fabricated commission or retroactive repricing"
                );
            }

            // Check 13: Administrators can self-claim and require a lecturer grant to invoice
            {
                for (index, who) in [&admin, &peer_admin].into_iter().enumerate() {
                    let id =
                        commission_job(&env, 4 + (index as i64), 400.0, "EUR", None).await?;
                    let before_access = parse_commercial_access(
                        &rpc_value(&db, who, "commercial_access", &[], "aal1").await?,
                    )?;
                    assert_eq!(before_access["can_submit_invoice"], false);
                    let result = claim(&db, who, &id, None).await?;
                    assert_eq!(result["status"], "confirmed");
                    let claim_id = result["claim_id"].as_str().unwrap();

                    db.sql(&format!(
                        "insert into public.user_roles(user_id,role) values ({},'lecturer')",
                        q(who)
                    ))
                    .await?;
                    let after_access = parse_commercial_access(
                        &rpc_value(&db, who, "commercial_access", &[], "aal1").await?,
                    )?;
                    assert_eq!(after_access["can_submit_invoice"], true);

                    let earnings = rpc_rows(&db, who, "finance_earnings", &[], "aal1").await?;
                    assert!(earnings.iter().any(|x| {
                        x["job_id"].as_str() == Some(id.as_str())
                            && (as_f64_field(x, "total_amount") - 124.0).abs() < 1e-9
                    }));

                    let doc = random_uuid();
                    let version = random_uuid();
                    let key = random_uuid();
                    let hash = "1".repeat(64);
                    db.sql(&format!(
                        "insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id) \
                         values('{doc}','{who}','{who}','personal','invoice','Invoice.pdf','application/pdf',100,'clean','{key}');\
                         insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256) \
                         values('{version}','{doc}','{who}','{key}',1,'{who}/{version}','Invoice.pdf','application/pdf',100,'clean','{hash}');\
                         update public.documents set current_version_id='{version}' where id='{doc}'"
                    ))
                    .await?;
                    db.sql(&format!(
                        "update public.assignment_sessions set starts_at=now()-interval '2 days',\
                         ends_at=now()-interval '1 day' where claim_id='{claim_id}'"
                    ))
                    .await?;
                    let invoice = rpc_value(
                        &db,
                        who,
                        "submit_invoice",
                        &[
                            SqlArg::from(format!("OWN-NET-{index}")),
                            SqlArg::from(format!("{{{claim_id}}}")),
                            SqlArg::from(&version),
                            SqlArg::from("2026-11-16"),
                            SqlArg::from("2026-12-16"),
                            SqlArg::from(random_uuid()),
                        ],
                        "aal1",
                    )
                    .await?;
                    let inv_rows = rpc_rows(&db, who, "invoice_records", &[], "aal1").await?;
                    let found_inv = inv_rows
                        .iter()
                        .find(|x| x["id"].as_str() == Some(invoice.as_str()))
                        .expect("submitted invoice in invoice_records");
                    assert_num_eq(as_f64_field(found_inv, "total_amount"), 124.0);
                }
                let mgmt_access: Value = serde_json::from_str(
                    &rpc_value(&db, &management, "commercial_access", &[], "aal1").await?,
                )?;
                assert_eq!(mgmt_access["can_submit_invoice"], false);

                checks += 1;
                println!("PASS Administrators can self-claim and require a lecturer grant to invoice");
            }

            // Check 14: Invoice labels trim/deduplicate for owners and permission finance operations without changing accepted amounts
            {
                let invoice = rpc_rows(&db, &peer_admin, "invoice_records", &[], "aal1")
                    .await?
                    .into_iter()
                    .next()
                    .expect("peerAdmin invoice");
                let invoice_id = invoice["id"].as_str().unwrap();

                rpc_value(
                    &db,
                    &peer_admin,
                    "set_invoice_labels",
                    &[
                        SqlArg::from(invoice_id),
                        SqlArg::from("{ Teaching ,Teaching,Reviewed}"),
                    ],
                    "aal1",
                )
                .await?;
                let updated = rpc_rows(&db, &peer_admin, "invoice_records", &[], "aal1").await?;
                assert_eq!(updated[0]["labels"], json!(["Reviewed", "Teaching"]));

                let err = rpc_value(
                    &db,
                    &senior,
                    "set_invoice_labels",
                    &[SqlArg::from(invoice_id), SqlArg::from("{Foreign}")],
                    "aal1",
                )
                .await
                .expect_err("expected Invoice access error");
                assert!(err.matches("Invoice access"), "{err}");

                rpc_value(
                    &db,
                    &management,
                    "set_invoice_labels",
                    &[SqlArg::from(invoice_id), SqlArg::from("{Finance}")],
                    "aal1",
                )
                .await?;

                rpc_value(
                    &db,
                    &peer_admin,
                    "set_invoice_labels",
                    &[SqlArg::from(invoice_id), SqlArg::from("{}")],
                    "aal1",
                )
                .await?;
                let eleven_labels = format!(
                    "{{{}}}",
                    (0..11)
                        .map(|i| format!("L{i}"))
                        .collect::<Vec<_>>()
                        .join(",")
                );
                let err = rpc_value(
                    &db,
                    &peer_admin,
                    "set_invoice_labels",
                    &[SqlArg::from(invoice_id), SqlArg::from(eleven_labels)],
                    "aal1",
                )
                .await
                .expect_err("expected ten labels error");
                assert!(err.matches("ten labels"), "{err}");

                let err = rpc_value(
                    &db,
                    &peer_admin,
                    "set_invoice_labels",
                    &[SqlArg::from(invoice_id), SqlArg::from(r#"{""}"#)],
                    "aal1",
                )
                .await
                .expect_err("expected ten labels error");
                assert!(err.matches("ten labels"), "{err}");

                let after_labels = rpc_rows(&db, &peer_admin, "invoice_records", &[], "aal1").await?;
                assert_num_eq(as_f64_field(&after_labels[0], "total_amount"), 124.0);

                let err = db
                    .actor(
                        &peer_admin,
                        &format!(
                            "update public.invoices set labels='{{Forged}}' where id='{invoice_id}'"
                        ),
                    )
                    .await
                    .expect_err("expected permission denied");
                assert!(err.matches("permission denied"), "{err}");

                checks += 1;
                println!(
                    "PASS Invoice labels trim/deduplicate for owners and permission finance operations without changing accepted amounts"
                );
            }

            // Check 15: Lecturers need declared expertise and executed contracts, and admin access preserves private messages and calendars
            {
                takeover_lecturer_fixtures(&db, &[&custom_lecturer], true).await?;
                db.sql(&format!(
                    "update public.contracts set status='expired' where user_id='{custom_lecturer}'"
                ))
                .await?;
                let topic = random_uuid();
                db.sql(&format!(
                    "insert into public.topics(id,label_de,label_en,kind) values('{topic}','Fictional lecturer qualification','Fictional lecturer qualification','topic');\
                     insert into public.lecturer_topics(user_id,topic_id) values('{custom_lecturer}','{topic}')"
                ))
                .await?;
                let job8 = commission_job(
                    &env,
                    8,
                    400.0,
                    "EUR",
                    Some(json!({
                        "topic_ids": [topic],
                        "requires_contract": true,
                    })),
                )
                .await?;
                assert_eq!(
                    claim(&db, &custom_lecturer, &job8, None).await?["status"],
                    "prerequisite_missing"
                );
                rpc_value(
                    &db,
                    &admin,
                    "verify_lecturer_topic",
                    &[
                        SqlArg::from(&custom_lecturer),
                        SqlArg::from(&topic),
                        SqlArg::Bool(true),
                        SqlArg::Null,
                    ],
                    "aal1",
                )
                .await?;
                assert_eq!(
                    claim(&db, &custom_lecturer, &job8, None).await?["status"],
                    "prerequisite_missing"
                );

                let doc = random_uuid();
                let version = random_uuid();
                let key = random_uuid();
                let hash = "2".repeat(64);
                db.sql(&format!(
                    "insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id) \
                     values('{doc}','{custom_lecturer}','{admin}','personal','contract','Executed.pdf','application/pdf',100,'clean','{key}');\
                     insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256) \
                     values('{version}','{doc}','{admin}','{key}',1,'{custom_lecturer}/{version}','Executed.pdf','application/pdf',100,'clean','{hash}');\
                     update public.documents set current_version_id='{version}' where id='{doc}'"
                ))
                .await?;
                let effective_from = format_utc_millis(now - 86_400_000)?;
                rpc_value(
                    &db,
                    &admin,
                    "register_executed_contract",
                    &[
                        SqlArg::from(&custom_lecturer),
                        SqlArg::from("Executed lecturer agreement"),
                        SqlArg::from(&version),
                        SqlArg::from(effective_from),
                        SqlArg::Null,
                        SqlArg::from("master"),
                        SqlArg::Null,
                        SqlArg::from(random_uuid()),
                    ],
                    "aal1",
                )
                .await?;
                assert_eq!(
                    claim(&db, &custom_lecturer, &job8, None).await?["status"],
                    "confirmed"
                );

                let dm = rpc_value(
                    &db,
                    &lecturer,
                    "create_dm",
                    &[SqlArg::from(&senior)],
                    "aal1",
                )
                .await?;
                rpc_value(
                    &db,
                    &lecturer,
                    "send_message",
                    &[
                        SqlArg::from(&dm),
                        SqlArg::from("Private peers"),
                        SqlArg::from(random_uuid()),
                        SqlArg::Null,
                    ],
                    "aal1",
                )
                .await?;
                let err = rpc_rows(&db, &peer_admin, "chat_messages", &[SqlArg::from(&dm)], "aal1")
                    .await
                    .expect_err("expected access denied");
                assert!(err.matches("access denied"), "{err}");

                let event = db
                    .actor(
                        &lecturer,
                        &format!(
                            "insert into public.personal_events(user_id,title,starts_at,ends_at) values('{lecturer}','Private peer event','2047-01-01T08:00:00Z','2047-01-01T09:00:00Z') returning id"
                        ),
                    )
                    .await?;
                assert_eq!(
                    db.actor_with_aal(
                        &peer_admin,
                        "aal1",
                        &format!("select count(*) from public.personal_events where id='{event}'")
                    )
                    .await?,
                    "0"
                );

                checks += 1;
                println!(
                    "PASS Lecturers need declared expertise and executed contracts, and admin access preserves private messages and calendars"
                );
            }

            // Check 16: Admin atomic gross creation preserves draft/status and operation retry identity
            {
                let mut body = payload(now, 6, 222.0, "EUR")?;
                let obj = body.as_object_mut().unwrap();
                obj.insert(
                    "customer_name".to_owned(),
                    json!("New fictional inline customer"),
                );
                obj.insert("status".to_owned(), json!("draft"));
                obj.insert("terms".to_owned(), json!("Draft net terms"));
                obj.insert("requires_contract".to_owned(), json!(false));

                let key = random_uuid();
                let id = rpc_value(
                    &db,
                    &peer_admin,
                    "create_commission_job",
                    &[
                        SqlArg::Null,
                        SqlArg::from(body.to_string()),
                        SqlArg::Null,
                        SqlArg::from(&key),
                    ],
                    "aal1",
                )
                .await?;
                assert_eq!(
                    rpc_value(
                        &db,
                        &peer_admin,
                        "create_commission_job",
                        &[
                            SqlArg::Null,
                            SqlArg::from(body.to_string()),
                            SqlArg::Null,
                            SqlArg::from(&key),
                        ],
                        "aal1",
                    )
                    .await?,
                    id
                );
                assert_eq!(
                    db.sql(&format!("select status from public.jobs where id='{id}'"))
                        .await?,
                    "draft"
                );
                let draft_org = db
                    .sql(&format!(
                        "select organisation_id from public.course_runs where id=(select course_run_id from public.jobs where id='{id}')"
                    ))
                    .await?;
                let spend_list =
                    rpc_rows(&db, &peer_admin, "client_spend_summary", &[], "aal1").await?;
                let summary = spend_list
                    .iter()
                    .find(|row| row["organisation_id"].as_str() == Some(draft_org.as_str()))
                    .expect("draftOrg in client_spend_summary");
                assert_num_eq(as_f64_field(summary, "request_count"), 1.0);
                assert_num_eq(
                    as_f64_field(summary, "published_count"),
                    0.0,
                );
                assert_num_eq(as_f64_field(summary, "assigned_count"), 0.0);
                assert_eq!(
                    db.actor(
                        &lecturer,
                        &format!("select count(*) from public.jobs where id='{id}'")
                    )
                    .await?,
                    "0"
                );

                let mut conflicting_body = body.clone();
                conflicting_body["status"] = json!("published");
                let err = rpc_value(
                    &db,
                    &peer_admin,
                    "create_commission_job",
                    &[
                        SqlArg::Null,
                        SqlArg::from(conflicting_body.to_string()),
                        SqlArg::Null,
                        SqlArg::from(&key),
                    ],
                    "aal1",
                )
                .await
                .expect_err("expected idempotency conflict");
                assert!(err.matches("idempotency conflict"), "{err}");

                rpc_value(
                    &db,
                    &peer_admin,
                    "set_job_status",
                    &[SqlArg::from(&id), SqlArg::from("published")],
                    "aal1",
                )
                .await?;
                let spend_list =
                    rpc_rows(&db, &peer_admin, "client_spend_summary", &[], "aal1").await?;
                let summary = spend_list
                    .iter()
                    .find(|row| row["organisation_id"].as_str() == Some(draft_org.as_str()))
                    .expect("draftOrg in client_spend_summary after publish");
                assert_num_eq(as_f64_field(summary, "published_count"), 1.0);

                checks += 1;
                println!(
                    "PASS Admin atomic gross creation preserves draft/status and operation retry identity"
                );
            }

            // Check 17: Client requests and individual compensation preserve CHF
            {
                let submitted =
                    submit_request(&db, &client, &org, &payload(now, 48, 123.45, "CHF")?, None)
                        .await?;
                let reqs = rpc_rows(&db, &client, "client_requests", &[], "aal1").await?;
                let found = reqs
                    .iter()
                    .find(|row| row["id"].as_str() == Some(submitted.as_str()));
                assert_eq!(found.and_then(|r| r["currency"].as_str()), Some("CHF"));

                rpc_value(
                    &db,
                    &admin,
                    "save_lecturer_compensation",
                    &[
                        SqlArg::from(&lecturer),
                        SqlArg::from("daily"),
                        SqlArg::Int(50),
                        SqlArg::Float(123.45),
                        SqlArg::from("CHF"),
                        SqlArg::Int(1),
                    ],
                    "aal1",
                )
                .await?;
                let compensation: Value = serde_json::from_str(
                    &rpc_value(
                        &db,
                        &admin,
                        "lecturer_compensation",
                        &[SqlArg::from(&lecturer)],
                        "aal1",
                    )
                    .await?,
                )?;
                assert_eq!(compensation["currency"], "CHF");

                checks += 1;
                println!("PASS Client requests and individual compensation preserve CHF");
            }

            // Check 18: Membership removal, role removal and suspension revoke existing-token client/gross access
            {
                rpc_value(
                    &db,
                    &admin,
                    "manage_client_organisation",
                    &[SqlArg::from(&client), SqlArg::from(&org), SqlArg::Bool(true)],
                    "aal1",
                )
                .await?;
                assert!(
                    rpc_rows(&db, &client, "client_requests", &[], "aal1")
                        .await?
                        .is_empty()
                );
                assert!(
                    rpc_rows(&db, &client, "client_spend_summary", &[], "aal1")
                        .await?
                        .is_empty()
                );
                assert!(
                    rpc_rows(&db, &client, "dashboard_financial_summary", &[], "aal1")
                        .await?
                        .is_empty()
                );
                let err = submit_request(&db, &client, &org, &payload(now, 9, 100.01, "EUR")?, None)
                    .await
                    .expect_err("expected Organisation access required");
                assert!(err.matches("Organisation access required"), "{err}");

                rpc_value(
                    &db,
                    &admin,
                    "manage_client_organisation",
                    &[SqlArg::from(&client), SqlArg::from(&org), SqlArg::Bool(false)],
                    "aal1",
                )
                .await?;
                db.sql(&format!(
                    "delete from public.user_roles where user_id='{client}' and role='client'"
                ))
                .await?;
                assert!(
                    rpc_rows(&db, &client, "client_requests", &[], "aal1")
                        .await?
                        .is_empty()
                );
                db.sql(&format!(
                    "update public.profiles set active=false where id='{peer_admin}'"
                ))
                .await?;
                assert!(
                    rpc_rows(&db, &peer_admin, "dashboard_financial_summary", &[], "aal1")
                        .await?
                        .is_empty()
                );
                for role in ["anon", "service_role"] {
                    let err = db
                        .sql(&format!(
                            "set role {role};select * from public.dashboard_financial_summary()"
                        ))
                        .await
                        .expect_err("expected permission denied");
                    assert!(err.matches("permission denied"), "{err}");
                }
                let err = rpc_rows(&db, &peer_admin, "commission_report", &[], "aal1")
                    .await
                    .expect_err("expected Gross finance permission");
                assert!(err.matches("Gross finance permission"), "{err}");
                let err = db
                    .sql("set role anon;select public.client_requests()")
                    .await
                    .expect_err("expected permission denied");
                assert!(err.matches("permission denied"), "{err}");

                checks += 1;
                println!(
                    "PASS Membership removal, role removal and suspension revoke existing-token client/gross access"
                );
            }

            println!(
                "\n{checks} commission PostgreSQL checks passed (private gross, client scope, immutable net/revenue and role/concurrency regressions)."
            );
            Ok(())
        },
    )
    .await
    .expect("db_commission failed");
}
