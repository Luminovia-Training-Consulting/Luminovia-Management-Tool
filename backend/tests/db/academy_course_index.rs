//! Ported from `scripts/academy-course-index-db-tests.mjs`.
//! Drive the Academy integration handler over loopback HTTP into migrated PostgreSQL.

use std::fs::File;
use std::io::Read;
use std::sync::Arc;

use axum::{
    Router,
    body::to_bytes,
    extract::{Request, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use flate2::read::GzDecoder;
use luminovia_backend::hex::is_lower_hex;
use luminovia_backend::identifiers::is_uuid_lower;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

use crate::qa::QaError;
use crate::qa::academy::{
    AcademyCourseAccessOptions, AcademyExpected, AcademyKeyPair, AcademyLimits, AcademyTerms,
    PrepareAcademyOptions, configure_academy_course_access, format_utc_millis, now_ms,
    prepare_academy_installation, sign_academy_licence,
};
use crate::qa::contracts::ContractValidator;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::require_portal_test_mode;
use crate::qa::util::{random_uuid, repo_root, sha256_hex};

const INDEX_PATH: &str = "/functions/v1/company-integration";

fn is_participant_id(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 27
        && bytes[0..2] == *b"LV"
        && [2, 7, 12, 17, 22].iter().all(|&i| bytes[i] == b'-')
        && bytes.iter().enumerate().all(|(i, &b)| {
            matches!(i, 0 | 1 | 2 | 7 | 12 | 17 | 22)
                || b.is_ascii_digit()
                || (b'A'..=b'F').contains(&b)
        })
}

fn parse_bearer_integration_key(header_value: &str) -> Option<(&str, &str)> {
    let token = header_value.strip_prefix("Bearer lvi_")?;
    let (id, secret) = token.split_once('_')?;
    if is_uuid_lower(id) && is_lower_hex(secret, 64) {
        Some((id, secret))
    } else {
        None
    }
}

fn is_valid_integration_key_format(value: &str) -> bool {
    let Some(rest) = value.strip_prefix("lvi_") else {
        return false;
    };
    let Some((id, secret)) = rest.split_once('_') else {
        return false;
    };
    id.len() == 36
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b) || b == b'-')
        && is_lower_hex(secret, 64)
}

fn is_valid_limit(value: &str) -> bool {
    if value.is_empty() || value.len() > 2 || !value.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let Ok(n) = value.parse::<u8>() else {
        return false;
    };
    (1..=50).contains(&n) && !(value.len() == 2 && n < 10)
}

fn gateway(name: &str, verb: &str, profile: &str) -> String {
    let headers_json = json!({ "content-profile": profile }).to_string();
    format!(
        "set local request.path={}; set local request.method={};\n\
         set local request.headers={};\n\
         select public.require_portal_access();",
        q(&format!("/rpc/{name}")),
        q(verb),
        q(&headers_json),
    )
}

