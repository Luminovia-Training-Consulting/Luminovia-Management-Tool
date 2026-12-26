//! Opt-in loopback HTTP transport for the Rust backend.
//! Optional application routes require explicit operator configuration.

use crate::{api_log, calendar, finance};

use std::{
    error::Error as _,
    fmt::Write as _,
    future::Future,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    num::NonZeroU32,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use axum::{
    Extension, Router,
    body::{Body, HttpBody, to_bytes},
    extract::{ConnectInfo, Request, State},
    http::{Extensions, HeaderMap, HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{any, get},
};
use governor::{
    DefaultKeyedRateLimiter, Quota, clock::Clock as _, middleware::StateInformationMiddleware,
};
use http_body_util::LengthLimitError;
use luminovia_domain::problem::{ApiError, PROBLEM_JSON};
use tokio::{net::TcpListener, time::timeout};
use tower_http::request_id::{
    MakeRequestId, PropagateRequestIdLayer, RequestId as TowerRequestId, SetRequestIdLayer,
};

pub(crate) const BODY_LIMIT: usize = 16 * 1024;
pub(crate) const PORTAL_API_BODY_LIMIT: usize = 1024 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const IMPORT_TIMEOUT: Duration = Duration::from_secs(40);
pub(crate) const PORTAL_API_TIMEOUT: Duration = Duration::from_secs(45);
const OUTER_TIMEOUT: Duration = Duration::from_secs(42);
const PORTAL_API_OUTER_TIMEOUT: Duration = Duration::from_secs(47);
const DRAIN_TIMEOUT: Duration = Duration::from_secs(48);

// IDs correlate responses within this process. They can repeat across restarts
// and carry no authority. Relaxed ordering is enough for the counter.
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy)]
pub(crate) struct RequestId(pub(crate) u64);

/// Internal marker attached only by `finance::portal::forward` so forwarded
/// portal-api requests keep their 1 MiB body limit and 45 s deadline.
#[derive(Clone, Copy)]
pub(crate) struct PortalApiRequest;

#[derive(Clone, Copy, Default)]
struct SequentialRequestId;

impl MakeRequestId for SequentialRequestId {
    fn make_request_id<B>(&mut self, _request: &axum::http::Request<B>) -> Option<TowerRequestId> {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        Some(TowerRequestId::new(HeaderValue::from(id)))
    }
}

fn request_id_from_extensions(extensions: &Extensions) -> RequestId {
    if let Some(&id) = extensions.get::<RequestId>() {
        return id;
    }
    extensions
        .get::<TowerRequestId>()
        .and_then(|id| id.header_value().to_str().ok())
        .and_then(|raw| raw.parse::<u64>().ok())
        .map(RequestId)
        .unwrap_or_else(|| RequestId(NEXT_ID.fetch_add(1, Ordering::Relaxed)))
}

pub(crate) fn request_id_or_next(extensions: &Extensions) -> u64 {
    request_id_from_extensions(extensions).0
}

async fn strip_client_request_id(mut request: Request, next: Next) -> Response {
    request.headers_mut().remove("x-request-id");
    next.run(request).await
}

/// Serialize an RFC 9457 Problem Details error with the server-generated correlation ID.
pub(crate) fn api_error(status: StatusCode, code: &'static str, id: RequestId) -> Response {
    ApiError::from_slug(status, code)
        .with_request_id(id.0)
        .into_response()
}

/// Supply the structured fallback for paths outside the configured routes.
async fn not_found(Extension(id): Extension<RequestId>) -> Response {
    api_error(StatusCode::NOT_FOUND, "not_found", id)
}

/// Publish the allowed methods for matched routes on a method mismatch.
async fn method_not_allowed(Extension(id): Extension<RequestId>, uri: axum::http::Uri) -> Response {
    let allow = if uri.path() == "/functions/v1/accounts/v1/sessions/current" {
        "DELETE, OPTIONS"
    } else {
        "GET, HEAD"
    };
    let mut response = api_error(StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed", id);
    response
        .headers_mut()
        .insert(header::ALLOW, HeaderValue::from_static(allow));
    response
}

fn is_portal_api_request(path: &str, extensions: &Extensions) -> bool {
    extensions.get::<PortalApiRequest>().is_some()
        || (path.starts_with("/functions/v1/portal-api/") && path != finance::portal::EVENTS_PATH)
}

/// Keep the retired recovery alias inert while directing callers to native email Auth.
async fn email_recovery_required(Extension(id): Extension<RequestId>) -> Response {
    ApiError::from_slug(StatusCode::GONE, "email_recovery_required")
        .with_request_id(id.0)
        .with_header(header::VARY, HeaderValue::from_static("Accept-Encoding"))
        .into_response()
}

/// Confirm that the process can receive and answer a local request.
async fn live() -> &'static str {
    "ok\n"
}

