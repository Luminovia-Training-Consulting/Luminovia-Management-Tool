//! Ported from `scripts/lecturer-invoice-history-db-tests.mjs` and
//! `scripts/testing/invoice-http-fixture.mjs`.
//! Exercises the additive invoice history contract against disposable PostgreSQL data only.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::process::Stdio;
use std::str::FromStr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::IntoResponse;
use axum::routing::any;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use jiff::civil::Date;
use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;
use tokio::net::TcpListener;
use tokio::process::Command;
use tokio::time::sleep;

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{
    TestDatabase, TestDatabaseOptions, q, with_default_test_database, with_test_database,
};
use crate::qa::util::{collect_utf8, random_uuid, repo_root};

fn comparable(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut out = serde_json::Map::with_capacity(map.len());
            for (key, val) in map {
                if matches!(key.as_str(), "invoiced" | "outstanding" | "paid") {
                    let num = json_as_f64(val).unwrap_or(0.0);
                    out.insert(key.clone(), Value::String(format!("{num:.2}")));
                } else {
                    out.insert(key.clone(), comparable(val));
                }
            }
            Value::Object(out)
        }
        Value::Array(arr) => Value::Array(arr.iter().map(comparable).collect()),
        other => other.clone(),
    }
}

fn json_as_f64(val: &Value) -> Option<f64> {
    match val {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.parse::<f64>().ok(),
        _ => None,
    }
}

/// Ported from `src/features/commercial/invoice-due.ts`: `dateOrdinal`.
fn date_ordinal(value: &str) -> Option<i64> {
    let bytes = value.as_bytes();
    if bytes.len() != 10
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || !bytes[..4].iter().all(u8::is_ascii_digit)
        || !bytes[5..7].iter().all(u8::is_ascii_digit)
        || !bytes[8..10].iter().all(u8::is_ascii_digit)
        || value.starts_with("0000-")
    {
        return None;
    }
    let date = Date::from_str(value).ok()?;
    let epoch = Date::constant(1970, 1, 1);
    Some(i64::from((date - epoch).get_days()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum InvoiceDueState {
    Overdue = 0,
    DueSoon = 1,
    HalfTerm = 2,
    Early = 3,
    Paid = 4,
    Inactive = 5,
}

/// Ported from `src/features/commercial/invoice-due.ts`: `invoiceDueState`.
fn invoice_due_state(invoice: &Value, today: &str) -> InvoiceDueState {
    let status = invoice["status"].as_str().unwrap_or("");
    if status == "cancelled" || status == "rejected" {
        return InvoiceDueState::Inactive;
    }
    let total_cents =
        ((json_as_f64(&invoice["total_amount"]).unwrap_or(0.0) * 100.0).round() as i64).max(0);
    let paid_cents =
        ((json_as_f64(&invoice["paid_amount"]).unwrap_or(0.0) * 100.0).round() as i64).max(0);
    if status == "paid" || (total_cents > 0 && paid_cents >= total_cents) {
        return InvoiceDueState::Paid;
    }
    let Some(issue_ordinal) = invoice["issued_on"].as_str().and_then(date_ordinal) else {
        return InvoiceDueState::Inactive;
    };
    let Some(due_ordinal) = invoice["due_on"].as_str().and_then(date_ordinal) else {
        return InvoiceDueState::Inactive;
    };
    let Some(today_ordinal) = date_ordinal(today) else {
        return InvoiceDueState::Inactive;
    };
    if today_ordinal > due_ordinal {
        return InvoiceDueState::Overdue;
    }
    if due_ordinal - today_ordinal <= 7 {
        return InvoiceDueState::DueSoon;
    }
    let term_days = due_ordinal - issue_ordinal;
    let elapsed_days = today_ordinal - issue_ordinal;
    if term_days > 0 && elapsed_days * 2 >= term_days {
        InvoiceDueState::HalfTerm
    } else {
        InvoiceDueState::Early
    }
}

/// Ported from `src/features/commercial/invoice-due.ts`: `compareDueDates`.
fn compare_due_dates(a: &str, b: &str) -> Ordering {
    if a == b {
        return Ordering::Equal;
    }
    if a == "-infinity" || b == "infinity" {
        return Ordering::Less;
    }
    if b == "-infinity" || a == "infinity" {
        return Ordering::Greater;
    }
    a.cmp(b)
}

/// Ported from `src/features/commercial/invoice-due.ts`: `invoicesDueFirst`.
fn invoices_due_first(rows: &[Value], today: &str) -> Vec<Value> {
    let mut indexed: Vec<(usize, InvoiceDueState, &Value)> = rows
        .iter()
        .enumerate()
        .map(|(index, invoice)| (index, invoice_due_state(invoice, today), invoice))
        .collect();
    indexed.sort_by(|left, right| {
        (left.1 as u8)
            .cmp(&(right.1 as u8))
            .then_with(|| {
                let a = left.2["due_on"].as_str().unwrap_or("");
                let b = right.2["due_on"].as_str().unwrap_or("");
                compare_due_dates(a, b)
            })
            .then_with(|| left.0.cmp(&right.0))
    });
    indexed
        .into_iter()
        .map(|(_, _, invoice)| invoice.clone())
        .collect()
}

fn item_ids(rows: &[Value]) -> Vec<String> {
    rows.iter()
        .map(|row| row["id"].as_str().unwrap_or("").to_owned())
        .collect()
}

fn is_yyyy_mm(month: &str) -> bool {
    let b = month.as_bytes();
    b.len() == 7
        && b[4] == b'-'
        && b[..4].iter().all(u8::is_ascii_digit)
        && b[5..7].iter().all(u8::is_ascii_digit)
}

fn is_uuid_db_name(database: &str, prefix: &str) -> bool {
    let Some(hex) = database
        .strip_prefix(prefix)
        .and_then(|s| s.strip_prefix('_'))
    else {
        return false;
    };
    hex.len() == 32 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

async fn rpc(db: &TestDatabase, who: &str, expression: &str) -> Result<Value, QaError> {
    db.actor_json(who, &format!("select {expression}")).await
}

struct ReadOpts<'a> {
    who: &'a str,
    all: bool,
    day: Option<&'a str>,
    filters: Value,
    cursor: Option<&'a Value>,
    limit: i64,
}

async fn read_history(db: &TestDatabase, opts: ReadOpts<'_>) -> Result<Value, QaError> {
    let day_sql = match opts.day {
        Some(d) => q(d),
        None => "null".to_owned(),
    };
    let filters_sql = q(&opts.filters.to_string());
    let cursor_sql = match opts.cursor {
        Some(c) if !c.is_null() => q(&c.to_string()),
        _ => "null".to_owned(),
    };
    rpc(
        db,
        opts.who,
        &format!(
            "public.invoice_history({},{day_sql},{filters_sql},{cursor_sql},{})",
            opts.all, opts.limit
        ),
    )
    .await
}

async fn run_exec_sync(
    program: &str,
    args: &[&str],
    stdin_data: Option<&[u8]>,
    timeout_dur: Option<Duration>,
) -> Result<String, QaError> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    if stdin_data.is_some() {
        cmd.stdin(Stdio::piped());
    } else {
        cmd.stdin(Stdio::null());
    }
    let mut child = cmd.spawn()?;
    if let Some(bytes) = stdin_data {
        let mut stdin = child
            .stdin
            .take()
            .ok_or_else(|| QaError::new("Failed to open probe stdin"))?;
        stdin.write_all(bytes).await?;
        stdin.shutdown().await?;
    }
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| QaError::new("Failed to open probe stdout"))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| QaError::new("Failed to open probe stderr"))?;

    let wait_all = async {
        let (out_res, err_res, status_res) =
            tokio::join!(collect_utf8(stdout), collect_utf8(stderr), child.wait());
        Ok::<_, QaError>((out_res?, err_res?, status_res?))
    };
    let (out, err, status) = match timeout_dur {
        Some(dur) => tokio::time::timeout(dur, wait_all)
            .await
            .map_err(|_| QaError::new(format!("Command {program} timed out")))??,
        None => wait_all.await?,
    };
    if !status.success() {
        return Err(QaError::new(format!(
            "Command {program} failed ({}): {}",
            status.code().unwrap_or(-1),
            err.trim()
        )));
    }
    Ok(out)
}

