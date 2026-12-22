//! Native local handler for `/functions/v1/portal-api/v1/{operation}`.

use super::{
    GatewayState, bearer_token, empty_response, json_response, secure_headers, single_header,
};
use axum::{
    body::{Body, Bytes},
    http::{HeaderMap, HeaderValue, Method, Request, Response, StatusCode, header},
};
use http_body_util::{BodyExt, Limited};
use hyper::body::Incoming;
use luminovia_backend::identifiers::is_uuid_lower;
use luminovia_backend::portal_route::{self, ErrorCode, Outcome, validate_arguments};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::sync::Arc;

const INPUT_LIMIT: usize = 1024 * 1024;
const QUERY_LIMIT: usize = 16 * 1024;
const ERROR_LIMIT: usize = 16 * 1024;

pub async fn handle(state: Arc<GatewayState>, request: Request<Incoming>) -> Response<Body> {
    let mut headers = HeaderMap::new();
    let origin = match state.check_origin(request.headers(), false) {
        Ok(o) => o,
        Err(()) => {
            return json_response(
                StatusCode::FORBIDDEN,
                &json!({"error": "origin_not_allowed"}),
                headers,
            );
        }
    };
    if let Some(ref o) = origin
        && let Ok(val) = HeaderValue::from_str(o)
    {
        headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, val);
        headers.insert(
            header::ACCESS_CONTROL_EXPOSE_HEADERS,
            HeaderValue::from_static("Allow, X-Request-Id"),
        );
        headers.insert(
            header::ACCESS_CONTROL_ALLOW_HEADERS,
            HeaderValue::from_static("authorization,apikey,content-type,x-client-info"),
        );
    }
    secure_headers(&mut headers, None);

    let path = request.uri().path().to_owned();
    let method = request.method().clone();
    let outcome = portal_route::registered(&path, method.as_str(), origin.is_some());
    let allowed = match &outcome {
        Outcome::Dispatch(d) => &d.allowed,
        Outcome::Preflight { allow, .. } | Outcome::Denied { allow, .. } => allow,
    };
    if !allowed.is_empty() {
        let allow_str = allowed
            .iter()
            .copied()
            .map(portal_route::method_name)
            .collect::<Vec<_>>()
            .join(", ");
        if let Ok(val) = HeaderValue::from_str(&allow_str) {
            if origin.is_some() {
                headers.insert(header::ACCESS_CONTROL_ALLOW_METHODS, val.clone());
            }
            headers.insert(header::ALLOW, val);
        }
    }
    let route = match outcome {
        Outcome::Dispatch(d) => d,
        Outcome::Preflight { .. } => return empty_response(StatusCode::NO_CONTENT, headers),
        Outcome::Denied { error, .. } => {
            let status = match error {
                ErrorCode::MethodNotAllowed => StatusCode::METHOD_NOT_ALLOWED,
                ErrorCode::BrowserOriginDenied => StatusCode::FORBIDDEN,
                _ => StatusCode::NOT_FOUND,
            };
            return json_response(status, &json!({"error": error.as_str()}), headers);
        }
    };

    let Some(bearer) = bearer_token(request.headers()).map(str::to_owned) else {
        return json_response(
            StatusCode::UNAUTHORIZED,
            &json!({"error": "authentication_required"}),
            headers,
        );
    };

    let token_cred = if route.token_kind.is_some() {
        let Some(cred) = parse_lvp_credential(&bearer) else {
            return json_response(
                StatusCode::UNAUTHORIZED,
                &json!({"error": "authentication_required"}),
                headers,
            );
        };
        Some(cred)
    } else {
        if bearer.starts_with("lvp_") {
            return json_response(
                StatusCode::UNAUTHORIZED,
                &json!({"error": "authentication_required"}),
                headers,
            );
        }
        None
    };

    let (raw_body, fields) = match parse_arguments(request).await {
        Ok(pair) => pair,
        Err((status, err)) => {
            return json_response(status, &json!({"error": err}), headers);
        }
    };
    let Some(obj) = fields.as_object() else {
        return json_response(
            StatusCode::BAD_REQUEST,
            &json!({"error": "invalid_request"}),
            headers,
        );
    };
    let operation = route.operation;
    if let Err(err) = validate_arguments(route, obj) {
        return json_response(
            StatusCode::BAD_REQUEST,
            &json!({"error": err.as_str()}),
            headers,
        );
    }

    if let Some((id, digest)) = token_cred {
        let args = json!({
            "p_id": id,
            "p_secret_hash": digest,
            "p_operation": operation,
            "p_input": fields,
        });
        let Ok((status, payload)) = state.service_rpc("use_account_api_token", &args).await else {
            return json_response(
                StatusCode::SERVICE_UNAVAILABLE,
                &json!({"error": "service_unavailable"}),
                headers,
            );
        };
        if !(200..300).contains(&status) {
            let code = payload
                .get("code")
                .and_then(Value::as_str)
                .filter(|c| valid_code(c));
            return match code {
                Some(c) => {
                    let s = error_status(c);
                    if s == StatusCode::TOO_MANY_REQUESTS {
                        headers.insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
                    }
                    json_response(s, &json!({"code": c}), headers)
                }
                None => json_response(
                    StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY),
                    &json!({"error": "upstream_unavailable"}),
                    headers,
                ),
            };
        }
        if let Some(code) = payload
            .as_object()
            .and_then(|m| m.get("error"))
            .and_then(Value::as_str)
        {
            if !valid_code(code) {
                return json_response(
                    StatusCode::BAD_GATEWAY,
                    &json!({"error": "upstream_unavailable"}),
                    headers,
                );
            }
            let out_status = error_status(code);
            if out_status == StatusCode::TOO_MANY_REQUESTS {
                headers.insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
            }
            return json_response(out_status, &json!({"code": code}), headers);
        }
        return json_response(StatusCode::OK, &payload, headers);
    }

    let (status, upstream_headers, bytes) =
        match state.caller_rpc_raw(&bearer, operation, raw_body).await {
            Ok(r) => r,
            Err(_) => {
                return json_response(
                    StatusCode::SERVICE_UNAVAILABLE,
                    &json!({"error": "service_unavailable"}),
                    headers,
                );
            }
        };

    if status == 204 {
        return empty_response(StatusCode::NO_CONTENT, headers);
    }
    let is_json = upstream_headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("application/json"));
    if !is_json {
        return json_response(
            StatusCode::BAD_GATEWAY,
            &json!({"error": "upstream_unavailable"}),
            headers,
        );
    }
    if (200..300).contains(&status) {
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json; charset=utf-8"),
        );
        let mut resp = Response::new(Body::from(bytes));
        *resp.status_mut() = StatusCode::from_u16(status).unwrap_or(StatusCode::OK);
        *resp.headers_mut() = headers;
        return resp;
    }
    if status == 401 {
        return json_response(
            StatusCode::UNAUTHORIZED,
            &json!({"error": "authentication_required"}),
            headers,
        );
    }
    let code = if bytes.len() <= ERROR_LIMIT {
        serde_json::from_slice::<Value>(&bytes)
            .ok()
            .and_then(|v| v.get("code")?.as_str().map(str::to_owned))
            .filter(|c| valid_code(c))
    } else {
        None
    };
    let out_status = if status == 500 && code.as_deref() == Some("40001") {
        StatusCode::CONFLICT
    } else {
        StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY)
    };
    let body = match code {
        Some(c) => json!({"code": c}),
        None => json!({"error": "request_rejected"}),
    };
    json_response(out_status, &body, headers)
}

