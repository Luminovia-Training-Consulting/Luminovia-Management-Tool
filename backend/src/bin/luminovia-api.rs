//! Opt-in loopback HTTP transport for the Rust backend.
//! Optional application routes require explicit operator configuration.

#[cfg(feature = "finance-db")]
#[path = "common/account_auth.rs"]
mod account_auth;
mod api_log;
#[cfg(feature = "calendar-api")]
mod calendar;
#[cfg(feature = "finance-db")]
mod finance;
#[cfg(feature = "finance-db")]
mod storage;

use std::{
    error::Error as _,
    future::Future,
    net::SocketAddr,
    process::ExitCode,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use axum::{
    Extension, Json, Router,
    body::{Body, HttpBody, to_bytes},
    extract::Request,
    http::{HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{any, get},
};
use http_body_util::LengthLimitError;
use luminovia_backend::ErrorBody;
use tokio::{net::TcpListener, time::timeout};

const BODY_LIMIT: usize = 16 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
#[cfg(feature = "finance-db")]
const IMPORT_TIMEOUT: Duration = Duration::from_secs(40);
const DRAIN_TIMEOUT: Duration = Duration::from_secs(8);

// IDs correlate responses within this process. They can repeat across restarts
// and carry no authority. Relaxed ordering is enough for the counter.
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy)]
struct RequestId(u64);

/// Serialize only the public code and server-generated correlation ID.
fn api_error(status: StatusCode, code: &'static str, id: RequestId) -> Response {
    (
        status,
        Json(ErrorBody {
            code,
            request_id: id.0,
        }),
    )
        .into_response()
}

/// Supply the structured fallback for paths outside the configured routes.
async fn not_found(Extension(id): Extension<RequestId>) -> Response {
    api_error(StatusCode::NOT_FOUND, "not_found", id)
}

/// Publish the allowed methods for liveness on a method mismatch.
async fn method_not_allowed(Extension(id): Extension<RequestId>) -> Response {
    let mut response = api_error(StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed", id);
    response
        .headers_mut()
        .insert(header::ALLOW, HeaderValue::from_static("GET, HEAD"));
    response
}

/// Keep the retired recovery alias inert while directing callers to native email Auth.
async fn email_recovery_required() -> Response {
    let mut response =
        (StatusCode::GONE, "{\"error\":\"email_recovery_required\"}").into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    response
        .headers_mut()
        .insert(header::VARY, HeaderValue::from_static("Accept-Encoding"));
    response
}

/// Confirm that the process can receive and answer a local request.
async fn live() -> &'static str {
    "ok\n"
}

/// Enforce the byte cap even when the matched route ignores its request body.
/// Preserve request parts, including the server-owned ID, for downstream routing.
async fn bounded_request(request: Request, next: Next, id: RequestId) -> Response {
    let (parts, body) = request.into_parts();
    // The retired recovery route ignores all input. Dispatch it before reading
    // or applying the ordinary body cap, discarding any request body.
    if parts.uri.path() == "/functions/v1/human-recovery" {
        return next.run(Request::from_parts(parts, Body::empty())).await;
    }
    let limit = request_body_limit(parts.uri.path(), &parts.method);
    if body.size_hint().lower() > limit as u64 {
        return api_error(StatusCode::PAYLOAD_TOO_LARGE, "body_too_large", id);
    }

    match to_bytes(body, limit).await {
        Ok(bytes) => {
            next.run(Request::from_parts(parts, Body::from(bytes)))
                .await
        }
        Err(error)
            if error
                .source()
                .is_some_and(|source| source.is::<LengthLimitError>()) =>
        {
            api_error(StatusCode::PAYLOAD_TOO_LARGE, "body_too_large", id)
        }
        Err(_) => api_error(StatusCode::BAD_REQUEST, "invalid_body", id),
    }
}