#[derive(Clone, Default)]
struct StubAuthState {
    sessions: Arc<Mutex<HashMap<String, String>>>,
    requests: Arc<Mutex<Vec<String>>>,
}

async fn stub_auth_handler(
    State(state): State<StubAuthState>,
    uri: Uri,
    headers: HeaderMap,
) -> impl IntoResponse {
    let url = uri.to_string();
    {
        let mut reqs = state.requests.lock().expect("requests mutex");
        reqs.push(url.clone());
    }
    let auth_header = headers
        .get(reqwest::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let apikey = headers
        .get("apikey")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let user_id = auth_header.as_deref().and_then(|auth| {
        let sessions = state.sessions.lock().expect("sessions mutex");
        sessions.get(auth).cloned()
    });
    if url != "/backend/auth/v1/user"
        || user_id.is_none()
        || apikey.as_deref() != Some("sb_publishable_loopback")
    {
        return (StatusCode::UNAUTHORIZED, "private denial".to_owned()).into_response();
    }
    let body = json!({
        "id": user_id.expect("checked Some"),
        "role": "authenticated",
        "aud": "authenticated",
        "is_anonymous": false,
    })
    .to_string();
    (
        StatusCode::OK,
        [(reqwest::header::CONTENT_TYPE, "application/json")],
        body,
    )
        .into_response()
}

struct CompareInvoiceHttpArgs<'a> {
    binary: &'a str,
    session_ids: &'a BTreeMap<String, String>,
    history: &'a [Value],
    timeline: &'a [Value],
    soon: &'a str,
    legacy: &'a [Value],
    late: &'a str,
    socket: &'a str,
    database: &'a str,
    role: &'a str,
    owner: &'a str,
    staff: &'a str,
    outsider: &'a str,
    expected: &'a [Value],
}

