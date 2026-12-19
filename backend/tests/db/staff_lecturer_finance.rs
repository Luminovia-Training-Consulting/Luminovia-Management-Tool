//! Ported from `scripts/staff-lecturer-finance-db-tests.mjs`.
//! Prove individual finance projections, local date boundaries and access in fictional PostgreSQL fixtures.

use std::collections::{BTreeMap, HashSet};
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
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::{random_uuid, repo_root};

struct AssignmentSpec<'a> {
    owner: &'a str,
    currency: &'a str,
    amount: f64,
    from: &'a str,
    until: &'a str,
    status: &'a str,
    gross: Option<f64>,
    title: &'a str,
}

impl<'a> AssignmentSpec<'a> {
    fn new(owner: &'a str, from: &'a str, until: &'a str) -> Self {
        Self {
            owner,
            currency: "EUR",
            amount: 100.25,
            from,
            until,
            status: "confirmed",
            gross: None,
            title: "Fictional assignment",
        }
    }
}

fn json_to_f64(value: &Value) -> f64 {
    if let Some(n) = value.as_f64() {
        return n;
    }
    if let Some(s) = value.as_str() {
        return s.parse::<f64>().expect("numeric string");
    }
    panic!("expected numeric value, got {value}");
}

fn read_money<'a>(bucket: &'a Value, currency: &str) -> &'a Value {
    bucket["currencies"]
        .as_array()
        .expect("currencies array")
        .iter()
        .find(|row| row["currency"].as_str() == Some(currency))
        .expect("currency row present")
}

fn amounts(bucket: &Value, currency: &str) -> [f64; 4] {
    let row = read_money(bucket, currency);
    [
        json_to_f64(&row["confirmed_fee"]),
        json_to_f64(&row["invoiced"]),
        json_to_f64(&row["outstanding"]),
        json_to_f64(&row["paid"]),
    ]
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
    admin: &'a str,
    manager: &'a str,
    lecturer: &'a str,
    other: &'a str,
    first: &'a Value,
    last: &'a Value,
    binary: &'a str,
}

async fn compare_staff(ctx: ProbeContext<'_>) -> Result<(), QaError> {
    let database = ctx.db.database();
    let suffix = database
        .strip_prefix("staff_lecturer_finance_")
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
    let role = format!("reader_{suffix}");
    ctx.db
        .sql(&format!(
            "create role {role} login noinherit nosuperuser nocreatedb nocreaterole noreplication nobypassrls"
        ))
        .await?;

    let inner_res = compare_staff_inner(&ctx, &role, &socket).await;
    let drop_res = ctx.db.sql(&format!("drop role {role}")).await;
    inner_res?;
    drop_res?;
    Ok(())
}

