//! Local gateway handlers for `/functions/v1/invite-lecturer` and account
//! invitation / creation routes under `/functions/v1/accounts/v1/*`.
//!
//! Reservations always run under the caller's bearer token; GoTrue admin calls
//! and completion receipts run only after a fresh server-issued reservation.

use super::{
    GatewayState, bearer_token, cors_headers, empty_response, error_response,
    invalid_transport_headers, is_json_content_type, is_uuid, json_response,
};
use axum::{
    body::Body,
    http::{HeaderMap, HeaderValue, Method, Request, Response, StatusCode, header},
};
use http_body_util::{BodyExt, Limited};
use hyper::body::Incoming;
use luminovia_backend::invoice_repository::identity_worker::{
    account_creation_input_value, definite_rejection, normalize_invitation_value,
};
use reqwest::Url;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::sync::Arc;
use tokio::sync::Semaphore;

const MAX_LECTURER_BODY: usize = 2048;
const MAX_ACCOUNT_BODY: usize = 16_384;
const MAX_AUTH_REPLY: usize = 64 * 1024;
static DELIVERY_SLOTS: Semaphore = Semaphore::const_new(4);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum InviteError {
    Rejected,
    Uncertain,
}

#[derive(Deserialize)]
struct AuthUser {
    id: String,
}

#[derive(Deserialize)]
struct AuthError {
    error_code: Option<String>,
    code: Option<Value>,
}

pub fn is_account_invite_route(method: &Method, path: &str) -> bool {
    if *method != Method::POST {
        return false;
    }
    let Some(sub) = path.strip_prefix("/functions/v1/accounts/v1/") else {
        return false;
    };
    let parts: Vec<&str> = sub.split('/').collect();
    matches!(
        parts.as_slice(),
        ["users"]
            | ["invitations"]
            | ["company-participant-invitations"]
            | ["invitations", _, "retry"]
            | ["academy", "users" | "company-invitations"]
            | ["academy", "invitations", _, "retry"]
    )
}

pub async fn handle_invite_lecturer(
    state: Arc<GatewayState>,
    request: Request<Incoming>,
) -> Response<Body> {
    if invalid_transport_headers(request.headers()) {
        return error_response(StatusCode::BAD_REQUEST, "invalid_request", HeaderMap::new());
    }
    let Ok(Some(origin)) = state.check_origin(request.headers(), true) else {
        return error_response(
            StatusCode::FORBIDDEN,
            "origin_not_allowed",
            HeaderMap::new(),
        );
    };
    let mut headers = cors_headers(&origin, "POST, OPTIONS", None);
    match *request.method() {
        Method::OPTIONS => return empty_response(StatusCode::NO_CONTENT, headers),
        Method::POST => {}
        _ => {
            headers.insert(header::ALLOW, HeaderValue::from_static("POST, OPTIONS"));
            return error_response(
                StatusCode::METHOD_NOT_ALLOWED,
                "method_not_allowed",
                headers,
            );
        }
    }
    let Some(bearer) = super::single_header(request.headers(), header::AUTHORIZATION.as_str())
        .and_then(luminovia_backend::bearer::bearer_token)
        .filter(|v| super::valid_bearer_token(v))
        .map(str::to_owned)
    else {
        return error_response(StatusCode::UNAUTHORIZED, "authentication_required", headers);
    };
    if bearer == state.anon_key {
        return error_response(StatusCode::FORBIDDEN, "permission_required", headers);
    }
    match can_invite(&state, &bearer).await {
        Ok(true) => {}
        Ok(false) | Err(401 | 403) => {
            return error_response(StatusCode::FORBIDDEN, "permission_required", headers);
        }
        Err(_) => {
            return error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "invitation_unavailable",
                headers,
            );
        }
    }
    let Ok(collected) = Limited::new(request.into_body(), MAX_LECTURER_BODY)
        .collect()
        .await
    else {
        return error_response(StatusCode::PAYLOAD_TOO_LARGE, "request_too_large", headers);
    };
    let Ok(raw_input) = serde_json::from_slice::<Value>(&collected.to_bytes()) else {
        return error_response(StatusCode::BAD_REQUEST, "invalid_request", headers);
    };
    let Some(input) = normalized("lecturer", &raw_input) else {
        return error_response(StatusCode::BAD_REQUEST, "invalid_request", headers);
    };
    let Ok(permit) = DELIVERY_SLOTS.try_acquire() else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "invitation_unavailable",
            headers,
        );
    };
    let task_state = state.clone();
    let task = tokio::spawn(async move {
        let _slot = permit;
        reserve_and_send_lecturer(&task_state, &bearer, &input).await
    });
    let (status, body) = task.await.ok().and_then(Result::ok).unwrap_or_else(|| {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            json!({"error":"invitation_unavailable"}),
        )
    });
    if !status.is_success()
        && let Some(err) = body.get("error").and_then(Value::as_str)
    {
        return error_response(status, err, headers);
    }
    json_response(status, &body, headers)
}