fn request_body_limit(path: &str, method: &axum::http::Method) -> usize {
    let limit = BODY_LIMIT;
    #[cfg(feature = "finance-db")]
    let limit =
        if method == axum::http::Method::POST {
            match path {
                "/rest/v1/rpc/save_readiness_settings" => 128 * 1024,
                "/rest/v1/rpc/learning_portfolio_command"
                | "/rest/v1/rpc/course_competency_action" => 64 * 1024,
                "/rest/v1/rpc/academy_save_draft_schedule" => 256 * 1024,
                "/rest/v1/rpc/course_content_action" => 1024 * 1024,
                "/rest/v1/rpc/course_h5p_action" | "/rest/v1/rpc/course_scorm_action" => 256 * 1024,
                "/rest/v1/rpc/save_course_scorm_runtime" => 64 * 1024,
                "/rest/v1/rpc/course_weighted_gradebook_command" => 32 * 1024,
                "/rest/v1/rpc/preview_training_block_import"
                | "/rest/v1/rpc/import_training_blocks" => 2048 * 1024,
                "/rest/v1/rpc/bind_training_block_internal_documents" => 256 * 1024,
                "/rest/v1/rpc/review_training_block" => 64 * 1024,
                "/rest/v1/rpc/course_assignment_action" => 96 * 1024,
                "/rest/v1/rpc/save_course_exam_grades"
                | "/rest/v1/rpc/import_course_exam_grades" => 64 * 1024,
                "/rest/v1/rpc/publish_course_welcome_content"
                | "/rest/v1/rpc/course_question_bank_action" => 256 * 1024,
                "/rest/v1/rpc/course_text_exam_action" => 512 * 1024,
                "/rest/v1/rpc/save_course_lti_tool" => 32 * 1024,
                "/rest/v1/rpc/save_work_task" => 64 * 1024,
                "/rest/v1/rpc/course_workspace_action" => 512 * 1024,
                "/rest/v1/rpc/company_import_course_json"
                | "/rest/v1/rpc/company_import_course_json_batch_item"
                | "/rest/v1/rpc/course_catalogue_json_apply" => 768 * 1024,
                path if luminovia_backend::invoice_repository::IMPORT_ROUTES.contains(&path) => {
                    768 * 1024
                }
                "/rest/v1/rpc/import_table_row" => 128 * 1024,
                "/rest/v1/rpc/save_profile_details" => 80 * 1024,
                "/rest/v1/rpc/save_account_profile" => 128 * 1024,
                "/rest/v1/rpc/plan_course_series"
                | "/rest/v1/rpc/revise_course_series"
                | "/rest/v1/rpc/course_h5p_question_import"
                | "/rest/v1/rpc/course_h5p_collection_import" => 256 * 1024,
                "/rest/v1/rpc/submit_company_invoice_intake"
                | "/rest/v1/rpc/register_customer_invoice"
                | "/rest/v1/rpc/register_customer_credit_note" => 32 * 1024,
                "/rest/v1/rpc/academy_learning_action" => 512 * 1024,
                "/rest/v1/rpc/academy_create_course_draft" => 64 * 1024,
                "/rest/v1/rpc/import_chat_archive" => 10240 * 1024,
                "/rest/v1/rpc/import_chat_message_drafts" => 512 * 1024,
                "/rest/v1/rpc/send_course_chat_message"
                | "/rest/v1/rpc/send_course_chat_attachment"
                | "/rest/v1/rpc/send_message"
                | "/rest/v1/rpc/edit_message"
                | "/rest/v1/rpc/send_message_with_mentions"
                | "/rest/v1/rpc/send_chat_reply"
                | "/rest/v1/rpc/edit_message_with_mentions" => 64 * 1024,
                "/rest/v1/rpc/save_wiki_page" => 256 * 1024,
                "/rest/v1/rpc/save_work_template" => 64 * 1024,
                "/rest/v1/rpc/apply_work_template" => 128 * 1024,
                "/rest/v1/rpc/platform_json_plan" => 768 * 1024,
                "/rest/v1/rpc/consume_lti_launch"
                | "/rest/v1/rpc/lti_begin_dynamic_registration" => 32 * 1024,
                luminovia_backend::invoice_repository::BATCH => 2 * 1024 * 1024,
                "/rest/v1/rpc/configure_learning_program_curriculum" => 512 * 1024,
                "/rest/v1/rpc/import_course_session_attendance"
                | "/rest/v1/rpc/save_course_session_attendance"
                | "/rest/v1/rpc/sign_course_lesson_log" => 512 * 1024,
                path if luminovia_backend::invoice_repository::CATALOGUE_ROUTES.contains(&path)
                    || matches!(
                        path,
                        "/rest/v1/rpc/create_forum_thread"
                            | "/rest/v1/rpc/edit_forum_post"
                            | "/rest/v1/rpc/add_forum_post"
                            | "/rest/v1/rpc/manage_announcement"
                            | "/rest/v1/rpc/create_support_ticket"
                            | "/rest/v1/rpc/update_support_ticket"
                            | "/rest/v1/rpc/save_learning_program"
                    )
                    || luminovia_backend::invoice_repository::EDITOR_ROUTES.contains(&path) =>
                {
                    256 * 1024
                }
                "/rest/v1/rpc/save_client_request_brief" | "/rest/v1/rpc/save_job_briefing" => {
                    64 * 1024
                }
                "/rest/v1/rpc/submit_company_assignment_change"
                | "/rest/v1/rpc/save_assignment_change" => 128 * 1024,
                "/rest/v1/rpc/training_offer_creator_draft_action" => 256 * 1024,
                "/rest/v1/rpc/create_job"
                | "/rest/v1/rpc/create_capacity_job"
                | "/rest/v1/rpc/create_client_request"
                | "/rest/v1/rpc/create_client_request_with_brief"
                | "/rest/v1/rpc/repeat_client_request"
                | "/rest/v1/rpc/create_commission_job"
                | "/rest/v1/rpc/create_course_run_job"
                | "/rest/v1/rpc/create_training_offer_from_preset"
                | "/rest/v1/rpc/apply_job_direct_edit"
                | "/rest/v1/rpc/manage_job_offer" => 256 * 1024,
                "/rest/v1/rpc/save_delivery_draft"
                | "/rest/v1/rpc/assignment_calendar_metadata" => 64 * 1024,
                "/rest/v1/rpc/apply_json_calendar_commands" => 2 * 1024 * 1024,
                "/rest/v1/rpc/import_my_calendar" => 8 * 1024 * 1024,
                "/rest/v1/rpc/manage_global_event"
                | "/rest/v1/rpc/create_my_personal_event_series" => 128 * 1024,
                "/rest/v1/rpc/save_training_delivery" => 1024 * 1024,
                "/rest/v1/rpc/save_training_venue"
                | "/rest/v1/rpc/save_internal_course_prices"
                | "/rest/v1/rpc/training_offer_compensation"
                | "/rest/v1/rpc/training_commercial_presets" => 256 * 1024,
                _ => limit,
            }
        } else {
            limit
        };
    #[cfg(not(feature = "finance-db"))]
    let _ = (path, method);
    limit
}

#[cfg(all(test, feature = "finance-db"))]
#[test]
fn import_and_catalogue_body_caps_are_768kib() {
    use axum::http::Method;
    for path in [
        "/rest/v1/rpc/import_course_json",
        "/rest/v1/rpc/import_course_json_batch_item",
        "/rest/v1/rpc/company_import_course_json",
        "/rest/v1/rpc/company_import_course_json_batch_item",
        "/rest/v1/rpc/course_catalogue_json_apply",
        "/rest/v1/rpc/platform_json_plan",
    ] {
        assert_eq!(
            request_body_limit(path, &Method::POST),
            768 * 1024,
            "{path}"
        );
        assert_eq!(request_body_limit(path, &Method::GET), BODY_LIMIT, "{path}");
    }
    assert_eq!(
        request_body_limit("/rest/v1/rpc/create_forum_thread", &Method::POST),
        256 * 1024
    );
}