/// Ported from `scripts/testing/invoice-http-fixture.mjs`: `compareInvoiceHttp`.
async fn compare_invoice_http(args: CompareInvoiceHttpArgs<'_>) -> Result<(), QaError> {
    let valid_db = [
        "lecturer_invoice_history",
        "finance_earnings_export",
        "staff_lecturer_finance",
    ]
    .iter()
    .any(|prefix| is_uuid_db_name(args.database, prefix));
    assert!(valid_db, "unexpected database name: {}", args.database);

    let credentials = tempfile::Builder::new().prefix("invoice-http-").tempdir()?;
    let password_path = credentials.path().join("password");
    std::fs::write(&password_path, random_uuid())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&password_path, std::fs::Permissions::from_mode(0o600))?;
    }

    let state = StubAuthState::default();
    let app = Router::new()
        .route("/{*rest}", any(stub_auth_handler))
        .with_state(state.clone());
    let auth_listener = TcpListener::bind("127.0.0.1:0").await?;
    let auth_addr = auth_listener.local_addr()?;
    let auth_task = tokio::spawn(async move {
        let _ = axum::serve(auth_listener, app).await;
    });

    let origin = format!("http://{auth_addr}/backend");
    let reserved = TcpListener::bind("127.0.0.1:0").await?;
    let address = reserved.local_addr()?.to_string();
    drop(reserved);

    let mut child = Command::new(args.binary)
        .env("LUMINOVIA_API_BIND", &address)
        .env("LUMINOVIA_AUTH_CACHE_MS", "0")
        .env("LUMINOVIA_FINANCE_SUPABASE_URL", &origin)
        .env(
            "LUMINOVIA_FINANCE_PUBLISHABLE_KEY",
            "sb_publishable_loopback",
        )
        .env("LUMINOVIA_INVOICE_DB_SOCKET", args.socket)
        .env("LUMINOVIA_INVOICE_DB_DATABASE", args.database)
        .env("LUMINOVIA_INVOICE_DB_LOGIN", args.role)
        .env("LUMINOVIA_INVOICE_DB_PASSWORD_FILE", &password_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .kill_on_drop(true)
        .spawn()?;

    let res = async {
        let http = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_millis(6500))
            .build()?;
        let base_url = format!("http://{address}");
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
            sleep(Duration::from_millis(50)).await;
        }

        let token = |id: &str, sub: &str, aal: &str| -> Result<String, QaError> {
            let now_secs = (jiff::Timestamp::now().as_nanosecond() / 1_000_000_000) as i64;
            let claims = json!({
                "sub": sub,
                "role": "authenticated",
                "aud": "authenticated",
                "session_id": args.session_ids.get(id),
                "aal": aal,
                "exp": now_secs + 120,
                "iss": format!("{origin}/auth/v1"),
            });
            let encoded = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&claims)?);
            let bearer = format!("Bearer fixture.{encoded}.{}", random_uuid());
            {
                let mut sessions = state.sessions.lock().expect("sessions mutex");
                sessions.insert(bearer.clone(), id.to_owned());
            }
            Ok(bearer)
        };

        let check_http = |authorization: &str,
                          all: Option<bool>,
                          status: u16,
                          report: Option<Value>,
                          route: &str,
                          extra: Value| {
            let http = http.clone();
            let endpoint = format!("{base_url}/rest/v1/rpc/{route}");
            let authorization = authorization.to_owned();
            let route = route.to_owned();
            async move {
                let mut body_obj = match extra {
                    Value::Object(m) => m,
                    _ => serde_json::Map::new(),
                };
                if let Some(all_val) = all {
                    body_obj.insert("p_all".to_owned(), Value::Bool(all_val));
                }
                let resp = http
                    .post(&endpoint)
                    .header(reqwest::header::AUTHORIZATION, &authorization)
                    .header(reqwest::header::CONTENT_TYPE, "application/json")
                    .json(&Value::Object(body_obj))
                    .send()
                    .await?;
                let actual_status = resp.status().as_u16();
                assert_eq!(actual_status, status, "{route} status {actual_status}");
                assert_eq!(
                    resp.headers()
                        .get(reqwest::header::CACHE_CONTROL)
                        .and_then(|v| v.to_str().ok()),
                    Some("no-store")
                );
                let body: Value = resp.json().await?;
                if status == 200 {
                    assert_eq!(body, report.unwrap_or(Value::Null));
                } else {
                    let mut keys: Vec<String> = body
                        .as_object()
                        .map(|m| m.keys().cloned().collect())
                        .unwrap_or_default();
                    keys.sort();
                    assert_eq!(keys, vec!["code".to_owned(), "request_id".to_owned()]);
                }
                Ok::<(), QaError>(())
            }
        };

        let privileged = token(args.staff, args.staff, "aal2")?;
        let owner_tok = token(args.owner, args.owner, "aal1")?;
        let outsider_tok = token(args.outsider, args.outsider, "aal1")?;
        let mismatch_tok = token(args.owner, args.staff, "aal1")?;

        check_http(
            &privileged,
            Some(true),
            200,
            Some(args.expected[0].clone()),
            "invoice_history_overview",
            json!({}),
        )
        .await?;
        check_http(
            &owner_tok,
            Some(true),
            403,
            None,
            "invoice_history_overview",
            json!({}),
        )
        .await?;
        check_http(
            &outsider_tok,
            Some(false),
            200,
            Some(args.expected[1].clone()),
            "invoice_history_overview",
            json!({}),
        )
        .await?;
        check_http(
            &owner_tok,
            Some(false),
            200,
            Some(args.expected[2].clone()),
            "invoice_history_overview",
            json!({}),
        )
        .await?;
        check_http(
            &privileged,
            Some(false),
            200,
            Some(args.expected[3].clone()),
            "invoice_history_overview",
            json!({}),
        )
        .await?;
        check_http(
            &mismatch_tok,
            Some(true),
            401,
            None,
            "invoice_history_overview",
            json!({}),
        )
        .await?;

        let invoice = json!({ "p_invoice_id": args.late });
        let receipt: Vec<Value> = args
            .legacy
            .iter()
            .filter(|row| row["id"].as_str() == Some(args.late))
            .cloned()
            .collect();
        assert_eq!(receipt.len(), 1);
        check_http(
            &owner_tok,
            Some(false),
            200,
            Some(Value::Array(receipt.clone())),
            "invoice_record",
            invoice.clone(),
        )
        .await?;
        check_http(
            &privileged,
            Some(true),
            200,
            Some(Value::Array(receipt)),
            "invoice_record",
            invoice.clone(),
        )
        .await?;
        check_http(
            &privileged,
            Some(false),
            200,
            Some(json!([])),
            "invoice_record",
            invoice.clone(),
        )
        .await?;
        check_http(
            &outsider_tok,
            Some(false),
            200,
            Some(json!([])),
            "invoice_record",
            invoice.clone(),
        )
        .await?;
        check_http(
            &outsider_tok,
            Some(true),
            403,
            None,
            "invoice_record",
            invoice.clone(),
        )
        .await?;
        check_http(
            &owner_tok,
            Some(false),
            200,
            Some(Value::Array(args.legacy.to_vec())),
            "invoice_records",
            json!({}),
        )
        .await?;
        let cursor = &args.legacy[39];
        check_http(
            &owner_tok,
            Some(false),
            200,
            Some(Value::Array(args.legacy[40..80].to_vec())),
            "invoice_records",
            json!({
                "p_page_limit": 40,
                "p_before_at": cursor["created_at"],
                "p_before_id": cursor["id"],
            }),
        )
        .await?;
        check_http(
            &owner_tok,
            Some(false),
            400,
            None,
            "invoice_records",
            json!({ "p_page_limit": 251 }),
        )
        .await?;
        check_http(
            &owner_tok,
            Some(false),
            400,
            None,
            "invoice_record",
            json!({ "p_invoice_id": "invalid" }),
        )
        .await?;

        let route = "invoice_history";
        let day = json!({ "p_today": "2026-12-10" });
        check_http(
            &owner_tok,
            Some(false),
            200,
            Some(args.history[0].clone()),
            route,
            day.clone(),
        )
        .await?;
        check_http(
            &owner_tok,
            Some(false),
            200,
            Some(args.history[1].clone()),
            route,
            json!({
                "p_today": "2026-12-10",
                "p_cursor": args.history[0]["next_cursor"],
            }),
        )
        .await?;
        check_http(
            &owner_tok,
            Some(false),
            200,
            Some(args.history[2].clone()),
            route,
            json!({
                "p_today": "2026-12-10",
                "p_filters": { "search": "urgent %_!" },
            }),
        )
        .await?;
        check_http(
            &privileged,
            Some(true),
            200,
            Some(args.history[3].clone()),
            route,
            json!({
                "p_today": null,
                "p_limit": 80,
            }),
        )
        .await?;
        check_http(
            &owner_tok,
            Some(false),
            200,
            Some(args.history[4].clone()),
            route,
            json!({
                "p_today": "2026-12-10",
                "p_filters": { "label": "Inherited" },
            }),
        )
        .await?;
        check_http(
            &privileged,
            Some(true),
            200,
            Some(args.history[5].clone()),
            route,
            day.clone(),
        )
        .await?;
        check_http(&outsider_tok, Some(true), 403, None, route, day).await?;
        check_http(
            &owner_tok,
            Some(false),
            400,
            None,
            route,
            json!({ "p_today": "2026-02-29" }),
        )
        .await?;
        check_http(
            &owner_tok,
            Some(false),
            400,
            None,
            route,
            json!({ "p_limit": 81 }),
        )
        .await?;

        let payments = "invoice_payments";
        check_http(
            &owner_tok,
            None,
            200,
            Some(Value::Array(args.timeline.to_vec())),
            payments,
            invoice.clone(),
        )
        .await?;
        check_http(
            &privileged,
            None,
            200,
            Some(Value::Array(args.timeline.to_vec())),
            payments,
            invoice.clone(),
        )
        .await?;
        check_http(
            &owner_tok,
            None,
            200,
            Some(json!([])),
            payments,
            json!({ "p_invoice_id": args.soon }),
        )
        .await?;
        check_http(&outsider_tok, None, 403, None, payments, invoice.clone()).await?;
        check_http(
            &owner_tok,
            None,
            403,
            None,
            payments,
            json!({ "p_invoice_id": random_uuid() }),
        )
        .await?;
        check_http(&owner_tok, Some(true), 400, None, payments, invoice).await?;
        check_http(
            &owner_tok,
            None,
            400,
            None,
            payments,
            json!({ "p_invoice_id": "bad" }),
        )
        .await?;

        {
            let mut sessions = state.sessions.lock().expect("sessions mutex");
            sessions.remove(&privileged);
        }
        check_http(
            &privileged,
            Some(true),
            401,
            None,
            "invoice_history_overview",
            json!({}),
        )
        .await?;

        {
            let reqs = state.requests.lock().expect("requests mutex");
            assert_eq!(reqs.as_slice(), vec!["/backend/auth/v1/user"; 26].as_slice());
        }
        println!(
            "PASS HTTP to SQLx with simulated Auth, personal and staff scopes, mismatched and revoked sessions"
        );
        Ok(())
    }
    .await;

    let _ = child.kill().await;
    let _ = child.wait().await;
    auth_task.abort();
    res
}