pub async fn handle_account_route(
    state: Arc<GatewayState>,
    request: Request<Incoming>,
) -> Response<Body> {
    if invalid_transport_headers(request.headers()) {
        return error_response(StatusCode::BAD_REQUEST, "invalid_request", HeaderMap::new());
    }
    let Ok(origin) = state.check_origin(request.headers(), false) else {
        return error_response(
            StatusCode::FORBIDDEN,
            "origin_not_allowed",
            HeaderMap::new(),
        );
    };
    let mut headers = origin
        .as_deref()
        .map(|o| cors_headers(o, "POST, OPTIONS", None))
        .unwrap_or_default();
    if *request.method() == Method::OPTIONS {
        return empty_response(StatusCode::NO_CONTENT, headers);
    }
    if *request.method() != Method::POST {
        headers.insert(header::ALLOW, HeaderValue::from_static("POST, OPTIONS"));
        return error_response(
            StatusCode::METHOD_NOT_ALLOWED,
            "method_not_allowed",
            headers,
        );
    }
    let sub = request
        .uri()
        .path()
        .strip_prefix("/functions/v1/accounts/v1/")
        .unwrap_or_default()
        .to_owned();
    let Some(bearer) = bearer_token(request.headers()).map(str::to_owned) else {
        return error_response(StatusCode::UNAUTHORIZED, "authentication_required", headers);
    };
    if !is_json_content_type(request.headers()) {
        return error_response(StatusCode::UNSUPPORTED_MEDIA_TYPE, "json_required", headers);
    }
    let Ok(collected) = Limited::new(request.into_body(), MAX_ACCOUNT_BODY)
        .collect()
        .await
    else {
        return error_response(StatusCode::PAYLOAD_TOO_LARGE, "request_too_large", headers);
    };
    let Ok(input) = serde_json::from_slice::<Value>(&collected.to_bytes()) else {
        return error_response(StatusCode::BAD_REQUEST, "invalid_request", headers);
    };
    let Ok(permit) = DELIVERY_SLOTS.try_acquire() else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "service_unavailable",
            headers,
        );
    };
    let task_state = state.clone();
    let task = tokio::spawn(async move {
        let _slot = permit;
        dispatch_account(&task_state, &bearer, &input, &sub).await
    });
    let (status, body) = task
        .await
        .unwrap_or((503, json!({"error":"service_unavailable"})));
    let status_code = StatusCode::from_u16(status).unwrap_or(StatusCode::SERVICE_UNAVAILABLE);
    if !status_code.is_success()
        && let Some(err) = body.get("error").and_then(Value::as_str)
    {
        return error_response(status_code, err, headers);
    }
    json_response(status_code, &body, headers)
}

async fn can_invite(state: &GatewayState, bearer: &str) -> Result<bool, u16> {
    let value = state
        .caller_rpc_ok(bearer, "get_my_permissions", &json!({}))
        .await?;
    let rows = value.as_array().ok_or(503u16)?;
    if rows.len() > 256 {
        return Err(503);
    }
    let mut allowed = false;
    for row in rows {
        allowed |= row.as_str().ok_or(503u16)? == "users.manage";
    }
    Ok(allowed)
}

async fn reserve_and_send_lecturer(
    state: &GatewayState,
    bearer: &str,
    input: &Value,
) -> Result<(StatusCode, Value), ()> {
    let plan = match state
        .caller_rpc_ok(
            bearer,
            "reserve_invitation",
            &json!({
                "p_email": input["email"],
                "p_idempotency_key": input["idempotency_key"]
            }),
        )
        .await
    {
        Ok(plan) => plan,
        Err(401 | 403) => {
            return Ok((
                StatusCode::FORBIDDEN,
                json!({"error":"permission_required"}),
            ));
        }
        Err(400 | 422) => {
            return Ok((StatusCode::BAD_REQUEST, json!({"error":"invalid_request"})));
        }
        Err(409) => {
            return Ok((
                StatusCode::CONFLICT,
                json!({"status":"idempotency_conflict"}),
            ));
        }
        Err(429) => {
            return Ok((StatusCode::TOO_MANY_REQUESTS, json!({"status":"throttled"})));
        }
        Err(_) => return Err(()),
    };
    let id = match reservation_id(&plan) {
        Ok(id) => id,
        Err((code, body)) => {
            return Ok((StatusCode::from_u16(code).map_err(|_| ())?, body));
        }
    };
    let email = input["email"].as_str().ok_or(())?;
    let display_name = input["display_name"].as_str().ok_or(())?;
    let (sent, op, args) = match auth_invite(state, email).await {
        Ok(user_id) => (
            true,
            "complete_invitation",
            json!({
                "p_invitation_id": id,
                "p_user_id": user_id,
                "p_display_name": display_name,
                "p_success": true
            }),
        ),
        Err(error) => (
            false,
            "complete_invitation_delivery_failure",
            json!({
                "p_invitation_id": id,
                "p_definite_rejection": matches!(error, InviteError::Rejected)
            }),
        ),
    };
    state.service_rpc_ok(op, &args).await.map_err(|_| ())?;
    let (code, state_label) = if sent {
        (StatusCode::OK, "sent")
    } else {
        (StatusCode::BAD_GATEWAY, "failed")
    };
    Ok((code, json!({"status": state_label, "invitation_id": id})))
}