fn request_budget(path: &str, method: &axum::http::Method) -> Duration {
    if cfg!(feature = "calendar-api") && path == "/functions/v1/calendar-feed" {
        return Duration::from_secs(11);
    }
    if cfg!(feature = "finance-db") && path == "/functions/v1/mail-admin" {
        return Duration::from_secs(32);
    }
    // Import, batch, export, and document-reservation RPCs run multi-step
    // transactions with an extended 15 s PostgreSQL statement_timeout. Allow
    // up to 40 s while staying below the proxy's 45 s response deadline. Reads
    // outside these endpoints keep the short deadline.
    #[cfg(feature = "finance-db")]
    if method == axum::http::Method::POST
        && (luminovia_backend::invoice_repository::IMPORT_ROUTES.contains(&path)
            || matches!(
                path,
                "/rest/v1/rpc/company_import_course_json"
                    | "/rest/v1/rpc/company_import_course_json_batch_item"
                    | "/rest/v1/rpc/platform_json_plan"
                    | "/rest/v1/rpc/course_json_batch_existing"
                    | "/rest/v1/rpc/course_json_export"
                    | "/rest/v1/rpc/course_catalogue_json_apply"
                    | "/rest/v1/rpc/import_training_blocks"
                    | "/rest/v1/rpc/import_table_row"
                    | "/rest/v1/rpc/reserve_document"
            ))
    {
        return IMPORT_TIMEOUT;
    }
    #[cfg(not(feature = "finance-db"))]
    let _ = method;
    REQUEST_TIMEOUT
}

#[cfg(all(test, feature = "finance-db"))]
#[test]
fn import_deadline_is_exact_and_inside_the_proxy_window() {
    use axum::http::Method;
    for path in luminovia_backend::invoice_repository::IMPORT_ROUTES
        .iter()
        .copied()
        .chain([
            "/rest/v1/rpc/company_import_course_json",
            "/rest/v1/rpc/company_import_course_json_batch_item",
            "/rest/v1/rpc/platform_json_plan",
            "/rest/v1/rpc/course_json_batch_existing",
            "/rest/v1/rpc/course_json_export",
            "/rest/v1/rpc/course_catalogue_json_apply",
            "/rest/v1/rpc/import_training_blocks",
            "/rest/v1/rpc/import_table_row",
            "/rest/v1/rpc/reserve_document",
        ])
    {
        let budget = request_budget(path, &Method::POST);
        assert!(budget >= REQUEST_TIMEOUT && budget < Duration::from_secs(45));
        assert_eq!(budget, Duration::from_secs(40));
        assert_eq!(request_budget(path, &Method::GET), REQUEST_TIMEOUT);
        assert_eq!(
            request_budget(&format!("{path}/extra"), &Method::POST),
            REQUEST_TIMEOUT
        );
    }
    assert_eq!(
        request_budget("/health/live", &Method::GET),
        REQUEST_TIMEOUT
    );
}

#[cfg(feature = "finance-db")]
const GZIP_MIN_BYTES: u64 = 1024;
#[cfg(feature = "finance-db")]
const GZIP_BLOCKING_THRESHOLD: usize = 16_384;
#[cfg(feature = "finance-db")]
const MAX_GZIP_BODY: usize = 16 * 1024 * 1024;

#[cfg(feature = "finance-db")]
fn gzip_compress(input: &[u8]) -> Option<Vec<u8>> {
    use std::io::Write as _;
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    encoder.write_all(input).ok()?;
    encoder.finish().ok()
}

/// Parse an RFC 9110 quality value (`0`, `1`, `0.xxx`, `1.000`).
#[cfg(feature = "finance-db")]
fn parse_qvalue(input: &str) -> Option<f32> {
    if input == "0" || input == "1" {
        return input.parse().ok();
    }
    if let Some(frac) = input.strip_prefix("0.")
        && frac.len() <= 3
        && frac.bytes().all(|b| b.is_ascii_digit())
    {
        return input.parse().ok();
    } else if let Some(frac) = input.strip_prefix("1.")
        && frac.len() <= 3
        && frac.bytes().all(|b| b == b'0')
    {
        return Some(1.0);
    }
    None
}

/// Parse an RFC 9110 `Accept-Encoding` header set for `gzip` support.
/// Explicit `gzip`/`x-gzip` entries take precedence over `*`; a zero quality
/// value (`q=0`) rejects compression even when `*` is present.
#[cfg(feature = "finance-db")]
fn accepts_gzip<'a>(values: impl IntoIterator<Item = &'a HeaderValue>) -> bool {
    let mut explicit: Option<f32> = None;
    let mut wildcard: Option<f32> = None;

    for raw_value in values {
        let Ok(header_str) = raw_value.to_str() else {
            continue;
        };
        for item in header_str.split(',') {
            let trimmed = item.trim();
            if trimmed.is_empty() {
                continue;
            }
            let mut parts = trimmed.split(';');
            let token = parts.next().unwrap_or("").trim().to_ascii_lowercase();
            if token.is_empty() {
                continue;
            }
            let mut q = 1.0_f32;
            let mut seen_q = false;
            let mut valid = true;
            for param in parts {
                let param = param.trim();
                if param.is_empty() {
                    continue;
                }
                let Some((key, val)) = param.split_once('=') else {
                    valid = false;
                    break;
                };
                if key.trim().eq_ignore_ascii_case("q") {
                    if seen_q {
                        valid = false;
                        break;
                    }
                    seen_q = true;
                    match parse_qvalue(val.trim()) {
                        Some(parsed) => q = parsed,
                        None => {
                            valid = false;
                            break;
                        }
                    }
                }
            }
            if !valid {
                continue;
            }
            if matches!(token.as_str(), "gzip" | "x-gzip") {
                explicit = Some(match explicit {
                    Some(prev) if prev == 0.0 || q == 0.0 => 0.0,
                    Some(prev) => prev.max(q),
                    None => q,
                });
            } else if token == "*" {
                wildcard = Some(match wildcard {
                    Some(prev) if prev == 0.0 || q == 0.0 => 0.0,
                    Some(prev) => prev.max(q),
                    None => q,
                });
            }
        }
    }

    match explicit {
        Some(q) => q > 0.0,
        None => wildcard.is_some_and(|q| q > 0.0),
    }
}