/// Enforce the byte cap even when the matched route ignores its request body.
/// Preserve request parts, including the server-owned ID, for downstream routing.
async fn bounded_request(request: Request, next: Next, id: RequestId) -> Response {
    let (parts, body) = request.into_parts();
    let path = parts.uri.path();
    // Retired recovery and calendar-feed ignore all request bodies. Dispatch
    // them before reading so method/error status codes stay intact.
    if path == "/functions/v1/human-recovery"
        || path == "/functions/v1/calendar-feed"
        || path == finance::portal::EVENTS_PATH
        || path == finance::portal::CERTIFICATE_VERIFY_PATH
    {
        return next.run(Request::from_parts(parts, Body::empty())).await;
    }
    // mail-admin checks Origin, OPTIONS, Method (405 + Allow), Bearer (401),
    // Content-Type, and its 2048-byte cap (400) before buffering any POST body.
    if path == "/functions/v1/mail-admin" {
        return next.run(Request::from_parts(parts, body)).await;
    }
    let portal_forwarded = parts.extensions.get::<PortalApiRequest>().is_some();
    if path.starts_with("/functions/v1/portal-api/")
        && !portal_forwarded
        && !crate::finance::has_valid_bearer(&parts.headers)
    {
        return next.run(Request::from_parts(parts, Body::empty())).await;
    }
    let limit = effective_body_limit(path, &parts.method, portal_forwarded);
    // Defer buffering large RPC payloads (up to 10 MiB) to `finance::summary`
    // so method, bearer, and remote session authentication run before allocation.
    if path.starts_with("/rest/v1/rpc/") && limit > BODY_LIMIT {
        return next.run(Request::from_parts(parts, body)).await;
    }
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

pub(crate) fn effective_body_limit(
    path: &str,
    method: &axum::http::Method,
    portal_api: bool,
) -> usize {
    let limit = request_body_limit(path, method);
    if portal_api {
        limit.max(PORTAL_API_BODY_LIMIT)
    } else {
        limit
    }
}

fn request_body_limit(path: &str, method: &axum::http::Method) -> usize {
    if path.starts_with("/functions/v1/portal-api/")
        && path != finance::portal::EVENTS_PATH
        && matches!(
            *method,
            axum::http::Method::POST
                | axum::http::Method::PUT
                | axum::http::Method::PATCH
                | axum::http::Method::DELETE
        )
    {
        return PORTAL_API_BODY_LIMIT;
    }
    let limit = BODY_LIMIT;
    if method == axum::http::Method::POST {
        match path {
            "/rest/v1/rpc/save_readiness_settings" => 128 * 1024,
            "/rest/v1/rpc/learning_portfolio_command" | "/rest/v1/rpc/course_competency_action" => {
                64 * 1024
            }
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
            "/rest/v1/rpc/save_course_exam_grades" | "/rest/v1/rpc/import_course_exam_grades" => {
                64 * 1024
            }
            "/rest/v1/rpc/publish_course_welcome_content"
            | "/rest/v1/rpc/course_question_bank_action" => 256 * 1024,
            "/rest/v1/rpc/course_text_exam_action" => 512 * 1024,
            "/rest/v1/rpc/save_course_lti_tool" => 32 * 1024,
            "/rest/v1/rpc/save_work_task" => 64 * 1024,
            "/rest/v1/rpc/course_workspace_action" => 512 * 1024,
            "/rest/v1/rpc/company_import_course_json"
            | "/rest/v1/rpc/company_import_course_json_batch_item"
            | "/rest/v1/rpc/course_catalogue_json_apply" => 768 * 1024,
            path if luminovia_db::invoice_repository::IMPORT_ROUTES.contains(&path) => 768 * 1024,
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
            "/rest/v1/rpc/consume_lti_launch" | "/rest/v1/rpc/lti_begin_dynamic_registration" => {
                32 * 1024
            }
            luminovia_db::invoice_repository::BATCH => 2 * 1024 * 1024,
            "/rest/v1/rpc/configure_learning_program_curriculum" => 512 * 1024,
            "/rest/v1/rpc/import_course_session_attendance"
            | "/rest/v1/rpc/save_course_session_attendance"
            | "/rest/v1/rpc/sign_course_lesson_log" => 512 * 1024,
            path if luminovia_db::invoice_repository::CATALOGUE_ROUTES.contains(&path)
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
                || luminovia_db::invoice_repository::EDITOR_ROUTES.contains(&path) =>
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
            "/rest/v1/rpc/save_delivery_draft" | "/rest/v1/rpc/assignment_calendar_metadata" => {
                64 * 1024
            }
            "/rest/v1/rpc/apply_json_calendar_commands" => 2 * 1024 * 1024,
            "/rest/v1/rpc/import_my_calendar" => 8 * 1024 * 1024,
            "/rest/v1/rpc/manage_global_event" | "/rest/v1/rpc/create_my_personal_event_series" => {
                128 * 1024
            }
            "/rest/v1/rpc/save_training_delivery" => 1024 * 1024,
            "/rest/v1/rpc/save_training_venue"
            | "/rest/v1/rpc/save_internal_course_prices"
            | "/rest/v1/rpc/training_offer_compensation"
            | "/rest/v1/rpc/training_commercial_presets" => 256 * 1024,
            _ => limit,
        }
    } else {
        limit
    }
}

#[cfg(test)]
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

fn effective_request_budget(path: &str, method: &axum::http::Method, portal_api: bool) -> Duration {
    let budget = request_budget(path, method);
    if portal_api {
        budget.max(PORTAL_API_TIMEOUT)
    } else {
        budget
    }
}

fn request_budget(path: &str, method: &axum::http::Method) -> Duration {
    if path.starts_with("/functions/v1/portal-api/") && path != finance::portal::EVENTS_PATH {
        return PORTAL_API_TIMEOUT;
    }
    if path == "/functions/v1/calendar-feed" {
        return Duration::from_secs(11);
    }
    if path == "/functions/v1/mail-admin" {
        return Duration::from_secs(32);
    }
    // Import, batch, export, and document-reservation RPCs run multi-step
    // transactions with an extended 15 s PostgreSQL statement_timeout. Allow
    // up to 40 s while staying below the proxy's 45 s response deadline. Reads
    // outside these endpoints keep the short deadline.
    if method == axum::http::Method::POST
        && (luminovia_db::invoice_repository::IMPORT_ROUTES.contains(&path)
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
    REQUEST_TIMEOUT
}

#[cfg(test)]
#[test]
fn import_deadline_is_exact_and_inside_the_proxy_window() {
    use axum::http::Method;
    for path in luminovia_db::invoice_repository::IMPORT_ROUTES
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

fn is_compressible_content_type(headers: &HeaderMap) -> bool {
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
        || media_type == PROBLEM_JSON
        || media_type == "image/svg+xml"
        || (media_type.starts_with("text/") && media_type != "text/event-stream")
}

fn append_vary_accept_encoding(headers: &mut HeaderMap) {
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

/// Ensure `Vary: Accept-Encoding` is set on eligible compressible responses
/// without modifying `Accept-Encoding` or compressing in-process (Caddy applies
/// `zstd`/`gzip` encoding at the edge).
async fn vary_accept_encoding_guard(request: Request, next: Next) -> Response {
    let breach_sensitive = is_breach_sensitive_path(request.uri().path());
    let mut response = next.run(request).await;
    let status = response.status();
    if !status.is_informational()
        && !matches!(status, StatusCode::NO_CONTENT | StatusCode::NOT_MODIFIED)
        && !response.headers().contains_key(header::CONTENT_ENCODING)
        && !response.headers().contains_key(header::CONTENT_RANGE)
        && !breach_sensitive
        && is_compressible_content_type(response.headers())
    {
        append_vary_accept_encoding(response.headers_mut());
    }
    response
}

const DEFAULT_LOGIN_PER_MIN: u32 = 120;
const DEFAULT_ENQUIRY_PER_MIN: u32 = 60;
const DEFAULT_INVITE_PER_MIN: u32 = 120;
const DEFAULT_PUBLIC_RPC_PER_MIN: u32 = 600;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RateLimitBucket {
    Login,
    Enquiry,
    Invite,
    PublicRpc,
}

fn env_flag(name: &str, default: bool) -> bool {
    match std::env::var(name) {
        Ok(val) => match val.trim().to_ascii_lowercase().as_str() {
            "1" | "true" | "yes" | "on" => true,
            "0" | "false" | "no" | "off" => false,
            _ => default,
        },
        Err(_) => default,
    }
}

fn parse_rate_limit_env(name: &str, default: u32) -> NonZeroU32 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.trim().parse::<u32>().ok())
        .and_then(NonZeroU32::new)
        .or_else(|| NonZeroU32::new(default))
        .unwrap_or(NonZeroU32::MIN)
}

fn parse_optional_burst_env(name: &str) -> Option<NonZeroU32> {
    std::env::var(name)
        .ok()
        .and_then(|v| v.trim().parse::<u32>().ok())
        .and_then(NonZeroU32::new)
}

fn build_quota(per_min: NonZeroU32, burst: Option<NonZeroU32>) -> Quota {
    let quota = Quota::per_minute(per_min);
    match burst {
        Some(max_burst) => quota.allow_burst(max_burst),
        None => quota,
    }
}

struct RateLimitOutcome {
    allowed: bool,
    limit: u32,
    remaining: u32,
    reset_secs: u64,
    retry_after_secs: u64,
}

fn ceil_secs(wait: Duration) -> u64 {
    wait.as_secs()
        .saturating_add(u64::from(wait.subsec_nanos() > 0))
}

fn new_bucket_limiter(quota: Quota) -> DefaultKeyedRateLimiter<IpAddr, StateInformationMiddleware> {
    DefaultKeyedRateLimiter::keyed(quota).with_middleware::<StateInformationMiddleware>()
}

struct RateLimiters {
    enabled: bool,
    trust_proxy: bool,
    trust_cloudflare: bool,
    login: DefaultKeyedRateLimiter<IpAddr, StateInformationMiddleware>,
    enquiry: DefaultKeyedRateLimiter<IpAddr, StateInformationMiddleware>,
    invite: DefaultKeyedRateLimiter<IpAddr, StateInformationMiddleware>,
    public_rpc: DefaultKeyedRateLimiter<IpAddr, StateInformationMiddleware>,
}

impl RateLimiters {
    fn from_env() -> Self {
        let login = build_quota(
            parse_rate_limit_env("PORTAL_RATE_LIMIT_LOGIN_PER_MIN", DEFAULT_LOGIN_PER_MIN),
            parse_optional_burst_env("PORTAL_RATE_LIMIT_LOGIN_BURST"),
        );
        let enquiry = build_quota(
            parse_rate_limit_env("PORTAL_RATE_LIMIT_ENQUIRY_PER_MIN", DEFAULT_ENQUIRY_PER_MIN),
            parse_optional_burst_env("PORTAL_RATE_LIMIT_ENQUIRY_BURST"),
        );
        let invite = build_quota(
            parse_rate_limit_env("PORTAL_RATE_LIMIT_INVITE_PER_MIN", DEFAULT_INVITE_PER_MIN),
            parse_optional_burst_env("PORTAL_RATE_LIMIT_INVITE_BURST"),
        );
        let public_rpc = build_quota(
            parse_rate_limit_env(
                "PORTAL_RATE_LIMIT_PUBLIC_RPC_PER_MIN",
                DEFAULT_PUBLIC_RPC_PER_MIN,
            ),
            parse_optional_burst_env("PORTAL_RATE_LIMIT_PUBLIC_RPC_BURST"),
        );
        Self {
            enabled: env_flag("PORTAL_RATE_LIMIT_ENABLED", true),
            trust_proxy: env_flag("PORTAL_RATE_LIMIT_TRUST_PROXY", false),
            trust_cloudflare: env_flag("PORTAL_RATE_LIMIT_TRUST_CLOUDFLARE", false),
            login: new_bucket_limiter(login),
            enquiry: new_bucket_limiter(enquiry),
            invite: new_bucket_limiter(invite),
            public_rpc: new_bucket_limiter(public_rpc),
        }
    }

    #[cfg(test)]
    fn with_quotas(
        login: Quota,
        enquiry: Quota,
        invite: Quota,
        public_rpc: Quota,
        trust_proxy: bool,
        trust_cloudflare: bool,
    ) -> Self {
        Self {
            enabled: true,
            trust_proxy,
            trust_cloudflare,
            login: new_bucket_limiter(login),
            enquiry: new_bucket_limiter(enquiry),
            invite: new_bucket_limiter(invite),
            public_rpc: new_bucket_limiter(public_rpc),
        }
    }

    fn sweep(&self) {
        self.login.retain_recent();
        self.login.shrink_to_fit();
        self.enquiry.retain_recent();
        self.enquiry.shrink_to_fit();
        self.invite.retain_recent();
        self.invite.shrink_to_fit();
        self.public_rpc.retain_recent();
        self.public_rpc.shrink_to_fit();
    }

    fn limiter(
        &self,
        bucket: RateLimitBucket,
    ) -> &DefaultKeyedRateLimiter<IpAddr, StateInformationMiddleware> {
        match bucket {
            RateLimitBucket::Login => &self.login,
            RateLimitBucket::Enquiry => &self.enquiry,
            RateLimitBucket::Invite => &self.invite,
            RateLimitBucket::PublicRpc => &self.public_rpc,
        }
    }

    fn check_with_info(&self, bucket: RateLimitBucket, key: IpAddr) -> RateLimitOutcome {
        if !self.enabled {
            return RateLimitOutcome {
                allowed: true,
                limit: 0,
                remaining: 0,
                reset_secs: 0,
                retry_after_secs: 0,
            };
        }
        let limiter = self.limiter(bucket);
        match limiter.check_key(&key) {
            Ok(snapshot) => {
                let quota = snapshot.quota();
                let limit = quota.burst_size().get();
                let remaining = snapshot.remaining_burst_capacity();
                let used = limit.saturating_sub(remaining);
                let reset_secs = if used == 0 {
                    0
                } else {
                    ceil_secs(quota.replenish_interval().saturating_mul(used)).max(1)
                };
                RateLimitOutcome {
                    allowed: true,
                    limit,
                    remaining,
                    reset_secs,
                    retry_after_secs: 0,
                }
            }
            Err(not_until) => {
                let limit = not_until.quota().burst_size().get();
                let wait = not_until.wait_time_from(limiter.clock().now());
                let retry_after_secs = ceil_secs(wait).max(1);
                RateLimitOutcome {
                    allowed: false,
                    limit,
                    remaining: 0,
                    reset_secs: retry_after_secs,
                    retry_after_secs,
                }
            }
        }
    }
}

fn path_matches_prefix(path: &str, prefix: &str) -> bool {
    path == prefix
        || path
            .strip_prefix(prefix)
            .is_some_and(|rest| rest.starts_with('/'))
}

fn classify_rate_limit(path: &str) -> Option<RateLimitBucket> {
    if path_matches_prefix(path, "/functions/v1/human-login")
        || path_matches_prefix(path, "/functions/v1/accounts/v1/sessions")
    {
        return Some(RateLimitBucket::Login);
    }
    if path_matches_prefix(path, "/functions/v1/website-enquiry")
        || path_matches_prefix(path, "/functions/v1/website-enquiries")
    {
        return Some(RateLimitBucket::Enquiry);
    }
    if path == "/functions/v1/invite"
        || path.starts_with("/functions/v1/invite/")
        || path.starts_with("/functions/v1/invite-")
        || matches!(
            path,
            "/rest/v1/rpc/reserve_invitation"
                | "/rest/v1/rpc/reserve_account_invitation"
                | "/rest/v1/rpc/reserve_academy_account"
                | "/rest/v1/rpc/reserve_company_participant_invitation"
                | "/rest/v1/rpc/reserve_class_participant_invitation"
                | "/rest/v1/rpc/reserve_invitation_delivery_retry"
                | "/rest/v1/rpc/academy_reserve_invitation_delivery_retry"
                | "/rest/v1/rpc/reserve_account_creation"
                | "/rest/v1/rpc/reserve_participant_account_creation"
        )
    {
        return Some(RateLimitBucket::Invite);
    }
    if matches!(
        path,
        "/rest/v1/rpc/academy_public_brand_links"
            | "/rest/v1/rpc/academy_public_branding"
            | "/rest/v1/rpc/academy_public_logo"
            | "/rest/v1/rpc/academy_pwa_icon"
            | "/rest/v1/rpc/academy_pwa_manifest"
            | "/rest/v1/rpc/read_academy_pwa_icon"
            | "/rest/v1/rpc/installation_capabilities"
            | "/functions/v1/files"
            | "/functions/v1/accounts/openapi.json"
            | "/functions/v1/calendar-feed"
            | "/functions/v1/portal-api/v1/certificate_verify"
    ) || path.starts_with("/functions/v1/portal-api/public/")
    {
        return Some(RateLimitBucket::PublicRpc);
    }
    None
}

fn parse_single_ip_header(headers: &HeaderMap, name: &str) -> Option<IpAddr> {
    let mut values = headers.get_all(name).iter();
    let value = values.next()?;
    if values.next().is_some() {
        return None;
    }
    value.to_str().ok()?.trim().parse::<IpAddr>().ok()
}

fn parse_rightmost_forwarded_for(headers: &HeaderMap) -> Option<IpAddr> {
    headers
        .get_all("x-forwarded-for")
        .iter()
        .rev()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|raw| raw.split(',').rev())
        .find_map(|entry| entry.trim().parse::<IpAddr>().ok())
}

fn extract_client_ip(
    headers: &HeaderMap,
    peer: Option<SocketAddr>,
    trust_proxy: bool,
    trust_cloudflare: bool,
) -> IpAddr {
    let peer_ip = peer.map_or(IpAddr::V4(Ipv4Addr::UNSPECIFIED), |addr| {
        addr.ip().to_canonical()
    });
    if trust_proxy
        && peer.is_some_and(|addr| addr.ip().to_canonical().is_loopback())
        && let Some(ip) = trust_cloudflare
            .then(|| parse_single_ip_header(headers, "cf-connecting-ip"))
            .flatten()
            .or_else(|| parse_single_ip_header(headers, "x-real-ip"))
            .or_else(|| parse_rightmost_forwarded_for(headers))
    {
        return ip.to_canonical();
    }
    peer_ip
}

fn attach_rate_limit_headers(headers: &mut HeaderMap, outcome: &RateLimitOutcome) {
    headers.insert(
        header::HeaderName::from_static("x-ratelimit-limit"),
        HeaderValue::from(outcome.limit),
    );
    headers.insert(
        header::HeaderName::from_static("x-ratelimit-remaining"),
        HeaderValue::from(outcome.remaining),
    );
    headers.insert(
        header::HeaderName::from_static("x-ratelimit-reset"),
        HeaderValue::from(outcome.reset_secs),
    );
}

async fn rate_limit_middleware(
    State((limiters, metrics)): State<(Arc<RateLimiters>, Arc<Metrics>)>,
    request: Request,
    next: Next,
) -> Response {
    let Some(bucket) = classify_rate_limit(request.uri().path()) else {
        return next.run(request).await;
    };
    if !limiters.enabled {
        return next.run(request).await;
    }
    let peer = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|info| info.0);
    let client_ip = extract_client_ip(
        request.headers(),
        peer,
        limiters.trust_proxy,
        limiters.trust_cloudflare,
    );
    let outcome = limiters.check_with_info(bucket, client_ip);
    if outcome.allowed {
        let mut response = next.run(request).await;
        attach_rate_limit_headers(response.headers_mut(), &outcome);
        response
    } else {
        metrics.record_rate_limit_rejection(bucket);
        let id = request_id_from_extensions(request.extensions());
        let mut response = api_error(StatusCode::TOO_MANY_REQUESTS, "rate_limited", id);
        let headers = response.headers_mut();
        attach_rate_limit_headers(headers, &outcome);
        headers.insert(
            header::RETRY_AFTER,
            HeaderValue::from(outcome.retry_after_secs),
        );
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        response
    }
}