async fn dispatch_account(
    state: &GatewayState,
    token: &str,
    input: &Value,
    path: &str,
) -> (u16, Value) {
    let parts: Vec<&str> = path.split('/').collect();
    match parts.as_slice() {
        ["academy", kind @ ("users" | "company-invitations")] => {
            return handle_academy(state, token, input, *kind == "company-invitations", None).await;
        }
        ["academy", "invitations", id, "retry"] => {
            return handle_academy(state, token, input, false, Some(id)).await;
        }
        ["users"]
        | ["invitations"]
        | ["company-participant-invitations"]
        | ["invitations", _, "retry"] => {}
        _ => return (404, json!({"error":"not_found"})),
    }
    match state.caller_rpc_ok(token, "account_me", &json!({})).await {
        Ok(v) if v.is_object() => {}
        Err(401 | 403) | Ok(_) => return (401, json!({"error":"authentication_required"})),
        Err(_) => return (503, json!({"error":"service_unavailable"})),
    }
    if path == "users" {
        return handle_account_create(state, token, input).await;
    }
    if path == "company-participant-invitations" {
        return handle_company_invite(state, token, input).await;
    }
    handle_account_invite(state, token, input, parts.get(1).copied()).await
}

async fn handle_account_invite(
    state: &GatewayState,
    token: &str,
    input: &Value,
    retry: Option<&str>,
) -> (u16, Value) {
    if retry.is_some_and(|id| !is_uuid(id)) {
        return (400, json!({"error":"invalid_request"}));
    }
    let Some(mut invitation) = normalized("account", input) else {
        return (400, json!({"error":"invalid_request"}));
    };
    if retry.is_some()
        && !input.as_object().is_some_and(|fields| {
            fields
                .keys()
                .all(|key| matches!(key.as_str(), "email" | "idempotency_key"))
        })
    {
        return (400, json!({"error":"invalid_request"}));
    }

    let reservation = if let Some(id) = retry {
        state
            .caller_rpc_ok(
                token,
                "reserve_invitation_delivery_retry",
                &json!({
                    "p_invitation_id": id,
                    "p_email": invitation["email"],
                    "p_request_id": invitation["idempotency_key"]
                }),
            )
            .await
    } else {
        state
            .caller_rpc_ok(
                token,
                "reserve_account_invitation",
                &json!({
                    "p_email": invitation["email"],
                    "p_display_name": invitation["display_name"],
                    "p_role": invitation["role"],
                    "p_organisation_id": invitation["organisation_id"],
                    "p_idempotency_key": invitation["idempotency_key"]
                }),
            )
            .await
    };
    let reserved = match reservation {
        Ok(value) => value,
        Err(403) => return (403, json!({"error":"permission_required"})),
        Err(400) => return (400, json!({"error":"invalid_request"})),
        Err(409) => return (409, json!({"status":"idempotency_conflict"})),
        Err(429) => return (429, json!({"status":"throttled"})),
        Err(_) => return (503, json!({"error":"service_unavailable"})),
    };
    let invitation_id = match reservation_id(&reserved) {
        Ok(id) => id,
        Err(response) => return response,
    };
    if retry.is_some() {
        let Some(recovered) = account_retry_target(&reserved, &invitation) else {
            return (503, json!({"error":"service_unavailable"}));
        };
        invitation = recovered;
        if let Some(dispatch) = reserved.get("dispatch_id") {
            let Some(dispatch_id) = dispatch.as_str().filter(|id| is_uuid(id)) else {
                return (503, json!({"error":"service_unavailable"}));
            };
            let outcome =
                deliver_company(state, dispatch_id, &invitation, Some(invitation_id)).await;
            return (
                if outcome == "failed" { 502 } else { 200 },
                json!({"status": outcome, "invitation_id": invitation_id}),
            );
        }
    }
    match send_account_invite(state, invitation_id, &invitation).await {
        Some(true) => (200, json!({"status":"sent","invitation_id":invitation_id})),
        Some(false) => (
            502,
            json!({"status":"failed","invitation_id":invitation_id}),
        ),
        None => (503, json!({"error":"service_unavailable"})),
    }
}

async fn handle_company_invite(state: &GatewayState, token: &str, input: &Value) -> (u16, Value) {
    let Some(norm) = normalized("participant", input) else {
        return (400, json!({"error":"invalid_request"}));
    };
    let Some(organisation) = norm["organisation_id"].as_str().filter(|v| is_uuid(v)) else {
        return (400, json!({"error":"invalid_request"}));
    };
    let (name, mut args) = if let Some(class_id) = norm["class_id"].as_str().filter(|v| is_uuid(v))
    {
        (
            "reserve_class_participant_invitation",
            json!({"p_organisation_id": organisation, "p_class_id": class_id}),
        )
    } else {
        (
            "reserve_company_participant_invitation",
            json!({"p_organisation_id": organisation}),
        )
    };
    args["p_email"] = norm["email"].clone();
    args["p_display_name"] = norm["display_name"].clone();
    args["p_request_id"] = norm["idempotency_key"].clone();
    let reservation = match state.caller_rpc_ok(token, name, &args).await {
        Ok(value) => value,
        Err(403) => return (403, json!({"error":"permission_required"})),
        Err(409) => return (409, json!({"error":"invalid_request"})),
        Err(400) => return (400, json!({"error":"invalid_request"})),
        Err(_) => return (503, json!({"error":"invitation_unavailable"})),
    };
    let Some(request_id) = reservation["request_id"].as_str().filter(|v| is_uuid(v)) else {
        return (202, json!({"status":"requested"}));
    };
    deliver_company(state, request_id, &norm, None).await;
    (202, json!({"status":"requested"}))
}