#[cfg(feature = "finance-db")]
fn is_breach_sensitive_path(path: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "/functions/v1/human-login",
        "/functions/v1/human-recovery",
        "/functions/v1/accounts/v1/sessions",
    ];
    PREFIXES.iter().any(|prefix| {
        path == *prefix
            || path
                .strip_prefix(prefix)
                .is_some_and(|rest| rest.starts_with('/'))
    })
}

#[cfg(feature = "finance-db")]
fn is_compressible_content_type(headers: &axum::http::HeaderMap) -> bool {
    let Some(value) = headers.get(header::CONTENT_TYPE) else {
        return false;
    };
    let Ok(raw) = value.to_str() else {
        return false;
    };
    let media_type = raw
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    media_type == "application/json"
        || media_type == "image/svg+xml"
        || media_type.starts_with("text/")
}

#[cfg(feature = "finance-db")]
fn append_vary_accept_encoding(headers: &mut axum::http::HeaderMap) {
    let mut existing = Vec::new();
    for value in headers.get_all(header::VARY) {
        let Ok(raw) = value.to_str() else {
            return;
        };
        for token in raw.split(',').map(str::trim).filter(|t| !t.is_empty()) {
            if token.eq_ignore_ascii_case("accept-encoding") || token == "*" {
                return;
            }
            existing.push(token.to_owned());
        }
    }
    existing.push("Accept-Encoding".to_owned());
    if let Ok(value) = HeaderValue::from_str(&existing.join(", ")) {
        headers.insert(header::VARY, value);
    }
}

#[cfg(feature = "finance-db")]
async fn maybe_gzip_response(
    response: Response,
    method: &axum::http::Method,
    path: &str,
    client_accepts_gzip: bool,
) -> Response {
    let status = response.status();
    if status.is_informational()
        || matches!(status, StatusCode::NO_CONTENT | StatusCode::NOT_MODIFIED)
        || response.headers().contains_key(header::CONTENT_ENCODING)
        || is_breach_sensitive_path(path)
        || !is_compressible_content_type(response.headers())
    {
        return response;
    }

    let (mut parts, body) = response.into_parts();
    append_vary_accept_encoding(&mut parts.headers);

    if !client_accepts_gzip
        || *method == axum::http::Method::HEAD
        || !body
            .size_hint()
            .upper()
            .is_some_and(|n| n >= GZIP_MIN_BYTES && n <= MAX_GZIP_BODY as u64)
    {
        return Response::from_parts(parts, body);
    }

    let raw = match to_bytes(body, MAX_GZIP_BODY).await {
        Ok(bytes) => bytes,
        Err(_) => {
            return Response::builder()
                .status(StatusCode::INTERNAL_SERVER_ERROR)
                .body(Body::empty())
                .unwrap_or_else(|_| Response::new(Body::empty()));
        }
    };
    if (raw.len() as u64) < GZIP_MIN_BYTES {
        return Response::from_parts(parts, Body::from(raw));
    }

    let compressed = if raw.len() >= GZIP_BLOCKING_THRESHOLD {
        let input = raw.clone();
        match tokio::task::spawn_blocking(move || gzip_compress(&input)).await {
            Ok(Some(bytes)) => bytes,
            _ => return Response::from_parts(parts, Body::from(raw)),
        }
    } else {
        let Some(bytes) = gzip_compress(&raw) else {
            return Response::from_parts(parts, Body::from(raw));
        };
        bytes
    };
    if compressed.len() >= raw.len() {
        return Response::from_parts(parts, Body::from(raw));
    }

    parts
        .headers
        .insert(header::CONTENT_ENCODING, HeaderValue::from_static("gzip"));
    parts
        .headers
        .insert(header::CONTENT_LENGTH, HeaderValue::from(compressed.len()));
    Response::from_parts(parts, Body::from(compressed))
}

/// Apply correlation and the deadline to every request admitted by the router.
/// An elapsed deadline drops the in-flight body read or handler future.
async fn transport(mut request: Request, next: Next) -> Response {
    let route = request
        .extensions()
        .get::<axum::extract::MatchedPath>()
        .cloned();
    let id = RequestId(NEXT_ID.fetch_add(1, Ordering::Relaxed));
    request.headers_mut().remove("x-request-id");
    request.extensions_mut().insert(id);

    #[cfg(feature = "finance-db")]
    let (method, path, client_accepts_gzip) = (
        request.method().clone(),
        request.uri().path().to_owned(),
        accepts_gzip(request.headers().get_all(header::ACCEPT_ENCODING)),
    );

    let budget = request_budget(request.uri().path(), request.method());
    let mut response = match timeout(budget, bounded_request(request, next, id)).await {
        Ok(response) => response,
        Err(_) => api_error(StatusCode::REQUEST_TIMEOUT, "request_timeout", id),
    };
    response
        .headers_mut()
        .insert("x-request-id", HeaderValue::from(id.0));
    response
        .headers_mut()
        .entry(header::CACHE_CONTROL)
        .or_insert(HeaderValue::from_static("no-store"));
    #[cfg(feature = "finance-db")]
    {
        response = maybe_gzip_response(response, &method, &path, client_accepts_gzip).await;
    }
    if let Some(route) = route {
        response.extensions_mut().insert(route);
    }
    response
}

/// Place the Tower-backed Axum middleware around the route and both fallbacks.
fn router(application: Router) -> Router {
    Router::new()
        .route("/health/live", get(live).head(live))
        .route("/functions/v1/human-recovery", any(email_recovery_required))
        .merge(application)
        .fallback(not_found)
        .method_not_allowed_fallback(method_not_allowed)
        .layer(middleware::from_fn(transport))
}

/// Operator configuration requires a numeric loopback socket and nonzero port.
/// Tests can separately supply a listener bound with an explicit port zero.
fn parse_bind(input: &str) -> Result<SocketAddr, &'static str> {
    let address = input
        .parse::<SocketAddr>()
        .map_err(|_| "LUMINOVIA_API_BIND must be an IP socket address")?;
    if !address.ip().is_loopback() || address.port() == 0 {
        return Err("LUMINOVIA_API_BIND must use loopback and a nonzero port");
    }
    Ok(address)
}