const DEFAULT_HEAVY_CONCURRENCY_CAP: usize = 2;
const DEFAULT_FAST_EXPORT_CONCURRENCY_CAP: usize = 4;
const MIN_HEAVY_CONCURRENCY_CAP: usize = 1;
const MAX_HEAVY_CONCURRENCY_CAP: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HeavyRouteTier {
    FastExport,
    HeavyRender,
}

struct HeavyRouteLimiter {
    heavy_semaphore: Arc<tokio::sync::Semaphore>,
    heavy_cap: usize,
    fast_export_semaphore: Arc<tokio::sync::Semaphore>,
    fast_export_cap: usize,
}

impl HeavyRouteLimiter {
    fn with_caps(heavy_cap: usize, fast_export_cap: usize) -> Self {
        let heavy_clamped = heavy_cap.clamp(MIN_HEAVY_CONCURRENCY_CAP, MAX_HEAVY_CONCURRENCY_CAP);
        let export_clamped =
            fast_export_cap.clamp(MIN_HEAVY_CONCURRENCY_CAP, MAX_HEAVY_CONCURRENCY_CAP);
        Self {
            heavy_semaphore: Arc::new(tokio::sync::Semaphore::new(heavy_clamped)),
            heavy_cap: heavy_clamped,
            fast_export_semaphore: Arc::new(tokio::sync::Semaphore::new(export_clamped)),
            fast_export_cap: export_clamped,
        }
    }

    fn parse_cap_env(name: &str, default: usize) -> usize {
        std::env::var(name)
            .ok()
            .and_then(|v| v.trim().parse::<usize>().ok())
            .unwrap_or(default)
    }

    fn from_env() -> Self {
        let heavy_cap = Self::parse_cap_env(
            "LUMINOVIA_HEAVY_CONCURRENCY_CAP",
            DEFAULT_HEAVY_CONCURRENCY_CAP,
        );
        let export_cap = Self::parse_cap_env(
            "LUMINOVIA_EXPORT_CONCURRENCY_CAP",
            DEFAULT_FAST_EXPORT_CONCURRENCY_CAP,
        );
        Self::with_caps(heavy_cap, export_cap)
    }

    fn try_acquire(
        &self,
        tier: HeavyRouteTier,
    ) -> Result<tokio::sync::OwnedSemaphorePermit, tokio::sync::TryAcquireError> {
        let semaphore = match tier {
            HeavyRouteTier::FastExport => &self.fast_export_semaphore,
            HeavyRouteTier::HeavyRender => &self.heavy_semaphore,
        };
        Arc::clone(semaphore).try_acquire_owned()
    }
}

fn classify_heavy_route(path: &str) -> Option<HeavyRouteTier> {
    match path {
        "/functions/v1/portal-api/v1/invoice_e_document"
        | "/functions/v1/portal-api/v1/sepa_payout_xml"
        | "/functions/v1/portal-api/v1/gdpr_self_export" => Some(HeavyRouteTier::FastExport),
        "/functions/v1/portal-api/v1/certificate_pdf"
        | "/functions/v1/portal-api/v1/dunning_notice_pdf"
        | "/rest/v1/rpc/import_chat_archive"
        | "/rest/v1/rpc/preview_training_block_import"
        | "/rest/v1/rpc/import_training_blocks"
        | "/rest/v1/rpc/company_import_course_json"
        | "/rest/v1/rpc/company_import_course_json_batch_item"
        | "/rest/v1/rpc/course_catalogue_json_apply" => Some(HeavyRouteTier::HeavyRender),
        _ => None,
    }
}

async fn heavy_route_shedding(
    State((limiter, metrics)): State<(Arc<HeavyRouteLimiter>, Arc<Metrics>)>,
    request: Request,
    next: Next,
) -> Response {
    if request.method() == axum::http::Method::OPTIONS {
        return next.run(request).await;
    }
    let Some(tier) = classify_heavy_route(request.uri().path()) else {
        return next.run(request).await;
    };
    let Ok(_permit) = limiter.try_acquire(tier) else {
        metrics.record_load_shed();
        let id = request_id_from_extensions(request.extensions());
        let mut response = api_error(StatusCode::SERVICE_UNAVAILABLE, "heavy_route_busy", id);
        let headers = response.headers_mut();
        headers.insert(header::RETRY_AFTER, HeaderValue::from_static("5"));
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        response.extensions_mut().insert(api_log::LoadShedMarker);
        return response;
    };
    next.run(request).await
}

const LATENCY_BUCKETS_US: [u64; 11] = [
    5_000, 10_000, 25_000, 50_000, 100_000, 300_000, 500_000, 1_000_000, 2_500_000, 5_000_000,
    10_000_000,
];
const LATENCY_BUCKET_LABELS: [&str; 11] = [
    "0.005", "0.01", "0.025", "0.05", "0.1", "0.3", "0.5", "1", "2.5", "5", "10",
];

#[derive(Default)]
struct Metrics {
    status_2xx: AtomicU64,
    status_3xx: AtomicU64,
    status_4xx: AtomicU64,
    status_5xx: AtomicU64,
    status_other: AtomicU64,
    in_flight: AtomicU64,
    slow_requests_total: AtomicU64,
    load_shed_total: AtomicU64,
    latency_buckets: [AtomicU64; 12],
    latency_sum_us: AtomicU64,
    latency_count: AtomicU64,
    rate_limit_login: AtomicU64,
    rate_limit_enquiry: AtomicU64,
    rate_limit_invite: AtomicU64,
    rate_limit_public_rpc: AtomicU64,
    pool_repository: std::sync::OnceLock<luminovia_db::invoice_repository::InvoiceRepository>,
}

impl Metrics {
    fn attach_repository(&self, repository: luminovia_db::invoice_repository::InvoiceRepository) {
        let _ = self.pool_repository.set(repository);
    }

    fn pool_metrics_snapshot(&self) -> Option<(u32, u32, Option<u64>)> {
        self.pool_repository.get().map(|repository| {
            let stats = repository.pool_stats().reader;
            let idle = u32::try_from(stats.num_idle).unwrap_or(u32::MAX);
            // `luminovia_db::invoice_repository::PoolStats` currently exposes only
            // `{ size, num_idle, max_connections }`; omit `acquire_wait_ms` rather
            // than reporting a hardcoded zero.
            (stats.size, idle, None)
        })
    }

    fn record_response(&self, status: StatusCode, elapsed: Duration) {
        match status.as_u16() {
            200..=299 => self.status_2xx.fetch_add(1, Ordering::Relaxed),
            300..=399 => self.status_3xx.fetch_add(1, Ordering::Relaxed),
            400..=499 => self.status_4xx.fetch_add(1, Ordering::Relaxed),
            500..=599 => self.status_5xx.fetch_add(1, Ordering::Relaxed),
            _ => self.status_other.fetch_add(1, Ordering::Relaxed),
        };
        let elapsed_us = u64::try_from(elapsed.as_micros()).unwrap_or(u64::MAX);
        if elapsed_us >= api_log::SLOW_REQUEST_MS.saturating_mul(1000) {
            self.slow_requests_total.fetch_add(1, Ordering::Relaxed);
        }
        self.latency_sum_us.fetch_add(elapsed_us, Ordering::Relaxed);
        self.latency_count.fetch_add(1, Ordering::Relaxed);
        let idx = LATENCY_BUCKETS_US
            .iter()
            .position(|&bound_us| elapsed_us <= bound_us)
            .unwrap_or(LATENCY_BUCKETS_US.len());
        self.latency_buckets[idx].fetch_add(1, Ordering::Relaxed);
    }

    fn record_rate_limit_rejection(&self, bucket: RateLimitBucket) {
        let counter = match bucket {
            RateLimitBucket::Login => &self.rate_limit_login,
            RateLimitBucket::Enquiry => &self.rate_limit_enquiry,
            RateLimitBucket::Invite => &self.rate_limit_invite,
            RateLimitBucket::PublicRpc => &self.rate_limit_public_rpc,
        };
        counter.fetch_add(1, Ordering::Relaxed);
    }

    fn record_load_shed(&self) {
        self.load_shed_total.fetch_add(1, Ordering::Relaxed);
    }