fn json_reply(status: StatusCode, body: Value, extra: &[(&str, &str)]) -> Response {
    let bytes = serde_json::to_vec(&body).unwrap_or_else(|_| b"{}".to_vec());
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    for (k, v) in extra {
        if let (Ok(name), Ok(val)) = (
            header::HeaderName::from_bytes(k.as_bytes()),
            HeaderValue::from_str(v),
        ) {
            headers.insert(name, val);
        }
    }
    (status, headers, bytes).into_response()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum IntegrationOp {
    Courses,
    Enrol,
    Report,
}

#[derive(Clone)]
struct ServerState {
    db: Arc<TestDatabase>,
}

/// Loopback HTTP adapter matching `backend/src/company_integration.rs` and `company_http.rs`.
async fn handle_company_integration(State(state): State<ServerState>, req: Request) -> Response {
    let path = req.uri().path().to_owned();
    let (op, expected_method) = match path.as_str() {
        "/functions/v1/company-integration" => (IntegrationOp::Courses, Method::GET),
        "/functions/v1/company-integration/enrolments" => (IntegrationOp::Enrol, Method::POST),
        "/functions/v1/company-integration/participation" => (IntegrationOp::Report, Method::GET),
        _ => return json_reply(StatusCode::NOT_FOUND, json!({ "error": "not_found" }), &[]),
    };
    if req.method() != expected_method {
        return json_reply(
            StatusCode::METHOD_NOT_ALLOWED,
            json!({ "error": "method_not_allowed" }),
            &[("Allow", expected_method.as_str())],
        );
    }
    if req.headers().contains_key("origin") {
        // Matches company-course-index-contract.ts / academy-openapi 403 const "browser_origin_denied".
        return json_reply(
            StatusCode::FORBIDDEN,
            json!({ "error": "browser_origin_denied" }),
            &[],
        );
    }
    let auth_header = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let Some((p_id, secret)) = parse_bearer_integration_key(auth_header) else {
        return json_reply(
            StatusCode::UNAUTHORIZED,
            json!({ "error": "invalid_credential" }),
            &[],
        );
    };
    let p_id = p_id.to_owned();
    let p_secret_hash = sha256_hex(secret.as_bytes());
    let raw_query = req.uri().query().unwrap_or("").to_owned();

    let result = match op {
        IntegrationOp::Courses => {
            let mut limit: i64 = 25;
            let mut after: Option<String> = None;
            let mut seen_limit = false;
            let mut seen_after = false;
            if !raw_query.is_empty() {
                for (key, value) in form_urlencoded::parse(raw_query.as_bytes()) {
                    if key == "limit" && !seen_limit && is_valid_limit(&value) {
                        seen_limit = true;
                        limit = value.parse::<i64>().unwrap_or(25);
                    } else if key == "after" && !seen_after && is_uuid_lower(&value) {
                        seen_after = true;
                        after = Some(value.into_owned());
                    } else {
                        return json_reply(
                            StatusCode::BAD_REQUEST,
                            json!({ "error": "invalid_query" }),
                            &[],
                        );
                    }
                }
            }
            let after_sql = after.as_deref().map(q).unwrap_or_else(|| "null".to_owned());
            let stmt = format!(
                "begin; set local role service_role;\n\
                 {}\n\
                 select public.integration_course_index({},{},{limit},{after_sql}); commit;",
                gateway("integration_course_index", "POST", "public"),
                q(&p_id),
                q(&p_secret_hash),
            );
            state.db.sql_json(&stmt).await
        }
        IntegrationOp::Report => {
            let entries: Vec<(String, String)> = form_urlencoded::parse(raw_query.as_bytes())
                .map(|(k, v)| (k.into_owned(), v.into_owned()))
                .collect();
            if entries.len() != 1 || entries[0].0 != "course_id" || !is_uuid_lower(&entries[0].1) {
                return json_reply(
                    StatusCode::BAD_REQUEST,
                    json!({ "error": "invalid_request" }),
                    &[],
                );
            }
            let stmt = format!(
                "begin; set local role service_role;\n\
                 {}\n\
                 select public.integration_course_operation({},{},'report',{},null); commit;",
                gateway("integration_course_operation", "POST", "public"),
                q(&p_id),
                q(&p_secret_hash),
                q(&entries[0].1),
            );
            state.db.sql_json(&stmt).await
        }
        IntegrationOp::Enrol => {
            let media = req
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.split(';').next())
                .map(str::trim)
                .unwrap_or("")
                .to_ascii_lowercase();
            if !raw_query.is_empty() || media != "application/json" {
                return json_reply(
                    StatusCode::BAD_REQUEST,
                    json!({ "error": "invalid_request" }),
                    &[],
                );
            }
            let Ok(body_bytes) = to_bytes(req.into_body(), 64 * 1024).await else {
                return json_reply(
                    StatusCode::BAD_REQUEST,
                    json!({ "error": "invalid_request" }),
                    &[],
                );
            };
            let Ok(body) = serde_json::from_slice::<Value>(&body_bytes) else {
                return json_reply(
                    StatusCode::BAD_REQUEST,
                    json!({ "error": "invalid_request" }),
                    &[],
                );
            };
            let Some(obj) = body.as_object() else {
                return json_reply(
                    StatusCode::BAD_REQUEST,
                    json!({ "error": "invalid_request" }),
                    &[],
                );
            };
            let course_id = obj.get("course_id").and_then(Value::as_str).unwrap_or("");
            let participant_id = obj
                .get("participant_id")
                .and_then(Value::as_str)
                .unwrap_or("");
            if obj.len() != 2 || !is_uuid_lower(course_id) || !is_participant_id(participant_id) {
                return json_reply(
                    StatusCode::BAD_REQUEST,
                    json!({ "error": "invalid_request" }),
                    &[],
                );
            }
            let stmt = format!(
                "begin; set local role service_role;\n\
                 {}\n\
                 select public.integration_course_operation({},{},'enrol',{},{}); commit;",
                gateway("integration_course_operation", "POST", "public"),
                q(&p_id),
                q(&p_secret_hash),
                q(course_id),
                q(participant_id),
            );
            state.db.sql_json(&stmt).await
        }
    };

    let Ok(result) = result else {
        return json_reply(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "error": "internal_error" }),
            &[],
        );
    };

    match result["status"].as_str() {
        Some("ok") => match op {
            IntegrationOp::Courses => json_reply(
                StatusCode::OK,
                json!({
                    "items": result["items"],
                    "next_cursor": result["next_cursor"],
                }),
                &[],
            ),
            IntegrationOp::Enrol => json_reply(
                StatusCode::OK,
                json!({
                    "course_id": result["course_id"],
                    "participant_id": result["participant_id"],
                    "status": "enrolled",
                }),
                &[],
            ),
            IntegrationOp::Report => json_reply(
                StatusCode::OK,
                json!({
                    "course_id": result["course_id"],
                    "session_count": result["session_count"],
                    "enrolled_count": result["enrolled_count"],
                    "completed_count": result["completed_count"],
                }),
                &[],
            ),
        },
        Some("denied") => json_reply(
            StatusCode::UNAUTHORIZED,
            json!({ "error": "invalid_credential" }),
            &[],
        ),
        Some("rate_limited") => json_reply(
            StatusCode::TOO_MANY_REQUESTS,
            json!({ "error": "rate_limited" }),
            &[("Retry-After", "60")],
        ),
        Some("not_found") => {
            json_reply(StatusCode::NOT_FOUND, json!({ "error": "not_found" }), &[])
        }
        Some("conflict") => json_reply(
            StatusCode::CONFLICT,
            json!({ "error": "enrolment_unavailable" }),
            &[],
        ),
        _ => json_reply(
            StatusCode::BAD_REQUEST,
            json!({ "error": "invalid_request" }),
            &[],
        ),
    }
}

