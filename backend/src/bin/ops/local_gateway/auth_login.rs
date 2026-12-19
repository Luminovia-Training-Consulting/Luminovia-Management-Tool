//! Native local handlers for `/functions/v1/human-recovery` and `/functions/v1/human-login`.

use super::{
    GatewayState, cors_headers, empty_response, is_json_content_type, json_response, secure_headers,
};
use axum::{
    body::Body,
    http::{HeaderMap, HeaderValue, Method, Request, Response, StatusCode, header},
};
use http_body_util::{BodyExt, Limited};
use hyper::body::Incoming;
use luminovia_backend::invoice_repository::entry_worker::LoginAttempt;
use serde_json::{Value, json};
use std::sync::Arc;
use zeroize::Zeroizing;

const MAX_BODY: usize = 1024;
const FAILURE: &str = "invalid_credentials";

pub async fn handle_recovery() -> Response<Body> {
    let mut resp = Response::new(Body::from(r#"{"error":"email_recovery_required"}"#));
    *resp.status_mut() = StatusCode::GONE;
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    resp.headers_mut()
        .insert(header::VARY, HeaderValue::from_static("Accept-Encoding"));
    resp
}

pub async fn handle_login(state: Arc<GatewayState>, request: Request<Incoming>) -> Response<Body> {
    let headers = request.headers();
    let origin_present = headers.contains_key(header::ORIGIN);
    let allowed_origin = match state.check_origin(headers, false) {
        Ok(o) => o,
        Err(()) => {
            return json_response(
                StatusCode::FORBIDDEN,
                &json!({"error": FAILURE}),
                HeaderMap::new(),
            );
        }
    };
    let mut response_headers = allowed_origin
        .as_deref()
        .map(|o| cors_headers(o, "POST, OPTIONS", None))
        .unwrap_or_default();
    secure_headers(&mut response_headers, None);
    if origin_present && allowed_origin.is_none() {
        return json_response(
            StatusCode::FORBIDDEN,
            &json!({"error": FAILURE}),
            response_headers,
        );
    }

    match *request.method() {
        Method::OPTIONS => return empty_response(StatusCode::NO_CONTENT, response_headers),
        Method::POST => {}
        _ => {
            response_headers.insert(header::ALLOW, HeaderValue::from_static("POST, OPTIONS"));
            return json_response(
                StatusCode::METHOD_NOT_ALLOWED,
                &json!({"error": "method_not_allowed"}),
                response_headers,
            );
        }
    }

    if !is_json_content_type(headers) {
        return json_response(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            &json!({"error": "json_required"}),
            response_headers,
        );
    }

    let bytes = match Limited::new(request.into_body(), MAX_BODY).collect().await {
        Ok(b) => b.to_bytes(),
        Err(_) => {
            return json_response(
                StatusCode::BAD_REQUEST,
                &json!({"error": "invalid_request"}),
                response_headers,
            );
        }
    };

    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Credentials {
        identifier: String,
        password: String,
    }
    let Ok(Credentials {
        identifier,
        password,
    }) = serde_json::from_slice::<Credentials>(&bytes)
    else {
        return json_response(
            StatusCode::BAD_REQUEST,
            &json!({"error": "invalid_request"}),
            response_headers,
        );
    };
    let password = Zeroizing::new(password);
    let password_len = password.encode_utf16().count();
    if !(1..=128).contains(&password_len)
        || password
            .chars()
            .any(|c| matches!(c as u32, 0..=0x1f | 0x7f))
    {
        return json_response(
            StatusCode::BAD_REQUEST,
            &json!({"error": "invalid_request"}),
            response_headers,
        );
    }

    let Some((email, digest)) = LoginAttempt::prepare(&identifier).map(LoginAttempt::into_parts)
    else {
        return json_response(
            StatusCode::UNAUTHORIZED,
            &json!({"error": FAILURE}),
            response_headers,
        );
    };

    match state
        .service_rpc_ok(
            "reserve_login_attempt",
            &json!({ "p_identifier_hash": digest }),
        )
        .await
    {
        Ok(Value::Bool(true)) => {}
        Ok(Value::Bool(false)) => {
            return json_response(
                StatusCode::TOO_MANY_REQUESTS,
                &json!({"error": "rate_limited"}),
                response_headers,
            );
        }
        _ => {
            return json_response(
                StatusCode::SERVICE_UNAVAILABLE,
                &json!({"error": "login_unavailable"}),
                response_headers,
            );
        }
    }

    let Ok(token_url) = state.upstream_url("/auth/v1/token", Some("grant_type=password")) else {
        return json_response(
            StatusCode::SERVICE_UNAVAILABLE,
            &json!({"error": "login_unavailable"}),
            response_headers,
        );
    };
    let resp = match state
        .http
        .post(token_url)
        .header("apikey", &state.anon_key)
        .json(&json!({ "email": email, "password": password.as_str() }))
        .send()
        .await
    {
        Ok(r) => r,
        Err(_) => {
            return json_response(
                StatusCode::SERVICE_UNAVAILABLE,
                &json!({"error": "login_unavailable"}),
                response_headers,
            );
        }
    };
    drop(password);

    let status = resp.status().as_u16();
    if status == 429 {
        return json_response(
            StatusCode::TOO_MANY_REQUESTS,
            &json!({"error": "rate_limited"}),
            response_headers,
        );
    }
    if status == 400 || status == 401 {
        return json_response(
            StatusCode::UNAUTHORIZED,
            &json!({"error": FAILURE}),
            response_headers,
        );
    }
    if !(200..300).contains(&status) {
        return json_response(
            StatusCode::SERVICE_UNAVAILABLE,
            &json!({"error": "login_unavailable"}),
            response_headers,
        );
    }
    let session: Value = match resp.json().await {
        Ok(v) => v,
        Err(_) => {
            return json_response(
                StatusCode::SERVICE_UNAVAILABLE,
                &json!({"error": "login_unavailable"}),
                response_headers,
            );
        }
    };
    let (Some(access_token), Some(refresh_token), Some(expires_in), Some(user_id)) = (
        session.get("access_token").and_then(Value::as_str),
        session.get("refresh_token").and_then(Value::as_str),
        session.get("expires_in").and_then(Value::as_u64),
        session.pointer("/user/id").and_then(Value::as_str),
    ) else {
        return json_response(
            StatusCode::UNAUTHORIZED,
            &json!({"error": FAILURE}),
            response_headers,
        );
    };

    match state
        .service_rpc_ok(
            "human_login_profile_active",
            &json!({ "p_user_id": user_id }),
        )
        .await
    {
        Ok(Value::Bool(true)) => {}
        Ok(Value::Bool(false)) => {
            return json_response(
                StatusCode::UNAUTHORIZED,
                &json!({"error": FAILURE}),
                response_headers,
            );
        }
        _ => {
            return json_response(
                StatusCode::SERVICE_UNAVAILABLE,
                &json!({"error": "login_unavailable"}),
                response_headers,
            );
        }
    }

    json_response(
        StatusCode::OK,
        &json!({
            "access_token": access_token,
            "refresh_token": refresh_token,
            "expires_in": expires_in,
            "token_type": "bearer"
        }),
        response_headers,
    )
}