fn parse_lvp_credential(bearer: &str) -> Option<(String, String)> {
    let token = bearer.strip_prefix("lvp_")?;
    let (id, secret) = token.split_once('_')?;
    if !is_uuid_lower(id)
        || secret.len() != 64
        || !secret
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return None;
    }
    let digest = luminovia_backend::hex::encode_lower(&Sha256::digest(secret.as_bytes()));
    Some((id.to_owned(), digest))
}

async fn parse_arguments(
    request: Request<Incoming>,
) -> Result<(Bytes, Value), (StatusCode, &'static str)> {
    let invalid = (StatusCode::BAD_REQUEST, "invalid_request");
    let query = request.uri().query().unwrap_or_default().to_owned();
    let method = request.method().clone();
    let body = if method == Method::GET {
        if query.encode_utf16().take(QUERY_LIMIT).count() >= QUERY_LIMIT {
            return Err((StatusCode::URI_TOO_LONG, "request_uri_too_large"));
        }
        let mut pairs = form_urlencoded::parse(query.as_bytes());
        match pairs.next() {
            None => Bytes::from_static(b"{}"),
            Some((k, v)) if k == "input" && pairs.next().is_none() => Bytes::from(v.into_owned()),
            _ => return Err(invalid),
        }
    } else if !query.is_empty() {
        return Err(invalid);
    } else {
        let has_ct = single_header(request.headers(), header::CONTENT_TYPE.as_str()).is_some();
        let ct_json = single_header(request.headers(), header::CONTENT_TYPE.as_str())
            .and_then(|v| v.split(';').next())
            .is_some_and(|v| v.trim().eq_ignore_ascii_case("application/json"));
        let raw = Limited::new(request.into_body(), INPUT_LIMIT)
            .collect()
            .await
            .map_err(|_| (StatusCode::PAYLOAD_TOO_LARGE, "request_too_large"))?
            .to_bytes();
        if raw.is_empty() {
            Bytes::from_static(b"{}")
        } else if !has_ct || !ct_json {
            return Err((StatusCode::UNSUPPORTED_MEDIA_TYPE, "unsupported_media_type"));
        } else if raw.starts_with(b"\xef\xbb\xbf") {
            raw.slice(3..)
        } else {
            raw
        }
    };
    let parsed: Value = serde_json::from_slice(&body).map_err(|_| invalid)?;
    if !parsed.is_object() {
        return Err(invalid);
    }
    Ok((body, parsed))
}

fn valid_code(code: &str) -> bool {
    (code.len() == 5
        && code
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit()))
        || (code.len() == 8
            && code.starts_with("PGRST")
            && code[5..].bytes().all(|b| b.is_ascii_digit()))
}

fn error_status(code: &str) -> StatusCode {
    if code.len() == 5
        && code.starts_with("PT")
        && code[2..].bytes().all(|b| b.is_ascii_digit())
        && let Ok(s) = code[2..].parse::<u16>()
        && (400..=599).contains(&s)
    {
        return StatusCode::from_u16(s).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    }
    match code {
        "42501" => StatusCode::FORBIDDEN,
        "P0002" => StatusCode::NOT_FOUND,
        "40001" | "23505" => StatusCode::CONFLICT,
        _ if code.starts_with("22") || code.starts_with("23") => StatusCode::BAD_REQUEST,
        _ => StatusCode::INTERNAL_SERVER_ERROR,
    }
}