async fn compare_staff_inner(
    ctx: &ProbeContext<'_>,
    role: &str,
    socket: &str,
) -> Result<(), QaError> {
    ctx.db
        .sql(&format!("grant authenticated to {role} with inherit false"))
        .await?;
    let root = repo_root();
    for name in ["dashboard", "forecast", "staff"] {
        let sql_path = root.join(format!("deploy/hostinger/finance/{name}-reader.sql"));
        let source = std::fs::read_to_string(&sql_path)?;
        ctx.db
            .sql(&source.replace(":'finance_reader'", &q(role)))
            .await?;
    }

    let session_ids: BTreeMap<String, String> = [ctx.admin, ctx.manager, ctx.lecturer]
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

        let make_token = |id: &str| -> String {
            let exp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("system clock")
                .as_secs()
                + 120;
            let claims = json!({
                "sub": id,
                "role": "authenticated",
                "aud": "authenticated",
                "session_id": session_ids[id],
                "aal": "aal1",
                "exp": exp,
                "iss": format!("{origin}/auth/v1"),
            });
            let encoded = URL_SAFE_NO_PAD.encode(claims.to_string().as_bytes());
            let bearer = format!("Bearer fixture.{encoded}.{}", random_uuid());
            auth_state
                .sessions
                .lock()
                .expect("stub sessions lock")
                .insert(bearer.clone(), id.to_owned());
            bearer
        };

        let check = |authorization: &str,
                     all: Option<bool>,
                     expected_status: u16,
                     expected_report: Option<&Value>,
                     route: &str,
                     extra: Value| {
            let http = &http;
            let base_url = &base_url;
            let authorization = authorization.to_owned();
            let route = route.to_owned();
            let expected_report = expected_report.cloned();
            async move {
                let mut payload = extra.as_object().cloned().unwrap_or_default();
                if let Some(all_val) = all {
                    payload.insert("p_all".to_owned(), Value::Bool(all_val));
                }
                let resp = http
                    .post(format!("{base_url}/rest/v1/rpc/{route}"))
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
                    assert_eq!(body, expected_report.unwrap_or(Value::Null));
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
                Ok::<(), QaError>(())
            }
        };

        let read = |who: &str, expr: &str| {
            let db = ctx.db;
            let who = who.to_owned();
            let expr = expr.to_owned();
            async move { db.actor_json(&who, &format!("select public.{expr}")).await }
        };

        let period = json!({
            "p_lecturer_id": ctx.lecturer,
            "p_from": "2026-03-29",
            "p_until": "2026-04-02",
        });
        let search = json!({ "p_search": "  100% INStru  " });
        let prefix = "staff_lecturer_finance_";

        for who in [ctx.admin, ctx.manager] {
            let auth = make_token(who);
            let acc = read(
                who,
                &format!("staff_lecturer_finance_accounts({})", q("  100% INStru  ")),
            )
            .await?;
            check(
                &auth,
                None,
                200,
                Some(&acc),
                &format!("{prefix}accounts"),
                search.clone(),
            )
            .await?;
            let rep = read(
                who,
                &format!(
                    "staff_lecturer_finance_report({},'2026-03-29','2026-04-02')",
                    q(ctx.lecturer)
                ),
            )
            .await?;
            check(
                &auth,
                None,
                200,
                Some(&rep),
                &format!("{prefix}report"),
                period.clone(),
            )
            .await?;
            let crs = read(
                who,
                &format!(
                    "staff_lecturer_finance_assignments({},'2026-03-29','2026-04-02')",
                    q(ctx.lecturer)
                ),
            )
            .await?;
            check(
                &auth,
                None,
                200,
                Some(&crs),
                &format!("{prefix}assignments"),
                period.clone(),
            )
            .await?;
        }

        let day = json!({
            "p_lecturer_id": ctx.other,
            "p_from": "2026-04-04",
            "p_until": "2026-04-04",
        });
        let admin_tok = make_token(ctx.admin);
        check(
            &admin_tok,
            None,
            200,
            Some(ctx.first),
            &format!("{prefix}assignments"),
            day.clone(),
        )
        .await?;
        check(
            &admin_tok,
            None,
            200,
            Some(ctx.last),
            &format!("{prefix}assignments"),
            json!({
                "p_lecturer_id": ctx.other,
                "p_from": "2026-04-04",
                "p_until": "2026-04-04",
                "p_after_at": ctx.first["next_cursor"]["at"],
                "p_after_claim_id": ctx.first["next_cursor"]["claim_id"],
            }),
        )
        .await?;

        let lecturer_tok = make_token(ctx.lecturer);
        check(
            &lecturer_tok,
            None,
            403,
            None,
            &format!("{prefix}accounts"),
            search.clone(),
        )
        .await?;
        check(
            &lecturer_tok,
            None,
            403,
            None,
            &format!("{prefix}report"),
            period.clone(),
        )
        .await?;
        check(
            &lecturer_tok,
            None,
            403,
            None,
            &format!("{prefix}assignments"),
            period.clone(),
        )
        .await?;

        check(
            &admin_tok,
            None,
            400,
            None,
            &format!("{prefix}report"),
            json!({
                "p_lecturer_id": ctx.lecturer,
                "p_from": "2026-03-29",
                "p_until": "2030-01-01",
            }),
        )
        .await?;
        check(
            &admin_tok,
            None,
            400,
            None,
            &format!("{prefix}assignments"),
            json!({
                "p_lecturer_id": ctx.other,
                "p_from": "2026-04-04",
                "p_until": "2026-04-04",
                "p_after_at": "2026-01-01T00:00:00Z",
                "p_after_claim_id": ctx.first["next_cursor"]["claim_id"],
            }),
        )
        .await?;

        let manager_token = make_token(ctx.manager);
        let mgr_rep = read(
            ctx.manager,
            &format!(
                "staff_lecturer_finance_report({},'2026-03-29','2026-04-02')",
                q(ctx.lecturer)
            ),
        )
        .await?;
        check(
            &manager_token,
            None,
            200,
            Some(&mgr_rep),
            &format!("{prefix}report"),
            period.clone(),
        )
        .await?;

        ctx.db
            .sql("delete from public.role_permissions where role='management' and permission='finance.manage'")
            .await?;

        check(
            &manager_token,
            None,
            403,
            None,
            &format!("{prefix}report"),
            period.clone(),
        )
        .await?;
        check(
            &manager_token,
            None,
            403,
            None,
            &format!("{prefix}assignments"),
            period.clone(),
        )
        .await?;
        check(
            &manager_token,
            None,
            403,
            None,
            &format!("{prefix}accounts"),
            search.clone(),
        )
        .await?;

        println!("PASS direct lecturer accounts, monthly finance and assignment pages");
        Ok(())
    }
    .await;

    let _ = child.kill().await;
    let _ = child.wait().await;
    auth_task.abort();
    exercise_res
}