async fn handle_account_create(state: &GatewayState, token: &str, input: &Value) -> (u16, Value) {
    let Some((operation, args)) = creation_reservation(input) else {
        return (400, json!({"error":"invalid_request"}));
    };
    let (Some(email), Some(password)) = (args["p_email"].as_str(), input["password"].as_str())
    else {
        return (400, json!({"error":"invalid_request"}));
    };
    let result = match state.caller_rpc_ok(token, operation, &args).await {
        Ok(value) => value,
        Err(403) => return (403, json!({"error":"permission_required"})),
        Err(409) => return (409, json!({"error":"invalid_request"})),
        Err(400 | 422) => return (400, json!({"error":"invalid_request"})),
        Err(429) => return (429, json!({"error":"creation_rate_limited"})),
        Err(_) => return (503, json!({"error":"creation_unavailable"})),
    };
    let (creation_id, replay) = match creation_receipt(&result) {
        Ok(ready) => ready,
        Err(response) => return response,
    };
    let created_id = if replay {
        let Some(id) = auth_reserved_user(state, creation_id, email).await else {
            return (
                409,
                json!({"status":"in_progress","creation_id":creation_id}),
            );
        };
        Some(id)
    } else {
        match auth_provision(state, email, password, Some(creation_id)).await {
            Ok(id) => Some(id),
            Err(InviteError::Rejected) => None,
            Err(InviteError::Uncertain) => {
                return (503, json!({"error":"creation_unavailable"}));
            }
        }
    };
    if let Some(user_id) = created_id.as_deref() {
        match state
            .service_rpc_ok(
                "complete_account_creation",
                &json!({
                    "p_creation_id": creation_id,
                    "p_user_id": user_id,
                    "p_success": true
                }),
            )
            .await
        {
            Ok(Value::Null) => {
                let sent = auth_access_mail(state, email).await;
                let _ = state
                    .service_rpc_ok(
                        "_record_account_access_mail",
                        &json!({"p_creation_id": creation_id, "p_requested": sent}),
                    )
                    .await;
                return (
                    201,
                    json!({
                        "status": "created",
                        "user_id": user_id,
                        "creation_id": creation_id,
                        "access_email": if sent { "requested" } else { "failed" }
                    }),
                );
            }
            Err(400 | 403) if !replay => {}
            _ => return (503, json!({"error":"creation_unavailable"})),
        }
    }
    let failed = state
        .service_rpc_ok(
            "complete_account_creation",
            &json!({
                "p_creation_id": creation_id,
                "p_user_id": Value::Null,
                "p_success": false
            }),
        )
        .await
        .is_ok_and(|value| value.is_null());
    if !failed {
        return (503, json!({"error":"service_unavailable"}));
    }
    if let Some(user_id) = created_id.as_deref().filter(|id| is_uuid(id))
        && auth_remove(state, user_id).await.is_err()
    {
        return (503, json!({"error":"creation_unavailable"}));
    }
    (502, json!({"error":"creation_failed"}))
}

struct AcademyInvitation {
    email: String,
    display_name: String,
    idempotency_key: String,
    role: String,
    organisation_id: Option<String>,
}