/// Register the supported operating-system signals before serving requests.
fn shutdown_signal() -> std::io::Result<impl Future<Output = ()>> {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};

        let mut interrupt = signal(SignalKind::interrupt())?;
        let mut terminate = signal(SignalKind::terminate())?;
        Ok(async move {
            tokio::select! {
                _ = interrupt.recv() => {},
                _ = terminate.recv() => {},
            }
        })
    }

    #[cfg(windows)]
    {
        let mut interrupt = tokio::signal::windows::ctrl_c()?;
        Ok(async move {
            let _ = interrupt.recv().await;
        })
    }
}

/// Own the serving future through shutdown. Start the drain budget only after
/// the stop signal. On expiry, returning from main drops the dedicated runtime
/// and its remaining asynchronous connection tasks.
#[cfg(feature = "finance-db")]
async fn serve(
    listener: TcpListener,
    app: Router,
    stop: impl Future<Output = ()>,
) -> Result<(), &'static str> {
    let (trigger, shutdown) = tokio::sync::watch::channel(false);
    let mut tasks = tokio::task::JoinSet::new();
    tokio::pin!(stop);

    loop {
        tokio::select! {
            biased;
            _ = &mut stop => break,
            Some(_) = tasks.join_next(), if !tasks.is_empty() => {},
            accepted = listener.accept() => {
                let (stream, _) = accepted.map_err(|_| "HTTP server failed")?;
                let _ = stream.set_nodelay(true);
                let mut rx = shutdown.clone();
                let service = hyper_util::service::TowerToHyperService::new(app.clone());
                tasks.spawn(async move {
                    let conn = hyper::server::conn::http1::Builder::new()
                        .keep_alive(true)
                        .timer(hyper_util::rt::TokioTimer::new())
                        .header_read_timeout(Duration::from_secs(10))
                        .serve_connection(hyper_util::rt::TokioIo::new(stream), service);
                    tokio::pin!(conn);
                    tokio::select! {
                        biased;
                        _ = rx.changed() => {
                            conn.as_mut().graceful_shutdown();
                            let _ = conn.await;
                        }
                        _ = &mut conn => {}
                    }
                });
            }
        }
    }

    drop(listener);
    let _ = trigger.send(true);
    timeout(DRAIN_TIMEOUT, async move {
        while tasks.join_next().await.is_some() {}
    })
    .await
    .map_err(|_| "HTTP shutdown exceeded the drain deadline")?;
    Ok(())
}

/// Own the serving future through shutdown. Start the drain budget only after
/// the stop signal. On expiry, returning from main drops the dedicated runtime
/// and its remaining asynchronous connection tasks.
#[cfg(not(feature = "finance-db"))]
async fn serve(
    listener: TcpListener,
    app: Router,
    stop: impl Future<Output = ()>,
) -> Result<(), &'static str> {
    let (trigger, shutdown) = tokio::sync::oneshot::channel::<()>();
    let server = async move {
        axum::serve(listener, app)
            .with_graceful_shutdown(async {
                let _ = shutdown.await;
            })
            .await
    };
    tokio::pin!(server);

    tokio::select! {
        biased;
        _ = stop => {},
        result = &mut server => return result.map_err(|_| "HTTP server failed"),
    }

    let _ = trigger.send(());
    timeout(DRAIN_TIMEOUT, server)
        .await
        .map_err(|_| "HTTP shutdown exceeded the drain deadline")?
        .map_err(|_| "HTTP server failed during shutdown")
}

/// Validate configuration and start the listener. All diagnostics are fixed
/// strings so configuration values and internal errors stay out of logs.
async fn run() -> Result<(), &'static str> {
    let bind = std::env::var("LUMINOVIA_API_BIND")
        .map_err(|_| "Set LUMINOVIA_API_BIND to an explicit loopback socket address")?;
    let address = parse_bind(&bind)?;
    #[cfg(feature = "calendar-api")]
    let application = calendar::direct::configured(Router::new()).await?;
    #[cfg(not(feature = "calendar-api"))]
    let application = Router::new();
    #[cfg(feature = "finance-db")]
    let (api, repository) = finance::configured_routes(
        std::env::var_os("LUMINOVIA_FINANCE_SUPABASE_URL"),
        std::env::var_os("LUMINOVIA_FINANCE_PUBLISHABLE_KEY"),
    )
    .await?;
    #[cfg(feature = "finance-db")]
    let application = application.merge(api);
    let signal = shutdown_signal().map_err(|_| "Could not register HTTP shutdown signals")?;
    let listener = TcpListener::bind(address)
        .await
        .map_err(|_| "Could not bind the HTTP listener")?;
    let app = router(application);
    #[cfg(feature = "finance-db")]
    let app = finance::portal::configured(app, repository)?;
    let (app, drained) = api_log::attach(app)?;
    let result = serve(listener, app, signal).await;
    let _ = drained.recv_timeout(Duration::from_millis(500));
    result
}