    fn render_prometheus(&self, pool: Option<(u32, u32, Option<u64>)>) -> String {
        let mut out = String::with_capacity(1536);
        let _ = writeln!(
            out,
            "# HELP luminovia_http_requests_total Total completed HTTP requests by status class."
        );
        let _ = writeln!(out, "# TYPE luminovia_http_requests_total counter");
        for (class, counter) in [
            ("2xx", &self.status_2xx),
            ("3xx", &self.status_3xx),
            ("4xx", &self.status_4xx),
            ("5xx", &self.status_5xx),
            ("other", &self.status_other),
        ] {
            let _ = writeln!(
                out,
                "luminovia_http_requests_total{{status_class=\"{class}\"}} {}",
                counter.load(Ordering::Relaxed)
            );
        }
        let _ = writeln!(
            out,
            "# HELP luminovia_http_requests_in_flight Current in-flight HTTP requests."
        );
        let _ = writeln!(out, "# TYPE luminovia_http_requests_in_flight gauge");
        let _ = writeln!(
            out,
            "luminovia_http_requests_in_flight {}",
            self.in_flight.load(Ordering::Relaxed)
        );
        let _ = writeln!(
            out,
            "# HELP luminovia_http_slow_requests_total HTTP requests taking at least {}ms.",
            api_log::SLOW_REQUEST_MS
        );
        let _ = writeln!(out, "# TYPE luminovia_http_slow_requests_total counter");
        let _ = writeln!(
            out,
            "luminovia_http_slow_requests_total {}",
            self.slow_requests_total.load(Ordering::Relaxed)
        );
        let _ = writeln!(
            out,
            "# HELP luminovia_http_load_shed_total Heavy requests rejected with HTTP 503 due to concurrency cap."
        );
        let _ = writeln!(out, "# TYPE luminovia_http_load_shed_total counter");
        let _ = writeln!(
            out,
            "luminovia_http_load_shed_total {}",
            self.load_shed_total.load(Ordering::Relaxed)
        );
        let _ = writeln!(
            out,
            "# HELP luminovia_http_request_duration_seconds HTTP request duration histogram."
        );
        let _ = writeln!(
            out,
            "# TYPE luminovia_http_request_duration_seconds histogram"
        );
        let mut cumulative: u64 = 0;
        for (idx, label) in LATENCY_BUCKET_LABELS.iter().enumerate() {
            cumulative =
                cumulative.saturating_add(self.latency_buckets[idx].load(Ordering::Relaxed));
            let _ = writeln!(
                out,
                "luminovia_http_request_duration_seconds_bucket{{le=\"{label}\"}} {cumulative}"
            );
        }
        cumulative = cumulative
            .saturating_add(self.latency_buckets[LATENCY_BUCKETS_US.len()].load(Ordering::Relaxed));
        let _ = writeln!(
            out,
            "luminovia_http_request_duration_seconds_bucket{{le=\"+Inf\"}} {cumulative}"
        );
        let sum_secs = self.latency_sum_us.load(Ordering::Relaxed) as f64 / 1_000_000.0;
        let _ = writeln!(
            out,
            "luminovia_http_request_duration_seconds_sum {sum_secs:.6}"
        );
        let _ = writeln!(
            out,
            "luminovia_http_request_duration_seconds_count {}",
            self.latency_count.load(Ordering::Relaxed)
        );
        let _ = writeln!(
            out,
            "# HELP luminovia_http_rate_limit_rejections_total Requests rejected with HTTP 429 by bucket."
        );
        let _ = writeln!(
            out,
            "# TYPE luminovia_http_rate_limit_rejections_total counter"
        );
        for (bucket, counter) in [
            ("login", &self.rate_limit_login),
            ("enquiry", &self.rate_limit_enquiry),
            ("invite", &self.rate_limit_invite),
            ("public_rpc", &self.rate_limit_public_rpc),
        ] {
            let _ = writeln!(
                out,
                "luminovia_http_rate_limit_rejections_total{{bucket=\"{bucket}\"}} {}",
                counter.load(Ordering::Relaxed)
            );
        }
        if let Some((size, idle, wait_ms)) = pool {
            let _ = writeln!(
                out,
                "# HELP luminovia_db_pool_size Total connections currently held by the primary DB pool."
            );
            let _ = writeln!(out, "# TYPE luminovia_db_pool_size gauge");
            let _ = writeln!(out, "luminovia_db_pool_size {size}");
            let _ = writeln!(
                out,
                "# HELP luminovia_db_pool_idle Idle connections currently available in the primary DB pool."
            );
            let _ = writeln!(out, "# TYPE luminovia_db_pool_idle gauge");
            let _ = writeln!(out, "luminovia_db_pool_idle {idle}");
            if let Some(wait_ms) = wait_ms {
                let _ = writeln!(
                    out,
                    "# HELP luminovia_db_pool_acquire_wait_ms Observed DB pool acquire wait time in milliseconds."
                );
                let _ = writeln!(out, "# TYPE luminovia_db_pool_acquire_wait_ms gauge");
                let _ = writeln!(out, "luminovia_db_pool_acquire_wait_ms {wait_ms}");
            }
        }
        out
    }
}

struct InFlightGuard(Arc<Metrics>);

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        self.0.in_flight.fetch_sub(1, Ordering::Relaxed);
    }
}

async fn metrics_middleware(
    State(metrics): State<Arc<Metrics>>,
    request: Request,
    next: Next,
) -> Response {
    metrics.in_flight.fetch_add(1, Ordering::Relaxed);
    let _guard = InFlightGuard(Arc::clone(&metrics));
    let start = Instant::now();
    let response = next.run(request).await;
    metrics.record_response(response.status(), start.elapsed());
    response
}

fn has_proxy_forwarding_headers(headers: &HeaderMap) -> bool {
    [
        "x-forwarded-for",
        "forwarded",
        "x-real-ip",
        "cf-connecting-ip",
    ]
    .iter()
    .any(|name| headers.contains_key(*name))
}

async fn metrics_handler(State(metrics): State<Arc<Metrics>>, request: Request) -> Response {
    let id = request
        .extensions()
        .get::<RequestId>()
        .copied()
        .unwrap_or_else(|| request_id_from_extensions(request.extensions()));
    let is_loopback = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .is_some_and(|info| info.0.ip().to_canonical().is_loopback());
    if !is_loopback || has_proxy_forwarding_headers(request.headers()) {
        return api_error(StatusCode::FORBIDDEN, "forbidden", id);
    }
    let body = metrics.render_prometheus(metrics.pool_metrics_snapshot());
    let mut response = (StatusCode::OK, body).into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/plain; version=0.0.4; charset=utf-8"),
    );
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

/// Apply correlation and the deadline to every request admitted by the router.
/// An elapsed deadline drops the in-flight body read or handler future.
async fn transport(mut request: Request, next: Next) -> Response {
    let route = request
        .extensions()
        .get::<axum::extract::MatchedPath>()
        .cloned();
    if let Some(ref matched) = route {
        api_log::record_matched_path(matched);
    }
    let id = request_id_from_extensions(request.extensions());
    request.extensions_mut().insert(id);

    let mut response = if request.uri().path() == finance::portal::EVENTS_PATH {
        bounded_request(request, next, id).await
    } else {
        let portal_api = is_portal_api_request(request.uri().path(), request.extensions());
        let budget = effective_request_budget(request.uri().path(), request.method(), portal_api);
        match timeout(budget, bounded_request(request, next, id)).await {
            Ok(response) => response,
            Err(_) => api_error(StatusCode::REQUEST_TIMEOUT, "request_timeout", id),
        }
    };
    response
        .headers_mut()
        .insert("x-request-id", HeaderValue::from(id.0));
    response
        .headers_mut()
        .entry(header::CACHE_CONTROL)
        .or_insert(HeaderValue::from_static("no-store"));
    if let Some(route) = route {
        response.extensions_mut().insert(route);
    }
    response
}

/// Apply an outer safety deadline above `transport` while preserving the
/// 45 s budget for `portal-api` requests and emitting Problem Details with
/// `request_id` on timeout.
async fn outer_deadline(request: Request, next: Next) -> Response {
    let route = request
        .extensions()
        .get::<axum::extract::MatchedPath>()
        .cloned();
    let id = request_id_from_extensions(request.extensions());
    let mut response = if request.uri().path() == finance::portal::EVENTS_PATH {
        next.run(request).await
    } else {
        let budget = if is_portal_api_request(request.uri().path(), request.extensions()) {
            PORTAL_API_OUTER_TIMEOUT
        } else {
            OUTER_TIMEOUT
        };
        match timeout(budget, next.run(request)).await {
            Ok(response) => response,
            Err(_) => api_error(StatusCode::REQUEST_TIMEOUT, "request_timeout", id),
        }
    };
    response
        .headers_mut()
        .entry("x-request-id")
        .or_insert_with(|| HeaderValue::from(id.0));
    if let Some(route) = route
        && response
            .extensions()
            .get::<axum::extract::MatchedPath>()
            .is_none()
    {
        response.extensions_mut().insert(route);
    }
    response
}

/// Assemble the core router, transport deadline, `Vary: Accept-Encoding` guard
/// (compression is delegated to Caddy), and both structured fallbacks.
fn core_router(application: Router, metrics: Arc<Metrics>) -> Router {
    let metrics_router = Router::new()
        .route("/metrics", get(metrics_handler).head(metrics_handler))
        .with_state(metrics);
    Router::new()
        .route("/health/live", get(live).head(live))
        .route("/functions/v1/human-recovery", any(email_recovery_required))
        .merge(metrics_router)
        .merge(application)
        .fallback(not_found)
        .method_not_allowed_fallback(method_not_allowed)
        .layer(middleware::from_fn(transport))
        .layer(middleware::from_fn(vary_accept_encoding_guard))
        .layer(middleware::from_fn(outer_deadline))
}

/// Wrap the router (and optional portal ingress) with heavy-route load shedding,
/// rate limiting, server-owned request IDs, and Prometheus request metrics.
fn edge_layers(
    app: Router,
    metrics: Arc<Metrics>,
    rate_limiters: Arc<RateLimiters>,
    heavy_limiter: Arc<HeavyRouteLimiter>,
) -> Router {
    app.layer(middleware::from_fn_with_state(
        (heavy_limiter, Arc::clone(&metrics)),
        heavy_route_shedding,
    ))
    .layer(middleware::from_fn_with_state(
        (rate_limiters, Arc::clone(&metrics)),
        rate_limit_middleware,
    ))
    .layer(PropagateRequestIdLayer::x_request_id())
    .layer(SetRequestIdLayer::x_request_id(SequentialRequestId))
    .layer(middleware::from_fn(strip_client_request_id))
    .layer(middleware::from_fn_with_state(metrics, metrics_middleware))
}

#[cfg(test)]
fn router_with_limits(
    application: Router,
    metrics: Arc<Metrics>,
    rate_limiters: Arc<RateLimiters>,
    heavy_limiter: Arc<HeavyRouteLimiter>,
) -> Router {
    edge_layers(
        core_router(application, Arc::clone(&metrics)),
        metrics,
        rate_limiters,
        heavy_limiter,
    )
}

#[cfg(test)]
fn router_with_state(
    application: Router,
    metrics: Arc<Metrics>,
    rate_limiters: Arc<RateLimiters>,
) -> Router {
    router_with_limits(
        application,
        metrics,
        rate_limiters,
        Arc::new(HeavyRouteLimiter::from_env()),
    )
}