async fn handle_academy(
    state: &GatewayState,
    token: &str,
    input: &Value,
    company: bool,
    retry: Option<&str>,
) -> (u16, Value) {
    if !company && !auth_verify(state, token).await {
        return (401, json!({"error":"authentication_required"}));
    }
    let Some(obj) = input.as_object() else {
        return (400, json!({"error":"invalid_request"}));
    };
    if company && retry.is_some() {
        return (400, json!({"error":"invalid_request"}));
    }
    if (company || retry.is_some()) && obj.contains_key("password") {
        return (400, json!({"error":"invalid_request"}));
    }
    if retry.is_some_and(|id| !is_uuid(id)) {
        return (400, json!({"error":"invalid_request"}));
    }
    let kind = if company {
        "academy_company"
    } else if retry.is_some() {
        "academy_retry"
    } else {
        "academy"
    };
    let metadata = Value::Object(
        obj.iter()
            .filter(|(k, _)| k.as_str() != "password")
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect(),
    );
    let Some(norm) = normalized(kind, &metadata) else {
        return (400, json!({"error":"invalid_request"}));
    };
    let Some(mode) = norm["mode"].as_str() else {
        return (400, json!({"error":"invalid_request"}));
    };
    let Some(mut invitation) = academy_from_value(&norm["invitation"]) else {
        return (400, json!({"error":"invalid_request"}));
    };
    let course = norm["course"].as_str().map(str::to_owned);
    let password = obj.get("password");
    if (mode == "password" && !password.is_some_and(valid_password))
        || (mode == "invite" && password.is_some())
    {
        return (400, json!({"error":"invalid_request"}));
    }
    if (company || retry.is_some()) && mode != "invite" {
        return (503, json!({"error":"creation_unavailable"}));
    }

    let reserved = if let Some(source) = retry {
        state
            .caller_rpc(
                token,
                "academy_reserve_invitation_delivery_retry",
                &json!({
                    "p_invitation_id": source,
                    "p_email": invitation.email,
                    "p_request_id": invitation.idempotency_key,
                }),
            )
            .await
    } else if company {
        let actor = match state.authenticate(token).await {
            Ok(Some(actor)) => actor,
            _ => return (401, json!({"error":"authentication_required"})),
        };
        state
            .service_rpc(
                "reserve_academy_company_invitation",
                &json!({
                    "p_request_id": invitation.idempotency_key,
                    "p_email": invitation.email,
                    "p_display_name": invitation.display_name,
                    "p_creator": actor,
                    "p_course_id": course,
                }),
            )
            .await
    } else {
        state
            .caller_rpc(
                token,
                "reserve_academy_account",
                &json!({
                    "p_request_id": invitation.idempotency_key,
                    "p_email": invitation.email,
                    "p_display_name": invitation.display_name,
                    "p_role": invitation.role,
                    "p_organisation_id": invitation.organisation_id,
                    "p_mode": mode,
                }),
            )
            .await
    };
    let record = match reserved {
        Ok((200..=299, val)) => val,
        Ok((403, _)) | Err(403) => return (403, json!({"error":"permission_required"})),
        Ok((_, val)) if val.get("code").and_then(Value::as_str) == Some("PT460") => {
            return (409, json!({"error":"academy_seat_limit"}));
        }
        Ok((409, _)) | Err(409) => return (409, json!({"error":"creation_conflict"})),
        Ok((429, _)) | Err(429) => {
            return if company {
                (202, json!({"status":"requested"}))
            } else {
                (429, json!({"error":"creation_rate_limited"}))
            };
        }
        Ok((400 | 422, _)) | Err(400 | 422) => return (400, json!({"error":"invalid_request"})),
        _ => return (503, json!({"error":"creation_unavailable"})),
    };
    if company && record["status"] == "requested" {
        return (202, json!({"status":"requested"}));
    }
    let Some(creation) = record["creation_id"].as_str().filter(|s| is_uuid(s)) else {
        return (503, json!({"error":"creation_unavailable"}));
    };
    if retry.is_some() {
        let Some(recovered) = academy_retry_target(&record, &invitation) else {
            return (503, json!({"error":"creation_unavailable"}));
        };
        invitation = recovered;
    }
    let receipt = |status: u16, user: &str| {
        if company {
            (202, json!({"status":"requested"}))
        } else {
            (status, json!({"status":"created","user_id":user}))
        }
    };
    if record["status"] == "created"
        && let Some(user) = record["user_id"].as_str().filter(|s| is_uuid(s))
    {
        return receipt(200, user);
    }
    if record["status"] == "in_progress" {
        return if company {
            (202, json!({"status":"requested"}))
        } else {
            (202, json!({"status":"in_progress"}))
        };
    }
    if !matches!(record["status"].as_str(), Some("reserved" | "cleanup")) {
        return if company {
            (202, json!({"status":"requested"}))
        } else {
            (409, json!({"error":"creation_conflict"}))
        };
    }

    let password = password.and_then(Value::as_str);
    let mut created: Option<String> = None;
    let mut denied = false;
    if record["status"] == "reserved" {
        let delivered = if mode == "invite" {
            auth_invite(state, &invitation.email).await
        } else if let Some(pw) = password {
            auth_provision(state, &invitation.email, pw, None)
                .await
                .map_err(|_| InviteError::Uncertain)
        } else {
            Err(InviteError::Uncertain)
        };
        match delivered {
            Ok(user) if is_uuid(&user) => {
                created = Some(user.clone());
                let completion = state
                    .service_rpc_ok(
                        "finish_academy_account",
                        &json!({
                            "p_creation_id": creation,
                            "p_user_id": user,
                            "p_decision": "complete",
                        }),
                    )
                    .await;
                denied = matches!(completion, Err(403));
                if let Ok(done) = completion
                    && done["status"] == "created"
                    && done["user_id"] == user
                {
                    if mode == "password" {
                        let mail = auth_access_mail(state, &invitation.email).await;
                        return (
                            201,
                            json!({
                                "status": "created",
                                "user_id": user,
                                "access_email": if mail { "requested" } else { "failed" }
                            }),
                        );
                    }
                    return receipt(201, &user);
                }
            }
            Err(InviteError::Rejected)
                if mode == "invite"
                    && state
                        .service_rpc_ok(
                            "academy_reject_invitation_delivery",
                            &json!({"p_creation_id": creation}),
                        )
                        .await
                        == Ok(Value::Bool(true)) =>
            {
                return if company {
                    (202, json!({"status":"requested"}))
                } else {
                    (502, json!({"error":"creation_failed"}))
                };
            }
            _ => {}
        }
    }
    let cleanup = match state
        .service_rpc_ok(
            "finish_academy_account",
            &json!({
                "p_creation_id": creation,
                "p_user_id": created,
                "p_decision": "cleanup",
            }),
        )
        .await
    {
        Ok(value) => value,
        Err(_) => {
            return if company {
                (202, json!({"status":"requested"}))
            } else {
                (502, json!({"error":"creation_failed"}))
            };
        }
    };
    if cleanup["status"] == "created"
        && let Some(user) = cleanup["user_id"].as_str().filter(|s| is_uuid(s))
    {
        return receipt(200, user);
    }
    if cleanup["status"] == "cleanup"
        && let Some(user) = cleanup["user_id"].as_str().filter(|s| is_uuid(s))
    {
        if auth_remove(state, user).await.is_ok() {
            let discarded = state
                .service_rpc_ok(
                    "finish_academy_account",
                    &json!({
                        "p_creation_id": creation,
                        "p_user_id": user,
                        "p_decision": "discard",
                    }),
                )
                .await;
            if !discarded.is_ok_and(|v| v["status"] == "failed") {
                return if company {
                    (202, json!({"status":"requested"}))
                } else {
                    (502, json!({"error":"creation_failed"}))
                };
            }
        } else {
            return if company {
                (202, json!({"status":"requested"}))
            } else {
                (502, json!({"error":"creation_failed"}))
            };
        }
    }
    if company {
        (202, json!({"status":"requested"}))
    } else if denied {
        (403, json!({"error":"permission_required"}))
    } else {
        (502, json!({"error":"creation_failed"}))
    }
}