async fn run_lecturer_invoice_history(upgrade: bool) -> Result<(), QaError> {
    let run = move |db: Arc<TestDatabase>| async move {
        let owner = random_uuid();
        let outsider = random_uuid();
        let staff = random_uuid();
        let document = random_uuid();
        let version = random_uuid();
        let other_document = random_uuid();
        let other_version = random_uuid();

        let users_values = [&owner, &outsider, &staff]
            .into_iter()
            .map(|id| format!("({},{})", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        db.sql(&format!(
            "insert into auth.users(id,email) values {users_values};
             insert into public.user_roles(user_id,role) values
               ({},'lecturer'),({},'lecturer'),({},'admin');
             update public.profiles set display_name='Fictional Payee' where id={};",
            q(&owner),
            q(&outsider),
            q(&staff),
            q(&owner),
        ))
        .await?;

        for (who, (id, file_version)) in [
            (&owner, (&document, &version)),
            (&outsider, (&other_document, &other_version)),
        ] {
            let key = random_uuid();
            let obj_path = format!("{who}/{file_version}");
            db.sql(&format!(
                "insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)
                   values({},{},{},'personal','invoice','Fictional invoice.pdf','application/pdf',100,'clean',{});
                 insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256)
                   values({},{},{},{},1,{},'Fictional invoice.pdf','application/pdf',100,'clean',repeat('c',64));
                 update public.documents set current_version_id={} where id={};",
                q(id),
                q(who),
                q(who),
                q(&key),
                q(file_version),
                q(id),
                q(who),
                q(&key),
                q(&obj_path),
                q(file_version),
                q(id),
            ))
            .await?;
        }

        let late = random_uuid();
        let soon = random_uuid();
        let paid = random_uuid();
        let rejected = random_uuid();
        let historical = random_uuid();
        db.sql(&format!(
            "insert into public.invoices(user_id,number,issued_on,due_on,currency,total_amount,document_version_id,client_id,created_at,status,labels)
               select {},'FICT-HISTORY-'||seq,date '2024-01-01' + (seq % 18) * interval '1 month',
                 '2027-02-01','EUR',100.01,{},gen_random_uuid(),'2026-11-15T14:30:00.123456Z','approved','{{Fictional}}'
               from generate_series(1,1201) seq;
             insert into public.invoices(id,user_id,number,issued_on,due_on,currency,total_amount,document_version_id,client_id,status,note,labels)
             values
               ({},{},'Fixture urgent %_!','2026-11-01','2026-12-05','EUR',123.47,{},gen_random_uuid(),'approved','Fictional urgent detail','{{Urgent}}'),
               ({},{},'Fixture due soon','2026-11-01','2026-12-11','AUD',50.05,{},gen_random_uuid(),'approved','', '{{}}'),
               ({},{},'Fixture already paid','2026-11-01','2026-12-06','EUR',66.61,{},gen_random_uuid(),'approved','', '{{}}'),
               ({},{},'Fixture rejected','2026-11-01','2026-12-11','EUR',30.09,{},gen_random_uuid(),'rejected','', '{{}}'),
               ({},{},'Fixture inherited date','infinity','infinity','EUR',19.03,{},gen_random_uuid(),'approved','', '{{Inherited}}'),
               (gen_random_uuid(),{},'Fixture other scope','2026-11-01','2026-12-02','CHF',30.09,{},gen_random_uuid(),'approved','', '{{PrivateLabel}}');
             insert into public.payment_records(invoice_id,amount,currency,paid_at,reference,recorded_by,client_id,voided_at,voided_by)
             values
               ({},23.45,'EUR','2026-12-04Z','Fictional partial payment',{},gen_random_uuid(),null,null),
               ({},3.47,'EUR','2026-12-05Z','Fictional reversal',{},gen_random_uuid(),'2026-12-06Z',{}),
               ({},66.61,'EUR','2026-12-06Z','Fictional legacy full balance',{},gen_random_uuid(),null,null),
               ({},9.99,'EUR','2026-12-07Z','Fictional retained receipt',{},gen_random_uuid(),null,null);",
            q(&owner),
            q(&version),
            q(&late),
            q(&owner),
            q(&version),
            q(&soon),
            q(&owner),
            q(&version),
            q(&paid),
            q(&owner),
            q(&version),
            q(&rejected),
            q(&owner),
            q(&version),
            q(&historical),
            q(&owner),
            q(&version),
            q(&outsider),
            q(&other_version),
            q(&late),
            q(&staff),
            q(&late),
            q(&staff),
            q(&staff),
            q(&paid),
            q(&staff),
            q(&rejected),
            q(&staff),
        ))
        .await?;

        if upgrade {
            let take_snapshot = || {
                let db = db.clone();
                let owner = owner.clone();
                let staff = staff.clone();
                async move {
                    let (r1, r2, r3, t1, t2, t3, t4) = tokio::join!(
                        rpc(&db, &owner, "public.invoice_history_overview()"),
                        rpc(&db, &staff, "public.invoice_history_overview(true)"),
                        rpc(&db, &staff, "public.finance_forecast('2026-12-01','2027-01-01',0)"),
                        db.sql("select md5(jsonb_agg(t order by t.id)::text) from public.invoices t"),
                        db.sql("select md5(jsonb_agg(t order by t.id)::text) from public.payment_records t"),
                        db.sql("select md5(jsonb_agg(t order by t.id)::text) from public.documents t"),
                        db.sql("select md5(jsonb_agg(t order by t.id)::text) from public.document_versions t"),
                    );
                    Ok::<_, QaError>((r1?, r2?, r3?, t1?, t2?, t3?, t4?))
                }
            };
            let before = take_snapshot().await?;
            assert_eq!(
                db.sql(
                    "select to_regprocedure('public.dashboard_financial_summary(text)') is null"
                )
                .await?,
                "t"
            );
            db.upgrade_to_latest().await?;
            assert_eq!(take_snapshot().await?, before);
            let inputs = db
                .actor_json(
                    &owner,
                    "select coalesce(jsonb_agg(x), '[]'::jsonb) from public.dashboard_financial_summary() x",
                )
                .await?;
            let rows = inputs
                .as_array()
                .ok_or_else(|| QaError::new("expected dashboard_financial_summary array"))?;
            assert!(rows.iter().all(|row| {
                row.get("kind").is_some()
                    && row.get("currency").is_some()
                    && row.get("amount").is_some()
            }));
            let err = rpc(
                &db,
                &owner,
                "public.finance_forecast('2026-12-01','2027-01-01','full',0)",
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            let payments = rpc(
                &db,
                &staff,
                "public.finance_forecast('2026-12-01','2027-01-01','full',0)",
            )
            .await?;
            let eur_row = payments["months"]
                .as_array()
                .and_then(|arr| arr.iter().find(|row| row["currency"] == "EUR"))
                .ok_or_else(|| QaError::new("missing EUR row in finance_forecast"))?;
            assert_eq!(
                json_as_f64(&eur_row["lecturer_invoice_payments"]),
                Some(100.05)
            );
            println!(
                "PASS populated upgrade from d9d0bed6 with unchanged invoice, payment and document records and role-scoped reports"
            );
        }

        let first = read_history(
            &db,
            ReadOpts {
                who: &owner,
                all: false,
                day: Some("2026-12-10"),
                filters: json!({}),
                cursor: None,
                limit: 40,
            },
        )
        .await?;
        let first_items = first["items"]
            .as_array()
            .ok_or_else(|| QaError::new("first.items missing"))?;
        assert_eq!(first_items.len(), 40);
        assert_eq!(
            item_ids(&first_items[..2]),
            vec![late.clone(), soon.clone()]
        );
        assert_eq!(json_as_f64(&first_items[0]["paid_amount"]), Some(23.45));
        assert!(!first["next_cursor"].is_null());

        let next = read_history(
            &db,
            ReadOpts {
                who: &owner,
                all: false,
                day: Some("2026-12-10"),
                filters: json!({}),
                cursor: Some(&first["next_cursor"]),
                limit: 40,
            },
        )
        .await?;
        let next_items = next["items"]
            .as_array()
            .ok_or_else(|| QaError::new("next.items missing"))?;
        assert_eq!(next_items.len(), 40);
        assert!(next_items.iter().all(|item| {
            first_items
                .iter()
                .all(|previous| previous["id"] != item["id"])
        }));
        assert_eq!(
            next_items[0]["created_at"],
            "2026-11-15T14:30:00.123456+00:00"
        );

        for search in ["urgent %_!", "FICTIONAL URGENT DETAIL"] {
            let page = read_history(
                &db,
                ReadOpts {
                    who: &owner,
                    all: false,
                    day: Some("2026-12-10"),
                    filters: json!({ "search": search }),
                    cursor: None,
                    limit: 40,
                },
            )
            .await?;
            assert_eq!(
                item_ids(page["items"].as_array().unwrap_or(&Vec::new())),
                vec![late.clone()]
            );
        }
        assert_eq!(
            read_history(
                &db,
                ReadOpts {
                    who: &owner,
                    all: false,
                    day: Some("2026-12-10"),
                    filters: json!({ "search": "%_not_a_match" }),
                    cursor: None,
                    limit: 40,
                },
            )
            .await?["items"]
                .as_array()
                .map_or(0, Vec::len),
            0
        );
        let filtered_aud = read_history(
            &db,
            ReadOpts {
                who: &owner,
                all: false,
                day: Some("2026-12-10"),
                filters: json!({
                    "search": "Fictional Payee",
                    "currency": "AUD",
                    "status": "approved",
                }),
                cursor: None,
                limit: 40,
            },
        )
        .await?;
        assert_eq!(
            item_ids(filtered_aud["items"].as_array().unwrap_or(&Vec::new())),
            vec![soon.clone()]
        );
        let urgent_label = read_history(
            &db,
            ReadOpts {
                who: &owner,
                all: false,
                day: Some("2026-12-10"),
                filters: json!({ "label": "Urgent" }),
                cursor: None,
                limit: 40,
            },
        )
        .await?;
        assert_eq!(
            item_ids(urgent_label["items"].as_array().unwrap_or(&Vec::new())),
            vec![late.clone()]
        );
        assert_eq!(
            read_history(
                &db,
                ReadOpts {
                    who: &owner,
                    all: false,
                    day: Some("2026-12-10"),
                    filters: json!({ "label": "urgent" }),
                    cursor: None,
                    limit: 40,
                },
            )
            .await?["items"],
            json!([])
        );

        let legacy_val = rpc(
            &db,
            &owner,
            "coalesce((select jsonb_agg(i) from public.invoice_records() i),'[]'::jsonb)",
        )
        .await?;
        let legacy = legacy_val
            .as_array()
            .ok_or_else(|| QaError::new("legacy array missing"))?;

        let mut all_exported: Vec<Value> = Vec::new();
        let mut cursor: Option<Value> = None;
        loop {
            let page = read_history(
                &db,
                ReadOpts {
                    who: &owner,
                    all: false,
                    day: None,
                    filters: json!({}),
                    cursor: cursor.as_ref(),
                    limit: 80,
                },
            )
            .await?;
            let items = page["items"].as_array().cloned().unwrap_or_default();
            all_exported.extend(items);
            if page["next_cursor"].is_null() {
                break;
            }
            cursor = Some(page["next_cursor"].clone());
        }
        let exported_unique: HashSet<String> = item_ids(&all_exported).into_iter().collect();
        assert_eq!(exported_unique.len(), legacy.len());
        let mut exported_sorted = item_ids(&all_exported);
        exported_sorted.sort();
        let mut legacy_sorted = item_ids(legacy);
        legacy_sorted.sort();
        assert_eq!(exported_sorted, legacy_sorted);

        let mut ranked: Vec<String> = Vec::new();
        let mut cursor: Option<Value> = None;
        loop {
            let page = read_history(
                &db,
                ReadOpts {
                    who: &owner,
                    all: false,
                    day: Some("2026-12-10"),
                    filters: json!({}),
                    cursor: cursor.as_ref(),
                    limit: 80,
                },
            )
            .await?;
            let items = page["items"].as_array().cloned().unwrap_or_default();
            let item_len = items.len();
            ranked.extend(item_ids(&items));
            if page["next_cursor"].is_null() {
                break;
            }
            assert!(item_len > 0 && ranked.len() < legacy.len());
            cursor = Some(page["next_cursor"].clone());
        }
        assert_eq!(
            item_ids(&invoices_due_first(&all_exported, "2026-12-10")),
            ranked
        );

        let filters = json!({ "search": "Fixture" });
        let raw = read_history(
            &db,
            ReadOpts {
                who: &owner,
                all: false,
                day: None,
                filters: filters.clone(),
                cursor: None,
                limit: 40,
            },
        )
        .await?;
        let raw_items = raw["items"].as_array().cloned().unwrap_or_default();
        assert_eq!(raw_items.len(), 5);
        for day in ["2026-11-01", "2026-11-18", "2026-12-04", "2026-12-10"] {
            let page = read_history(
                &db,
                ReadOpts {
                    who: &owner,
                    all: false,
                    day: Some(day),
                    filters: filters.clone(),
                    cursor: None,
                    limit: 40,
                },
            )
            .await?;
            assert_eq!(
                item_ids(&invoices_due_first(&raw_items, day)),
                item_ids(page["items"].as_array().unwrap_or(&Vec::new()))
            );
        }
        for record in first_items {
            let expected_rec = legacy
                .iter()
                .find(|row| row["id"] == record["id"])
                .ok_or_else(|| QaError::new("missing record in legacy"))?;
            assert_eq!(record, expected_rec);
        }

        let overview = rpc(&db, &owner, "public.invoice_history_overview()").await?;
        if let Ok(probe) = std::env::var("PORTAL_INVOICE_SNAPSHOT_PROBE")
            && !probe.is_empty()
        {
            for (who, all) in [(&owner, false), (&staff, true), (&outsider, false)] {
                let rows = rpc(
                    &db,
                    who,
                    &format!(
                        "(select jsonb_agg(r) from (
                        select i.id,i.user_id,i.issued_on,i.status,i.currency,i.labels,i.total_amount::text,
                          array(select jsonb_build_object('id',p.id,'amount',p.amount::text)
                                from public.payment_records p where p.invoice_id=i.id and p.voided_at is null
                                order by p.id) entries,
                          array(select jsonb_build_object('id',p.id)
                                from public.payment_records p where p.invoice_id=i.id and p.voided_at is null
                                order by p.id desc limit 1) last_entry
                        from public.invoices i where {all} or i.user_id=auth.uid()
                      ) r)"
                    ),
                )
                .await?;
                let row_count = rows.as_array().map_or(0, Vec::len);
                let range_arg = format!("0-{}/{row_count}", row_count as isize - 1);
                let args: Vec<&str> = if all {
                    vec![&range_arg]
                } else {
                    vec![&range_arg, who]
                };
                let input_bytes = serde_json::to_vec(&rows)?;
                let result_text = run_exec_sync(&probe, &args, Some(&input_bytes), None).await?;
                let actual: Value = serde_json::from_str(&result_text)?;
                let expected =
                    rpc(&db, who, &format!("public.invoice_history_overview({all})")).await?;
                assert_eq!(actual, comparable(&expected));
            }
            println!("PASS Rust invoice snapshots match SQL for both owners and staff");
        }

        assert_eq!(
            overview["labels"],
            json!(["Fictional", "Inherited", "Urgent"])
        );
        let eur = overview["totals"]
            .as_array()
            .and_then(|arr| arr.iter().find(|row| row["currency"] == "EUR"))
            .ok_or_else(|| QaError::new("missing EUR total in overview"))?;
        assert_eq!(eur["invoiced"], "120302.09");
        assert_eq!(eur["paid"], "100.05");
        assert_eq!(eur["outstanding"], "120212.03");
        let months = overview["months"]
            .as_array()
            .ok_or_else(|| QaError::new("overview.months missing"))?;
        assert_eq!(
            months.iter().filter(|row| row["currency"] == "EUR").count(),
            12
        );
        assert!(
            months
                .iter()
                .all(|row| row["month"].as_str().is_some_and(is_yyyy_mm))
        );

        assert_eq!(
            read_history(
                &db,
                ReadOpts {
                    who: &outsider,
                    all: false,
                    day: Some("2026-12-10"),
                    filters: json!({ "label": "Urgent" }),
                    cursor: None,
                    limit: 40,
                },
            )
            .await?["items"],
            json!([])
        );
        assert_eq!(
            read_history(
                &db,
                ReadOpts {
                    who: &staff,
                    all: true,
                    day: Some("2026-12-10"),
                    filters: json!({ "label": "PrivateLabel" }),
                    cursor: None,
                    limit: 40,
                },
            )
            .await?["items"]
                .as_array()
                .map_or(0, Vec::len),
            1
        );

        let err = read_history(
            &db,
            ReadOpts {
                who: &owner,
                all: true,
                day: Some("2026-12-10"),
                filters: json!({}),
                cursor: None,
                limit: 40,
            },
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        let err = rpc(&db, &owner, "public.invoice_history_overview(true)")
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        let err = read_history(
            &db,
            ReadOpts {
                who: &owner,
                all: false,
                day: Some("2026-12-10"),
                filters: json!({}),
                cursor: None,
                limit: 81,
            },
        )
        .await
        .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");

        let empty_cursor = json!({});
        let err = read_history(
            &db,
            ReadOpts {
                who: &owner,
                all: false,
                day: Some("2026-12-10"),
                filters: json!({}),
                cursor: Some(&empty_cursor),
                limit: 40,
            },
        )
        .await
        .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");

        assert_eq!(
            db.sql(
                "select has_function_privilege('anon','public.invoice_history(boolean,date,jsonb,jsonb,integer)','execute')"
            )
            .await?,
            "f"
        );

        db.sql(&format!(
            "update public.profiles set active=false where id={}",
            q(&staff)
        ))
        .await?;
        let err = read_history(
            &db,
            ReadOpts {
                who: &staff,
                all: true,
                day: Some("2026-12-10"),
                filters: json!({}),
                cursor: None,
                limit: 40,
            },
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");
        let err = rpc(&db, &staff, "public.invoice_history_overview(true)")
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        if let Ok(direct) = std::env::var("PORTAL_INVOICE_DB_PROBE")
            && !direct.is_empty()
        {
            let socket = std::env::var("PORTAL_INVOICE_DB_SOCKET")
                .map_err(|_| QaError::new("PORTAL_INVOICE_DB_SOCKET must be set"))?;
            assert!(socket.starts_with('/'));
            let database = db.database().to_owned();
            assert!(is_uuid_db_name(&database, "lecturer_invoice_history"));
            let role = format!("reader_{}", &database[database.len() - 32..]);
            db.sql(&format!(
                "create role {role} login noinherit nosuperuser nocreatedb nocreaterole noreplication nobypassrls"
            ))
            .await?;

            let probe_res = async {
                db.sql(&format!("grant authenticated to {role} with inherit false"))
                    .await?;
                let check_probe = |cases: &[String]| {
                    let direct = direct.clone();
                    let socket = socket.clone();
                    let database = database.clone();
                    let cases = cases.to_vec();
                    async move {
                        let mut args: Vec<&str> = Vec::with_capacity(2 + cases.len());
                        args.push(&socket);
                        args.push(&database);
                        for c in &cases {
                            args.push(c);
                        }
                        let out = run_exec_sync(
                            &direct,
                            &args,
                            None,
                            Some(Duration::from_millis(30_000)),
                        )
                        .await?;
                        Ok::<Value, QaError>(serde_json::from_str(&out)?)
                    }
                };

                assert_eq!(
                    check_probe(&[format!("deny:{staff}:{}:aal2", random_uuid())]).await?,
                    json!([])
                );
                let mut sessions = BTreeMap::new();
                for id in [&owner, &staff, &outsider] {
                    sessions.insert((*id).clone(), random_uuid());
                }
                let cases: Vec<(&str, &String, &str, String)> = [
                    ("all", &staff, "aal2"),
                    ("deny", &owner, "aal1"),
                    ("own", &outsider, "aal1"),
                    ("own", &owner, "aal1"),
                    ("own", &staff, "aal2"),
                    ("deny", &outsider, "aal1"),
                    ("own-check", &owner, "aal1"),
                    ("all", &staff, "aal2"),
                ]
                .into_iter()
                .map(|(scope, who, aal)| (scope, who, aal, random_uuid()))
                .collect();
                let case_session_set: HashSet<&str> =
                    cases.iter().map(|(_, _, _, sid)| sid.as_str()).collect();
                assert_eq!(case_session_set.len(), cases.len());

                let mut session_claims = serde_json::Map::new();
                for (who, session_id) in &sessions {
                    session_claims.insert(
                        session_id.clone(),
                        json!({ "sub": who, "aal": if who == &staff { "aal2" } else { "aal1" } }),
                    );
                }
                for (_, who, aal, session_id) in &cases {
                    session_claims.insert(session_id.clone(), json!({ "sub": who, "aal": aal }));
                }
                let session_ids_used: HashSet<&str> = sessions
                    .values()
                    .map(String::as_str)
                    .chain(cases.iter().map(|(_, _, _, sid)| sid.as_str()))
                    .collect();
                assert_eq!(session_ids_used.len(), sessions.len() + cases.len());

                db.sql(&format!(
                    "update public.profiles set active=true where id={}",
                    q(&staff)
                ))
                .await?;
                let (e0, e1, e2, e3, e4) = tokio::join!(
                    rpc(&db, &staff, "public.invoice_history_overview(true)"),
                    rpc(&db, &outsider, "public.invoice_history_overview(false)"),
                    rpc(&db, &owner, "public.invoice_history_overview(false)"),
                    rpc(&db, &staff, "public.invoice_history_overview(false)"),
                    rpc(&db, &staff, "public.invoice_history_overview(true)"),
                );
                let expected = vec![e0?, e1?, e2?, e3?, e4?];

                let http_binary = std::env::var("PORTAL_INVOICE_HTTP_PROBE")
                    .ok()
                    .filter(|s| !s.is_empty());
                let mut history = Vec::new();
                let mut timeline = Vec::new();
                if http_binary.is_some() {
                    history = vec![
                        first.clone(),
                        next.clone(),
                        read_history(
                            &db,
                            ReadOpts {
                                who: &owner,
                                all: false,
                                day: Some("2026-12-10"),
                                filters: json!({ "search": "urgent %_!" }),
                                cursor: None,
                                limit: 40,
                            },
                        )
                        .await?,
                        read_history(
                            &db,
                            ReadOpts {
                                who: &staff,
                                all: true,
                                day: None,
                                filters: json!({}),
                                cursor: None,
                                limit: 80,
                            },
                        )
                        .await?,
                        read_history(
                            &db,
                            ReadOpts {
                                who: &owner,
                                all: false,
                                day: Some("2026-12-10"),
                                filters: json!({ "label": "Inherited" }),
                                cursor: None,
                                limit: 40,
                            },
                        )
                        .await?,
                        read_history(
                            &db,
                            ReadOpts {
                                who: &staff,
                                all: true,
                                day: Some("2026-12-10"),
                                filters: json!({}),
                                cursor: None,
                                limit: 40,
                            },
                        )
                        .await?,
                    ];
                    let timeline_val = rpc(
                        &db,
                        &owner,
                        &format!(
                            "(select jsonb_agg(p order by created_at,id) from public.invoice_payments({}) p)",
                            q(&late)
                        ),
                    )
                    .await?;
                    timeline = timeline_val.as_array().cloned().unwrap_or_default();
                    assert_eq!(timeline.len(), 2);
                    assert_eq!(
                        timeline
                            .iter()
                            .filter(|p| !p["voided_at"].is_null())
                            .count(),
                        1
                    );
                    let recorders_sql = std::fs::read_to_string(
                        repo_root().join("deploy/hostinger/finance/payment-recorders.sql"),
                    )?;
                    db.sql(&recorders_sql).await?;
                    let first_payment_id = timeline[0]["id"]
                        .as_str()
                        .ok_or_else(|| QaError::new("timeline[0].id missing"))?;
                    assert_eq!(
                        rpc(
                            &db,
                            &owner,
                            &format!(
                                "(select count(*) from private.invoice_payment_recorders where payment_id={})",
                                q(first_payment_id)
                            ),
                        )
                        .await?,
                        json!(1)
                    );
                    assert_eq!(
                        rpc(
                            &db,
                            &outsider,
                            &format!(
                                "(select count(*) from private.invoice_payment_recorders where payment_id={})",
                                q(first_payment_id)
                            ),
                        )
                        .await?,
                        json!(0)
                    );
                    assert_eq!(
                        rpc(
                            &db,
                            &owner,
                            &format!(
                                "(select count(*) from public.profiles where id={})",
                                q(&staff)
                            ),
                        )
                        .await?,
                        json!(0)
                    );
                    assert_eq!(
                        db.sql(
                            "select has_table_privilege('anon','private.invoice_payment_recorders','select')"
                        )
                        .await?,
                        "f"
                    );
                }

                let claims_json = Value::Object(session_claims).to_string();
                db.sql(&format!(
                    "create policy fixture_verify_session on public.invoices
                      as restrictive for select to authenticated using (
                        ({}::jsonb -> (auth.jwt()->>'session_id') ->> 'sub') = auth.uid()::text
                        and ({}::jsonb -> (auth.jwt()->>'session_id') ->> 'aal') = (auth.jwt()->>'aal')
                        and (auth.jwt()->>'aal') = (case when auth.uid()={} then 'aal2' else 'aal1' end)
                      )",
                    q(&claims_json),
                    q(&claims_json),
                    q(&staff),
                ))
                .await?;
                let case_args: Vec<String> = cases
                    .iter()
                    .map(|(scope, who, aal, sid)| format!("{scope}:{who}:{sid}:{aal}"))
                    .collect();
                let actual = check_probe(&case_args).await?;
                let expected_comparable = comparable(&Value::Array(expected));
                assert_eq!(actual, expected_comparable);

                if let Some(binary) = http_binary.as_deref() {
                    let expected_slice = expected_comparable
                        .as_array()
                        .ok_or_else(|| QaError::new("expected array"))?;
                    compare_invoice_http(CompareInvoiceHttpArgs {
                        binary,
                        session_ids: &sessions,
                        history: &history,
                        timeline: &timeline,
                        soon: &soon,
                        legacy,
                        late: &late,
                        socket: &socket,
                        database: &database,
                        role: &role,
                        owner: &owner,
                        staff: &staff,
                        outsider: &outsider,
                        expected: expected_slice,
                    })
                    .await?;
                }
                println!(
                    "PASS SQLx invoice report, empty owner, denied and inactive actors, one pooled connection"
                );
                Ok::<(), QaError>(())
            }
            .await;

            let drop_res = db.sql(&format!("drop role {role}")).await;
            probe_res?;
            drop_res?;
        }

        let page_bytes = serde_json::to_string(&first)?.len();
        let legacy_bytes = serde_json::to_string(&legacy_val)?.len();
        let overview_bytes = serde_json::to_string(&overview)?.len();
        assert!((page_bytes + overview_bytes) * 20 < legacy_bytes);
        println!(
            "PASS scoped due order, literal filters, full exports, exact cents and labels; first page {} invoices / {} bytes plus {} overview bytes versus {} / {} bytes legacy",
            first_items.len(),
            page_bytes,
            overview_bytes,
            legacy.len(),
            legacy_bytes
        );
        Ok(())
    };

    if upgrade {
        with_test_database(
            "lecturer_invoice_history",
            TestDatabaseOptions::migrations_through("20261213161000"),
            run,
        )
        .await
    } else {
        with_default_test_database("lecturer_invoice_history", run).await
    }
}

#[tokio::test]
async fn db_lecturer_invoice_history() {
    if !qa::require_portal_test_mode("db_lecturer_invoice_history") {
        return;
    }
    run_lecturer_invoice_history(false)
        .await
        .expect("db_lecturer_invoice_history failed");
}

#[tokio::test]
async fn db_lecturer_invoice_history_from_kvm_baseline() {
    if !qa::require_portal_test_mode("db_lecturer_invoice_history_from_kvm_baseline") {
        return;
    }
    run_lecturer_invoice_history(true)
        .await
        .expect("db_lecturer_invoice_history_from_kvm_baseline failed");
}
