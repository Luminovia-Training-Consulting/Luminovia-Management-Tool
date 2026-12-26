//! Native portal endpoints for Wave 7B platform compliance & LMS standards:
//! webhook DLQ inspection/replay, GDPR self-export & deletion requests,
//! active session listing/revocation, WebAuthn passkey registration lifecycle,
//! cmi5 statement validation, and video lesson progress tracking.

use super::{Failure, SseHub};
use crate::finance::repository::DashboardRepository;
use axum::{
    body::{Body, Bytes, HttpBody as _},
    extract::Request,
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use http_body_util::{BodyExt as _, Limited};
use luminovia_db::invoice_repository::{
    AuthSessionsOutcome, ComplianceDaoError, DEFAULT_DLQ_LIST_LIMIT, InvoiceRepository,
    MAX_DLQ_LIST_LIMIT, MAX_DLQ_REPLAY_IDS,
};
use luminovia_domain::{
    gdpr_export::{self, GdprDeletionRequestInput, GdprError, RetentionNotice},
    identifiers::{is_uuid_any_case, random_uuid_v4, uuid_lower},
    lms_standards::{
        self, Cmi5MoveOn, Cmi5Statement, LessonProgressInput, LessonProgressSummary,
        LmsStandardError,
    },
    webauthn_policy::{
        self, CHALLENGE_TTL_SECS, PasskeySummary, WebAuthnError, WebAuthnRelyingParty, WebAuthnUser,
    },
};
use moka::future::Cache;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, Mutex, OnceLock, PoisonError},
    time::Duration,
};

pub(super) const WEBHOOK_DLQ_PATH: &str = "/functions/v1/portal-api/v1/webhook_dlq";
pub(super) const WEBHOOK_DLQ_REPLAY_PATH: &str = "/functions/v1/portal-api/v1/webhook_dlq_replay";
pub(super) const GDPR_SELF_EXPORT_PATH: &str = "/functions/v1/portal-api/v1/gdpr_self_export";
pub(super) const GDPR_DELETION_REQUEST_PATH: &str =
    "/functions/v1/portal-api/v1/gdpr_deletion_request";
pub(super) const AUTH_SESSIONS_PATH: &str = "/functions/v1/portal-api/v1/auth_sessions";
pub(super) const AUTH_SESSION_REVOKE_PATH: &str = "/functions/v1/portal-api/v1/auth_session_revoke";
pub(super) const WEBAUTHN_CHALLENGE_PATH: &str = "/functions/v1/portal-api/v1/webauthn_challenge";
pub(super) const WEBAUTHN_REGISTER_PATH: &str = "/functions/v1/portal-api/v1/webauthn_register";
pub(super) const WEBAUTHN_CREDENTIALS_PATH: &str =
    "/functions/v1/portal-api/v1/webauthn_credentials";
pub(super) const WEBAUTHN_REVOKE_PATH: &str = "/functions/v1/portal-api/v1/webauthn_revoke";
pub(super) const CMI5_STATEMENTS_PATH: &str = "/functions/v1/portal-api/v1/cmi5_statements";
pub(super) const LESSON_PROGRESS_PATH: &str = "/functions/v1/portal-api/v1/lesson_progress";

const AUTH_TIMEOUT: Duration = Duration::from_secs(10);
const SMALL_JSON_LIMIT: usize = 64 * 1024;
const MAX_QUERY_LEN: usize = 1024;
const MAX_CHALLENGE_ENTRIES: u64 = 4096;
const MAX_PASSKEYS_PER_USER: usize = 16;
const MAX_LESSONS_PER_USER: usize = 256;
const MAX_RUNTIME_USERS: usize = 10_000;
const MAX_CREDENTIAL_ID_LEN: usize = 1024;
const MAX_LESSON_ID_CHARS: usize = 160;
const RP_NAME: &str = "Luminovia Portal";
const RUNTIME_PERSISTENCE: &str = "session_runtime";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Route {
    WebhookDlq,
    WebhookDlqReplay,
    GdprSelfExport,
    GdprDeletionRequest,
    AuthSessions,
    AuthSessionRevoke,
    WebAuthnChallenge,
    WebAuthnRegister,
    WebAuthnCredentials,
    WebAuthnRevoke,
    Cmi5Statements,
    LessonProgress,
}

fn match_route(path: &str) -> Option<Route> {
    match path {
        WEBHOOK_DLQ_PATH => Some(Route::WebhookDlq),
        WEBHOOK_DLQ_REPLAY_PATH => Some(Route::WebhookDlqReplay),
        GDPR_SELF_EXPORT_PATH => Some(Route::GdprSelfExport),
        GDPR_DELETION_REQUEST_PATH => Some(Route::GdprDeletionRequest),
        AUTH_SESSIONS_PATH => Some(Route::AuthSessions),
        AUTH_SESSION_REVOKE_PATH => Some(Route::AuthSessionRevoke),
        WEBAUTHN_CHALLENGE_PATH => Some(Route::WebAuthnChallenge),
        WEBAUTHN_REGISTER_PATH => Some(Route::WebAuthnRegister),
        WEBAUTHN_CREDENTIALS_PATH => Some(Route::WebAuthnCredentials),
        WEBAUTHN_REVOKE_PATH => Some(Route::WebAuthnRevoke),
        CMI5_STATEMENTS_PATH => Some(Route::Cmi5Statements),
        LESSON_PROGRESS_PATH => Some(Route::LessonProgress),
        _ => None,
    }
}

fn allow_header(route: Route) -> &'static str {
    match route {
        Route::WebhookDlq | Route::AuthSessions | Route::WebAuthnCredentials => "GET, OPTIONS",
        Route::LessonProgress => "GET, POST, OPTIONS",
        Route::WebhookDlqReplay
        | Route::GdprSelfExport
        | Route::GdprDeletionRequest
        | Route::AuthSessionRevoke
        | Route::WebAuthnChallenge
        | Route::WebAuthnRegister
        | Route::WebAuthnRevoke
        | Route::Cmi5Statements => "POST, OPTIONS",
    }
}

fn method_allowed(route: Route, method: &Method) -> bool {
    match route {
        Route::WebhookDlq | Route::AuthSessions | Route::WebAuthnCredentials => {
            *method == Method::GET
        }
        Route::LessonProgress => *method == Method::GET || *method == Method::POST,
        Route::WebhookDlqReplay
        | Route::GdprSelfExport
        | Route::GdprDeletionRequest
        | Route::AuthSessionRevoke
        | Route::WebAuthnChallenge
        | Route::WebAuthnRegister
        | Route::WebAuthnRevoke
        | Route::Cmi5Statements => *method == Method::POST,
    }
}

pub(super) fn handles(path: &str) -> bool {
    match_route(path).is_some()
}

/// Grouped dependencies passed to [`dispatch`] to stay within clippy argument limits.
pub(super) struct ComplianceContext<'a> {
    pub(super) repository: &'a InvoiceRepository,
    pub(super) dashboard: &'a DashboardRepository,
    pub(super) allowed_origin: &'a HeaderValue,
    pub(super) sse_hub: Arc<SseHub>,
    pub(super) read_cache: Option<Arc<crate::finance::read_cache::ReadCache>>,
}

#[derive(Clone)]
struct StoredChallenge {
    rp_id: String,
    origin: String,
    expires_at_epoch_secs: u64,
}

type ActorLessonProgress = BTreeMap<(String, String), LessonProgressSummary>;

struct ComplianceRuntimeState {
    challenges: Cache<(String, String), StoredChallenge>,
    passkeys: Mutex<HashMap<String, Vec<PasskeySummary>>>,
    lesson_progress: Mutex<HashMap<String, ActorLessonProgress>>,
}

impl ComplianceRuntimeState {
    fn new() -> Self {
        Self {
            challenges: Cache::builder()
                .max_capacity(MAX_CHALLENGE_ENTRIES)
                .time_to_live(Duration::from_secs(CHALLENGE_TTL_SECS))
                .build(),
            passkeys: Mutex::new(HashMap::new()),
            lesson_progress: Mutex::new(HashMap::new()),
        }
    }