/// Report startup or drain failure through the process exit status.
#[tokio::main(flavor = "multi_thread", worker_threads = 4)]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpStream,
        sync::oneshot,
    };

    /// Operator binds accept both loopback families and reject implicit or
    /// ephemeral configuration. The TCP fixture exercises port zero separately.
    #[test]
    fn operator_bind_requires_an_explicit_loopback_socket() {
        for input in ["127.0.0.1:8080", "[::1]:8080"] {
            assert!(parse_bind(input).is_ok(), "{input}");
        }
        for input in [
            "",
            "localhost:8080",
            "127.0.0.1",
            "0.0.0.0:8080",
            "[::]:8080",
            "127.0.0.1:0",
        ] {
            assert!(parse_bind(input).is_err(), "{input}");
        }
    }

    /// Issue one HTTP/1.1 request over the isolated listener and bound the
    /// harness wait so a regression cannot leave the test hanging.
    async fn exchange(address: SocketAddr, request: &[u8]) -> String {
        timeout(Duration::from_secs(10), async {
            let mut socket = TcpStream::connect(address).await.unwrap();
            socket.write_all(request).await.unwrap();
            let mut response = Vec::new();
            socket.read_to_end(&mut response).await.unwrap();
            String::from_utf8(response).unwrap()
        })
        .await
        .expect("TCP exchange exceeded the test deadline")
    }

    /// Read a header without relying on wire casing or header order.
    fn header_value<'a>(headers: &'a str, name: &str) -> &'a str {
        headers
            .lines()
            .filter_map(|line| line.split_once(':'))
            .find_map(|(key, value)| key.eq_ignore_ascii_case(name).then(|| value.trim()))
            .expect("expected response header")
    }

    /// Exercise actual HTTP parsing, liveness, method errors, and a clean
    /// shutdown using a loopback port allocated by the operating system.
    #[tokio::test]
    async fn liveness_and_method_error_over_loopback() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (stop, signal) = oneshot::channel();
        let server = tokio::spawn(serve(listener, router(Router::new()), async {
            signal.await.expect("test sends a shutdown signal");
        }));

        let response = exchange(
            address,
            b"GET /health/live HTTP/1.1\r\nHost: localhost\r\n\
              x-request-id: forged\r\nConnection: close\r\n\r\n",
        )
        .await;
        let (headers, body) = response.split_once("\r\n\r\n").unwrap();
        assert!(headers.starts_with("HTTP/1.1 200 "));
        assert_eq!(body, "ok\n");
        assert_eq!(header_value(headers, "cache-control"), "no-store");
        let live_id = header_value(headers, "x-request-id")
            .parse::<u64>()
            .unwrap();

        let response = exchange(
            address,
            b"POST /health/live HTTP/1.1\r\nHost: localhost\r\n\
              Content-Length: 0\r\nConnection: close\r\n\r\n",
        )
        .await;
        let (headers, body) = response.split_once("\r\n\r\n").unwrap();
        assert!(headers.starts_with("HTTP/1.1 405 "));
        let allowed: Vec<_> = header_value(headers, "allow")
            .split(',')
            .map(str::trim)
            .collect();
        assert!(allowed.contains(&"GET"));
        assert!(allowed.contains(&"HEAD"));
        let error_id = header_value(headers, "x-request-id")
            .parse::<u64>()
            .unwrap();
        assert_ne!(live_id, error_id);
        assert!(body.contains("\"code\":\"method_not_allowed\""));
        assert!(body.contains(&format!("\"request_id\":{error_id}")));

        stop.send(()).unwrap();
        timeout(Duration::from_secs(10), server)
            .await
            .expect("server did not stop")
            .expect("server task panicked")
            .expect("server failed to drain");
    }

    /// The retired alias ignores request bodies, preserves JSON/no-store headers,
    /// and applies to all methods at one exact path. Similar paths do not alias it.
    #[tokio::test]
    async fn retired_email_recovery_alias_is_inert() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (stop, signal) = oneshot::channel();
        let server = tokio::spawn(serve(listener, router(Router::new()), async {
            signal.await.expect("test sends a shutdown signal");
        }));

        for method in ["GET", "POST", "PUT", "DELETE", "OPTIONS"] {
            let request = format!(
                "{method} /functions/v1/human-recovery?email=private%40example.invalid HTTP/1.1\r\nHost: localhost\r\nAccept-Encoding: identity\r\nContent-Length: 20\r\nConnection: close\r\n\r\nprivate request body"
            );
            let response = exchange(address, request.as_bytes()).await;
            let (headers, body) = response.split_once("\r\n\r\n").unwrap();
            assert!(headers.starts_with("HTTP/1.1 410 "), "{headers}");
            assert_eq!(header_value(headers, "cache-control"), "no-store");
            assert_eq!(header_value(headers, "content-type"), "application/json");
            assert_eq!(header_value(headers, "vary"), "Accept-Encoding");
            assert_eq!(body, r#"{"error":"email_recovery_required"}"#);
            assert!(!response.contains("private@example.invalid"));
            assert!(!response.contains("private request body"));
        }

        let head_response = exchange(
            address,
            b"HEAD /functions/v1/human-recovery HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
        )
        .await;
        let (headers, body) = head_response.split_once("\r\n\r\n").unwrap();
        assert!(headers.starts_with("HTTP/1.1 410 "), "{headers}");
        assert_eq!(header_value(headers, "content-type"), "application/json");
        assert!(body.is_empty());

        let oversized = exchange(
            address,
            b"POST /functions/v1/human-recovery HTTP/1.1\r\nHost: localhost\r\nContent-Length: 16777216\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert!(oversized.starts_with("HTTP/1.1 410 "), "{oversized}");
        assert!(oversized.ends_with(r#"{"error":"email_recovery_required"}"#));

        for path in [
            "/functions/v1/human-recovery/",
            "/functions/v1/human-recovery-extra",
        ] {
            let request =
                format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
            let response = exchange(address, request.as_bytes()).await;
            assert!(response.starts_with("HTTP/1.1 404 "), "{response}");
        }

        stop.send(()).unwrap();
        timeout(Duration::from_secs(10), server)
            .await
            .expect("server did not stop")
            .expect("server task panicked")
            .expect("server failed to drain");
    }

    #[cfg(feature = "calendar-api")]
    #[tokio::test]
    async fn calendar_rechecks_access_and_facts_over_loopback() {
        use serde_json::{Value, json};
        use std::sync::Arc;
        let calls = Arc::new(AtomicU64::new(0));
        let counter = calls.clone();
        let app = router(calendar::fixture(move |digest| {
            assert_eq!(
                digest,
                "ffe054fe7ae0cb6dc65c3af9b61d5209f439851db43d0ba5997337df154668eb"
            );
            let call = counter.fetch_add(1, Ordering::SeqCst);
            if call == 5 {
                return Value::Null;
            }
            let title = if call == 3 {
                "Changed"
            } else {
                "Private, event"
            };
            json!({"label":"Test","items":[{
                "id":"abcdef12-0000-4000-8000-0123456789ab", "kind":"private",
                "title":title, "starts_at":"2026-07-01T10:00:00+02:00",
                "ends_at":"2026-07-01T11:00:00+02:00", "time_zone":"Europe/Berlin"
            }]})
        }));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (stop, signal) = oneshot::channel();
        let api = tokio::spawn(serve(listener, app, async { signal.await.unwrap() }));
        let token = "a".repeat(64);
        let request = |method: &str, query: &str| {
            format!(
                "{method} /functions/v1/calendar-feed?{query} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n"
            )
        };
        for (method, query, status) in [
            ("POST", format!("token={token}"), 405),
            ("GET", format!("token={token}&token={token}"), 404),
            ("GET", format!("token={token}&extra="), 404),
            ("GET", format!("token={}", token.to_uppercase()), 404),
        ] {
            let response = exchange(address, request(method, &query).as_bytes()).await;
            assert!(response.starts_with(&format!("HTTP/1.1 {status} ")));
            assert!(!response.contains(&token));
        }
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let get = request("GET", &format!("token={token}"));
        for expected in [200, 404, 404] {
            let response = exchange(address, get.as_bytes()).await;
            let (headers, body) = response.split_once("\r\n\r\n").unwrap();
            assert!(headers.starts_with(&format!("HTTP/1.1 {expected} ")));
            assert_eq!(
                header_value(headers, "cache-control"),
                "private, no-store, max-age=0"
            );
            assert_eq!(header_value(headers, "referrer-policy"), "no-referrer");
            assert_eq!(header_value(headers, "pragma"), "no-cache");
            assert_eq!(header_value(headers, "x-content-type-options"), "nosniff");
            assert!(!response.contains("fixture-key") && !response.contains(&token));
            if expected == 200 {
                assert_eq!(
                    header_value(headers, "content-type"),
                    "text/calendar; charset=utf-8"
                );
                assert!(body.contains("DTSTART:20260701T080000Z\r\n"));
                assert!(body.contains("SUMMARY:Private\\, event\r\n"));
                assert!(body.ends_with("END:VCALENDAR\r\n"));
            } else {
                assert_eq!(body, "calendar_unavailable");
            }
        }
        assert_eq!(calls.load(Ordering::SeqCst), 6);
        stop.send(()).unwrap();
        api.await.unwrap().unwrap();
    }

    #[cfg(feature = "finance-db")]
    #[tokio::test]
    async fn gzip_response_compression_respects_negotiation_size_type_and_breach_paths() {
        use axum::routing::post;
        use serde_json::json;
        use std::io::Read as _;

        let large_payload = json!({ "items": vec!["luminovia-entry"; 200] });
        let large_bytes = serde_json::to_vec(&large_payload).unwrap();
        assert!(large_bytes.len() > 1024);
        let small_payload = json!({ "ok": true });
        let binary_payload = vec![0x42_u8; 2048];

        let large_for_get = large_payload.clone();
        let large_for_login = large_payload.clone();
        let large_for_recovery = large_payload.clone();
        let large_for_sessions = large_payload.clone();
        let app = router(
            Router::new()
                .route(
                    "/api/large",
                    get(move || {
                        let body = large_for_get.clone();
                        async move { Json(body) }
                    }),
                )
                .route(
                    "/api/small",
                    get(move || {
                        let body = small_payload.clone();
                        async move { Json(body) }
                    }),
                )
                .route(
                    "/api/binary",
                    get(move || {
                        let body = binary_payload.clone();
                        async move { ([(header::CONTENT_TYPE, "application/octet-stream")], body) }
                    }),
                )
                .route(
                    "/functions/v1/human-login",
                    post(move || {
                        let body = large_for_login.clone();
                        async move { Json(body) }
                    }),
                )
                .route(
                    "/functions/v1/human-recovery-probe",
                    get(move || {
                        let body = large_for_recovery.clone();
                        async move { Json(body) }
                    }),
                )
                .route(
                    "/functions/v1/accounts/v1/sessions/current",
                    get(move || {
                        let body = large_for_sessions.clone();
                        async move { Json(body) }
                    }),
                ),
        );

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (stop, signal) = oneshot::channel();
        let server = tokio::spawn(serve(listener, app, async {
            signal.await.expect("test sends a shutdown signal");
        }));

        async fn exchange_bytes(address: SocketAddr, request: &[u8]) -> (String, Vec<u8>) {
            timeout(Duration::from_secs(10), async {
                let mut socket = TcpStream::connect(address).await.unwrap();
                socket.write_all(request).await.unwrap();
                let mut response = Vec::new();
                socket.read_to_end(&mut response).await.unwrap();
                let split = response
                    .windows(4)
                    .position(|w| w == b"\r\n\r\n")
                    .expect("header terminator");
                let headers = String::from_utf8(response[..split].to_vec()).unwrap();
                let body = response[split + 4..].to_vec();
                (headers, body)
            })
            .await
            .expect("TCP exchange exceeded the test deadline")
        }

        fn optional_header<'a>(headers: &'a str, name: &str) -> Option<&'a str> {
            headers
                .lines()
                .filter_map(|line| line.split_once(':'))
                .find_map(|(key, value)| key.eq_ignore_ascii_case(name).then(|| value.trim()))
        }

        // (a) >1 KiB JSON with Accept-Encoding: gzip compresses cleanly.
        for encoding in ["gzip", "br, gzip;q=0.8", "x-gzip"] {
            let req = format!(
                "GET /api/large HTTP/1.1\r\nHost: localhost\r\nAccept-Encoding: {encoding}\r\nConnection: close\r\n\r\n"
            );
            let (headers, body) = exchange_bytes(address, req.as_bytes()).await;
            assert!(headers.starts_with("HTTP/1.1 200 "), "{headers}");
            assert_eq!(
                optional_header(&headers, "content-encoding"),
                Some("gzip"),
                "{encoding}"
            );
            assert_eq!(
                optional_header(&headers, "vary"),
                Some("Accept-Encoding"),
                "{encoding}"
            );
            assert_eq!(
                optional_header(&headers, "content-length"),
                Some(body.len().to_string().as_str()),
                "{encoding}"
            );
            let mut decoded = Vec::new();
            flate2::read::GzDecoder::new(body.as_slice())
                .read_to_end(&mut decoded)
                .unwrap();
            assert_eq!(decoded, large_bytes);
            assert!(body.len() < large_bytes.len());
        }

        // (b) <1 KiB JSON and disallowed Accept-Encoding stay uncompressed.
        let (headers, body) = exchange_bytes(
            address,
            b"GET /api/small HTTP/1.1\r\nHost: localhost\r\nAccept-Encoding: gzip\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert!(headers.starts_with("HTTP/1.1 200 "));
        assert_eq!(optional_header(&headers, "content-encoding"), None);
        assert_eq!(optional_header(&headers, "vary"), Some("Accept-Encoding"));
        assert_eq!(body, serde_json::to_vec(&json!({ "ok": true })).unwrap());

        for encoding in [
            "identity",
            "gzip;q=0",
            "gzip;q=0, *;q=1",
            "gzip;q=abc",
            "*;q=0",
        ] {
            let req = format!(
                "GET /api/large HTTP/1.1\r\nHost: localhost\r\nAccept-Encoding: {encoding}\r\nConnection: close\r\n\r\n"
            );
            let (headers, body) = exchange_bytes(address, req.as_bytes()).await;
            assert!(headers.starts_with("HTTP/1.1 200 "), "{encoding}");
            assert_eq!(
                optional_header(&headers, "content-encoding"),
                None,
                "{encoding}"
            );
            assert_eq!(
                optional_header(&headers, "vary"),
                Some("Accept-Encoding"),
                "{encoding}"
            );
            assert_eq!(body, large_bytes, "{encoding}");
        }

        // (c) HEAD request stays uncompressed.
        let (headers, body) = exchange_bytes(
            address,
            b"HEAD /api/large HTTP/1.1\r\nHost: localhost\r\nAccept-Encoding: gzip\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert!(headers.starts_with("HTTP/1.1 200 "));
        assert_eq!(optional_header(&headers, "content-encoding"), None);
        assert_eq!(optional_header(&headers, "vary"), Some("Accept-Encoding"));
        assert!(body.is_empty());

        // (d) Sensitive auth/recovery endpoints stay uncompressed (BREACH mitigation).
        let (headers, body) = exchange_bytes(
            address,
            b"POST /functions/v1/human-login HTTP/1.1\r\nHost: localhost\r\nAccept-Encoding: gzip\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert!(headers.starts_with("HTTP/1.1 200 "));
        assert_eq!(optional_header(&headers, "content-encoding"), None);
        assert_eq!(body, large_bytes);

        let (headers, body) = exchange_bytes(
            address,
            b"POST /functions/v1/human-recovery HTTP/1.1\r\nHost: localhost\r\nAccept-Encoding: gzip\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert!(headers.starts_with("HTTP/1.1 410 "));
        assert_eq!(optional_header(&headers, "content-encoding"), None);
        assert_eq!(optional_header(&headers, "vary"), Some("Accept-Encoding"));
        assert_eq!(body, br#"{"error":"email_recovery_required"}"#);

        let (headers, body) = exchange_bytes(
            address,
            b"GET /functions/v1/accounts/v1/sessions/current HTTP/1.1\r\nHost: localhost\r\nAccept-Encoding: gzip\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert!(headers.starts_with("HTTP/1.1 200 "));
        assert_eq!(optional_header(&headers, "content-encoding"), None);
        assert_eq!(body, large_bytes);

        // Sanity check that non-matching prefix is still compressed normally.
        let (headers, _) = exchange_bytes(
            address,
            b"GET /functions/v1/human-recovery-probe HTTP/1.1\r\nHost: localhost\r\nAccept-Encoding: gzip\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert!(headers.starts_with("HTTP/1.1 200 "));
        assert_eq!(optional_header(&headers, "content-encoding"), Some("gzip"));

        // (f) Incompressible content type stays uncompressed without modifying Vary.
        let (headers, body) = exchange_bytes(
            address,
            b"GET /api/binary HTTP/1.1\r\nHost: localhost\r\nAccept-Encoding: gzip\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert!(headers.starts_with("HTTP/1.1 200 "));
        assert_eq!(optional_header(&headers, "content-encoding"), None);
        assert_eq!(optional_header(&headers, "vary"), None);
        assert_eq!(body.len(), 2048);

        // Verify Vary deduplication and preservation, plus q-value edge cases.
        let mut vary_headers = axum::http::HeaderMap::new();
        vary_headers.insert(header::VARY, HeaderValue::from_static("Origin"));
        append_vary_accept_encoding(&mut vary_headers);
        assert_eq!(
            vary_headers.get(header::VARY).unwrap(),
            "Origin, Accept-Encoding"
        );
        append_vary_accept_encoding(&mut vary_headers);
        assert_eq!(
            vary_headers.get(header::VARY).unwrap(),
            "Origin, Accept-Encoding"
        );

        assert!(accepts_gzip(&[HeaderValue::from_static(
            "gzip;q=0.5, *;q=0"
        )]));
        assert!(accepts_gzip(&[HeaderValue::from_static("*")]));
        assert!(!accepts_gzip(&[HeaderValue::from_static(
            "gzip;q=0, gzip;q=1"
        )]));

        stop.send(()).unwrap();
        server.await.unwrap().unwrap();
    }

    #[cfg(feature = "finance-db")]
    #[tokio::test]
    async fn gzip_offloads_payloads_at_or_above_blocking_threshold() {
        use std::io::Read as _;

        let raw = serde_json::to_vec(&serde_json::json!({
            "items": vec!["luminovia-blocking-threshold-entry"; 600]
        }))
        .unwrap();
        assert!(raw.len() >= GZIP_BLOCKING_THRESHOLD);

        let response = Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(raw.clone()))
            .unwrap();
        let compressed =
            maybe_gzip_response(response, &axum::http::Method::GET, "/api/huge", true).await;
        assert_eq!(
            compressed.headers().get(header::CONTENT_ENCODING),
            Some(&HeaderValue::from_static("gzip"))
        );
        let body = to_bytes(compressed.into_body(), MAX_GZIP_BODY)
            .await
            .unwrap();
        assert!(body.len() < raw.len());
        let mut decoded = Vec::new();
        flate2::read::GzDecoder::new(body.as_ref())
            .read_to_end(&mut decoded)
            .unwrap();
        assert_eq!(decoded, raw);
    }
}