/// Place the Tower-backed Axum middleware around the route and both fallbacks.
#[cfg(test)]
pub(crate) fn router(application: Router) -> Router {
    router_with_state(
        application,
        Arc::new(Metrics::default()),
        Arc::new(RateLimiters::from_env()),
    )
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

/// Own the serving future through shutdown via `axum::serve`, setting
/// `TCP_NODELAY` on every accepted socket and publishing peer `ConnectInfo`.
/// Start the drain budget only after the stop signal.
async fn serve(
    listener: TcpListener,
    app: Router,
    stop: impl Future<Output = ()>,
) -> Result<(), &'static str> {
    use axum::serve::ListenerExt as _;

    let listener = listener.tap_io(|stream| {
        let _ = stream.set_nodelay(true);
    });
    let (trigger, shutdown) = tokio::sync::oneshot::channel::<()>();
    let server = async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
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

const AUTH_REVOKE_CHANNEL: &str = "luminovia_auth_revoke";
const CACHE_INVALIDATE_CHANNEL: &str = "luminovia_cache_invalidate";
const AUTH_REVOKE_BACKOFF_MIN: Duration = Duration::from_secs(1);
const AUTH_REVOKE_BACKOFF_MAX: Duration = Duration::from_secs(5);

fn auth_revocation_listener_options() -> Option<sqlx::postgres::PgConnectOptions> {
    let config = [
        "LUMINOVIA_INVOICE_DB_SOCKET",
        "LUMINOVIA_INVOICE_DB_DATABASE",
        "LUMINOVIA_INVOICE_DB_LOGIN",
        "LUMINOVIA_INVOICE_DB_PASSWORD_FILE",
    ]
    .map(std::env::var_os);
    if config.iter().any(Option::is_none) {
        return None;
    }
    luminovia_db::storage::options(config, "Invalid invoice database configuration").ok()
}

pub(crate) async fn wait_for_shutdown(shutdown: &mut tokio::sync::watch::Receiver<bool>) {
    while !*shutdown.borrow() {
        if shutdown.changed().await.is_err() {
            return;
        }
    }
}

async fn handle_auth_revoke_payload(
    payload: &str,
    read_cache: &finance::read_cache::ReadCache,
    sse_hub: &finance::portal::SseHub,
) {
    if let Some(raw) = payload.strip_prefix("delete:")
        && let Ok(uuid) = luminovia_domain::identifiers::uuid_lower(raw)
    {
        luminovia_auth::account_auth::revoke_user(&uuid, false, true).await;
        read_cache.invalidate_user(&uuid);
        sse_hub.disconnect_user(&uuid);
    } else if let Some(raw) = payload.strip_prefix("ban:")
        && let Ok(uuid) = luminovia_domain::identifiers::uuid_lower(raw)
    {
        luminovia_auth::account_auth::revoke_user(&uuid, true, false).await;
        read_cache.invalidate_user(&uuid);
        sse_hub.disconnect_user(&uuid);
    } else if let Some(raw) = payload.strip_prefix("unban:")
        && let Ok(uuid) = luminovia_domain::identifiers::uuid_lower(raw)
    {
        luminovia_auth::account_auth::clear_ban(&uuid).await;
        read_cache.invalidate_user(&uuid);
    } else if let Some(rest) = payload.strip_prefix("session:")
        && let Some((raw_uid, sid)) = rest.split_once(':')
        && !sid.trim().is_empty()
        && let Ok(uuid) = luminovia_domain::identifiers::uuid_lower(raw_uid)
    {
        luminovia_auth::account_auth::revoke_session(&uuid, sid).await;
        read_cache.invalidate_user(&uuid);
        sse_hub.disconnect_user(&uuid);
    } else if let Some(raw) = payload.strip_prefix("invalidate:")
        && let Ok(uuid) = luminovia_domain::identifiers::uuid_lower(raw)
    {
        luminovia_auth::account_auth::invalidate_user(&uuid).await;
        read_cache.invalidate_user(&uuid);
        sse_hub.disconnect_user(&uuid);
    } else if let Ok(uuid) = luminovia_domain::identifiers::uuid_lower(payload) {
        luminovia_auth::account_auth::invalidate_user(&uuid).await;
        read_cache.invalidate_user(&uuid);
        sse_hub.disconnect_user(&uuid);
    }
}

async fn run_auth_revocation_listener(
    options: sqlx::postgres::PgConnectOptions,
    read_cache: Arc<finance::read_cache::ReadCache>,
    sse_hub: Arc<finance::portal::SseHub>,
    mut shutdown: tokio::sync::watch::Receiver<bool>,
) {
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .connect_lazy_with(options);
    let mut backoff = AUTH_REVOKE_BACKOFF_MIN;
    let mut needs_resync = false;
    loop {
        if *shutdown.borrow() {
            return;
        }
        let listener = tokio::select! {
            biased;
            _ = wait_for_shutdown(&mut shutdown) => return,
            result = sqlx::postgres::PgListener::connect_with(&pool) => result,
        };
        let mut listener = match listener {
            Ok(listener) => listener,
            Err(_) => {
                needs_resync = true;
                tracing::warn!(
                    target: "luminovia_api::auth_revoke",
                    "auth revocation listener unavailable; retrying"
                );
                tokio::select! {
                    biased;
                    _ = wait_for_shutdown(&mut shutdown) => return,
                    _ = tokio::time::sleep(backoff) => {},
                }
                backoff = (backoff.saturating_mul(2)).min(AUTH_REVOKE_BACKOFF_MAX);
                continue;
            }
        };
        let listen_result = tokio::select! {
            biased;
            _ = wait_for_shutdown(&mut shutdown) => return,
            result = async {
                listener.listen(AUTH_REVOKE_CHANNEL).await?;
                listener.listen(CACHE_INVALIDATE_CHANNEL).await?;
                listener.listen(finance::portal::PORTAL_EVENTS_CHANNEL).await
            } => result,
        };
        if listen_result.is_err() {
            needs_resync = true;
            tracing::warn!(
                target: "luminovia_api::auth_revoke",
                "auth revocation listener subscribe failed; retrying"
            );
            tokio::select! {
                biased;
                _ = wait_for_shutdown(&mut shutdown) => return,
                _ = tokio::time::sleep(backoff) => {},
            }
            backoff = (backoff.saturating_mul(2)).min(AUTH_REVOKE_BACKOFF_MAX);
            continue;
        }
        if std::mem::take(&mut needs_resync) {
            read_cache.invalidate_public();
            read_cache.invalidate_all();
            sse_hub.broadcast_resync();
            tracing::info!(
                target: "luminovia_api::auth_revoke",
                "auth revocation listener reconnected; invalidated read cache"
            );
            // Persistent ban/deletion resync via `luminovia_auth::account_auth::seed_revoked_users`
            // should be invoked here and at startup once `luminovia-db` exposes a restricted
            // reader query returning active banned and deleted user IDs.
        }
        backoff = AUTH_REVOKE_BACKOFF_MIN;
        loop {
            let message = tokio::select! {
                biased;
                _ = wait_for_shutdown(&mut shutdown) => return,
                result = listener.recv() => result,
            };
            match message {
                Ok(notification) if notification.channel() == CACHE_INVALIDATE_CHANNEL => {
                    read_cache.handle_notify(notification.payload());
                }
                Ok(notification)
                    if notification.channel() == finance::portal::PORTAL_EVENTS_CHANNEL =>
                {
                    sse_hub.publish_payload(notification.payload());
                }
                Ok(notification) if notification.channel() == AUTH_REVOKE_CHANNEL => {
                    handle_auth_revoke_payload(notification.payload(), &read_cache, &sse_hub).await;
                }
                Ok(_) => {}
                Err(_) => {
                    needs_resync = true;
                    tracing::warn!(
                        target: "luminovia_api::auth_revoke",
                        "auth revocation listener disconnected; reconnecting"
                    );
                    break;
                }
            }
        }
        tokio::select! {
            biased;
            _ = wait_for_shutdown(&mut shutdown) => return,
            _ = tokio::time::sleep(backoff) => {},
        }
        backoff = (backoff.saturating_mul(2)).min(AUTH_REVOKE_BACKOFF_MAX);
    }
}

const RATE_LIMIT_SWEEP_INTERVAL: Duration = Duration::from_secs(60);

async fn run_rate_limit_sweeper(
    limiters: Arc<RateLimiters>,
    mut shutdown: tokio::sync::watch::Receiver<bool>,
) {
    let mut interval = tokio::time::interval(RATE_LIMIT_SWEEP_INTERVAL);
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    interval.tick().await;
    loop {
        tokio::select! {
            biased;
            _ = wait_for_shutdown(&mut shutdown) => return,
            _ = interval.tick() => {
                limiters.sweep();
            }
        }
    }
}

/// Validate configuration and start the listener. All diagnostics are fixed
/// strings so configuration values and internal errors stay out of logs.
pub async fn run() -> Result<(), &'static str> {
    api_log::init_tracing();
    let bind = std::env::var("LUMINOVIA_API_BIND")
        .map_err(|_| "Set LUMINOVIA_API_BIND to an explicit loopback socket address")?;
    let address = parse_bind(&bind)?;
    let application = calendar::direct::configured(Router::new()).await?;
    let (api, repository, read_cache, dashboard) = finance::configured_routes(
        std::env::var_os("LUMINOVIA_FINANCE_SUPABASE_URL"),
        std::env::var_os("LUMINOVIA_FINANCE_PUBLISHABLE_KEY"),
    )
    .await?;
    let application = application.merge(api);
    let signal = shutdown_signal().map_err(|_| "Could not register HTTP shutdown signals")?;
    let listener = TcpListener::bind(address)
        .await
        .map_err(|_| "Could not bind the HTTP listener")?;
    let metrics = Arc::new(Metrics::default());
    if let Some(ref repo) = repository {
        metrics.attach_repository(repo.clone());
    }
    let rate_limiters = Arc::new(RateLimiters::from_env());
    let heavy_limiter = Arc::new(HeavyRouteLimiter::from_env());
    tracing::info!(
        target: "luminovia_api::startup",
        heavy_concurrency_cap = heavy_limiter.heavy_cap,
        fast_export_concurrency_cap = heavy_limiter.fast_export_cap,
        "configured heavy-route concurrency caps"
    );
    let (revoke_stop_tx, revoke_stop_rx) = tokio::sync::watch::channel(false);
    let sse_hub = Arc::new(finance::portal::SseHub::new(revoke_stop_rx.clone()));
    let app = core_router(application, Arc::clone(&metrics));
    let app = finance::portal::configured(app, repository, dashboard, Arc::clone(&sse_hub))?;
    let sweep_task = rate_limiters.enabled.then(|| {
        tokio::spawn(run_rate_limit_sweeper(
            Arc::clone(&rate_limiters),
            revoke_stop_rx.clone(),
        ))
    });
    let app = edge_layers(app, metrics, rate_limiters, heavy_limiter);
    let app = api_log::attach(app);
    let revoke_task = auth_revocation_listener_options().map(|opts| {
        tokio::spawn(run_auth_revocation_listener(
            opts,
            Arc::clone(&read_cache),
            Arc::clone(&sse_hub),
            revoke_stop_rx,
        ))
    });
    let shutdown_fut = async move {
        signal.await;
        let _ = revoke_stop_tx.send(true);
    };
    let result = serve(listener, app, shutdown_fut).await;
    if let Some(task) = sweep_task {
        let _ = timeout(Duration::from_secs(2), task).await;
    }
    if let Some(task) = revoke_task {
        let _ = timeout(Duration::from_secs(2), task).await;
    }
    result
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
        assert_eq!(header_value(headers, "content-type"), PROBLEM_JSON);
        let problem: serde_json::Value = serde_json::from_str(body).unwrap();
        assert_eq!(problem["type"], "urn:luminovia:problem:method-not-allowed");
        assert_eq!(problem["title"], "Method Not Allowed");
        assert_eq!(problem["status"], 405);
        assert_eq!(problem["detail"], "method_not_allowed");
        assert_eq!(problem["error"], "method_not_allowed");
        assert_eq!(problem["code"], "method_not_allowed");
        assert_eq!(problem["message"], "method_not_allowed");
        assert_eq!(problem["request_id"], error_id);
        assert_eq!(
            problem["instance"],
            format!("urn:luminovia:request:{error_id}")
        );

        stop.send(()).unwrap();
        timeout(Duration::from_secs(10), server)
            .await
            .expect("server did not stop")
            .expect("server task panicked")
            .expect("server failed to drain");
    }

    /// The retired alias ignores request bodies, preserves Problem Details/no-store headers,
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
            assert_eq!(header_value(headers, "content-type"), PROBLEM_JSON);
            assert_eq!(header_value(headers, "vary"), "Accept-Encoding");
            let req_id = header_value(headers, "x-request-id")
                .parse::<u64>()
                .unwrap();
            let problem: serde_json::Value = serde_json::from_str(body).unwrap();
            assert_eq!(
                problem["type"],
                "urn:luminovia:problem:email-recovery-required"
            );
            assert_eq!(problem["title"], "Gone");
            assert_eq!(problem["status"], 410);
            assert_eq!(problem["detail"], "email_recovery_required");
            assert_eq!(problem["error"], "email_recovery_required");
            assert_eq!(problem["code"], "email_recovery_required");
            assert_eq!(problem["message"], "email_recovery_required");
            assert_eq!(problem["request_id"], req_id);
            assert_eq!(
                problem["instance"],
                format!("urn:luminovia:request:{req_id}")
            );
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
        assert_eq!(header_value(headers, "content-type"), PROBLEM_JSON);
        assert!(body.is_empty());

        let oversized = exchange(
            address,
            b"POST /functions/v1/human-recovery HTTP/1.1\r\nHost: localhost\r\nContent-Length: 16777216\r\nConnection: close\r\n\r\n",
        )
        .await;
        let (headers, body) = oversized.split_once("\r\n\r\n").unwrap();
        assert!(headers.starts_with("HTTP/1.1 410 "), "{oversized}");
        assert_eq!(header_value(headers, "content-type"), PROBLEM_JSON);
        let problem: serde_json::Value = serde_json::from_str(body).unwrap();
        assert_eq!(problem["status"], 410);
        assert_eq!(problem["detail"], "email_recovery_required");
        assert_eq!(problem["error"], "email_recovery_required");
        assert_eq!(problem["code"], "email_recovery_required");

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

    #[tokio::test]
    async fn delegates_compression_to_caddy_and_preserves_vary_accept_encoding() {
        use axum::{Json, routing::post};
        use serde_json::json;

        let large_payload = json!({ "items": vec!["luminovia-entry"; 200] });
        let large_bytes = serde_json::to_vec(&large_payload).unwrap();
        let binary_payload = vec![0x42_u8; 2048];

        let large_for_get = large_payload.clone();
        let large_for_login = large_payload.clone();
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
                    "/api/binary",
                    get(move || {
                        let body = binary_payload.clone();
                        async move { ([(header::CONTENT_TYPE, "application/octet-stream")], body) }
                    }),
                )
                .route(
                    "/api/empty",
                    get(|| async {
                        (
                            StatusCode::NO_CONTENT,
                            [(header::CONTENT_TYPE, "application/json")],
                        )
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
                (headers, response[split + 4..].to_vec())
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

        fn has_vary_accept_encoding(headers: &str) -> bool {
            headers
                .lines()
                .filter_map(|line| line.split_once(':'))
                .filter(|(key, _)| key.eq_ignore_ascii_case("vary"))
                .flat_map(|(_, value)| value.split(','))
                .any(|token| token.trim().eq_ignore_ascii_case("accept-encoding"))
        }

        // Large JSON stays uncompressed in-process while advertising Vary: Accept-Encoding.
        for encoding in ["gzip", "br, zstd, gzip;q=0.8", "identity"] {
            let req = format!(
                "GET /api/large HTTP/1.1\r\nHost: localhost\r\nAccept-Encoding: {encoding}\r\nConnection: close\r\n\r\n"
            );
            let (headers, body) = exchange_bytes(address, req.as_bytes()).await;
            assert!(headers.starts_with("HTTP/1.1 200 "), "{headers}");
            assert_eq!(optional_header(&headers, "content-encoding"), None);
            assert!(has_vary_accept_encoding(&headers), "{encoding}: {headers}");
            assert_eq!(body, large_bytes, "{encoding}");
        }

        // HEAD stays uncompressed with Vary: Accept-Encoding.
        let (headers, body) = exchange_bytes(
            address,
            b"HEAD /api/large HTTP/1.1\r\nHost: localhost\r\nAccept-Encoding: gzip\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert!(headers.starts_with("HTTP/1.1 200 "));
        assert_eq!(optional_header(&headers, "content-encoding"), None);
        assert!(has_vary_accept_encoding(&headers), "{headers}");
        assert!(body.is_empty());

        // BREACH-sensitive auth/session paths stay uncompressed without adding Vary.
        let (headers, body) = exchange_bytes(
            address,
            b"POST /functions/v1/human-login HTTP/1.1\r\nHost: localhost\r\nAccept-Encoding: gzip\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert!(headers.starts_with("HTTP/1.1 200 "));
        assert_eq!(optional_header(&headers, "content-encoding"), None);
        assert_eq!(optional_header(&headers, "vary"), None);
        assert_eq!(body, large_bytes);

        let (headers, body) = exchange_bytes(
            address,
            b"GET /functions/v1/accounts/v1/sessions/current HTTP/1.1\r\nHost: localhost\r\nAccept-Encoding: gzip\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert!(headers.starts_with("HTTP/1.1 200 "));
        assert_eq!(optional_header(&headers, "content-encoding"), None);
        assert_eq!(optional_header(&headers, "vary"), None);
        assert_eq!(body, large_bytes);

        // Retired human-recovery explicitly preserves Problem JSON + Vary: Accept-Encoding.
        let (headers, body) = exchange_bytes(
            address,
            b"POST /functions/v1/human-recovery HTTP/1.1\r\nHost: localhost\r\nAccept-Encoding: gzip\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert!(headers.starts_with("HTTP/1.1 410 "));
        assert_eq!(
            optional_header(&headers, "content-type"),
            Some(PROBLEM_JSON)
        );
        assert_eq!(optional_header(&headers, "content-encoding"), None);
        assert!(has_vary_accept_encoding(&headers), "{headers}");
        let problem: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(problem["code"], "email_recovery_required");

        // Incompressible content types and 204 responses omit Vary.
        let (headers, body) = exchange_bytes(
            address,
            b"GET /api/binary HTTP/1.1\r\nHost: localhost\r\nAccept-Encoding: gzip\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert!(headers.starts_with("HTTP/1.1 200 "));
        assert_eq!(optional_header(&headers, "content-encoding"), None);
        assert_eq!(optional_header(&headers, "vary"), None);
        assert_eq!(body.len(), 2048);

        let (headers, _) = exchange_bytes(
            address,
            b"GET /api/empty HTTP/1.1\r\nHost: localhost\r\nAccept-Encoding: gzip\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert!(headers.starts_with("HTTP/1.1 204 "));
        assert_eq!(optional_header(&headers, "vary"), None);

        // Verify Vary preservation and deduplication.
        let mut vary_headers = HeaderMap::new();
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

        stop.send(()).unwrap();
        server.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn rate_limiter_enforces_quota_and_sets_retry_after_on_sensitive_routes() {
        use axum::routing::post;

        assert!(matches!(
            classify_rate_limit("/functions/v1/website-enquiries"),
            Some(RateLimitBucket::Enquiry)
        ));
        let one = Quota::per_minute(NonZeroU32::MIN);
        let metrics = Arc::new(Metrics::default());
        let limiters = Arc::new(RateLimiters::with_quotas(one, one, one, one, false, false));
        let app = router_with_state(
            Router::new()
                .route("/functions/v1/human-login", post(|| async { "ok" }))
                .route("/functions/v1/website-enquiry", post(|| async { "ok" }))
                .route("/functions/v1/invite-lecturer", post(|| async { "ok" }))
                .route(
                    "/rest/v1/rpc/academy_public_branding",
                    get(|| async { "ok" }),
                ),
            Arc::clone(&metrics),
            limiters,
        );
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (stop, signal) = oneshot::channel();
        let server = tokio::spawn(serve(listener, app, async {
            signal.await.expect("test sends a shutdown signal");
        }));

        for (method, path) in [
            ("POST", "/functions/v1/human-login"),
            ("POST", "/functions/v1/website-enquiry"),
            ("POST", "/functions/v1/invite-lecturer"),
            ("GET", "/rest/v1/rpc/academy_public_branding"),
        ] {
            let req = format!(
                "{method} {path} HTTP/1.1\r\nHost: localhost\r\nX-Forwarded-For: 203.0.113.1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
            let first = exchange(address, req.as_bytes()).await;
            let (first_headers, _) = first.split_once("\r\n\r\n").unwrap();
            assert!(
                first_headers.starts_with("HTTP/1.1 200 "),
                "{path}: {first}"
            );
            assert_eq!(header_value(first_headers, "x-ratelimit-limit"), "1");
            assert_eq!(header_value(first_headers, "x-ratelimit-remaining"), "0");
            let first_reset = header_value(first_headers, "x-ratelimit-reset")
                .parse::<u64>()
                .unwrap();
            assert!((1..=60).contains(&first_reset), "{path}: {first_headers}");

            let spoofed = format!(
                "{method} {path} HTTP/1.1\r\nHost: localhost\r\nX-Forwarded-For: 203.0.113.2\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
            let second = exchange(address, spoofed.as_bytes()).await;
            let (headers, body) = second.split_once("\r\n\r\n").unwrap();
            assert!(headers.starts_with("HTTP/1.1 429 "), "{path}: {headers}");
            assert_eq!(header_value(headers, "x-ratelimit-limit"), "1");
            assert_eq!(header_value(headers, "x-ratelimit-remaining"), "0");
            let retry_after = header_value(headers, "retry-after").parse::<u64>().unwrap();
            assert!(retry_after >= 1, "{path}: {headers}");
            let reset = header_value(headers, "x-ratelimit-reset")
                .parse::<u64>()
                .unwrap();
            assert_eq!(reset, retry_after, "{path}: {headers}");
            assert_eq!(header_value(headers, "cache-control"), "no-store");
            assert_eq!(header_value(headers, "content-type"), PROBLEM_JSON);
            let req_id = header_value(headers, "x-request-id")
                .parse::<u64>()
                .unwrap();
            let problem: serde_json::Value = serde_json::from_str(body).unwrap();
            assert_eq!(problem["type"], "urn:luminovia:problem:rate-limited");
            assert_eq!(problem["title"], "Too Many Requests");
            assert_eq!(problem["status"], 429);
            assert_eq!(problem["detail"], "rate_limited");
            assert_eq!(problem["error"], "rate_limited");
            assert_eq!(problem["code"], "rate_limited");
            assert_eq!(problem["request_id"], req_id);
            assert_eq!(
                problem["instance"],
                format!("urn:luminovia:request:{req_id}")
            );
        }

        // Health checks remain exempt from rate limits.
        let live_resp = exchange(
            address,
            b"GET /health/live HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert!(live_resp.starts_with("HTTP/1.1 200 "), "{live_resp}");

        let rendered = metrics.render_prometheus(None);
        assert!(
            rendered.contains("luminovia_http_rate_limit_rejections_total{bucket=\"login\"} 1")
        );
        assert!(
            rendered.contains("luminovia_http_rate_limit_rejections_total{bucket=\"enquiry\"} 1")
        );
        assert!(
            rendered.contains("luminovia_http_rate_limit_rejections_total{bucket=\"invite\"} 1")
        );
        assert!(
            rendered
                .contains("luminovia_http_rate_limit_rejections_total{bucket=\"public_rpc\"} 1")
        );

        let mut proxy_headers = HeaderMap::new();
        proxy_headers.insert(
            "x-forwarded-for",
            HeaderValue::from_static("198.51.100.1, 203.0.113.7"),
        );
        let loopback = Some(SocketAddr::from(([127, 0, 0, 1], 40000)));
        let remote = Some(SocketAddr::from(([198, 51, 100, 9], 40000)));
        assert_eq!(
            extract_client_ip(&proxy_headers, loopback, false, false),
            IpAddr::from([127, 0, 0, 1])
        );
        assert_eq!(
            extract_client_ip(&proxy_headers, loopback, false, true),
            IpAddr::from([127, 0, 0, 1])
        );
        assert_eq!(
            extract_client_ip(&proxy_headers, remote, true, true),
            IpAddr::from([198, 51, 100, 9])
        );
        assert_eq!(
            extract_client_ip(&proxy_headers, loopback, true, false),
            IpAddr::from([203, 0, 113, 7])
        );
        proxy_headers.insert("x-real-ip", HeaderValue::from_static("198.51.100.42"));
        assert_eq!(
            extract_client_ip(&proxy_headers, loopback, true, false),
            IpAddr::from([198, 51, 100, 42])
        );
        proxy_headers.insert("cf-connecting-ip", HeaderValue::from_static("192.0.2.55"));
        // Without explicit trust_cloudflare, CF-Connecting-IP cannot spoof the bucket.
        assert_eq!(
            extract_client_ip(&proxy_headers, loopback, true, false),
            IpAddr::from([198, 51, 100, 42])
        );
        assert_eq!(
            extract_client_ip(&proxy_headers, loopback, false, true),
            IpAddr::from([127, 0, 0, 1])
        );
        assert_eq!(
            extract_client_ip(&proxy_headers, loopback, true, true),
            IpAddr::from([192, 0, 2, 55])
        );
        proxy_headers.insert("cf-connecting-ip", HeaderValue::from_static("not-an-ip"));
        assert_eq!(
            extract_client_ip(&proxy_headers, loopback, true, true),
            IpAddr::from([198, 51, 100, 42])
        );
        proxy_headers.append("x-real-ip", HeaderValue::from_static("198.51.100.43"));
        assert_eq!(
            extract_client_ip(&proxy_headers, loopback, true, true),
            IpAddr::from([203, 0, 113, 7])
        );
        proxy_headers.insert("cf-connecting-ip", HeaderValue::from_static("192.0.2.60"));
        proxy_headers.append("cf-connecting-ip", HeaderValue::from_static("192.0.2.61"));
        assert_eq!(
            extract_client_ip(&proxy_headers, loopback, true, true),
            IpAddr::from([203, 0, 113, 7])
        );

        stop.send(()).unwrap();
        server.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn rate_limiter_decrements_remaining_header_across_burst_and_on_rejection() {
        use axum::routing::post;

        let three = Quota::per_minute(NonZeroU32::new(3).unwrap());
        let metrics = Arc::new(Metrics::default());
        let limiters = Arc::new(RateLimiters::with_quotas(
            three, three, three, three, false, false,
        ));
        let app = router_with_state(
            Router::new().route("/functions/v1/human-login", post(|| async { "ok" })),
            Arc::clone(&metrics),
            limiters,
        );
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (stop, signal) = oneshot::channel();
        let server = tokio::spawn(serve(listener, app, async {
            signal.await.expect("test sends a shutdown signal");
        }));

        let req = b"POST /functions/v1/human-login HTTP/1.1\r\nHost: localhost\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        for expected_remaining in ["2", "1", "0"] {
            let resp = exchange(address, req).await;
            let (headers, _) = resp.split_once("\r\n\r\n").unwrap();
            assert!(headers.starts_with("HTTP/1.1 200 "), "{headers}");
            assert_eq!(header_value(headers, "x-ratelimit-limit"), "3");
            assert_eq!(
                header_value(headers, "x-ratelimit-remaining"),
                expected_remaining
            );
            let reset = header_value(headers, "x-ratelimit-reset")
                .parse::<u64>()
                .unwrap();
            assert!((1..=60).contains(&reset), "{headers}");
        }

        let rejected = exchange(address, req).await;
        let (headers, _) = rejected.split_once("\r\n\r\n").unwrap();
        assert!(headers.starts_with("HTTP/1.1 429 "), "{headers}");
        assert_eq!(header_value(headers, "x-ratelimit-limit"), "3");
        assert_eq!(header_value(headers, "x-ratelimit-remaining"), "0");
        let retry_after = header_value(headers, "retry-after").parse::<u64>().unwrap();
        let reset = header_value(headers, "x-ratelimit-reset")
            .parse::<u64>()
            .unwrap();
        assert!(retry_after >= 1, "{headers}");
        assert_eq!(reset, retry_after, "{headers}");

        stop.send(()).unwrap();
        server.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn trusted_proxy_buckets_by_x_real_ip_and_ignores_spoofed_cf_connecting_ip() {
        use axum::routing::post;

        let one = Quota::per_minute(NonZeroU32::MIN);
        let metrics = Arc::new(Metrics::default());
        let limiters = Arc::new(RateLimiters::with_quotas(one, one, one, one, true, false));
        let app = router_with_state(
            Router::new().route("/functions/v1/human-login", post(|| async { "ok" })),
            Arc::clone(&metrics),
            limiters,
        );
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (stop, signal) = oneshot::channel();
        let server = tokio::spawn(serve(listener, app, async {
            signal.await.expect("test sends a shutdown signal");
        }));

        let req_a1 = b"POST /functions/v1/human-login HTTP/1.1\r\nHost: localhost\r\nX-Real-IP: 203.0.113.10\r\nCF-Connecting-IP: 192.0.2.1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        assert!(exchange(address, req_a1).await.starts_with("HTTP/1.1 200 "));

        // Changing CF-Connecting-IP alone must not escape the bucket for 203.0.113.10.
        let req_a2_spoofed = b"POST /functions/v1/human-login HTTP/1.1\r\nHost: localhost\r\nX-Real-IP: 203.0.113.10\r\nCF-Connecting-IP: 192.0.2.2\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        assert!(
            exchange(address, req_a2_spoofed)
                .await
                .starts_with("HTTP/1.1 429 ")
        );

        // A distinct client X-Real-IP gets its own independent bucket.
        let req_b1 = b"POST /functions/v1/human-login HTTP/1.1\r\nHost: localhost\r\nX-Real-IP: 203.0.113.11\r\nCF-Connecting-IP: 192.0.2.1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        assert!(exchange(address, req_b1).await.starts_with("HTTP/1.1 200 "));

        stop.send(()).unwrap();
        server.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn metrics_endpoint_is_loopback_only_and_exports_prometheus_text() {
        use tower::ServiceExt as _;

        let metrics = Arc::new(Metrics::default());
        let app = router_with_state(
            Router::new(),
            Arc::clone(&metrics),
            Arc::new(RateLimiters::from_env()),
        );

        // Missing ConnectInfo fails closed with 403.
        let missing = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/metrics")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(missing.status(), StatusCode::FORBIDDEN);

        // Non-loopback peer fails closed with 403.
        let mut remote_req = Request::builder()
            .uri("/metrics")
            .body(Body::empty())
            .unwrap();
        remote_req
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::from(([203, 0, 113, 9], 12345))));
        let remote = app.clone().oneshot(remote_req).await.unwrap();
        assert_eq!(remote.status(), StatusCode::FORBIDDEN);

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (stop, signal) = oneshot::channel();
        let server = tokio::spawn(serve(listener, app, async {
            signal.await.expect("test sends a shutdown signal");
        }));

        // Proxied request arriving from loopback still fails closed.
        let proxied = exchange(
            address,
            b"GET /metrics HTTP/1.1\r\nHost: localhost\r\nX-Forwarded-For: 203.0.113.9\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert!(proxied.starts_with("HTTP/1.1 403 "), "{proxied}");

        // Generate one completed 2xx request first.
        let live_resp = exchange(
            address,
            b"GET /health/live HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert!(live_resp.starts_with("HTTP/1.1 200 "));

        let response = exchange(
            address,
            b"GET /metrics HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
        )
        .await;
        let (headers, body) = response.split_once("\r\n\r\n").unwrap();
        assert!(headers.starts_with("HTTP/1.1 200 "), "{headers}");
        assert_eq!(
            header_value(headers, "content-type"),
            "text/plain; version=0.0.4; charset=utf-8"
        );
        assert_eq!(header_value(headers, "cache-control"), "no-store");
        assert!(body.contains("luminovia_http_requests_total{status_class=\"2xx\"}"));
        assert!(body.contains("luminovia_http_request_duration_seconds_bucket{le=\"0.3\"}"));
        assert!(body.contains("luminovia_http_request_duration_seconds_bucket{le=\"+Inf\"}"));
        assert!(body.contains("luminovia_http_slow_requests_total"));
        assert!(body.contains("luminovia_http_rate_limit_rejections_total{bucket=\"login\"}"));

        let with_pool = metrics.render_prometheus(Some((16, 12, Some(4))));
        assert!(with_pool.contains("luminovia_db_pool_size 16"));
        assert!(with_pool.contains("luminovia_db_pool_idle 12"));
        assert!(with_pool.contains("luminovia_db_pool_acquire_wait_ms 4"));
        let without_wait = metrics.render_prometheus(Some((16, 12, None)));
        assert!(without_wait.contains("luminovia_db_pool_size 16"));
        assert!(without_wait.contains("luminovia_db_pool_idle 12"));
        assert!(!without_wait.contains("luminovia_db_pool_acquire_wait_ms"));

        stop.send(()).unwrap();
        server.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn handle_auth_revoke_payload_unban_clears_ban_watermark() {
        use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
        use serde_json::json;

        let uid = "99999999-9999-4999-8999-999999999999";
        let sid = "88888888-8888-4888-8888-888888888888";
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let app = Router::new().route(
            "/auth/v1/user",
            get(move || async move {
                axum::Json(json!({
                    "id": uid,
                    "role": "authenticated",
                    "aud": "authenticated",
                    "is_anonymous": false,
                    "email": "user@example.invalid",
                    "email_confirmed_at": "2026-01-01T00:00:00Z"
                }))
            }),
        );
        let (stop, signal) = oneshot::channel::<()>();
        let mock = tokio::spawn(async move {
            let _ = axum::serve(listener, app)
                .with_graceful_shutdown(async {
                    let _ = signal.await;
                })
                .await;
        });

        let base = url::Url::parse(&format!("http://{addr}")).unwrap();
        let issuer = format!("http://{addr}/auth/v1");
        let jwt_header = URL_SAFE_NO_PAD.encode(br#"{"alg":"HS256","typ":"JWT"}"#);
        let jwt_payload = URL_SAFE_NO_PAD.encode(
            serde_json::to_vec(&json!({
                "sub": uid,
                "iss": issuer,
                "aud": "authenticated",
                "role": "authenticated",
                "session_id": sid,
                "exp": 4_102_444_800u64,
                "aal": "aal2"
            }))
            .unwrap(),
        );
        let bearer =
            HeaderValue::from_str(&format!("Bearer {jwt_header}.{jwt_payload}.sig")).unwrap();
        let apikey = HeaderValue::from_static("test-key");
        let client = reqwest::Client::new();
        let read_cache = finance::read_cache::ReadCache::new();
        let (_sse_stop_tx, sse_stop_rx) = tokio::sync::watch::channel(false);
        let sse_hub = finance::portal::SseHub::new(sse_stop_rx);

        handle_auth_revoke_payload(&format!("ban:{uid}"), &read_cache, &sse_hub).await;
        let banned = luminovia_auth::account_auth::authenticate(
            &client,
            &base,
            &apikey,
            bearer.clone(),
            false,
            true,
        )
        .await;
        assert_eq!(banned.err(), Some(StatusCode::UNAUTHORIZED));

        handle_auth_revoke_payload(
            &format!("unban:{}", uid.to_ascii_uppercase()),
            &read_cache,
            &sse_hub,
        )
        .await;
        let unbanned = luminovia_auth::account_auth::authenticate(
            &client, &base, &apikey, bearer, false, true,
        )
        .await;
        assert!(unbanned.is_ok(), "expected unban to clear ban watermark");

        let _ = stop.send(());
        let _ = mock.await;
    }

    #[tokio::test]
    async fn portal_api_limits_timeouts_and_bounded_request_ordering() {
        use axum::routing::{delete, post};
        use tower::ServiceExt as _;

        // Portal-api body limit (1 MiB), request timeout (45 s), and graceful drain.
        assert_eq!(PORTAL_API_BODY_LIMIT, 1024 * 1024);
        assert_eq!(PORTAL_API_TIMEOUT, Duration::from_secs(45));
        assert!(!is_portal_api_request(
            finance::portal::EVENTS_PATH,
            &Extensions::new()
        ));
        assert_eq!(
            request_budget(finance::portal::EVENTS_PATH, &axum::http::Method::GET),
            REQUEST_TIMEOUT
        );
        let mut sse_headers = HeaderMap::new();
        sse_headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("text/event-stream; charset=utf-8"),
        );
        assert!(!is_compressible_content_type(&sse_headers));
        assert!(DRAIN_TIMEOUT >= Duration::from_secs(45));
        assert!(DRAIN_TIMEOUT > OUTER_TIMEOUT);
        assert!(DRAIN_TIMEOUT > PORTAL_API_OUTER_TIMEOUT);
        assert_eq!(
            effective_body_limit(
                "/functions/v1/portal-api/v1/example",
                &axum::http::Method::POST,
                false
            ),
            PORTAL_API_BODY_LIMIT
        );
        assert_eq!(
            effective_body_limit("/rest/v1/rpc/ordinary_op", &axum::http::Method::POST, true),
            PORTAL_API_BODY_LIMIT
        );
        assert_eq!(
            effective_body_limit(
                "/rest/v1/rpc/import_chat_archive",
                &axum::http::Method::POST,
                true
            ),
            10240 * 1024
        );
        assert_eq!(
            effective_request_budget(
                "/functions/v1/portal-api/v1/example",
                &axum::http::Method::POST,
                false
            ),
            Duration::from_secs(45)
        );
        assert_eq!(
            effective_request_budget("/rest/v1/rpc/ordinary_op", &axum::http::Method::POST, true),
            Duration::from_secs(45)
        );
        assert_eq!(
            effective_request_budget("/rest/v1/rpc/ordinary_op", &axum::http::Method::POST, false),
            REQUEST_TIMEOUT
        );

        // Route-specific Allow header on 405 Method Not Allowed fallback,
        // calendar-feed 405 with oversized body, mail-admin passthrough,
        // and unauthenticated portal-api / large RPC zero-buffer guard.
        let app = router(
            Router::new()
                .route(
                    "/functions/v1/accounts/v1/sessions/current",
                    delete(|| async { StatusCode::NO_CONTENT }),
                )
                .route(
                    "/functions/v1/calendar-feed",
                    any(|| async {
                        (
                            StatusCode::METHOD_NOT_ALLOWED,
                            [(header::ALLOW, "GET")],
                            "method_not_allowed",
                        )
                    }),
                )
                .route(
                    "/functions/v1/mail-admin",
                    any(|| async { (StatusCode::UNAUTHORIZED, "unauthorized") }),
                )
                .route(
                    "/functions/v1/portal-api/v1/example",
                    post(|body: axum::body::Bytes| async move {
                        if body.is_empty() {
                            StatusCode::UNAUTHORIZED
                        } else {
                            StatusCode::OK
                        }
                    }),
                )
                .route(
                    "/rest/v1/rpc/import_chat_archive",
                    post(|body: axum::body::Bytes| async move {
                        if body.is_empty() {
                            StatusCode::UNAUTHORIZED
                        } else {
                            StatusCode::OK
                        }
                    }),
                ),
        );

        let wrong_session_method = app
            .clone()
            .oneshot(
                Request::get("/functions/v1/accounts/v1/sessions/current")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            wrong_session_method.status(),
            StatusCode::METHOD_NOT_ALLOWED
        );
        assert_eq!(
            wrong_session_method.headers()[header::ALLOW],
            "DELETE, OPTIONS"
        );

        let oversized_calendar = app
            .clone()
            .oneshot(
                Request::post("/functions/v1/calendar-feed")
                    .body(Body::from(vec![b'x'; BODY_LIMIT + 1024]))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(oversized_calendar.status(), StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(oversized_calendar.headers()[header::ALLOW], "GET");

        let oversized_mail = app
            .clone()
            .oneshot(
                Request::post("/functions/v1/mail-admin")
                    .body(Body::from(vec![b'x'; BODY_LIMIT + 1024]))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(oversized_mail.status(), StatusCode::UNAUTHORIZED);

        let unauth_portal = app
            .clone()
            .oneshot(
                Request::post("/functions/v1/portal-api/v1/example")
                    .body(Body::from(vec![b'x'; PORTAL_API_BODY_LIMIT + 1024]))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unauth_portal.status(), StatusCode::UNAUTHORIZED);

        // Large RPC routes defer buffering past bounded_request.
        let unauth_import = app
            .oneshot(
                Request::post("/rest/v1/rpc/import_chat_archive")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unauth_import.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn heavy_route_shedding_caps_concurrency_and_preserves_liveness() {
        use axum::routing::post;
        use tokio::sync::{Semaphore, watch};

        let clamped_low = HeavyRouteLimiter::with_caps(0, 0);
        assert_eq!(clamped_low.heavy_cap, 1);
        assert_eq!(clamped_low.fast_export_cap, 1);
        let nominal = HeavyRouteLimiter::with_caps(2, 4);
        assert_eq!(nominal.heavy_cap, 2);
        assert_eq!(nominal.fast_export_cap, 4);
        let clamped_high = HeavyRouteLimiter::with_caps(99, 99);
        assert_eq!(clamped_high.heavy_cap, 16);
        assert_eq!(clamped_high.fast_export_cap, 16);

        for fast_export in [
            "/functions/v1/portal-api/v1/invoice_e_document",
            "/functions/v1/portal-api/v1/sepa_payout_xml",
            "/functions/v1/portal-api/v1/gdpr_self_export",
        ] {
            assert_eq!(
                classify_heavy_route(fast_export),
                Some(HeavyRouteTier::FastExport),
                "{fast_export}"
            );
        }
        for heavy in [
            "/functions/v1/portal-api/v1/certificate_pdf",
            "/functions/v1/portal-api/v1/dunning_notice_pdf",
            "/rest/v1/rpc/import_chat_archive",
            "/rest/v1/rpc/preview_training_block_import",
            "/rest/v1/rpc/import_training_blocks",
            "/rest/v1/rpc/company_import_course_json",
            "/rest/v1/rpc/company_import_course_json_batch_item",
            "/rest/v1/rpc/course_catalogue_json_apply",
        ] {
            assert_eq!(
                classify_heavy_route(heavy),
                Some(HeavyRouteTier::HeavyRender),
                "{heavy}"
            );
        }
        assert_eq!(classify_heavy_route("/health/live"), None);
        assert_eq!(classify_heavy_route("/metrics"), None);
        assert_eq!(classify_heavy_route("/rest/v1/rpc/ordinary_op"), None);

        let rate_limiters = Arc::new(RateLimiters::from_env());
        rate_limiters.sweep();

        let entered = Arc::new(Semaphore::new(0));
        let (release_tx, release_rx) = watch::channel(false);
        let entered_for_handler = Arc::clone(&entered);
        let release_for_handler = release_rx.clone();

        let metrics = Arc::new(Metrics::default());
        let heavy_limiter = Arc::new(HeavyRouteLimiter::with_caps(2, 1));
        let app = api_log::attach(router_with_limits(
            Router::new()
                .route(
                    "/functions/v1/portal-api/v1/certificate_pdf",
                    post(move || {
                        let entered = Arc::clone(&entered_for_handler);
                        let mut release = release_for_handler.clone();
                        async move {
                            entered.add_permits(1);
                            while !*release.borrow() {
                                if release.changed().await.is_err() {
                                    break;
                                }
                            }
                            "pdf-ok"
                        }
                    })
                    .options(|| async { StatusCode::NO_CONTENT }),
                )
                .route(
                    "/functions/v1/portal-api/v1/dunning_notice_pdf",
                    post(|| async { "dunning-ok" }),
                )
                .route(
                    "/functions/v1/portal-api/v1/invoice_e_document",
                    post(|| async { "xml-ok" }),
                ),
            Arc::clone(&metrics),
            rate_limiters,
            heavy_limiter,
        ));

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (stop, signal) = oneshot::channel();
        let server = tokio::spawn(serve(listener, app, async {
            signal.await.expect("test sends a shutdown signal");
        }));

        let heavy_req = b"POST /functions/v1/portal-api/v1/certificate_pdf HTTP/1.1\r\nHost: localhost\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        let first_task = tokio::spawn(exchange(address, heavy_req));
        let second_task = tokio::spawn(exchange(address, heavy_req));

        timeout(Duration::from_secs(5), async {
            let _permits = entered.acquire_many(2).await.unwrap();
        })
        .await
        .expect("two heavy requests did not enter handler");

        // Third concurrent heavy render across the HeavyRender tier is shed with 503.
        let shed = exchange(
            address,
            b"POST /functions/v1/portal-api/v1/dunning_notice_pdf HTTP/1.1\r\nHost: localhost\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        )
        .await;
        let (headers, body) = shed.split_once("\r\n\r\n").unwrap();
        assert!(headers.starts_with("HTTP/1.1 503 "), "{headers}");
        assert_eq!(header_value(headers, "retry-after"), "5");
        assert_eq!(header_value(headers, "cache-control"), "no-store");
        assert_eq!(header_value(headers, "content-type"), PROBLEM_JSON);
        let req_id = header_value(headers, "x-request-id")
            .parse::<u64>()
            .unwrap();
        let problem: serde_json::Value = serde_json::from_str(body).unwrap();
        assert_eq!(problem["status"], 503);
        assert_eq!(problem["code"], "heavy_route_busy");
        assert_eq!(problem["request_id"], req_id);

        // Fast export tier remains available even while HeavyRender tier is saturated.
        let fast_export = exchange(
            address,
            b"POST /functions/v1/portal-api/v1/invoice_e_document HTTP/1.1\r\nHost: localhost\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        )
        .await;
        let (fast_headers, fast_body) = fast_export.split_once("\r\n\r\n").unwrap();
        assert!(fast_headers.starts_with("HTTP/1.1 200 "), "{fast_headers}");
        assert_eq!(fast_body, "xml-ok");

        // OPTIONS preflight bypasses concurrency shedding.
        let preflight = exchange(
            address,
            b"OPTIONS /functions/v1/portal-api/v1/certificate_pdf HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert!(preflight.starts_with("HTTP/1.1 204 "), "{preflight}");

        // Liveness endpoint remains responsive while heavy routes are saturated.
        let live_resp = exchange(
            address,
            b"GET /health/live HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
        )
        .await;
        let (live_headers, live_body) = live_resp.split_once("\r\n\r\n").unwrap();
        assert!(live_headers.starts_with("HTTP/1.1 200 "), "{live_headers}");
        assert_eq!(live_body, "ok\n");

        let rendered = metrics.render_prometheus(None);
        assert!(
            rendered.contains("luminovia_http_load_shed_total 1"),
            "{rendered}"
        );

        let _ = release_tx.send(true);
        let first_resp = first_task.await.unwrap();
        let second_resp = second_task.await.unwrap();
        for resp in [first_resp, second_resp] {
            let (resp_headers, resp_body) = resp.split_once("\r\n\r\n").unwrap();
            assert!(resp_headers.starts_with("HTTP/1.1 200 "), "{resp_headers}");
            assert_eq!(resp_body, "pdf-ok");
        }

        stop.send(()).unwrap();
        server.await.unwrap().unwrap();
    }
}