    fn exclude_credential_ids(&self, actor_id: &str) -> Vec<String> {
        let guard = self.passkeys.lock().unwrap_or_else(PoisonError::into_inner);
        guard
            .get(actor_id)
            .map(|items| {
                items
                    .iter()
                    .map(|item| item.credential_id.clone())
                    .collect()
            })
            .unwrap_or_default()
    }

    fn list_passkeys(&self, actor_id: &str) -> Vec<PasskeySummary> {
        let guard = self.passkeys.lock().unwrap_or_else(PoisonError::into_inner);
        guard.get(actor_id).cloned().unwrap_or_default()
    }

    fn insert_passkey(&self, actor_id: &str, summary: PasskeySummary) -> Result<(), Failure> {
        let mut guard = self.passkeys.lock().unwrap_or_else(PoisonError::into_inner);
        if !guard.contains_key(actor_id) && guard.len() >= MAX_RUNTIME_USERS {
            return Err((StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"));
        }
        let entries = guard.entry(actor_id.to_owned()).or_default();
        if entries
            .iter()
            .any(|item| item.credential_id == summary.credential_id)
        {
            return Err((StatusCode::CONFLICT, "passkey_already_exists"));
        }
        if entries.len() >= MAX_PASSKEYS_PER_USER {
            return Err((StatusCode::UNPROCESSABLE_ENTITY, "passkey_limit_reached"));
        }
        entries.push(summary);
        Ok(())
    }

    fn revoke_passkey(&self, actor_id: &str, passkey_id: &str) -> bool {
        let mut guard = self.passkeys.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(entries) = guard.get_mut(actor_id) else {
            return false;
        };
        let before = entries.len();
        entries.retain(|item| !item.id.eq_ignore_ascii_case(passkey_id));
        let removed = entries.len() != before;
        if entries.is_empty() {
            guard.remove(actor_id);
        }
        removed
    }

    fn save_progress(&self, actor_id: &str, summary: LessonProgressSummary) -> Result<(), Failure> {
        let mut guard = self
            .lesson_progress
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if !guard.contains_key(actor_id) && guard.len() >= MAX_RUNTIME_USERS {
            return Err((StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"));
        }
        let entries = guard.entry(actor_id.to_owned()).or_default();
        let key = (
            summary.course_run_id.to_ascii_lowercase(),
            summary.lesson_id.clone(),
        );
        if !entries.contains_key(&key) && entries.len() >= MAX_LESSONS_PER_USER {
            return Err((
                StatusCode::UNPROCESSABLE_ENTITY,
                "lesson_progress_limit_reached",
            ));
        }
        entries.insert(key, summary);
        Ok(())
    }

    fn get_progress(
        &self,
        actor_id: &str,
        lesson_id: Option<&str>,
        course_run_id: Option<&str>,
    ) -> Vec<LessonProgressSummary> {
        let guard = self
            .lesson_progress
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let Some(entries) = guard.get(actor_id) else {
            return Vec::new();
        };
        entries
            .values()
            .filter(|entry| {
                lesson_id.is_none_or(|id| entry.lesson_id == id)
                    && course_run_id.is_none_or(|run| entry.course_run_id.eq_ignore_ascii_case(run))
            })
            .cloned()
            .collect()
    }
}

fn global_runtime_state() -> &'static ComplianceRuntimeState {
    static STATE: OnceLock<ComplianceRuntimeState> = OnceLock::new();
    STATE.get_or_init(ComplianceRuntimeState::new)
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct EmptyObject {}

#[derive(Debug, PartialEq, Eq)]
struct WebhookDlqQuery {
    company_id: String,
    subscription_id: Option<String>,
    limit: usize,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct WebhookDlqReplayRequest {
    #[serde(default)]
    subscription_id: Option<String>,
    #[serde(default)]
    delivery_ids: Option<Vec<String>>,
    #[serde(default)]
    company_id: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
struct ValidatedReplayRequest {
    company_id: String,
    subscription_id: Option<String>,
    delivery_ids: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct GdprDeletionRequestBody {
    confirmation_phrase: String,
    #[serde(default)]
    reason: Option<String>,
    acknowledge_legal_retention: bool,
}

#[derive(Debug, Serialize)]
struct GdprDeletionConfirmation {
    request_id: String,
    actor_id: String,
    status: &'static str,
    requested_at: String,
    actor_confirmation: String,
    retention_notices: Vec<RetentionNotice>,
    audit_persisted: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AuthSessionRevokeRequest {
    #[serde(default)]
    session_id: Option<String>,
    #[serde(default)]
    revoke_others: Option<bool>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct WebAuthnChallengeRequest {
    #[serde(default)]
    user_name: Option<String>,
    #[serde(default)]
    display_name: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct WebAuthnRegisterRequest {
    challenge: String,
    credential_id: String,
    client_data_json: String,
    authenticator_data: String,
    label: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct WebAuthnRevokeRequest {
    id: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Cmi5StatementRequest {
    statement: Cmi5Statement,
    move_on: Cmi5MoveOn,
    #[serde(default)]
    mastery_score: Option<f64>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct LessonProgressRequest {
    course_run_id: String,
    lesson_id: String,
    position_secs: u64,
    duration_secs: u64,
    completed: bool,
    playback_rate_hundredths: u16,
}

#[derive(Debug, PartialEq, Eq)]
struct LessonProgressQuery {
    lesson_id: Option<String>,
    course_run_id: Option<String>,
}

/// Dispatch Wave 7B compliance and LMS standards endpoints before `decision::resolve`.
/// `apply_cors` must have already run on `headers`.
pub(super) async fn dispatch(
    request: Request,
    next: Next,
    ctx: ComplianceContext<'_>,
    headers: &mut HeaderMap,
    request_id: u64,
) -> Result<Response, Failure> {
    let Some(route) = match_route(request.uri().path()) else {
        return Err((StatusCode::NOT_FOUND, "not_found"));
    };
    let allow = allow_header(route);
    headers.insert(header::ALLOW, HeaderValue::from_static(allow));
    if headers.contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN) {
        headers.insert(
            header::ACCESS_CONTROL_ALLOW_METHODS,
            HeaderValue::from_static(allow),
        );
    }
    if *request.method() == Method::OPTIONS {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    if !method_allowed(route, request.method()) {
        return Err((StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed"));
    }

    // Every compliance endpoint requires a live authenticated JWT (never `lvp_`).
    let auth = extract_jwt_bearer(request.headers())?;
    let session = authenticate_session(ctx.dashboard, auth.clone()).await?;
    let actor_id = session.actor.to_string();
    let origin = ctx
        .allowed_origin
        .to_str()
        .map_err(|_| (StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"))?;
    let state = global_runtime_state();

    match route {
        Route::WebhookDlq => {
            let query = parse_webhook_dlq_query(request.uri().query())?;
            require_webhook_admin(next, auth, &query.company_id, request_id).await?;
            let items = ctx
                .repository
                .list_webhook_dlq(
                    &session,
                    &query.company_id,
                    query.subscription_id.as_deref(),
                    query.limit,
                )
                .await
                .map_err(map_dao_error)?;
            let payload = json!({
                "items": items,
                "count": items.len(),
                "limit": query.limit,
            });
            json_response(StatusCode::OK, &payload)
        }
        Route::WebhookDlqReplay => {
            let body: WebhookDlqReplayRequest = read_json_body(request, SMALL_JSON_LIMIT).await?;
            let validated = validate_webhook_dlq_replay_body(body)?;
            require_webhook_admin(next, auth, &validated.company_id, request_id).await?;
            let outcome = ctx
                .repository
                .replay_webhook_dlq(
                    &session,
                    &validated.company_id,
                    validated.subscription_id.as_deref(),
                    &validated.delivery_ids,
                )
                .await
                .map_err(map_dao_error)?;
            let payload = json!({
                "status": "replayed",
                "replayed_count": outcome.replayed_count,
                "replayed_ids": outcome.replayed_ids,
                "notified": outcome.notified,
            });
            json_response(StatusCode::OK, &payload)
        }
        Route::GdprSelfExport => {
            read_optional_empty_json(request).await?;
            let sections = ctx
                .repository
                .collect_gdpr_self_export_sections(&session)
                .await;
            let bundle = build_gdpr_export_payload(&actor_id, &now_utc_rfc3339(), sections)?;
            json_response(StatusCode::OK, &bundle)
        }
        Route::GdprDeletionRequest => {
            let body: GdprDeletionRequestBody = read_json_body(request, SMALL_JSON_LIMIT).await?;
            let validated = validate_deletion_body(body)?;
            let req_id = random_uuid_v4()
                .map_err(|_| (StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"))?;
            let audit_persisted = ctx
                .repository
                .record_gdpr_deletion_audit(
                    &session,
                    &req_id,
                    &validated.actor_confirmation,
                    validated.reason.chars().count(),
                )
                .await;
            let response = GdprDeletionConfirmation {
                request_id: req_id,
                actor_id,
                status: "pending_review",
                requested_at: now_utc_rfc3339(),
                actor_confirmation: validated.actor_confirmation,
                retention_notices: validated.retention_notices,
                audit_persisted,
            };
            json_response(StatusCode::ACCEPTED, &response)
        }
        Route::AuthSessions => {
            reject_query(&request)?;
            let outcome = ctx.repository.list_auth_sessions(&session).await;
            build_auth_sessions_response(&outcome)
        }
        Route::AuthSessionRevoke => {
            let body: AuthSessionRevokeRequest = read_json_body(request, SMALL_JSON_LIMIT).await?;
            let (target_session_id, revoke_others) = validate_auth_session_revoke_body(body)?;
            let db_outcome = ctx
                .repository
                .revoke_auth_sessions(&session, target_session_id.as_deref(), revoke_others)
                .await;
            execute_auth_session_revoke_effects(
                &actor_id,
                target_session_id.as_deref(),
                revoke_others,
                &ctx.sse_hub,
            )
            .await;
            if let Some(cache) = ctx.read_cache.as_ref() {
                cache.invalidate_user(&actor_id);
            }
            if !db_outcome.notified
                && let Ok(canonical_actor) = uuid_lower(&actor_id)
            {
                let notify_payload = match target_session_id
                    .as_deref()
                    .and_then(|s| uuid_lower(s).ok())
                {
                    Some(sid) => format!("session:{canonical_actor}:{sid}"),
                    None => format!("invalidate:{canonical_actor}"),
                };
                let _ = ctx.repository.emit_auth_revoke(&notify_payload).await;
            }
            let payload = json!({
                "revoked": true,
                "session_id": target_session_id,
                "revoke_others": revoke_others,
                "db_revoked_count": db_outcome.db_revoked_count,
                "db_supported": db_outcome.db_supported,
                "sse_disconnected": true,
            });
            json_response(StatusCode::OK, &payload)
        }
        Route::WebAuthnChallenge => {
            let body: WebAuthnChallengeRequest =
                read_optional_json_body(request, SMALL_JSON_LIMIT).await?;
            let options = handle_webauthn_challenge(body, state, &actor_id, origin).await?;
            json_response(StatusCode::OK, &options)
        }
        Route::WebAuthnRegister => {
            let body: WebAuthnRegisterRequest = read_json_body(request, SMALL_JSON_LIMIT).await?;
            let summary = handle_webauthn_register(body, state, &actor_id, origin).await?;
            let payload = json!({
                "passkey": summary,
                "persistence": RUNTIME_PERSISTENCE,
            });
            json_response(StatusCode::CREATED, &payload)
        }
        Route::WebAuthnCredentials => {
            reject_query(&request)?;
            let credentials = state.list_passkeys(&actor_id);
            let payload = json!({
                "credentials": credentials,
                "persistence": RUNTIME_PERSISTENCE,
            });
            json_response(StatusCode::OK, &payload)
        }
        Route::WebAuthnRevoke => {
            let body: WebAuthnRevokeRequest = read_json_body(request, SMALL_JSON_LIMIT).await?;
            let revoked_id = handle_webauthn_revoke(body, state, &actor_id)?;
            let payload = json!({
                "revoked": true,
                "id": revoked_id,
                "persistence": RUNTIME_PERSISTENCE,
            });
            json_response(StatusCode::OK, &payload)
        }
        Route::Cmi5Statements => {
            let body: Cmi5StatementRequest = read_json_body(request, SMALL_JSON_LIMIT).await?;
            let payload = handle_cmi5_statement(body, &actor_id)?;
            json_response(StatusCode::OK, &payload)
        }
        Route::LessonProgress => match *request.method() {
            Method::GET => {
                let query = parse_lesson_progress_query(request.uri().query())?;
                let items = state.get_progress(
                    &actor_id,
                    query.lesson_id.as_deref(),
                    query.course_run_id.as_deref(),
                );
                let payload = json!({
                    "items": items,
                    "persistence": RUNTIME_PERSISTENCE,
                });
                json_response(StatusCode::OK, &payload)
            }
            Method::POST => {
                let body: LessonProgressRequest = read_json_body(request, SMALL_JSON_LIMIT).await?;
                let summary = handle_lesson_progress_post(body, state, &actor_id)?;
                let payload = json!({
                    "progress": summary,
                    "persistence": RUNTIME_PERSISTENCE,
                });
                json_response(StatusCode::OK, &payload)
            }
            _ => Err((StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed")),
        },
    }
}

fn extract_jwt_bearer(headers: &HeaderMap) -> Result<HeaderValue, Failure> {
    super::super::bearer(headers)
        .filter(|value| !value.as_bytes()[7..].starts_with(b"lvp_"))
        .ok_or((StatusCode::UNAUTHORIZED, "authentication_required"))
}

async fn authenticate_session(
    dashboard: &DashboardRepository,
    auth: HeaderValue,
) -> Result<luminovia_db::invoice_repository::InvoiceSession, Failure> {
    tokio::time::timeout(AUTH_TIMEOUT, dashboard.direct_session(auth))
        .await
        .map_err(|_| (StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"))?
        .map_err(|status| match status {
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
                (StatusCode::UNAUTHORIZED, "authentication_required")
            }
            _ => (StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"),
        })
}

async fn require_webhook_admin(
    next: Next,
    auth: HeaderValue,
    company_id: &str,
    request_id: u64,
) -> Result<(), Failure> {
    let body = serde_json::to_vec(&json!({ "p_organisation": company_id }))
        .map_err(|_| (StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"))?;
    let response = tokio::time::timeout(
        AUTH_TIMEOUT,
        super::forward(
            next,
            "company_course_webhook_list",
            auth,
            Bytes::from(body),
            true,
            request_id,
            true,
        ),
    )
    .await
    .map_err(|_| (StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"))??;

    match response.status() {
        StatusCode::OK => Ok(()),
        StatusCode::UNAUTHORIZED => Err((StatusCode::UNAUTHORIZED, "authentication_required")),
        StatusCode::FORBIDDEN => Err((StatusCode::FORBIDDEN, "forbidden")),
        _ => Err((StatusCode::SERVICE_UNAVAILABLE, "service_unavailable")),
    }
}

fn map_dao_error(error: ComplianceDaoError) -> Failure {
    match error {
        ComplianceDaoError::Denied => (StatusCode::FORBIDDEN, "forbidden"),
        ComplianceDaoError::BadRequest => (StatusCode::BAD_REQUEST, "invalid_request"),
        ComplianceDaoError::DlqReplayUnavailable => {
            (StatusCode::SERVICE_UNAVAILABLE, "dlq_replay_unavailable")
        }
        ComplianceDaoError::Unavailable => (StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"),
    }
}

fn reject_query(request: &Request) -> Result<(), Failure> {
    if request.uri().query().is_some_and(|q| !q.is_empty()) {
        return Err((StatusCode::BAD_REQUEST, "invalid_request"));
    }
    Ok(())
}

fn single_header<'a>(headers: &'a HeaderMap, name: &'static str) -> Option<&'a HeaderValue> {
    let mut values = headers.get_all(name).iter();
    let value = values.next()?;
    values.next().is_none().then_some(value)
}

async fn read_json_body<T: for<'de> Deserialize<'de>>(
    request: Request,
    max_bytes: usize,
) -> Result<T, Failure> {
    reject_query(&request)?;
    if request.body().is_end_stream() {
        return Err((StatusCode::BAD_REQUEST, "invalid_request"));
    }
    let is_json = single_header(request.headers(), "content-type")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .is_some_and(|value| value.trim().eq_ignore_ascii_case("application/json"));
    if !is_json {
        return Err((StatusCode::UNSUPPORTED_MEDIA_TYPE, "unsupported_media_type"));
    }
    let bytes = Limited::new(request.into_body(), max_bytes)
        .collect()
        .await
        .map_err(|_| (StatusCode::PAYLOAD_TOO_LARGE, "request_too_large"))?
        .to_bytes();
    let payload = if bytes.starts_with(b"\xef\xbb\xbf") {
        bytes.slice(3..)
    } else {
        bytes
    };
    serde_json::from_slice(&payload).map_err(|_| (StatusCode::BAD_REQUEST, "invalid_request"))
}

async fn read_optional_empty_json(request: Request) -> Result<(), Failure> {
    let _: EmptyObject = read_optional_json_body(request, SMALL_JSON_LIMIT).await?;
    Ok(())
}

async fn read_optional_json_body<T: Default + for<'de> Deserialize<'de>>(
    request: Request,
    max_bytes: usize,
) -> Result<T, Failure> {
    reject_query(&request)?;
    if request.body().is_end_stream() {
        return Ok(T::default());
    }
    let is_json = single_header(request.headers(), "content-type")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .is_some_and(|value| value.trim().eq_ignore_ascii_case("application/json"));
    if !is_json {
        return Err((StatusCode::UNSUPPORTED_MEDIA_TYPE, "unsupported_media_type"));
    }
    let bytes = Limited::new(request.into_body(), max_bytes)
        .collect()
        .await
        .map_err(|_| (StatusCode::PAYLOAD_TOO_LARGE, "request_too_large"))?
        .to_bytes();
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return Ok(T::default());
    }
    let payload = if bytes.starts_with(b"\xef\xbb\xbf") {
        bytes.slice(3..)
    } else {
        bytes
    };
    serde_json::from_slice(&payload).map_err(|_| (StatusCode::BAD_REQUEST, "invalid_request"))
}

fn json_response<T: Serialize>(status: StatusCode, payload: &T) -> Result<Response, Failure> {
    let body = serde_json::to_vec(payload)
        .map_err(|_| (StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"))?;
    let mut response = Response::new(Body::from(body));
    *response.status_mut() = status;
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json; charset=utf-8"),
    );
    Ok(response)
}

fn now_epoch_secs() -> u64 {
    u64::try_from(jiff::Timestamp::now().as_second()).unwrap_or(0)
}

fn now_utc_rfc3339() -> String {
    let secs = jiff::Timestamp::now().as_second();
    jiff::Timestamp::from_second(secs)
        .unwrap_or(jiff::Timestamp::UNIX_EPOCH)
        .to_string()
}

fn parse_webhook_dlq_query(query: Option<&str>) -> Result<WebhookDlqQuery, Failure> {
    const INVALID: Failure = (StatusCode::BAD_REQUEST, "invalid_request");
    let Some(raw) = query.filter(|q| !q.is_empty()) else {
        return Err((StatusCode::BAD_REQUEST, "company_id_required"));
    };
    if raw.len() > MAX_QUERY_LEN {
        return Err(INVALID);
    }
    let mut company_id: Option<String> = None;
    let mut subscription_id: Option<String> = None;
    let mut limit: Option<usize> = None;
    for (key, value) in form_urlencoded::parse(raw.as_bytes()) {
        match key.as_ref() {
            "company_id" if company_id.is_none() => {
                company_id = Some(uuid_lower(value.trim()).map_err(|_| INVALID)?);
            }
            "subscription_id" if subscription_id.is_none() => {
                subscription_id = Some(uuid_lower(value.trim()).map_err(|_| INVALID)?);
            }
            "limit" if limit.is_none() => {
                let parsed = value.trim().parse::<usize>().map_err(|_| INVALID)?;
                if !(1..=MAX_DLQ_LIST_LIMIT).contains(&parsed) {
                    return Err(INVALID);
                }
                limit = Some(parsed);
            }
            _ => return Err(INVALID),
        }
    }
    let Some(company_id) = company_id else {
        return Err((StatusCode::BAD_REQUEST, "company_id_required"));
    };
    Ok(WebhookDlqQuery {
        company_id,
        subscription_id,
        limit: limit.unwrap_or(DEFAULT_DLQ_LIST_LIMIT),
    })
}

fn validate_webhook_dlq_replay_body(
    body: WebhookDlqReplayRequest,
) -> Result<ValidatedReplayRequest, Failure> {
    let raw_ids = body.delivery_ids.unwrap_or_default();
    if raw_ids.len() > MAX_DLQ_REPLAY_IDS {
        return Err((StatusCode::UNPROCESSABLE_ENTITY, "too_many_delivery_ids"));
    }
    let mut delivery_ids = Vec::with_capacity(raw_ids.len());
    for raw in raw_ids {
        let id = uuid_lower(raw.trim())
            .map_err(|_| (StatusCode::UNPROCESSABLE_ENTITY, "invalid_delivery_id"))?;
        delivery_ids.push(id);
    }
    let subscription_id = match body.subscription_id {
        Some(raw) => Some(
            uuid_lower(raw.trim())
                .map_err(|_| (StatusCode::UNPROCESSABLE_ENTITY, "invalid_subscription_id"))?,
        ),
        None => None,
    };
    if subscription_id.is_none() && delivery_ids.is_empty() {
        return Err((StatusCode::UNPROCESSABLE_ENTITY, "invalid_request"));
    }
    let Some(raw_company) = body.company_id else {
        return Err((StatusCode::BAD_REQUEST, "company_id_required"));
    };
    let company_id = uuid_lower(raw_company.trim())
        .map_err(|_| (StatusCode::UNPROCESSABLE_ENTITY, "invalid_company_id"))?;
    Ok(ValidatedReplayRequest {
        company_id,
        subscription_id,
        delivery_ids,
    })
}

fn build_gdpr_export_payload(
    actor_id: &str,
    exported_at: &str,
    sections: BTreeMap<String, Value>,
) -> Result<gdpr_export::GdprExportBundle, Failure> {
    gdpr_export::build_gdpr_export_bundle(actor_id, exported_at, sections)
        .map_err(|_| (StatusCode::SERVICE_UNAVAILABLE, "export_failed"))
}

fn validate_deletion_body(
    body: GdprDeletionRequestBody,
) -> Result<gdpr_export::ValidatedGdprDeletionRequest, Failure> {
    let input = GdprDeletionRequestInput {
        confirmation_phrase: body.confirmation_phrase,
        reason: body.reason,
        acknowledge_legal_retention: body.acknowledge_legal_retention,
    };
    gdpr_export::validate_gdpr_deletion_request(&input).map_err(|err| match err {
        GdprError::InvalidConfirmationPhrase => (
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_confirmation_phrase",
        ),
        GdprError::RetentionNotAcknowledged => (
            StatusCode::UNPROCESSABLE_ENTITY,
            "retention_not_acknowledged",
        ),
        GdprError::ReasonTooLong { .. } => (StatusCode::UNPROCESSABLE_ENTITY, "reason_too_long"),
        GdprError::InvalidReason => (StatusCode::UNPROCESSABLE_ENTITY, "invalid_reason"),
        _ => (StatusCode::UNPROCESSABLE_ENTITY, "invalid_request"),
    })
}

fn build_auth_sessions_response(outcome: &AuthSessionsOutcome) -> Result<Response, Failure> {
    json_response(StatusCode::OK, outcome)
}

fn validate_auth_session_revoke_body(
    body: AuthSessionRevokeRequest,
) -> Result<(Option<String>, bool), Failure> {
    let revoke_others = body.revoke_others.unwrap_or(false);
    let target_session_id = match body.session_id {
        Some(raw) => Some(
            uuid_lower(raw.trim())
                .map_err(|_| (StatusCode::UNPROCESSABLE_ENTITY, "invalid_session_id"))?,
        ),
        None => None,
    };
    if target_session_id.is_none() && !revoke_others {
        return Err((StatusCode::UNPROCESSABLE_ENTITY, "invalid_request"));
    }
    Ok((target_session_id, revoke_others))
}

async fn execute_auth_session_revoke_effects(
    actor_id: &str,
    target_session_id: Option<&str>,
    revoke_others: bool,
    sse_hub: &SseHub,
) {
    if let Some(sid) = target_session_id {
        luminovia_auth::account_auth::revoke_session(actor_id, sid).await;
    } else if revoke_others {
        luminovia_auth::account_auth::invalidate_user(actor_id).await;
    }
    sse_hub.disconnect_user(actor_id);
}

fn derive_rp_id(origin: &str) -> Result<String, Failure> {
    let parsed = url::Url::parse(origin)
        .map_err(|_| (StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"))?;
    let host = parsed
        .host_str()
        .filter(|h| !h.is_empty())
        .ok_or((StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"))?;
    Ok(host.trim_matches(['[', ']']).to_owned())
}

fn map_webauthn_error(err: &WebAuthnError) -> Failure {
    let slug = match err {
        WebAuthnError::InvalidLabel => "invalid_label",
        WebAuthnError::InvalidEncoding(_) => "invalid_encoding",
        WebAuthnError::PayloadTooLarge { .. } => "payload_too_large",
        WebAuthnError::InvalidClientDataJson => "invalid_client_data_json",
        WebAuthnError::InvalidCeremonyType => "invalid_ceremony_type",
        WebAuthnError::ChallengeMismatch => "challenge_mismatch",
        WebAuthnError::OriginMismatch => "origin_mismatch",
        WebAuthnError::CrossOriginNotAllowed => "cross_origin_not_allowed",
        WebAuthnError::AuthenticatorDataTooShort { .. } => "authenticator_data_too_short",
        WebAuthnError::RpIdHashMismatch => "rp_id_hash_mismatch",
        WebAuthnError::UserNotPresent => "user_not_present",
        WebAuthnError::InvalidOrigin => "invalid_origin",
        WebAuthnError::InvalidRpId => "invalid_rp_id",
        WebAuthnError::RandomnessUnavailable => {
            return (StatusCode::SERVICE_UNAVAILABLE, "service_unavailable");
        }
        _ => "invalid_request",
    };
    (StatusCode::UNPROCESSABLE_ENTITY, slug)
}

async fn handle_webauthn_challenge(
    body: WebAuthnChallengeRequest,
    state: &ComplianceRuntimeState,
    actor_id: &str,
    origin: &str,
) -> Result<Value, Failure> {
    let rp_id = derive_rp_id(origin)?;
    let rp = WebAuthnRelyingParty {
        id: &rp_id,
        name: RP_NAME,
        origin,
    };
    let user_name = body
        .user_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(actor_id);
    let display_name = body
        .display_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(user_name);
    let user = WebAuthnUser {
        id: actor_id,
        name: user_name,
        display_name,
    };
    let excludes = state.exclude_credential_ids(actor_id);
    let options =
        webauthn_policy::generate_registration_options(&rp, &user, &excludes, now_epoch_secs())
            .map_err(|err| map_webauthn_error(&err))?;

    let stored = StoredChallenge {
        rp_id: options.rp_id.clone(),
        origin: options.origin.clone(),
        expires_at_epoch_secs: options.expires_at_epoch_secs,
    };
    state
        .challenges
        .insert((actor_id.to_owned(), options.challenge.clone()), stored)
        .await;

    let mut value = serde_json::to_value(&options)
        .map_err(|_| (StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"))?;
    if let Some(obj) = value.as_object_mut() {
        obj.insert("persistence".to_owned(), json!(RUNTIME_PERSISTENCE));
    }
    Ok(value)
}

async fn handle_webauthn_register(
    body: WebAuthnRegisterRequest,
    state: &ComplianceRuntimeState,
    actor_id: &str,
    origin: &str,
) -> Result<PasskeySummary, Failure> {
    let challenge = body.challenge.trim();
    if challenge.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "challenge_invalid_or_expired"));
    }
    let key = (actor_id.to_owned(), challenge.to_owned());
    let Some(stored) = state.challenges.remove(&key).await else {
        return Err((StatusCode::BAD_REQUEST, "challenge_invalid_or_expired"));
    };
    if stored.expires_at_epoch_secs < now_epoch_secs() {
        return Err((StatusCode::BAD_REQUEST, "challenge_invalid_or_expired"));
    }

    let expected_rp_id = derive_rp_id(origin)?;
    if stored.rp_id != expected_rp_id || stored.origin != origin {
        return Err((StatusCode::UNPROCESSABLE_ENTITY, "origin_mismatch"));
    }

    let verified = webauthn_policy::verify_registration_response(
        &body.client_data_json,
        &body.authenticator_data,
        challenge,
        origin,
        &expected_rp_id,
        &body.label,
    )
    .map_err(|err| map_webauthn_error(&err))?;

    let supplied_id = body.credential_id.trim();
    let credential_id = if !verified.credential_id.is_empty() {
        if !supplied_id.is_empty() && supplied_id != verified.credential_id {
            return Err((StatusCode::UNPROCESSABLE_ENTITY, "credential_id_mismatch"));
        }
        verified.credential_id
    } else {
        if supplied_id.is_empty()
            || supplied_id.len() > MAX_CREDENTIAL_ID_LEN
            || URL_SAFE_NO_PAD.decode(supplied_id).is_err()
        {
            return Err((StatusCode::UNPROCESSABLE_ENTITY, "invalid_credential_id"));
        }
        supplied_id.to_owned()
    };

    let summary = PasskeySummary {
        id: random_uuid_v4()
            .map_err(|_| (StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"))?,
        label: verified.label,
        credential_id,
        backup_eligible: verified.backup_eligible,
        backup_state: verified.backup_state,
        created_at: now_utc_rfc3339(),
        last_used_at: None,
    };
    state.insert_passkey(actor_id, summary.clone())?;
    Ok(summary)
}

fn handle_webauthn_revoke(
    body: WebAuthnRevokeRequest,
    state: &ComplianceRuntimeState,
    actor_id: &str,
) -> Result<String, Failure> {
    let id = uuid_lower(body.id.trim())
        .map_err(|_| (StatusCode::UNPROCESSABLE_ENTITY, "invalid_passkey_id"))?;
    if !state.revoke_passkey(actor_id, &id) {
        return Err((StatusCode::NOT_FOUND, "passkey_not_found"));
    }
    Ok(id)
}

fn map_lms_error(err: &LmsStandardError) -> Failure {
    let slug = match err {
        LmsStandardError::InvalidDuration | LmsStandardError::DurationOverflow => {
            "invalid_duration"
        }
        LmsStandardError::ScoreOutOfRange(_) => "score_out_of_range",
        LmsStandardError::MasteryScoreOutOfRange => "mastery_score_out_of_range",
        LmsStandardError::UnknownCmi5Verb(_) => "unknown_cmi5_verb",
        LmsStandardError::InvalidPlaybackRate(_) => "invalid_playback_rate",
        LmsStandardError::InvalidUuid(_) => "invalid_uuid",
        LmsStandardError::EmptyField(_) => "empty_field",
        _ => "invalid_request",
    };
    (StatusCode::UNPROCESSABLE_ENTITY, slug)
}

fn handle_cmi5_statement(body: Cmi5StatementRequest, actor_id: &str) -> Result<Value, Failure> {
    let stmt_actor = body.statement.actor_id.trim();
    if !stmt_actor.eq_ignore_ascii_case(actor_id) {
        return Err((StatusCode::FORBIDDEN, "actor_mismatch"));
    }
    let evaluation =
        lms_standards::validate_cmi5_statement(&body.statement, body.move_on, body.mastery_score)
            .map_err(|err| map_lms_error(&err))?;
    Ok(json!({
        "accepted": true,
        "actor_id": actor_id,
        "evaluation": evaluation,
    }))
}

fn parse_lesson_progress_query(query: Option<&str>) -> Result<LessonProgressQuery, Failure> {
    const INVALID: Failure = (StatusCode::BAD_REQUEST, "invalid_request");
    let Some(raw) = query.filter(|q| !q.is_empty()) else {
        return Ok(LessonProgressQuery {
            lesson_id: None,
            course_run_id: None,
        });
    };
    if raw.len() > MAX_QUERY_LEN {
        return Err(INVALID);
    }
    let mut lesson_id: Option<String> = None;
    let mut course_run_id: Option<String> = None;
    for (key, value) in form_urlencoded::parse(raw.as_bytes()) {
        match key.as_ref() {
            "lesson_id" if lesson_id.is_none() => {
                let trimmed = value.trim();
                if trimmed.is_empty()
                    || trimmed.chars().count() > MAX_LESSON_ID_CHARS
                    || trimmed.chars().any(char::is_control)
                {
                    return Err(INVALID);
                }
                lesson_id = Some(trimmed.to_owned());
            }
            "course_run_id" if course_run_id.is_none() => {
                let trimmed = value.trim();
                if !is_uuid_any_case(trimmed) {
                    return Err(INVALID);
                }
                course_run_id = Some(trimmed.to_ascii_lowercase());
            }
            _ => return Err(INVALID),
        }
    }
    Ok(LessonProgressQuery {
        lesson_id,
        course_run_id,
    })
}

fn handle_lesson_progress_post(
    body: LessonProgressRequest,
    state: &ComplianceRuntimeState,
    actor_id: &str,
) -> Result<LessonProgressSummary, Failure> {
    let lesson_id = body.lesson_id.trim();
    if lesson_id.is_empty()
        || lesson_id.chars().count() > MAX_LESSON_ID_CHARS
        || lesson_id.chars().any(char::is_control)
    {
        return Err((StatusCode::UNPROCESSABLE_ENTITY, "invalid_lesson_id"));
    }
    let input = LessonProgressInput {
        course_run_id: body.course_run_id,
        lesson_id: lesson_id.to_owned(),
        position_secs: body.position_secs,
        duration_secs: body.duration_secs,
        completed: body.completed,
        playback_rate_hundredths: body.playback_rate_hundredths,
    };
    let summary =
        lms_standards::evaluate_lesson_progress(&input).map_err(|err| map_lms_error(&err))?;
    state.save_progress(actor_id, summary.clone())?;
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Router, body::to_bytes, middleware, routing::get};
    use luminovia_db::invoice_repository::AuthSessionEntry;
    use sha2::{Digest as _, Sha256};
    use tokio::{net::TcpListener, sync::watch};
    use tower::ServiceExt as _;

    const ORIGIN: &str = "https://portal.luminovia.example";
    const FOREIGN_ORIGIN: &str = "https://evil.example.invalid";
    const ACTOR_ID: &str = "11111111-1111-4111-8111-111111111111";
    const SESSION_ID: &str = "22222222-2222-4222-8222-222222222222";
    const COMPANY_ID: &str = "33333333-3333-4333-8333-333333333333";
    const SUB_ID: &str = "44444444-4444-4444-8444-444444444444";
    const RUN_ID: &str = "55555555-5555-4555-8555-555555555555";
    const DEL_ID: &str = "66666666-6666-4666-8666-666666666666";

    fn build_client_data(challenge: &str, origin: &str) -> String {
        let json = json!({
            "type": "webauthn.create",
            "challenge": challenge,
            "origin": origin,
            "crossOrigin": false,
        });
        URL_SAFE_NO_PAD.encode(serde_json::to_vec(&json).unwrap_or_default())
    }

    fn build_auth_data(rp_id: &str, cred_id: &[u8]) -> String {
        let mut buf = Vec::new();
        buf.extend_from_slice(&Sha256::digest(rp_id.as_bytes()));
        buf.push(0x01 | 0x04 | 0x08 | 0x40);
        buf.extend_from_slice(&1_u32.to_be_bytes());
        buf.extend_from_slice(&[0xaa; 16]);
        buf.extend_from_slice(&(cred_id.len() as u16).to_be_bytes());
        buf.extend_from_slice(cred_id);
        URL_SAFE_NO_PAD.encode(buf)
    }

    fn test_jwt(issuer: &str) -> String {
        let hdr = URL_SAFE_NO_PAD.encode(br#"{"alg":"HS256","typ":"JWT"}"#);
        let payload = URL_SAFE_NO_PAD.encode(
            serde_json::to_vec(&json!({
                "sub": ACTOR_ID,
                "iss": issuer,
                "aud": "authenticated",
                "role": "authenticated",
                "session_id": SESSION_ID,
                "exp": 4_102_444_800_u64,
                "aal": "aal2"
            }))
            .unwrap_or_default(),
        );
        format!("Bearer {hdr}.{payload}.sig")
    }

    async fn spawn_mock_gotrue() -> (String, watch::Sender<bool>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (stop_tx, mut stop_rx) = watch::channel(false);
        let app = Router::new().route(
            "/auth/v1/user",
            get(|| async {
                axum::Json(json!({
                    "id": ACTOR_ID,
                    "role": "authenticated",
                    "aud": "authenticated",
                    "is_anonymous": false,
                    "email": "user@example.invalid",
                    "email_confirmed_at": "2026-01-01T00:00:00Z"
                }))
            }),
        );
        tokio::spawn(async move {
            let _ = axum::serve(listener, app)
                .with_graceful_shutdown(async move {
                    let _ = stop_rx.changed().await;
                })
                .await;
        });
        (format!("http://{addr}"), stop_tx)
    }

    #[test]
    fn route_matching_and_allow_headers_cover_all_twelve_endpoints() {
        let cases = [
            (WEBHOOK_DLQ_PATH, "GET, OPTIONS", Method::GET, Method::POST),
            (
                WEBHOOK_DLQ_REPLAY_PATH,
                "POST, OPTIONS",
                Method::POST,
                Method::GET,
            ),
            (
                GDPR_SELF_EXPORT_PATH,
                "POST, OPTIONS",
                Method::POST,
                Method::GET,
            ),
            (
                GDPR_DELETION_REQUEST_PATH,
                "POST, OPTIONS",
                Method::POST,
                Method::GET,
            ),
            (
                AUTH_SESSIONS_PATH,
                "GET, OPTIONS",
                Method::GET,
                Method::POST,
            ),
            (
                AUTH_SESSION_REVOKE_PATH,
                "POST, OPTIONS",
                Method::POST,
                Method::GET,
            ),
            (
                WEBAUTHN_CHALLENGE_PATH,
                "POST, OPTIONS",
                Method::POST,
                Method::GET,
            ),
            (
                WEBAUTHN_REGISTER_PATH,
                "POST, OPTIONS",
                Method::POST,
                Method::GET,
            ),
            (
                WEBAUTHN_CREDENTIALS_PATH,
                "GET, OPTIONS",
                Method::GET,
                Method::POST,
            ),
            (
                WEBAUTHN_REVOKE_PATH,
                "POST, OPTIONS",
                Method::POST,
                Method::GET,
            ),
            (
                CMI5_STATEMENTS_PATH,
                "POST, OPTIONS",
                Method::POST,
                Method::GET,
            ),
            (
                LESSON_PROGRESS_PATH,
                "GET, POST, OPTIONS",
                Method::GET,
                Method::DELETE,
            ),
        ];
        for (path, expected_allow, ok_method, bad_method) in cases {
            assert!(handles(path), "missing route {path}");
            let route = match_route(path).unwrap();
            assert_eq!(allow_header(route), expected_allow, "{path}");
            assert!(method_allowed(route, &ok_method), "{path}");
            assert!(!method_allowed(route, &bad_method), "{path}");
        }
        assert!(method_allowed(Route::LessonProgress, &Method::POST));
        assert!(!handles("/functions/v1/portal-api/v1/unknown"));
    }

    #[tokio::test]
    async fn cors_options_method_and_auth_guards_work_for_all_routes() {
        let (base, stop_tx) = spawn_mock_gotrue().await;
        let issuer = format!("{base}/auth/v1");
        let dashboard = DashboardRepository::new(&base, "sb_publishable_test").unwrap();
        let allowed = HeaderValue::from_static(ORIGIN);
        let state = Arc::new(ComplianceRuntimeState::new());
        let (_shutdown_tx, shutdown_rx) = watch::channel(false);
        let sse_hub = Arc::new(SseHub::new(shutdown_rx));

        let app = Router::new()
            .fallback(get(|| async { StatusCode::NOT_FOUND }))
            .layer(middleware::from_fn(move |request: Request, next: Next| {
                let allowed = allowed.clone();
                let dashboard = dashboard.clone();
                let state = Arc::clone(&state);
                let sse_hub = Arc::clone(&sse_hub);
                async move {
                    let mut headers = HeaderMap::new();
                    headers.insert(
                        header::CACHE_CONTROL,
                        HeaderValue::from_static("no-store, private"),
                    );
                    let res = async {
                        super::super::apply_cors(request.headers(), &allowed, &mut headers)?;
                        let Some(route) = match_route(request.uri().path()) else {
                            return Err((StatusCode::NOT_FOUND, "not_found"));
                        };
                        let allow = allow_header(route);
                        headers.insert(header::ALLOW, HeaderValue::from_static(allow));
                        if headers.contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN) {
                            headers.insert(
                                header::ACCESS_CONTROL_ALLOW_METHODS,
                                HeaderValue::from_static(allow),
                            );
                        }
                        if *request.method() == Method::OPTIONS {
                            return Ok(StatusCode::NO_CONTENT.into_response());
                        }
                        if !method_allowed(route, request.method()) {
                            return Err((StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed"));
                        }
                        let auth = extract_jwt_bearer(request.headers())?;
                        let session = authenticate_session(&dashboard, auth).await?;
                        let actor_id = session.actor.to_string();
                        if route == Route::WebAuthnCredentials {
                            let creds = state.list_passkeys(&actor_id);
                            let _ = next;
                            return json_response(
                                StatusCode::OK,
                                &json!({
                                    "credentials": creds,
                                    "persistence": RUNTIME_PERSISTENCE,
                                }),
                            );
                        }
                        if route == Route::AuthSessionRevoke {
                            let body: AuthSessionRevokeRequest =
                                read_json_body(request, SMALL_JSON_LIMIT).await?;
                            let (sid, others) = validate_auth_session_revoke_body(body)?;
                            execute_auth_session_revoke_effects(
                                &actor_id,
                                sid.as_deref(),
                                others,
                                &sse_hub,
                            )
                            .await;
                            return json_response(StatusCode::OK, &json!({ "revoked": true }));
                        }
                        json_response(StatusCode::OK, &json!({ "ok": true }))
                    }
                    .await;
                    let mut response = match res {
                        Ok(r) => r,
                        Err((status, slug)) => {
                            luminovia_domain::problem::ApiError::from_slug(status, slug)
                                .with_request_id(1)
                                .into_response()
                        }
                    };
                    response.headers_mut().extend(headers);
                    response
                }
            }));

        // Allowed CORS preflight exposes rate-limit headers.
        let preflight = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::OPTIONS)
                    .uri(LESSON_PROGRESS_PATH)
                    .header(header::ORIGIN, ORIGIN)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(preflight.status(), StatusCode::NO_CONTENT);
        assert_eq!(
            preflight.headers().get(header::ALLOW),
            Some(&HeaderValue::from_static("GET, POST, OPTIONS"))
        );
        let expose = preflight
            .headers()
            .get(header::ACCESS_CONTROL_EXPOSE_HEADERS)
            .unwrap()
            .to_str()
            .unwrap();
        assert!(expose.contains("X-RateLimit-Limit"));
        assert!(expose.contains("X-RateLimit-Remaining"));
        assert!(expose.contains("X-RateLimit-Reset"));

        // Foreign origin rejected.
        let bad_origin = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::GET)
                    .uri(AUTH_SESSIONS_PATH)
                    .header(header::ORIGIN, FOREIGN_ORIGIN)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_origin.status(), StatusCode::FORBIDDEN);

        // Wrong method returns 405 with Allow.
        let wrong_method = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(WEBHOOK_DLQ_PATH)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(wrong_method.status(), StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(
            wrong_method.headers().get(header::ALLOW),
            Some(&HeaderValue::from_static("GET, OPTIONS"))
        );

        // Missing bearer and `lvp_` bearer return 401.
        for auth in [
            None,
            Some(
                "Bearer lvp_11111111-1111-4111-8111-111111111111_0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
            ),
        ] {
            let mut req = Request::builder()
                .method(Method::GET)
                .uri(WEBAUTHN_CREDENTIALS_PATH);
            if let Some(val) = auth {
                req = req.header(header::AUTHORIZATION, val);
            }
            let res = app
                .clone()
                .oneshot(req.body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
        }

        // Valid JWT succeeds with `no-store, private`.
        let jwt = test_jwt(&issuer);
        let ok = app
            .oneshot(
                Request::builder()
                    .method(Method::GET)
                    .uri(WEBAUTHN_CREDENTIALS_PATH)
                    .header(header::AUTHORIZATION, jwt)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ok.status(), StatusCode::OK);
        assert_eq!(
            ok.headers().get(header::CACHE_CONTROL),
            Some(&HeaderValue::from_static("no-store, private"))
        );
        let bytes = to_bytes(ok.into_body(), 4096).await.unwrap();
        let json: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(json["persistence"], RUNTIME_PERSISTENCE);

        let _ = stop_tx.send(true);
    }

    #[test]
    fn webhook_dlq_query_and_replay_validation_enforce_limits() {
        let q = parse_webhook_dlq_query(Some(&format!(
            "company_id={}&subscription_id={}&limit=25",
            COMPANY_ID.to_ascii_uppercase(),
            SUB_ID
        )))
        .unwrap();
        assert_eq!(q.company_id, COMPANY_ID);
        assert_eq!(q.subscription_id.as_deref(), Some(SUB_ID));
        assert_eq!(q.limit, 25);

        assert!(
            parse_webhook_dlq_query(Some(&format!("company_id={COMPANY_ID}&limit=0"))).is_err()
        );
        assert!(
            parse_webhook_dlq_query(Some(&format!("company_id={COMPANY_ID}&limit=101"))).is_err()
        );
        assert!(
            parse_webhook_dlq_query(Some(&format!("company_id={COMPANY_ID}&extra=1"))).is_err()
        );
        assert_eq!(
            parse_webhook_dlq_query(Some("limit=10")).unwrap_err(),
            (StatusCode::BAD_REQUEST, "company_id_required")
        );

        let too_many: Vec<String> = (0..=MAX_DLQ_REPLAY_IDS)
            .map(|_| DEL_ID.to_owned())
            .collect();
        assert_eq!(
            validate_webhook_dlq_replay_body(WebhookDlqReplayRequest {
                subscription_id: None,
                delivery_ids: Some(too_many),
                company_id: Some(COMPANY_ID.to_owned()),
            })
            .unwrap_err(),
            (StatusCode::UNPROCESSABLE_ENTITY, "too_many_delivery_ids")
        );

        assert!(
            validate_webhook_dlq_replay_body(WebhookDlqReplayRequest {
                subscription_id: None,
                delivery_ids: Some(vec![]),
                company_id: Some(COMPANY_ID.to_owned()),
            })
            .is_err()
        );

        let ok = validate_webhook_dlq_replay_body(WebhookDlqReplayRequest {
            subscription_id: Some(SUB_ID.to_owned()),
            delivery_ids: Some(vec![DEL_ID.to_owned()]),
            company_id: Some(COMPANY_ID.to_owned()),
        })
        .unwrap();
        assert_eq!(ok.delivery_ids, vec![DEL_ID.to_owned()]);
    }

    #[test]
    fn gdpr_export_and_deletion_validation_behave_as_specified() {
        let mut sections = BTreeMap::new();
        sections.insert("profile".to_owned(), json!({"display_name": "Ada"}));
        sections.insert("roles".to_owned(), json!(["admin"]));
        let bundle = build_gdpr_export_payload(ACTOR_ID, "2026-12-26T10:00:00Z", sections).unwrap();
        assert_eq!(bundle.schema_version, gdpr_export::GDPR_EXPORT_SCHEMA);
        assert_eq!(bundle.sha256.len(), 64);
        assert_eq!(bundle.retention_notices.len(), 3);

        let valid = validate_deletion_body(GdprDeletionRequestBody {
            confirmation_phrase: "KONTO LÖSCHEN".to_owned(),
            reason: Some("Nicht mehr benötigt".to_owned()),
            acknowledge_legal_retention: true,
        })
        .unwrap();
        assert_eq!(valid.actor_confirmation, "KONTO LÖSCHEN");

        assert_eq!(
            validate_deletion_body(GdprDeletionRequestBody {
                confirmation_phrase: "wrong".to_owned(),
                reason: None,
                acknowledge_legal_retention: true,
            })
            .unwrap_err(),
            (
                StatusCode::UNPROCESSABLE_ENTITY,
                "invalid_confirmation_phrase"
            )
        );
        assert_eq!(
            validate_deletion_body(GdprDeletionRequestBody {
                confirmation_phrase: "DELETE ACCOUNT".to_owned(),
                reason: None,
                acknowledge_legal_retention: false,
            })
            .unwrap_err(),
            (
                StatusCode::UNPROCESSABLE_ENTITY,
                "retention_not_acknowledged"
            )
        );
    }

    #[tokio::test]
    async fn webauthn_challenge_is_single_use_and_supports_list_and_revoke() {
        let state = ComplianceRuntimeState::new();
        let options = handle_webauthn_challenge(
            WebAuthnChallengeRequest {
                user_name: Some("ada@luminovia.example".to_owned()),
                display_name: Some("Ada".to_owned()),
            },
            &state,
            ACTOR_ID,
            ORIGIN,
        )
        .await
        .unwrap();
        let challenge = options["challenge"].as_str().unwrap().to_owned();
        assert_eq!(options["rp_id"], "portal.luminovia.example");
        assert_eq!(options["persistence"], RUNTIME_PERSISTENCE);

        let cred_bytes = b"passkey-cred-001";
        let cred_b64 = URL_SAFE_NO_PAD.encode(cred_bytes);
        let client_data = build_client_data(&challenge, ORIGIN);
        let auth_data = build_auth_data("portal.luminovia.example", cred_bytes);

        let summary = handle_webauthn_register(
            WebAuthnRegisterRequest {
                challenge: challenge.clone(),
                credential_id: cred_b64.clone(),
                client_data_json: client_data.clone(),
                authenticator_data: auth_data.clone(),
                label: "Work Laptop".to_owned(),
            },
            &state,
            ACTOR_ID,
            ORIGIN,
        )
        .await
        .unwrap();
        assert_eq!(summary.credential_id, cred_b64);
        assert_eq!(state.list_passkeys(ACTOR_ID).len(), 1);

        // Reusing the same challenge must fail because it was removed on first verify.
        let replay = handle_webauthn_register(
            WebAuthnRegisterRequest {
                challenge,
                credential_id: cred_b64,
                client_data_json: client_data,
                authenticator_data: auth_data,
                label: "Replay".to_owned(),
            },
            &state,
            ACTOR_ID,
            ORIGIN,
        )
        .await;
        assert_eq!(
            replay.unwrap_err(),
            (StatusCode::BAD_REQUEST, "challenge_invalid_or_expired")
        );

        let revoked = handle_webauthn_revoke(
            WebAuthnRevokeRequest {
                id: summary.id.clone(),
            },
            &state,
            ACTOR_ID,
        )
        .unwrap();
        assert_eq!(revoked, summary.id.to_ascii_lowercase());
        assert!(state.list_passkeys(ACTOR_ID).is_empty());
        assert_eq!(
            handle_webauthn_revoke(WebAuthnRevokeRequest { id: summary.id }, &state, ACTOR_ID)
                .unwrap_err(),
            (StatusCode::NOT_FOUND, "passkey_not_found")
        );
    }

    #[tokio::test]
    async fn auth_sessions_validation_and_cmi5_and_lesson_progress_auto_complete() {
        let outcome = AuthSessionsOutcome {
            source: "current_only",
            current_session_id: SESSION_ID.to_owned(),
            sessions: vec![AuthSessionEntry {
                id: "current".to_owned(),
                current: true,
                aal: Some("aal2".to_owned()),
                created_at: None,
                updated_at: None,
                not_after: None,
            }],
        };
        let resp = build_auth_sessions_response(&outcome).unwrap();
        assert_eq!(resp.status(), StatusCode::OK);

        assert!(
            validate_auth_session_revoke_body(AuthSessionRevokeRequest {
                session_id: None,
                revoke_others: Some(false),
            })
            .is_err()
        );
        let (sid, others) = validate_auth_session_revoke_body(AuthSessionRevokeRequest {
            session_id: Some(SESSION_ID.to_ascii_uppercase()),
            revoke_others: None,
        })
        .unwrap();
        assert_eq!(sid.as_deref(), Some(SESSION_ID));
        assert!(!others);

        let cmi5_ok = handle_cmi5_statement(
            Cmi5StatementRequest {
                statement: Cmi5Statement {
                    id: None,
                    actor_id: ACTOR_ID.to_owned(),
                    verb_iri: "http://adlnet.gov/expapi/verbs/passed".to_owned(),
                    activity_id: "urn:luminovia:au:1".to_owned(),
                    registration: RUN_ID.to_owned(),
                    score_scaled: Some(0.92),
                    success: Some(true),
                    completion: Some(true),
                    duration: Some("PT12M30S".to_owned()),
                    timestamp: None,
                },
                move_on: Cmi5MoveOn::CompletedAndPassed,
                mastery_score: Some(0.8),
            },
            ACTOR_ID,
        )
        .unwrap();
        assert_eq!(cmi5_ok["accepted"], true);
        assert_eq!(cmi5_ok["evaluation"]["move_on_satisfied"], true);

        let cmi5_mismatch = handle_cmi5_statement(
            Cmi5StatementRequest {
                statement: Cmi5Statement {
                    id: None,
                    actor_id: SUB_ID.to_owned(),
                    verb_iri: "http://adlnet.gov/expapi/verbs/completed".to_owned(),
                    activity_id: "urn:luminovia:au:1".to_owned(),
                    registration: RUN_ID.to_owned(),
                    score_scaled: None,
                    success: None,
                    completion: Some(true),
                    duration: None,
                    timestamp: None,
                },
                move_on: Cmi5MoveOn::Completed,
                mastery_score: None,
            },
            ACTOR_ID,
        );
        assert_eq!(
            cmi5_mismatch.unwrap_err(),
            (StatusCode::FORBIDDEN, "actor_mismatch")
        );

        let state = ComplianceRuntimeState::new();
        let saved = handle_lesson_progress_post(
            LessonProgressRequest {
                course_run_id: RUN_ID.to_owned(),
                lesson_id: "lesson-intro-1".to_owned(),
                position_secs: 90,
                duration_secs: 100,
                completed: false,
                playback_rate_hundredths: 125,
            },
            &state,
            ACTOR_ID,
        )
        .unwrap();
        assert_eq!(saved.watched_percent, 90);
        assert!(saved.auto_completed);

        let query = parse_lesson_progress_query(Some("lesson_id=lesson-intro-1")).unwrap();
        let items = state.get_progress(
            ACTOR_ID,
            query.lesson_id.as_deref(),
            query.course_run_id.as_deref(),
        );
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].lesson_id, "lesson-intro-1");
    }
}