struct ServerGuard {
    handle: JoinHandle<()>,
}

impl Drop for ServerGuard {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

fn load_legacy_openapi() -> Result<ContractValidator, QaError> {
    let path = repo_root().join("scripts/testing/fixtures/academy-openapi-1.36.0.json.gz");
    let file = File::open(path)?;
    let mut decoder = GzDecoder::new(file);
    let mut text = String::new();
    decoder.read_to_string(&mut text)?;
    let doc: Value = serde_json::from_str(&text)?;
    Ok(ContractValidator::from_value(doc))
}

fn find_operation<'a>(
    contract: &'a ContractValidator,
    operation_id: &str,
) -> Result<(&'a str, &'a str, Vec<String>), QaError> {
    for (path, methods_val) in contract.paths()? {
        let Some(methods) = methods_val.as_object() else {
            continue;
        };
        for (method, op_val) in methods {
            if op_val.get("operationId").and_then(Value::as_str) == Some(operation_id) {
                let query_params = op_val
                    .get("parameters")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter(|p| p.get("in").and_then(Value::as_str) == Some("query"))
                            .filter_map(|p| {
                                p.get("name").and_then(Value::as_str).map(str::to_owned)
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                return Ok((path.as_str(), method.as_str(), query_params));
            }
        }
    }
    Err(QaError::new(format!(
        "Unknown operation for this Academy contract: {operation_id}"
    )))
}

fn build_contract_request(
    http: &reqwest::Client,
    base: &str,
    contract: &ContractValidator,
    operation_id: &str,
    integration_key: &str,
    query: &[(&str, String)],
    body: Option<&Value>,
) -> Result<reqwest::RequestBuilder, QaError> {
    let (path, method, allowed_query) = find_operation(contract, operation_id)?;
    if !is_valid_integration_key_format(integration_key) {
        return Err(QaError::new("An Academy integration key is required."));
    }
    for (k, _) in query {
        if !allowed_query.iter().any(|allowed| allowed == k) {
            return Err(QaError::new(format!("Undocumented query parameter: {k}")));
        }
    }
    let mut url = reqwest::Url::parse(&format!("{base}{path}"))
        .map_err(|e| QaError::new(format!("Invalid URL: {e}")))?;
    if !query.is_empty() {
        let mut pairs = url.query_pairs_mut();
        for (k, v) in query {
            pairs.append_pair(k, v);
        }
    }
    let req_method = reqwest::Method::from_bytes(method.to_ascii_uppercase().as_bytes())
        .map_err(|e| QaError::new(format!("Invalid method: {e}")))?;
    let mut builder = http
        .request(req_method, url)
        .header("Authorization", format!("Bearer {integration_key}"));
    if let Some(payload) = body {
        builder = builder.json(payload);
    }
    Ok(builder)
}

async fn contract_response(
    relative_path: &str,
    method: &str,
    response: reqwest::Response,
    expected_status: u16,
    contract: &ContractValidator,
) -> Result<Value, QaError> {
    assert_eq!(response.status().as_u16(), expected_status);
    let body: Value = response.json().await?;
    contract.validate_path_response(relative_path, method, expected_status, &body)?;
    Ok(body)
}

fn assert_rejects_match<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err("expected SQL/RPC rejection");
    assert!(
        err.matches(pattern),
        "expected error matching {pattern:?}, got: {err}"
    );
}

#[tokio::test]
async fn db_academy_course_index() {
    if !require_portal_test_mode("db_academy_course_index") {
        return;
    }

    let legacy_openapi = Arc::new(load_legacy_openapi().expect("load legacy 1.36.0 OpenAPI"));
    let current_openapi = ContractValidator::academy();

    for edition in ["customer-managed", "customer-self-hosted"] {
        let legacy_contract = Arc::clone(&legacy_openapi);
        with_default_test_database("academy_course_index", |db| async move {
            let admin = random_uuid();
            let manager = random_uuid();
            let org = random_uuid();
            let foreign = random_uuid();
            let template = random_uuid();
            let first = random_uuid();
            let second = random_uuid();
            let third = random_uuid();
            let next_published = random_uuid();
            let learner = random_uuid();

            let now = now_ms();
            let date = |days: i64| format_utc_millis(now + days * 86_400_000);
            let terms = AcademyTerms {
                installation_id: random_uuid(),
                edition: edition.to_owned(),
                release_commit: "5d".repeat(20),
                issued_at: date(-3)?,
                starts_at: date(-2)?,
                expires_at: date(4)?,
                grace_until: date(6)?,
                modules: ["lms".to_owned()],
                limits: AcademyLimits {
                    seat_count: 10,
                    storage_bytes: 1_000_000,
                    api_requests_per_minute: 100,
                },
            };
            let keypair = AcademyKeyPair::generate()?;
            let envelope = sign_academy_licence(&terms, &keypair.signing_key)?;
            let expected = AcademyExpected::from(&terms);

            prepare_academy_installation(
                &db,
                &PrepareAcademyOptions {
                    envelope: envelope.clone(),
                    public_key: keypair.verifying_key,
                    expected: expected.clone(),
                    now_ms: Some(now),
                    first_administrator: None,
                    release_pdf_brand: None,
                },
            )
            .await?;
            configure_academy_course_access(
                &db,
                &AcademyCourseAccessOptions {
                    envelope: envelope.clone(),
                    public_key: keypair.verifying_key,
                    expected: expected.clone(),
                    now_ms: Some(now),
                    enabled: true,
                    release_pdf_brand: None,
                },
            )
            .await?;

            db.sql(&format!(
                "\n      insert into auth.users(id,email,email_confirmed_at) values\n\
                 ({adm},'fictional-index-admin@example.invalid',now()),\n\
                 ({mgr},'fictional-index-manager@example.invalid',now()),\n\
                 ({lrn},'fictional-index-learner@example.invalid',now());\n\
               insert into public.user_roles(user_id,role) values\n\
                 ({adm},'admin'),({mgr},'management'),({lrn},'participant');\n\
               insert into public.organisations(id,name) values\n\
                 ({org},'Fictional training organisation'),({frn},'Different training organisation');\n\
               insert into public.course_templates(id,title) values({tpl},'Published training');\n\
               insert into public.course_runs(id,template_id,organisation_id,published,time_zone) values\n\
                 ({c1},{tpl},{org},true,'UTC'),\n\
                 ({c2},{tpl},{org},false,'UTC'),\n\
                 ({c3},{tpl},{frn},true,'UTC'),\n\
                 ({c4},{tpl},{org},true,'UTC');",
                adm = q(&admin),
                mgr = q(&manager),
                lrn = q(&learner),
                org = q(&org),
                frn = q(&foreign),
                tpl = q(&template),
                c1 = q(&first),
                c2 = q(&second),
                c3 = q(&third),
                c4 = q(&next_published),
            ))
            .await?;

            let call = |who: &str, name: &str, params: &str| {
                let db_c = db.clone();
                let who = who.to_owned();
                let stmt = format!(
                    "{}select public.{name}({params});",
                    gateway(name, "POST", "public")
                );
                async move { db_c.actor_json(&who, &stmt).await }
            };
            let list_keys = |who: &str| call(who, "company_integration_keys", &q(&org));
            let issue = |who: &str, key: Option<&str>, version: Option<i64>, company: &str| {
                let db_c = db.clone();
                let who = who.to_owned();
                let company = company.to_owned();
                let key_owned = key.map(str::to_owned);
                async move {
                    let exp = date(3)?;
                    let params = format!(
                        "{},'External course index',{},{},{}",
                        q(&company),
                        q(&exp),
                        key_owned.as_deref().map(q).unwrap_or_else(|| "null".to_owned()),
                        version
                            .map(|v| v.to_string())
                            .unwrap_or_else(|| "null".to_owned()),
                    );
                    db_c.actor_json(
                        &who,
                        &format!(
                            "{}select public.issue_company_integration_key({params});",
                            gateway("issue_company_integration_key", "POST", "public")
                        ),
                    )
                    .await
                }
            };

            let app = Router::new()
                .fallback(handle_company_integration)
                .with_state(ServerState { db: db.clone() });
            let listener = TcpListener::bind("127.0.0.1:0").await?;
            let port = listener.local_addr()?.port();
            let base = format!("http://127.0.0.1:{port}");
            let _server = ServerGuard {
                handle: tokio::spawn(async move {
                    let _ = axum::serve(listener, app).await;
                }),
            };

            let http = reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .build()?;

            let request = |integration_key: &str,
                           query: Vec<(&'static str, String)>,
                           sender: &ContractValidator| {
                let built = build_contract_request(
                    &http,
                    &base,
                    sender,
                    "integrationCourseIndex",
                    integration_key,
                    &query,
                    None,
                );
                async move { Ok::<reqwest::Response, QaError>(built?.send().await?) }
            };
            let raw_request = |path_and_query: &str,
                               method: reqwest::Method,
                               credential: &str,
                               extra_headers: Vec<(&'static str, String)>| {
                let mut builder = http
                    .request(method, format!("{base}{path_and_query}"))
                    .header("Authorization", format!("Bearer {credential}"));
                for (k, v) in extra_headers {
                    builder = builder.header(k, v);
                }
                async move { Ok::<reqwest::Response, QaError>(builder.send().await?) }
            };

            assert_rejects_match(list_keys(&manager).await, "42501");
            assert_rejects_match(issue(&manager, None, None, &org).await, "42501");
            assert_rejects_match(
                call(
                    &admin,
                    "issue_company_integration_key",
                    &format!("{},'No expiry on internal installs only',null,null,null", q(&org)),
                )
                .await,
                "22023",
            );
            assert_rejects_match(
                db.actor(&admin, &gateway("integration_course_index", "POST", "public"))
                    .await,
                "42501",
            );
            assert_rejects_match(
                db.sql(&format!(
                    "begin;set local role service_role;\n      {} commit;",
                    gateway("integration_course_index", "POST", "private")
                ))
                .await,
                "42501",
            );

            let webhook = call(
                &admin,
                "academy_subscribe_course_webhook",
                &format!("{},'reviewed-callback'", q(&org)),
            )
            .await?;
            assert_eq!(list_keys(&admin).await?, json!([]));
            let webhook_id = webhook["id"]
                .as_str()
                .ok_or_else(|| QaError::new("webhook missing id"))?;
            let webhook_key_id = db
                .sql(&format!(
                    "select integration_id from private.company_course_webhooks where id={}",
                    q(webhook_id)
                ))
                .await?;
            assert_rejects_match(
                db.actor(
                    &admin,
                    &format!(
                        "select public.revoke_company_integration_key({},1)",
                        q(&webhook_key_id)
                    ),
                )
                .await,
                "PT409",
            );

            let created = issue(&admin, None, None, &org).await?;
            let created_id = created["id"]
                .as_str()
                .ok_or_else(|| QaError::new("created missing id"))?
                .to_owned();
            let created_cred = created["credential"]
                .as_str()
                .ok_or_else(|| QaError::new("created missing credential"))?
                .to_owned();

            let listed = list_keys(&admin).await?;
            assert_eq!(listed.as_array().map(Vec::len), Some(1));
            assert!(
                listed[0]
                    .as_object()
                    .is_some_and(|obj| !obj.contains_key("credential"))
            );

            let mut sorted_courses = [first.clone(), next_published.clone()];
            sorted_courses.sort();
            let [page_one, page_two] = sorted_courses;
            let row = |id: &str| {
                json!({
                    "id": id,
                    "title": "Published training",
                    "time_zone": "UTC",
                })
            };

            let first_page = contract_response(
                INDEX_PATH,
                "get",
                request(&created_cred, vec![("limit", "1".to_owned())], current_openapi).await?,
                200,
                current_openapi,
            )
            .await?;
            assert_eq!(
                first_page,
                json!({
                    "items": [row(&page_one)],
                    "next_cursor": page_one,
                })
            );
            let next_cursor = first_page["next_cursor"]
                .as_str()
                .ok_or_else(|| QaError::new("first_page missing next_cursor"))?
                .to_owned();
            let second_page = contract_response(
                INDEX_PATH,
                "get",
                request(
                    &created_cred,
                    vec![("after", next_cursor), ("limit", "1".to_owned())],
                    current_openapi,
                )
                .await?,
                200,
                current_openapi,
            )
            .await?;
            assert_eq!(
                second_page,
                json!({
                    "items": [row(&page_two)],
                    "next_cursor": null,
                })
            );
            assert_eq!(
                contract_response(
                    INDEX_PATH,
                    "get",
                    request(
                        &created_cred,
                        vec![("limit", "1".to_owned())],
                        &legacy_contract,
                    )
                    .await?,
                    200,
                    &legacy_contract,
                )
                .await?,
                first_page
            );
            assert_eq!(
                contract_response(
                    INDEX_PATH,
                    "get",
                    request(
                        &created_cred,
                        vec![("after", page_two.clone())],
                        current_openapi,
                    )
                    .await?,
                    200,
                    current_openapi,
                )
                .await?,
                json!({ "items": [], "next_cursor": null })
            );

            for query in ["?limit=51", "?limit=1&limit=2", "?after=invalid", "?page=2"] {
                let path_with_q = format!("{INDEX_PATH}{query}");
                contract_response(
                    INDEX_PATH,
                    "get",
                    raw_request(&path_with_q, reqwest::Method::GET, &created_cred, vec![]).await?,
                    400,
                    current_openapi,
                )
                .await?;
            }

            let wrong_method = raw_request(
                INDEX_PATH,
                reqwest::Method::DELETE,
                &created_cred,
                vec![],
            )
            .await?;
            assert_eq!(
                wrong_method.headers().get("Allow").and_then(|v| v.to_str().ok()),
                Some("GET")
            );
            contract_response(INDEX_PATH, "get", wrong_method, 405, current_openapi).await?;

            contract_response(
                INDEX_PATH,
                "get",
                raw_request(
                    INDEX_PATH,
                    reqwest::Method::GET,
                    &created_cred,
                    vec![("Origin", base.clone())],
                )
                .await?,
                403,
                current_openapi,
            )
            .await?;

            let webhook_secret = webhook["signing_secret"]
                .as_str()
                .ok_or_else(|| QaError::new("webhook missing signing_secret"))?;
            let webhook_bearer = format!("lvi_{webhook_key_id}_{webhook_secret}");
            contract_response(
                INDEX_PATH,
                "get",
                request(&webhook_bearer, vec![], current_openapi).await?,
                401,
                current_openapi,
            )
            .await?;

            assert_rejects_match(
                issue(&admin, Some(&created_id), Some(1), &foreign).await,
                "PT409",
            );

            let (rot1, rot2) = tokio::join!(
                issue(&admin, Some(&created_id), Some(1), &org),
                issue(&admin, Some(&created_id), Some(1), &org),
            );
            let mut accepted_rotations = Vec::new();
            let mut refused_rotations = Vec::new();
            for res in [rot1, rot2] {
                match res {
                    Ok(v) => accepted_rotations.push(v),
                    Err(e) => refused_rotations.push(e),
                }
            }
            assert_eq!(accepted_rotations.len(), 1);
            assert_eq!(refused_rotations.len(), 1);
            assert!(refused_rotations[0].matches("PT409"), "{}", refused_rotations[0]);
            let rotated = accepted_rotations.into_iter().next().expect("1 accepted");
            assert_eq!(rotated["version"], 2);
            let rotated_cred = rotated["credential"]
                .as_str()
                .ok_or_else(|| QaError::new("rotated missing credential"))?
                .to_owned();

            contract_response(
                INDEX_PATH,
                "get",
                request(&created_cred, vec![], current_openapi).await?,
                401,
                current_openapi,
            )
            .await?;
            contract_response(
                INDEX_PATH,
                "get",
                request(&rotated_cred, vec![], current_openapi).await?,
                200,
                current_openapi,
            )
            .await?;

            let limited = issue(&admin, None, None, &org).await?;
            let limited_id = limited["id"]
                .as_str()
                .ok_or_else(|| QaError::new("limited missing id"))?;
            let limited_cred = limited["credential"]
                .as_str()
                .ok_or_else(|| QaError::new("limited missing credential"))?;
            db.sql(&format!(
                "update private.company_integration_keys\n      set window_started_at=clock_timestamp(),window_requests=58 where id={}",
                q(limited_id)
            ))
            .await?;
            let (b1, b2, b3, b4) = tokio::join!(
                request(limited_cred, vec![], current_openapi),
                request(limited_cred, vec![], current_openapi),
                request(limited_cred, vec![], current_openapi),
                request(limited_cred, vec![], current_openapi),
            );
            let batch = [b1?, b2?, b3?, b4?];
            let mut statuses: Vec<u16> = batch.iter().map(|r| r.status().as_u16()).collect();
            statuses.sort();
            assert_eq!(statuses, vec![200, 200, 429, 429]);
            for response in batch {
                let status = response.status().as_u16();
                if status == 429 {
                    assert_eq!(
                        response.headers().get("Retry-After").and_then(|v| v.to_str().ok()),
                        Some("60")
                    );
                }
                assert_eq!(
                    response.headers().get("Cache-Control").and_then(|v| v.to_str().ok()),
                    Some("no-store")
                );
                contract_response(INDEX_PATH, "get", response, status, current_openapi).await?;
            }
            assert_eq!(
                db.sql(&format!(
                    "select window_requests from private.company_integration_keys\n      where id={}",
                    q(limited_id)
                ))
                .await?,
                "60"
            );
            db.sql(&format!(
                "update private.company_integration_keys\n      set window_started_at=clock_timestamp()-interval '61 seconds' where id={}",
                q(limited_id)
            ))
            .await?;
            contract_response(
                INDEX_PATH,
                "get",
                request(limited_cred, vec![], current_openapi).await?,
                200,
                current_openapi,
            )
            .await?;
            db.actor(
                &admin,
                &format!(
                    "{}select public.revoke_company_integration_key({},1);",
                    gateway("revoke_company_integration_key", "POST", "public"),
                    q(limited_id),
                ),
            )
            .await?;
            contract_response(
                INDEX_PATH,
                "get",
                request(limited_cred, vec![], current_openapi).await?,
                401,
                current_openapi,
            )
            .await?;

            let issue_scope = |scope: &str| {
                let db_c = db.clone();
                let adm = admin.clone();
                let o = org.clone();
                let sc = scope.to_owned();
                async move {
                    let exp = date(3)?;
                    let params = format!(
                        "{},'Fictional scoped client',{},null,null,{}",
                        q(&o),
                        q(&exp),
                        q(&sc),
                    );
                    db_c.actor_json(
                        &adm,
                        &format!(
                            "{}select public.issue_scoped_company_integration_key({params});",
                            gateway("issue_scoped_company_integration_key", "POST", "public"),
                        ),
                    )
                    .await
                }
            };
            let writer = issue_scope("enrolments.write").await?;
            let reader = issue_scope("reports.read").await?;
            let active_count = list_keys(&admin)
                .await?
                .as_array()
                .ok_or_else(|| QaError::new("listKeys not array"))?
                .iter()
                .filter(|item| item["id"].as_str() != Some(limited_id))
                .count();
            assert_eq!(active_count, 3);

            let participant = db
                .sql(&format!(
                    "select luminovia_user_id from public.profiles where id={}",
                    q(&learner)
                ))
                .await?;
            let enrol = |key: &Value, course: &str, sender: &ContractValidator| {
                let cred = key["credential"].as_str().unwrap_or("");
                let body = json!({ "course_id": course, "participant_id": participant });
                let built = build_contract_request(
                    &http,
                    &base,
                    sender,
                    "integrationEnrolParticipant",
                    cred,
                    &[],
                    Some(&body),
                );
                async move { Ok::<reqwest::Response, QaError>(built?.send().await?) }
            };
            let report = |key: &Value, course: &str, sender: &ContractValidator| {
                let cred = key["credential"].as_str().unwrap_or("");
                let built = build_contract_request(
                    &http,
                    &base,
                    sender,
                    "integrationCourseParticipation",
                    cred,
                    &[("course_id", course.to_owned())],
                    None,
                );
                async move { Ok::<reqwest::Response, QaError>(built?.send().await?) }
            };

            let enrolments_path = format!("{INDEX_PATH}/enrolments");
            let report_path = format!("{INDEX_PATH}/participation");
            contract_response(
                &enrolments_path,
                "post",
                enrol(&reader, &first, current_openapi).await?,
                401,
                current_openapi,
            )
            .await?;
            contract_response(
                &enrolments_path,
                "post",
                enrol(&writer, &first, current_openapi).await?,
                404,
                current_openapi,
            )
            .await?;
            contract_response(
                &report_path,
                "get",
                report(&reader, &third, current_openapi).await?,
                404,
                current_openapi,
            )
            .await?;
            contract_response(
                &report_path,
                "get",
                report(&reader, &second, current_openapi).await?,
                404,
                current_openapi,
            )
            .await?;

            db.sql(&format!(
                "\n      with accepted as (\n\
                 insert into private.company_participant_link_requests(\n\
                   organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at\n\
                 ) values ({org},{adm},gen_random_uuid(),{ptc},{lrn},'accepted',now()+interval '1 day')\n\
                 returning id\n\
               )\n\
               insert into private.company_participant_memberships(organisation_id,user_id,status,link_request_id,invited_by,joined_at)\n\
               select {org},{lrn},'active',id,{adm},now() from accepted;",
                org = q(&org),
                adm = q(&admin),
                ptc = q(&participant),
                lrn = q(&learner),
            ))
            .await?;

            let legacy_writer = issue_scope("enrolments.write").await?;
            let (current_reply, legacy_reply) = tokio::join!(
                enrol(&writer, &first, current_openapi),
                enrol(&legacy_writer, &first, &legacy_contract),
            );
            let (receipt_res, repeated_res) = tokio::join!(
                contract_response(&enrolments_path, "post", current_reply?, 200, current_openapi),
                contract_response(&enrolments_path, "post", legacy_reply?, 200, &legacy_contract),
            );
            let receipt = receipt_res?;
            let repeated = repeated_res?;
            assert_eq!(
                receipt,
                json!({
                    "course_id": first,
                    "participant_id": participant,
                    "status": "enrolled",
                })
            );
            assert_eq!(repeated, receipt);
            assert_eq!(
                contract_response(
                    &enrolments_path,
                    "post",
                    enrol(&writer, &first, current_openapi).await?,
                    200,
                    current_openapi,
                )
                .await?,
                receipt
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.course_enrolments\n      where course_run_id={} and user_id={}",
                    q(&first),
                    q(&learner),
                ))
                .await?,
                "1"
            );
            let writer_id = writer["id"]
                .as_str()
                .ok_or_else(|| QaError::new("writer missing id"))?;
            let legacy_writer_id = legacy_writer["id"]
                .as_str()
                .ok_or_else(|| QaError::new("legacy_writer missing id"))?;
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.audit_events\n      where action='course.enrolment.changed' and resource_id={}\n        and details->>'integration_key_id' in ({},{})",
                    q(&first),
                    q(writer_id),
                    q(legacy_writer_id),
                ))
                .await?,
                "1"
            );
            assert_eq!(
                contract_response(
                    &report_path,
                    "get",
                    report(&reader, &first, &legacy_contract).await?,
                    200,
                    &legacy_contract,
                )
                .await?,
                json!({
                    "course_id": first,
                    "session_count": 0,
                    "enrolled_count": 1,
                    "completed_count": 0,
                })
            );
            db.actor(
                &admin,
                &format!(
                    "{}select public.manage_course_enrolment({},{},'removed');",
                    gateway("manage_course_enrolment", "POST", "public"),
                    q(&first),
                    q(&learner),
                ),
            )
            .await?;
            contract_response(
                &enrolments_path,
                "post",
                enrol(&writer, &first, current_openapi).await?,
                409,
                current_openapi,
            )
            .await?;
            assert_eq!(
                db.sql(&format!(
                    "select status from public.course_enrolments\n      where course_run_id={} and user_id={}",
                    q(&first),
                    q(&learner),
                ))
                .await?,
                "removed"
            );
            assert_rejects_match(
                db.actor(
                    &admin,
                    &gateway("integration_course_operation", "POST", "public"),
                )
                .await,
                "42501",
            );

            configure_academy_course_access(
                &db,
                &AcademyCourseAccessOptions {
                    envelope: envelope.clone(),
                    public_key: keypair.verifying_key,
                    expected: expected.clone(),
                    now_ms: Some(now),
                    enabled: false,
                    release_pdf_brand: None,
                },
            )
            .await?;
            contract_response(
                INDEX_PATH,
                "get",
                request(&rotated_cred, vec![], current_openapi).await?,
                401,
                current_openapi,
            )
            .await?;
            contract_response(
                &report_path,
                "get",
                report(&reader, &first, current_openapi).await?,
                401,
                current_openapi,
            )
            .await?;
            contract_response(
                &enrolments_path,
                "post",
                enrol(&writer, &first, current_openapi).await?,
                401,
                current_openapi,
            )
            .await?;

            configure_academy_course_access(
                &db,
                &AcademyCourseAccessOptions {
                    envelope: envelope.clone(),
                    public_key: keypair.verifying_key,
                    expected: expected.clone(),
                    now_ms: Some(now),
                    enabled: true,
                    release_pdf_brand: None,
                },
            )
            .await?;
            contract_response(
                INDEX_PATH,
                "get",
                request(&rotated_cred, vec![], current_openapi).await?,
                200,
                current_openapi,
            )
            .await?;

            db.sql(&format!(
                "delete from public.user_roles where user_id={} and role='admin'",
                q(&admin)
            ))
            .await?;
            contract_response(
                INDEX_PATH,
                "get",
                request(&rotated_cred, vec![], current_openapi).await?,
                401,
                current_openapi,
            )
            .await?;
            contract_response(
                &report_path,
                "get",
                report(&reader, &first, current_openapi).await?,
                401,
                current_openapi,
            )
            .await?;
            contract_response(
                &enrolments_path,
                "post",
                enrol(&writer, &first, current_openapi).await?,
                401,
                current_openapi,
            )
            .await?;

            println!(
                "PASS {edition} loopback HTTP and native PostgreSQL: current and 1.36 clients, scoped pagination, schemas, quota, concurrent key rotation and enrolment, no replay after removal, disabled profile, issuer role loss, and exact service boundary"
            );
            Ok(())
        })
        .await
        .expect("db_academy_course_index failed");
    }
}