async fn send_account_invite(state: &GatewayState, id: &str, target: &Value) -> Option<bool> {
    let email = target["email"].as_str()?;
    let display = target["display_name"].as_str()?;
    let (success, op, args) = match auth_invite(state, email).await {
        Ok(user) => (
            true,
            "complete_account_invitation",
            json!({
                "p_invitation_id": id,
                "p_user_id": user,
                "p_display_name": display,
                "p_success": true
            }),
        ),
        Err(error) => (
            false,
            "complete_invitation_delivery_failure",
            json!({
                "p_invitation_id": id,
                "p_definite_rejection": matches!(error, InviteError::Rejected)
            }),
        ),
    };
    state.service_rpc_ok(op, &args).await.ok()?;
    Some(success)
}

async fn deliver_company(
    state: &GatewayState,
    request_id: &str,
    target: &Value,
    expected: Option<&str>,
) -> &'static str {
    let Ok(claim) = state
        .service_rpc_ok(
            "claim_company_participant_invitation",
            &json!({"p_request_id": request_id}),
        )
        .await
    else {
        return "in_progress";
    };
    let Some(id) = claimed_id(&claim, request_id, target, expected) else {
        return "in_progress";
    };
    let Some(success) = send_account_invite(state, id, target).await else {
        return "in_progress";
    };
    match state
        .service_rpc_ok(
            "finish_company_participant_invitation",
            &json!({"p_request_id": request_id, "p_success": success}),
        )
        .await
    {
        Ok(_) if success => "sent",
        Ok(_) => "failed",
        Err(_) => "in_progress",
    }
}

fn claimed_id<'a>(
    claim: &'a Value,
    dispatch: &str,
    target: &Value,
    expected: Option<&str>,
) -> Option<&'a str> {
    let id = claim["invitation_id"].as_str().filter(|id| is_uuid(id))?;
    if claim["deliver"] != true
        || claim["role"] != "participant"
        || !claim["request_id"].as_str()?.eq_ignore_ascii_case(dispatch)
        || expected.is_some_and(|v| !v.eq_ignore_ascii_case(id))
        || claim["email"].as_str()? != target["email"].as_str()?
        || claim["display_name"].as_str()? != target["display_name"].as_str()?
    {
        return None;
    }
    for field in ["organisation_id", "idempotency_key"] {
        let value = claim[field].as_str()?;
        if !is_uuid(value) || !value.eq_ignore_ascii_case(target[field].as_str()?) {
            return None;
        }
    }
    Some(id)
}

fn reservation_id(receipt: &Value) -> Result<&str, (u16, Value)> {
    let unavailable = || (503, json!({"error":"service_unavailable"}));
    let id = match receipt.get("invitation_id") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) if is_uuid(s) => Some(s.as_str()),
        _ => return Err(unavailable()),
    };
    let status = receipt["status"].as_str().ok_or_else(unavailable)?;
    let http = match status {
        "reserved" => return id.ok_or_else(unavailable),
        "throttled" => 429,
        "idempotency_conflict" => 409,
        "already_sent" | "failed" if id.is_some() => 200,
        "in_progress" => 200,
        _ => return Err(unavailable()),
    };
    let mut body = json!({"status": status});
    if let Some(id) = id {
        body["invitation_id"] = json!(id);
    }
    Err((http, body))
}

fn account_retry_target(reserved: &Value, request: &Value) -> Option<Value> {
    let mut fields = json!({
        "email": reserved["email"],
        "display_name": reserved["display_name"],
        "organisation_id": reserved["organisation_id"],
        "idempotency_key": request["idempotency_key"]
    });
    let kind = if reserved.get("dispatch_id").is_some() {
        if reserved["role"] != "participant" {
            return None;
        }
        "participant"
    } else {
        fields["role"] = reserved["role"].clone();
        "account"
    };
    let target = normalized(kind, &fields)?;
    (target["email"] == request["email"]).then_some(target)
}

fn creation_reservation(input: &Value) -> Option<(&'static str, Value)> {
    if !valid_password(&input["password"]) {
        return None;
    }
    let metadata: serde_json::Map<String, Value> = input
        .as_object()?
        .iter()
        .filter(|(key, _)| key.as_str() != "password")
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    let envelope = Value::Object(serde_json::Map::from_iter([(
        "input".to_owned(),
        Value::Object(metadata),
    )]));
    let projected = account_creation_input_value(envelope);
    let account = projected.get("creation")?;
    let mut args = json!({
        "p_email": account["email"].as_str()?,
        "p_display_name": account["display_name"].as_str()?,
        "p_request_id": account["idempotency_key"].as_str()?
    });
    let operation = if let Some(company) = projected["participantCompany"].as_str() {
        args["p_organisation_id"] = json!(company);
        args["p_class_id"] = projected["class_id"].clone();
        "reserve_participant_account_creation"
    } else {
        args["p_role"] = account["role"].clone();
        args["p_organisation_id"] = account["organisation_id"].clone();
        "reserve_account_creation"
    };
    Some((operation, args))
}