#[tokio::test]
async fn db_staff_lecturer_finance() {
    if !qa::require_portal_test_mode("db_staff_lecturer_finance") {
        return;
    }

    with_default_test_database("staff_lecturer_finance", |db| async move {
        let admin = random_uuid();
        let manager = random_uuid();
        let lecturer = random_uuid();
        let other = random_uuid();
        let inactive = random_uuid();
        let customer = random_uuid();
        let organisation = random_uuid();
        let contract = random_uuid();
        let correction = random_uuid();

        let roles = [
            (&admin, "admin"),
            (&manager, "management"),
            (&lecturer, "lecturer"),
            (&other, "senior_lecturer"),
            (&inactive, "lecturer"),
            (&customer, "client"),
        ];
        let lecturer_name = "Fictional 100% Instructor";

        let user_values = roles
            .iter()
            .map(|(id, _)| format!("({},{})", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        let role_values = roles
            .iter()
            .map(|(id, role)| format!("({},{})", q(id), q(role)))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "insert into auth.users(id,email)\n    values {user_values};\n    insert into public.user_roles(user_id,role)\n    values {role_values};\n    update public.profiles set time_zone='Europe/Berlin' where id in ({adm},{mgr});\n    update public.profiles set display_name={lname} where id={lec};\n    update public.profiles set display_name='Fictional 100X Instructor' where id={oth};\n    update public.profiles set active=false,display_name='Fictional inactive instructor' where id={inac};\n    insert into public.organisations(id,name) values ({org},'Fictional analytics customer');\n    insert into public.client_organisation_memberships(user_id,organisation_id)\n    values ({cust},{org});\n    insert into public.contracts(id,user_id,status,effective_from,version)\n    values ({con},{lec},'active','2026-01-01T00:00Z',1);\n    with users as materialized (select gen_random_uuid() id, seq from generate_series(1,51) seq),\n    added as (insert into auth.users(id,email) select id,id||'@example.invalid' from users returning id)\n    insert into public.user_roles(user_id,role) select id,'lecturer' from added;",
            adm = q(&admin),
            mgr = q(&manager),
            lname = q(lecturer_name),
            lec = q(&lecturer),
            oth = q(&other),
            inac = q(&inactive),
            org = q(&organisation),
            cust = q(&customer),
            con = q(&contract),
        ))
        .await?;

        let assignment = |spec: AssignmentSpec<'_>| {
            let db = db.clone();
            let organisation = organisation.clone();
            let job = random_uuid();
            let claim = random_uuid();
            let owner = spec.owner.to_owned();
            let currency = spec.currency.to_owned();
            let amount = spec.amount;
            let from = spec.from.to_owned();
            let until = spec.until.to_owned();
            let status = spec.status.to_owned();
            let gross = spec.gross;
            let title = spec.title.to_owned();
            async move {
                db.sql(&format!(
                    "insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms)\n      values ({j},{t},'Fictional customer','online','filled',{amt},{amt},{cur},'fixed_total','Fictional accepted terms');\n      insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,status,amount,total_amount,currency,rate_unit,terms,terms_version)\n      values ({c},{j},{own},{idk},{st},{amt},{amt},{cur},'fixed_total','Fictional accepted terms',1);\n      insert into public.assignment_sessions(claim_id,lecturer_id,starts_at,ends_at)\n      values ({c},{own},{fr},{un});",
                    j = q(&job),
                    t = q(&title),
                    amt = amount,
                    cur = q(&currency),
                    c = q(&claim),
                    own = q(&owner),
                    idk = q(&random_uuid()),
                    st = q(&status),
                    fr = q(&from),
                    un = q(&until),
                ))
                .await?;
                if let Some(g) = gross {
                    let platform = g - amount;
                    db.sql(&format!(
                        "insert into private.job_commission_offers(job_id,organisation_id,gross_amount,gross_total_amount,platform_percent,platform_total_amount,\n          lecturer_net_amount,lecturer_net_total_amount,currency,pricing_mode)\n        values ({j},{org},{g},{g},50,{plat},{amt},{amt},{cur},'legacy');\n        insert into private.claim_revenue_ledger(claim_id,job_id,organisation_id,lecturer_id,gross_amount,gross_total_amount,platform_percent,platform_total_amount,lecturer_net_amount,lecturer_net_total_amount,currency)\n        values ({c},{j},{org},{own},{g},{g},50,{plat},{amt},{amt},{cur});",
                        j = q(&job),
                        org = q(&organisation),
                        g = g,
                        plat = platform,
                        amt = amount,
                        cur = q(&currency),
                        c = q(&claim),
                        own = q(&owner),
                    ))
                    .await?;
                }
                Ok::<String, QaError>(claim)
            }
        };

        let dst = assignment(AssignmentSpec {
            amount: 75.0,
            title: "Overnight course",
            ..AssignmentSpec::new(&lecturer, "2026-03-28T22:30:00Z", "2026-03-29T01:30:00Z")
        })
        .await?;
        let claim = assignment(AssignmentSpec {
            gross: Some(170.25),
            title: "Cross-month course",
            ..AssignmentSpec::new(&lecturer, "2026-03-31T21:30:00Z", "2026-03-31T22:30:00Z")
        })
        .await?;
        db.sql(&format!(
            "insert into public.assignment_sessions(claim_id,lecturer_id,starts_at,ends_at,released_at)\n    values ({c},{lec},'2026-04-02T21:00:00Z','2026-04-02T21:45:00Z',null),\n      ({c},{lec},'2026-03-29T10:00:00Z','2026-03-29T18:00:00Z',now());",
            c = q(&claim),
            lec = q(&lecturer),
        ))
        .await?;
        assignment(AssignmentSpec {
            currency: "CHF",
            amount: 80.90,
            ..AssignmentSpec::new(&lecturer, "2026-04-01T09:00:00Z", "2026-04-01T10:00:00Z")
        })
        .await?;
        assignment(AssignmentSpec::new(
            &lecturer,
            "2026-04-02T22:00:00Z",
            "2026-04-02T23:00:00Z",
        ))
        .await?;
        assignment(AssignmentSpec {
            status: "cancelled",
            ..AssignmentSpec::new(&lecturer, "2026-04-01T12:00:00Z", "2026-04-01T13:00:00Z")
        })
        .await?;
        assignment(AssignmentSpec {
            gross: Some(999.0),
            ..AssignmentSpec::new(&other, "2026-04-01T09:00:00Z", "2026-04-01T10:00:00Z")
        })
        .await?;

        let invoice = |issued: &str, amount: f64, status: &str, owner: &str, currency: &str| {
            let db = db.clone();
            let id = random_uuid();
            let document = random_uuid();
            let version = random_uuid();
            let issued = issued.to_owned();
            let status = status.to_owned();
            let owner = owner.to_owned();
            let currency = currency.to_owned();
            async move {
                let obj_path = format!("{owner}/{version}");
                db.sql(&format!(
                    "insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)\n      values ({doc},{own},{own},'personal','invoice','Fictional invoice.pdf','application/pdf',100,'clean',{k1});\n      insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,sha256,status)\n      values ({ver},{doc},{own},{k2},1,{obj},'Fictional invoice.pdf','application/pdf',100,{sha},'clean');\n      insert into public.invoices(id,user_id,number,issued_on,due_on,currency,total_amount,document_version_id,status,client_id)\n      values ({inv},{own},{inv},{iss},'2026-04-30',{cur},{amt},{ver},{st},{k3});",
                    doc = q(&document),
                    own = q(&owner),
                    k1 = q(&random_uuid()),
                    ver = q(&version),
                    k2 = q(&random_uuid()),
                    obj = q(&obj_path),
                    sha = q(&"b".repeat(64)),
                    inv = q(&id),
                    iss = q(&issued),
                    cur = q(&currency),
                    amt = amount,
                    st = q(&status),
                    k3 = q(&random_uuid()),
                ))
                .await?;
                Ok::<String, QaError>(id)
            }
        };

        let pay = |id: &str, amount: f64, time: &str, currency: &str, voided: bool| {
            let db = db.clone();
            let admin = admin.clone();
            let payment = random_uuid();
            let id = id.to_owned();
            let time = time.to_owned();
            let currency = currency.to_owned();
            async move {
                let void_cols = if voided {
                    format!("now(),{}", q(&admin))
                } else {
                    "null,null".to_owned()
                };
                db.sql(&format!(
                    "insert into public.payment_records(id,invoice_id,amount,currency,paid_at,recorded_by,client_id,voided_at,voided_by)\n      values ({p},{inv},{amt},{cur},{tm},{adm},{k},\n        {void_cols});",
                    p = q(&payment),
                    inv = q(&id),
                    amt = amount,
                    cur = q(&currency),
                    tm = q(&time),
                    adm = q(&admin),
                    k = q(&random_uuid()),
                ))
                .await?;
                Ok::<String, QaError>(payment)
            }
        };

        let approved = invoice("2026-03-31", 100.0, "approved", &lecturer, "EUR").await?;
        let payment = pay(&approved, 40.0, "2026-03-31T21:00:00Z", "EUR", false).await?;
        pay(&approved, 10.0, "2026-04-02T22:00:00Z", "EUR", false).await?;
        pay(&approved, 7.0, "2026-04-01T10:00:00Z", "EUR", true).await?;
        let carryover = invoice("2026-03-20", 20.0, "approved", &lecturer, "EUR").await?;
        pay(&carryover, 12.0, "2026-04-01T12:00:00Z", "EUR", false).await?;
        let settled = invoice("2026-04-01", 18.0, "paid", &lecturer, "EUR").await?;
        pay(&settled, 18.0, "2026-04-01T12:00:00Z", "EUR", false).await?;
        invoice("2026-04-01", 55.0, "rejected", &lecturer, "EUR").await?;
        invoice("2026-04-01", 58.0, "cancelled", &lecturer, "EUR").await?;
        invoice("2026-04-02", 80.0, "submitted", &lecturer, "CHF").await?;
        let foreign = invoice("2026-04-01", 140.0, "paid", &other, "EUR").await?;
        pay(&foreign, 140.0, "2026-04-01T12:00:00Z", "EUR", false).await?;

        db.sql(&format!(
            "insert into private.invoice_series_corrections(id,claim_id,contract_id,contract_version,currency,reviewed_total,credited,credited_payment_ids,basis,due_on,note,proposed_by,client_id,responded_at,accepted)\n    values ({cor},{c},{con},1,'EUR',35,40,array[{pay_id}::uuid],'{{}}','2026-04-30','Fictional accepted correction',{adm},{k1},'2026-04-01T10:00Z',true);\n    insert into private.invoice_series_repayments(correction_id,amount,received_on,reference,recorded_by,client_id,voided_at,voided_by,void_note)\n    values ({cor},3,'2026-04-02','Fictional repayment',{adm},{k2},null,null,null),\n      ({cor},1,'2026-04-02','Fictional reversed repayment',{adm},{k3},now(),{adm},'Fictional void reason');",
            cor = q(&correction),
            c = q(&claim),
            con = q(&contract),
            pay_id = q(&payment),
            adm = q(&admin),
            k1 = q(&random_uuid()),
            k2 = q(&random_uuid()),
            k3 = q(&random_uuid()),
        ))
        .await?;

        let read = |who: &str, expression: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let stmt = format!("select public.{expression}");
            async move { db.actor_json(&who, &stmt).await }
        };
        let accounts = |who: &str, search: &str| {
            read(who, &format!("staff_lecturer_finance_accounts({})", q(search)))
        };
        let report = |who: &str, from: &str, until: &str, id: &str| {
            read(
                who,
                &format!(
                    "staff_lecturer_finance_report({},{},{})",
                    q(id),
                    q(from),
                    q(until)
                ),
            )
        };
        let courses = |who: &str, from: &str, until: &str, id: &str, cursor: Option<(&str, &str)>| {
            let after = match cursor {
                Some((at, claim_id)) => format!(",{},{}", q(at), q(claim_id)),
                None => String::new(),
            };
            read(
                who,
                &format!(
                    "staff_lecturer_finance_assignments({},{},{}{after})",
                    q(id),
                    q(from),
                    q(until)
                ),
            )
        };

        for who in [&lecturer, &other, &customer] {
            for res in [
                accounts(who, "").await,
                report(who, "2026-03-29", "2026-04-02", &lecturer).await,
                courses(who, "2026-03-29", "2026-04-02", &lecturer, None).await,
            ] {
                let err = res.expect_err("expected 42501");
                assert!(err.matches("42501"), "expected 42501, got {err}");
            }
        }

        let err = accounts(&admin, &"x".repeat(101))
            .await
            .expect_err("expected 22023");
        assert!(err.matches("22023"), "expected 22023, got {err}");

        for res in [
            report(&admin, "2026-04-02", "2026-04-01", &lecturer).await,
            report(&admin, "2026-01-01", "2028-01-02", &lecturer).await,
            report(&admin, "2026-03-29", "2026-04-02", &inactive).await,
            report(&admin, "2026-03-29", "2026-04-02", &admin).await,
        ] {
            let err = res.expect_err("expected 22023");
            assert!(err.matches("22023"), "expected 22023, got {err}");
        }

        assert_eq!(
            accounts(&manager, "").await?.as_array().unwrap().len(),
            50
        );
        assert_eq!(
            accounts(&admin, "  100% INStru  ").await?,
            json!([{ "id": lecturer, "display_name": lecturer_name }])
        );

        for expression in [
            format!("staff_lecturer_finance_accounts({})", q(lecturer_name)),
            format!(
                "staff_lecturer_finance_report({},'2026-03-29','2026-04-02')",
                q(&lecturer)
            ),
        ] {
            for method in ["GET", "HEAD"] {
                let err = db
                    .actor(
                        &admin,
                        &format!(
                            "set local request.method={};\n        select public.{expression}",
                            q(method)
                        ),
                    )
                    .await
                    .expect_err("expected PT405");
                assert!(err.matches("PT405"), "expected PT405, got {err}");
            }
            db.actor(
                &admin,
                &format!("set local request.method='POST'; select public.{expression}"),
            )
            .await?;
        }

        let summary = report(&admin, "2026-03-29", "2026-04-02", &lecturer).await?;
        assert_eq!(
            summary["lecturer"],
            json!({ "id": lecturer, "display_name": lecturer_name })
        );
        assert_eq!(summary["time_zone"], "Europe/Berlin");
        assert_eq!(summary["can_gross"], true);
        let months = summary["months"].as_array().expect("months array");
        let month_tuples: Vec<(&str, i64, i64, i64)> = months
            .iter()
            .map(|m| {
                (
                    m["month"].as_str().unwrap(),
                    m["assignments"].as_i64().unwrap(),
                    m["sessions"].as_i64().unwrap(),
                    m["teaching_minutes"]
                        .as_i64()
                        .or_else(|| {
                            m["teaching_minutes"]
                                .as_f64()
                                .filter(|v| v.is_finite() && v.fract() == 0.0)
                                .map(|v| v as i64)
                        })
                        .unwrap(),
                )
            })
            .collect();
        assert_eq!(
            month_tuples,
            vec![("2026-03-01", 1, 1, 180), ("2026-04-01", 1, 2, 135)]
        );
        let totals = &summary["totals"];
        assert_eq!(
            [
                totals["assignments"].as_i64().unwrap(),
                totals["sessions"].as_i64().unwrap(),
                totals["teaching_minutes"]
                    .as_i64()
                    .or_else(|| {
                        totals["teaching_minutes"]
                            .as_f64()
                            .filter(|v| v.is_finite() && v.fract() == 0.0)
                            .map(|v| v as i64)
                    })
                    .unwrap(),
            ],
            [2, 3, 315]
        );
        let total_currencies: Vec<&str> = totals["currencies"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["currency"].as_str().unwrap())
            .collect();
        assert_eq!(total_currencies, vec!["CHF", "EUR"]);
        assert_eq!(amounts(totals, "EUR"), [100.25, 118.0, 50.0, 67.0]);
        assert_eq!(amounts(totals, "CHF"), [80.9, 80.0, 80.0, 0.0]);
        assert_eq!(amounts(&months[0], "EUR"), [100.25, 100.0, 50.0, 40.0]);
        assert_eq!(amounts(&months[1], "EUR"), [0.0, 18.0, 0.0, 27.0]);
        assert_eq!(read_money(totals, "EUR")["confirmed_fee"], "100.25");
        assert_eq!(read_money(totals, "EUR")["gross"], "170.25");
        assert_eq!(read_money(totals, "EUR")["platform"], "70.00");
        assert_eq!(read_money(totals, "EUR")["invoice_count"], 2);
        assert_eq!(read_money(totals, "CHF")["missing_gross"], 1);
        assert_eq!(read_money(totals, "CHF")["gross"], Value::Null);

        let single_day = report(&admin, "2026-04-02", "2026-04-02", &lecturer).await?;
        assert_eq!(single_day["totals"]["teaching_minutes"].as_f64(), Some(45.0));
        assert_eq!(amounts(&single_day["totals"], "EUR"), [0.0, 0.0, 0.0, -3.0]);
        assert_eq!(amounts(&single_day["totals"], "CHF"), [0.0, 80.0, 80.0, 0.0]);

        for (from, until) in [
            ("2030-10-26T21:59:00Z", "2030-10-26T22:00:00Z"),
            ("2030-10-27T00:30:00Z", "2030-10-27T02:30:00Z"),
            ("2030-10-27T23:00:00Z", "2030-10-27T23:01:00Z"),
        ] {
            assignment(AssignmentSpec::new(&other, from, until)).await?;
        }
        let fallback_day = report(&admin, "2030-10-27", "2030-10-27", &other).await?;
        let fb_totals = &fallback_day["totals"];
        assert_eq!(
            [
                fb_totals["assignments"].as_i64().unwrap(),
                fb_totals["sessions"].as_i64().unwrap(),
                fb_totals["teaching_minutes"]
                    .as_i64()
                    .or_else(|| {
                        fb_totals["teaching_minutes"]
                            .as_f64()
                            .filter(|v| v.is_finite() && v.fract() == 0.0)
                            .map(|v| v as i64)
                    })
                    .unwrap(),
            ],
            [1, 1, 120]
        );

        let range = courses(&admin, "2026-03-29", "2026-04-02", &lecturer, None).await?;
        assert_eq!(range["summary"]["assignments"], 3);
        assert_eq!(range["summary"]["completed"], 3);
        assert_eq!(range["next_cursor"], Value::Null);
        let range_items = range["items"].as_array().unwrap();
        let item_tuples: Vec<(&str, &str, i64)> = range_items
            .iter()
            .map(|item| {
                (
                    item["title"].as_str().unwrap(),
                    item["currency"].as_str().unwrap(),
                    item["sessions"].as_i64().unwrap(),
                )
            })
            .collect();
        assert_eq!(
            item_tuples,
            vec![
                ("Overnight course", "EUR", 1),
                ("Cross-month course", "EUR", 2),
                ("Fictional assignment", "CHF", 1),
            ]
        );
        assert_eq!(range_items[0]["claim_id"], dst);
        assert_eq!(range_items[0]["teaching_minutes"].as_f64(), Some(150.0));
        assert_eq!(range_items[0]["fee_in_period"], false);
        let summary_currencies: Vec<(&str, &str, i64)> = range["summary"]["currencies"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| {
                (
                    row["currency"].as_str().unwrap(),
                    row["confirmed_fee"].as_str().unwrap(),
                    row["missing_gross"].as_i64().unwrap(),
                )
            })
            .collect();
        assert_eq!(
            summary_currencies,
            vec![("CHF", "80.90", 1), ("EUR", "175.25", 1)]
        );

        let detail_page = courses(&admin, "2026-04-02", "2026-04-02", &lecturer, None).await?;
        let detail = detail_page["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["claim_id"].as_str() == Some(claim.as_str()))
            .expect("detail item present");
        assert_eq!(detail["title"], "Cross-month course");
        assert_eq!(detail["starts_at"], "2026-03-31T21:30:00+00:00");
        assert_eq!(detail["ends_at"], "2026-04-02T21:45:00+00:00");
        assert_eq!(detail["sessions"], json!(1));
        assert_eq!(detail["teaching_minutes"].as_f64(), Some(45.0));
        assert_eq!(detail["fee_in_period"], json!(false));
        assert_eq!(
            [
                detail["confirmed_fee"].as_str().unwrap(),
                detail["gross"].as_str().unwrap(),
                detail["platform"].as_str().unwrap(),
            ],
            ["100.25", "170.25", "70.00"]
        );

        let no_courses = courses(&admin, "2026-05-01", "2026-05-01", &lecturer, None).await?;
        assert_eq!(no_courses["can_gross"], true);
        assert_eq!(no_courses["items"], json!([]));
        assert_eq!(
            no_courses["summary"],
            json!({ "assignments": 0, "upcoming": 0, "in_progress": 0, "completed": 0, "currencies": [] })
        );

        let err = read(
            &admin,
            &format!(
                "staff_lecturer_finance_assignments({},'2026-04-02','2026-04-02',now(),null)",
                q(&lecturer)
            ),
        )
        .await
        .expect_err("expected 22023");
        assert!(err.matches("22023"), "expected 22023, got {err}");

        let err = db
            .actor(
                &admin,
                &format!(
                    "set local request.method='GET';\n    select public.staff_lecturer_finance_assignments({},'2026-04-02','2026-04-02')",
                    q(&lecturer)
                ),
            )
            .await
            .expect_err("expected PT405");
        assert!(err.matches("PT405"), "expected PT405, got {err}");

        db.sql(&format!(
            "with fixtures as materialized (\n      select gen_random_uuid() job_id,number from generate_series(1,62) number\n    ), jobs as (\n      insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms)\n      select job_id,'Course '||number,'Fictional customer','online','filled',1,1,'EUR','fixed_total','Fictional accepted terms' from fixtures\n      returning id\n    ), claims as (\n      insert into public.job_claims(job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version)\n      select id,{oth},gen_random_uuid(),1,1,'EUR','fixed_total','Fictional accepted terms',1 from jobs returning id,job_id\n    )\n    insert into public.assignment_sessions(claim_id,lecturer_id,starts_at,ends_at)\n    select c.id,{oth},'2026-04-04T08:00:00Z'::timestamptz + make_interval(mins => f.number*5),\n      '2026-04-04T08:00:00Z'::timestamptz + make_interval(mins => f.number*5+5)\n    from claims c join fixtures f on f.job_id = c.job_id;",
            oth = q(&other),
        ))
        .await?;

        let first = courses(&admin, "2026-04-04", "2026-04-04", &other, None).await?;
        let first_items = first["items"].as_array().unwrap();
        assert_eq!(first_items.len(), 60);
        assert_eq!(first["summary"]["assignments"], 62);
        assert_eq!(first["summary"]["currencies"][0]["confirmed_fee"], "62.00");
        let last_first = first_items.last().expect("non-empty first page");
        assert_eq!(
            first["next_cursor"],
            json!({ "at": last_first["starts_at"], "claim_id": last_first["claim_id"] })
        );
        let cursor_at = first["next_cursor"]["at"].as_str().unwrap();
        let cursor_claim_id = first["next_cursor"]["claim_id"].as_str().unwrap();
        let last = courses(
            &admin,
            "2026-04-04",
            "2026-04-04",
            &other,
            Some((cursor_at, cursor_claim_id)),
        )
        .await?;
        let last_items = last["items"].as_array().unwrap();
        let last_titles: Vec<&str> = last_items
            .iter()
            .map(|item| item["title"].as_str().unwrap())
            .collect();
        assert_eq!(last_titles, vec!["Course 61", "Course 62"]);
        assert_eq!(
            [last["next_cursor"].clone(), last["summary"].clone()],
            [Value::Null, Value::Null]
        );
        let unique_claims: HashSet<&str> = first_items
            .iter()
            .chain(last_items.iter())
            .map(|item| item["claim_id"].as_str().unwrap())
            .collect();
        assert_eq!(unique_claims.len(), 62);

        let retained = invoice("2026-04-01", 31.50, "approved", &inactive, "EUR").await?;
        pay(&retained, 9.50, "2026-04-02T10:00:00Z", "EUR", false).await?;
        assert_eq!(
            accounts(&admin, "inactive instructor").await?,
            json!([{ "id": inactive, "display_name": "Fictional inactive instructor" }])
        );
        let inactive_report = report(&admin, "2026-03-29", "2026-04-02", &inactive).await?;
        assert_eq!(
            amounts(&inactive_report["totals"], "EUR"),
            [0.0, 31.5, 22.0, 9.5]
        );
        let err = report(&inactive, "2026-03-29", "2026-04-02", &inactive)
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        db.sql(&format!(
            "delete from public.user_roles where user_id={} and role='senior_lecturer'",
            q(&other)
        ))
        .await?;
        assert_eq!(
            accounts(&admin, "100X Instructor").await?,
            json!([{ "id": other, "display_name": "Fictional 100X Instructor" }])
        );
        assert_eq!(
            report(&admin, "2026-03-29", "2026-04-02", &other).await?["totals"]["assignments"],
            1
        );

        let manager_summary = report(&manager, "2026-03-29", "2026-04-02", &lecturer).await?;
        assert_eq!(manager_summary["can_gross"], false);
        let mut buckets = vec![manager_summary["totals"].clone()];
        buckets.extend(manager_summary["months"].as_array().unwrap().iter().cloned());
        for bucket in buckets {
            for row in bucket["currencies"].as_array().unwrap() {
                assert_eq!(
                    [
                        row["gross"].clone(),
                        row["platform"].clone(),
                        row["missing_gross"].clone(),
                    ],
                    [Value::Null, Value::Null, Value::Null]
                );
            }
        }
        assert_eq!(
            amounts(&manager_summary["totals"], "EUR"),
            [100.25, 118.0, 50.0, 67.0]
        );

        let amendment = random_uuid();
        let original =
            q(r#"{"amount":100.25,"total_amount":100.25,"currency":"EUR","rate_unit":"fixed_total"}"#);
        let accepted =
            q(r#"{"amount":124.50,"total_amount":124.50,"currency":"EUR","rate_unit":"fixed_total"}"#);
        let claims_json = json!({ "sub": admin, "role": "authenticated", "aal": "aal1" }).to_string();
        db.sql(&format!(
            "set request.jwt.claims={claims};\n    insert into private.assignment_change_requests(id,claim_id,requester_id,lecturer_id,reason,status,original,proposed,source_hash)\n    values ({amd},{c},{adm},{lec},'Fictional consented amendment','applied',\n      {orig},{acc},'fixture');\n    insert into private.assignment_amendments(claim_id,change_id,version,original,accepted,manager_id,lecturer_id)\n    values ({c},{amd},1,{orig},{acc},{adm},{lec});",
            claims = q(&claims_json),
            amd = q(&amendment),
            c = q(&claim),
            adm = q(&admin),
            lec = q(&lecturer),
            orig = original,
            acc = accepted,
        ))
        .await?;

        let amended_report = courses(&admin, "2026-04-02", "2026-04-02", &lecturer, None).await?;
        let amended = amended_report["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["claim_id"].as_str() == Some(claim.as_str()))
            .expect("amended item present");
        let amended_details = [
            amended["confirmed_fee"].as_str().unwrap(),
            amended["gross"].as_str().unwrap(),
            amended["platform"].as_str().unwrap(),
        ];
        let commission_amounts = db
            .actor_json(
                &admin,
                &format!(
                    "select jsonb_build_array(lecturer_net_total_amount::text,\n    gross_total_amount::text,platform_total_amount::text) from public.commission_report(null) where claim_id={};",
                    q(&claim)
                ),
            )
            .await?;
        assert_eq!(amended_details, ["124.50", "170.25", "45.75"]);
        assert_eq!(
            json!([amended_details[0], amended_details[1], amended_details[2]]),
            commission_amounts
        );

        let amended_monthly_report = report(&admin, "2026-03-29", "2026-04-02", &lecturer).await?;
        let amended_monthly = read_money(&amended_monthly_report["totals"], "EUR");
        assert_eq!(
            [
                amended_monthly["confirmed_fee"].as_str().unwrap(),
                amended_monthly["gross"].as_str().unwrap(),
                amended_monthly["platform"].as_str().unwrap(),
            ],
            ["124.50", "170.25", "45.75"]
        );

        let dashboard_rows = db
            .actor_json(
                &admin,
                "select coalesce(jsonb_agg(row order by currency),'[]')\n    from public.dashboard_financial_summary() row",
            )
            .await?;
        let dashboard_tuples: Vec<(&str, f64, f64)> = dashboard_rows
            .as_array()
            .unwrap()
            .iter()
            .map(|row| {
                (
                    row["currency"].as_str().unwrap(),
                    json_to_f64(&row["amount"]),
                    json_to_f64(&row["accepted_gross"]),
                )
            })
            .collect();
        assert_eq!(
            dashboard_tuples,
            vec![("CHF", 0.0, 0.0), ("EUR", 944.50, 1169.25)]
        );

        let commission_by_job = |job: &str| {
            let db = db.clone();
            let admin = admin.clone();
            let stmt = format!(
                "select coalesce(jsonb_agg(row order by claim_id),'[]') from public.job_commission_report({}) row",
                q(job)
            );
            async move { db.actor_json(&admin, &stmt).await }
        };
        let amended_job = amended["job_id"].as_str().unwrap();
        let amended_prices = commission_by_job(amended_job).await?;
        let amended_price = &amended_prices.as_array().unwrap()[0];
        let amended_nums: Vec<f64> = amended_details
            .iter()
            .map(|s| s.parse::<f64>().unwrap())
            .collect();
        assert_eq!(
            vec![
                json_to_f64(&amended_price["lecturer_net_total_amount"]),
                json_to_f64(&amended_price["gross_total_amount"]),
                json_to_f64(&amended_price["platform_total_amount"]),
            ],
            amended_nums
        );

        let legacy_job = db
            .sql(&format!(
                "select job_id from public.job_claims where id={}",
                q(&dst)
            ))
            .await?;
        let legacy_prices = commission_by_job(&legacy_job).await?;
        let legacy_price = &legacy_prices.as_array().unwrap()[0];
        assert_eq!(legacy_price["claim_id"], dst);
        assert_eq!(json_to_f64(&legacy_price["lecturer_net_total_amount"]), 75.0);
        assert_eq!(legacy_price["gross_total_amount"], Value::Null);
        assert_eq!(legacy_price["platform_total_amount"], Value::Null);
        assert_eq!(legacy_price["pricing_model"], "legacy_net");

        assert_eq!(read_money(&amended_report["summary"], "EUR")["platform"], "45.75");
        assert_eq!(
            db.sql(&format!(
                "select total_amount from public.job_claims where id={}",
                q(&claim)
            ))
            .await?,
            "100.25"
        );

        db.sql("delete from public.role_permissions where role='management' and permission='jobs.manage'")
            .await?;
        let manager_courses = courses(&manager, "2026-03-29", "2026-04-02", &lecturer, None).await?;
        assert_eq!(manager_courses["can_gross"], false);
        for item in manager_courses["items"].as_array().unwrap() {
            assert_eq!(
                [
                    item["job_id"].clone(),
                    item["gross"].clone(),
                    item["platform"].clone(),
                ],
                [Value::Null, Value::Null, Value::Null]
            );
            assert!(
                item["title"]
                    .as_str()
                    .is_some_and(|title| !title.is_empty())
            );
        }
        for row in manager_courses["summary"]["currencies"].as_array().unwrap() {
            assert_eq!(
                [
                    row["gross"].clone(),
                    row["platform"].clone(),
                    row["missing_gross"].clone(),
                ],
                [Value::Null, Value::Null, Value::Null]
            );
        }

        if let Ok(binary) = std::env::var("PORTAL_INVOICE_HTTP_PROBE")
            && !binary.is_empty()
        {
            compare_staff(ProbeContext {
                db: &db,
                admin: &admin,
                manager: &manager,
                lecturer: &lecturer,
                other: &other,
                first: &first,
                last: &last,
                binary: &binary,
            })
            .await?;
        }

        db.sql("delete from public.role_permissions where role='management' and permission='finance.manage'")
            .await?;
        for res in [
            accounts(&manager, "").await,
            report(&manager, "2026-03-29", "2026-04-02", &lecturer).await,
            courses(&manager, "2026-03-29", "2026-04-02", &lecturer, None).await,
        ] {
            let err = res.expect_err("expected 42501");
            assert!(err.matches("42501"), "expected 42501, got {err}");
        }

        db.sql(&format!(
            "update public.profiles set active=false where id={}",
            q(&admin)
        ))
        .await?;
        for res in [
            accounts(&admin, "").await,
            report(&admin, "2026-03-29", "2026-04-02", &lecturer).await,
        ] {
            let err = res.expect_err("expected 42501");
            assert!(err.matches("42501"), "expected 42501, got {err}");
        }

        assert_eq!(
            db.sql(
                "select has_function_privilege('anon','public.staff_lecturer_finance_report(uuid,date,date)','EXECUTE')\n    or has_function_privilege('service_role','public.staff_lecturer_finance_accounts(text)','EXECUTE')\n    or has_function_privilege('anon','public.staff_lecturer_finance_assignments(uuid,date,date,timestamptz,uuid)','EXECUTE')\n    or has_function_privilege('service_role','public.staff_lecturer_finance_assignments(uuid,date,date,timestamptz,uuid)','EXECUTE')",
            )
            .await?,
            "f"
        );

        println!("PASS Individual lecturer finance authority, original currency, effective dates, exact fees, invoices and net cash.");
        Ok(())
    })
    .await
    .expect("db_staff_lecturer_finance failed");
}