fn creation_receipt(result: &Value) -> Result<(&str, bool), (u16, Value)> {
    let invalid = || (503, json!({"error":"service_unavailable"}));
    let id = result["creation_id"]
        .as_str()
        .filter(|id| is_uuid(id))
        .ok_or_else(invalid)?;
    match result["status"].as_str() {
        Some("reserved") => Ok((id, false)),
        Some("in_progress") => Ok((id, true)),
        Some("created") => {
            let user = result["user_id"]
                .as_str()
                .filter(|id| is_uuid(id))
                .ok_or_else(invalid)?;
            Err((
                200,
                json!({"status":"created","creation_id":id,"user_id":user}),
            ))
        }
        Some("failed") => Err((
            409,
            json!({"status":"failed","creation_id":id,"user_id":null}),
        )),
        _ => Err(invalid()),
    }
}

fn academy_retry_target(record: &Value, request: &AcademyInvitation) -> Option<AcademyInvitation> {
    let stored = json!({
        "email": record["email"],
        "display_name": record["display_name"],
        "idempotency_key": request.idempotency_key,
        "mode": "invite",
        "role": record["role"],
        "organisation_id": record["organisation_id"]
    });
    let projected = normalized("academy", &stored)?;
    let target = academy_from_value(&projected["invitation"])?;
    (target.email == request.email).then_some(target)
}

fn academy_from_value(value: &Value) -> Option<AcademyInvitation> {
    Some(AcademyInvitation {
        email: value["email"].as_str()?.to_owned(),
        display_name: value["display_name"].as_str()?.to_owned(),
        idempotency_key: value["idempotency_key"].as_str()?.to_owned(),
        role: value["role"].as_str()?.to_owned(),
        organisation_id: value["organisation_id"].as_str().map(str::to_owned),
    })
}

fn normalized(kind: &str, input: &Value) -> Option<Value> {
    let value = normalize_invitation_value(&json!({"kind": kind, "input": input}));
    (!value.is_null()).then_some(value)
}

fn valid_password(value: &Value) -> bool {
    value.as_str().is_some_and(|s| {
        (8..=128).contains(&s.encode_utf16().count())
            && s.chars().any(|c| c.is_ascii_uppercase())
            && s.chars().any(|c| c.is_ascii_lowercase())
            && s.chars().any(|c| c.is_ascii_digit())
            && s.chars().any(|c| "!@#$%^&*()_+-=[]{}|;:,.<>?/".contains(c))
            && !s.bytes().any(|b| b < 0x20 || b == 0x7f)
    })
}

fn valid_email(email: &str) -> bool {
    let Some((local, domain)) = email.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && !domain.contains('@')
        && domain
            .match_indices('.')
            .any(|(index, _)| index > 0 && index + 1 < domain.len())
        && email.chars().count() <= 254
        && !email
            .chars()
            .any(|character| character.is_whitespace() || character.is_control())
}

fn reserved_id(creation: &str) -> String {
    let digest = Sha256::digest(format!("luminovia:account:v1:{creation}").as_bytes());
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    bytes[6] = (bytes[6] & 15) | 64;
    bytes[8] = (bytes[8] & 63) | 128;
    let hex = format!("{:032x}", u128::from_be_bytes(bytes));
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )
}

fn auth_url(state: &GatewayState, path: &str, redirect_to: Option<&str>) -> Result<Url, ()> {
    let mut url = state.upstream_url(path, None)?;
    if let Some(target) = redirect_to {
        url.query_pairs_mut().append_pair("redirect_to", target);
    }
    Ok(url)
}

async fn read_bounded(response: reqwest::Response) -> Result<Vec<u8>, InviteError> {
    let mut out = Vec::new();
    let mut resp = response;
    while let Some(chunk) = resp.chunk().await.map_err(|_| InviteError::Uncertain)? {
        if out.len().saturating_add(chunk.len()) > MAX_AUTH_REPLY {
            return Err(InviteError::Uncertain);
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

async fn auth_invite(state: &GatewayState, email: &str) -> Result<String, InviteError> {
    if !valid_email(email) {
        return Err(InviteError::Uncertain);
    }
    let redirect = format!("{}/auth/callback", state.primary_origin);
    let url =
        auth_url(state, "/auth/v1/invite", Some(&redirect)).map_err(|_| InviteError::Uncertain)?;
    let resp = state
        .http
        .post(url)
        .header("apikey", state.service_key.as_str())
        .header(
            header::AUTHORIZATION,
            format!("Bearer {}", state.service_key.as_str()),
        )
        .json(&json!({"email": email}))
        .send()
        .await
        .map_err(|_| InviteError::Uncertain)?;
    let status = resp.status();
    let bytes = read_bounded(resp).await?;
    if !status.is_success() {
        let error: AuthError =
            serde_json::from_slice(&bytes).map_err(|_| InviteError::Uncertain)?;
        let rejected = definite_rejection(
            Some(f64::from(status.as_u16())),
            error
                .error_code
                .as_deref()
                .or_else(|| error.code.as_ref().and_then(Value::as_str)),
        );
        return Err(if rejected {
            InviteError::Rejected
        } else {
            InviteError::Uncertain
        });
    }
    let user: AuthUser = serde_json::from_slice(&bytes).map_err(|_| InviteError::Uncertain)?;
    if !is_uuid(&user.id) {
        return Err(InviteError::Uncertain);
    }
    Ok(user.id.to_ascii_lowercase())
}

async fn auth_verify(state: &GatewayState, token: &str) -> bool {
    let Ok(url) = auth_url(state, "/auth/v1/user", None) else {
        return false;
    };
    let Ok(resp) = state
        .http
        .get(url)
        .header("apikey", &state.anon_key)
        .bearer_auth(token)
        .send()
        .await
    else {
        return false;
    };
    if !resp.status().is_success() {
        return false;
    }
    read_bounded(resp)
        .await
        .ok()
        .and_then(|b| serde_json::from_slice::<AuthUser>(&b).ok())
        .is_some_and(|u| is_uuid(&u.id))
}

async fn confirmed_user(
    response: reqwest::Response,
    email: &str,
    creation: Option<&str>,
) -> Option<String> {
    #[derive(Deserialize)]
    struct Created {
        id: String,
        email: String,
        app_metadata: Value,
    }
    let bytes = read_bounded(response).await.ok()?;
    let user: Created = serde_json::from_slice(&bytes).ok()?;
    if !is_uuid(&user.id)
        || !user.email.eq_ignore_ascii_case(email)
        || user.app_metadata["portal_temporary_password"] != true
    {
        return None;
    }
    if let Some(key) = creation
        && (user.id != reserved_id(key) || user.app_metadata["portal_creation_id"] != key)
    {
        return None;
    }
    Some(user.id.to_ascii_lowercase())
}

async fn auth_reserved_user(state: &GatewayState, creation: &str, email: &str) -> Option<String> {
    if !is_uuid(creation) {
        return None;
    }
    let id = reserved_id(creation);
    let url = auth_url(state, &format!("/auth/v1/admin/users/{id}"), None).ok()?;
    let resp = state
        .http
        .get(url)
        .header("apikey", state.service_key.as_str())
        .header(
            header::AUTHORIZATION,
            format!("Bearer {}", state.service_key.as_str()),
        )
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    confirmed_user(resp, email, Some(creation)).await
}

async fn auth_provision(
    state: &GatewayState,
    email: &str,
    password: &str,
    creation: Option<&str>,
) -> Result<String, InviteError> {
    if !valid_email(email) || creation.is_some_and(|id| !is_uuid(id)) {
        return Err(InviteError::Rejected);
    }
    #[derive(serde::Serialize)]
    struct Creation<'a> {
        #[serde(skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        email: &'a str,
        password: &'a str,
        email_confirm: bool,
        app_metadata: Value,
    }
    let mut metadata = json!({"portal_temporary_password": true});
    if let Some(key) = creation {
        metadata["portal_creation_id"] = json!(key);
    }
    let url = auth_url(state, "/auth/v1/admin/users", None).map_err(|_| InviteError::Uncertain)?;
    let resp = state
        .http
        .post(url)
        .header("apikey", state.service_key.as_str())
        .header(
            header::AUTHORIZATION,
            format!("Bearer {}", state.service_key.as_str()),
        )
        .json(&Creation {
            id: creation.map(reserved_id),
            email,
            password,
            email_confirm: true,
            app_metadata: metadata,
        })
        .send()
        .await;
    if let Ok(response) = resp {
        if response.status().is_success() {
            if let Some(id) = confirmed_user(response, email, creation).await {
                return Ok(id);
            }
        } else if matches!(
            response.status().as_u16(),
            400 | 401 | 403 | 409 | 422 | 429
        ) {
            return Err(InviteError::Rejected);
        }
    }
    if let Some(key) = creation
        && let Some(id) = auth_reserved_user(state, key, email).await
    {
        return Ok(id);
    }
    Err(InviteError::Uncertain)
}

async fn auth_remove(state: &GatewayState, id: &str) -> Result<(), ()> {
    if !is_uuid(id) {
        return Err(());
    }
    let url = auth_url(state, &format!("/auth/v1/admin/users/{id}"), None)?;
    let resp = state
        .http
        .delete(url)
        .header("apikey", state.service_key.as_str())
        .header(
            header::AUTHORIZATION,
            format!("Bearer {}", state.service_key.as_str()),
        )
        .json(&json!({"should_soft_delete": false}))
        .send()
        .await
        .map_err(|_| ())?;
    resp.status().is_success().then_some(()).ok_or(())
}

async fn auth_access_mail(state: &GatewayState, email: &str) -> bool {
    if !valid_email(email) {
        return false;
    }
    let redirect = format!("{}/auth/callback?setup=1", state.primary_origin);
    let Ok(url) = auth_url(state, "/auth/v1/recover", Some(&redirect)) else {
        return false;
    };
    state
        .http
        .post(url)
        .header("apikey", &state.anon_key)
        .json(&json!({"email": email}))
        .send()
        .await
        .is_ok_and(|r| r.status().is_success())
}
