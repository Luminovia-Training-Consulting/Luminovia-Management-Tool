//! Native local handlers for `/functions/v1/accounts/openapi.json` and direct
//! account management aliases under `/functions/v1/accounts/v1/*`.

use super::{
    GatewayState, bearer_token, cors_headers, empty_response, is_json_content_type, is_uuid,
    json_response, secure_headers,
};
use axum::{
    body::Body,
    http::{HeaderMap, HeaderValue, Method, Request, Response, StatusCode, header},
};
use http_body_util::{BodyExt, Limited};
use hyper::body::Incoming;
use luminovia_backend::invoice_repository::identity_worker::role_command;
use serde_json::{Value, json};
use std::sync::Arc;

const OPENAPI_DOCUMENT: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/src/contracts/accounts.json"
));
const MAX_BODY: usize = 16 * 1024;
const MAX_QUERY: usize = 16 * 1024;

pub async fn handle_openapi(
    state: Arc<GatewayState>,
    request: Request<Incoming>,
) -> Response<Body> {
    let mut headers = match state.check_origin(request.headers(), false) {
        Ok(Some(origin)) => cors_headers(&origin, "GET, OPTIONS", Some("Allow, X-Request-Id")),
        Ok(None) => HeaderMap::new(),
        Err(()) => {
            return json_response(
                StatusCode::FORBIDDEN,
                &json!({"error": "origin_not_allowed"}),
                HeaderMap::new(),
            );
        }
    };
    secure_headers(&mut headers, None);

    match *request.method() {
        Method::OPTIONS => return empty_response(StatusCode::NO_CONTENT, headers),
        Method::GET => {}
        _ => {
            headers.insert(header::ALLOW, HeaderValue::from_static("GET, OPTIONS"));
            return json_response(
                StatusCode::METHOD_NOT_ALLOWED,
                &json!({"error": "method_not_allowed"}),
                headers,
            );
        }
    }

    let Some(bearer) = bearer_token(request.headers())
        .filter(|v| !v.starts_with("lvp_"))
        .map(str::to_owned)
    else {
        return json_response(
            StatusCode::UNAUTHORIZED,
            &json!({"error": "authentication_required"}),
            headers,
        );
    };

    match state.caller_rpc(&bearer, "account_me", &json!({})).await {
        Ok((200..=299, _)) => {}
        Ok((401 | 403, _)) | Err(401 | 403) => {
            return json_response(
                StatusCode::UNAUTHORIZED,
                &json!({"error": "authentication_required"}),
                headers,
            );
        }
        _ => {
            return json_response(
                StatusCode::SERVICE_UNAVAILABLE,
                &json!({"error": "service_unavailable"}),
                headers,
            );
        }
    }

    if !state.is_internal_installation().await {
        return json_response(
            StatusCode::NOT_FOUND,
            &json!({"error": "not_found"}),
            headers,
        );
    }

    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json; charset=utf-8"),
    );
    let mut resp = Response::new(Body::from(OPENAPI_DOCUMENT));
    *resp.status_mut() = StatusCode::OK;
    *resp.headers_mut() = headers;
    resp
}

pub async fn handle(state: Arc<GatewayState>, request: Request<Incoming>) -> Response<Body> {
    let mut headers = match state.check_origin(request.headers(), false) {
        Ok(Some(origin)) => cors_headers(
            &origin,
            "GET, PATCH, PUT, POST, DELETE, OPTIONS",
            Some("Allow, X-Request-Id"),
        ),
        Ok(None) => HeaderMap::new(),
        Err(()) => {
            return json_response(
                StatusCode::FORBIDDEN,
                &json!({"error": "origin_not_allowed"}),
                HeaderMap::new(),
            );
        }
    };
    secure_headers(&mut headers, None);

    let method = request.method().clone();
    if method == Method::OPTIONS {
        return empty_response(StatusCode::NO_CONTENT, headers);
    }

    let Some(bearer) = bearer_token(request.headers())
        .filter(|v| !v.starts_with("lvp_"))
        .map(str::to_owned)
    else {
        return json_response(
            StatusCode::UNAUTHORIZED,
            &json!({"error": "authentication_required"}),
            headers,
        );
    };

    let path = request.uri().path().to_owned();
    let query = request.uri().query().map(str::to_owned);

    let needs_body = method == Method::PATCH || (method == Method::PUT && path.ends_with("/roles"));
    let payload = if needs_body {
        if !is_json_content_type(request.headers()) {
            return json_response(
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                &json!({"error": "json_required"}),
                headers,
            );
        }
        let bytes = match Limited::new(request.into_body(), MAX_BODY).collect().await {
            Ok(b) => b.to_bytes(),
            Err(_) => {
                return json_response(
                    StatusCode::PAYLOAD_TOO_LARGE,
                    &json!({"error": "request_too_large"}),
                    headers,
                );
            }
        };
        match serde_json::from_slice::<Value>(&bytes) {
            Ok(v) if v.is_object() => v,
            _ => {
                return json_response(
                    StatusCode::BAD_REQUEST,
                    &json!({"error": "invalid_request"}),
                    headers,
                );
            }
        }
    } else {
        Value::Null
    };

    let (operation, args) = match project(&path, method.as_str(), query.as_deref(), payload) {
        Ok(pair) => pair,
        Err((status, err)) => {
            return json_response(status, &json!({ "error": err }), headers);
        }
    };

    let Ok(body) = serde_json::to_vec(&args) else {
        return json_response(
            StatusCode::BAD_REQUEST,
            &json!({"error": "invalid_request"}),
            headers,
        );
    };
    match state.authenticate(&bearer).await {
        Ok(Some(_)) => {}
        Ok(None) => {
            return json_response(
                StatusCode::UNAUTHORIZED,
                &json!({"error": "authentication_required"}),
                headers,
            );
        }
        Err(()) => {
            return json_response(
                StatusCode::SERVICE_UNAVAILABLE,
                &json!({"error": "service_unavailable"}),
                headers,
            );
        }
    }

    let (status, _, bytes) = match state.caller_rpc_raw(&bearer, operation, body.into()).await {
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
        return json_response(StatusCode::OK, &Value::Null, headers);
    }
    if (200..300).contains(&status) {
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json; charset=utf-8"),
        );
        let mut resp = Response::new(Body::from(bytes));
        *resp.status_mut() = StatusCode::OK;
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

    let code = serde_json::from_slice::<Value>(&bytes)
        .ok()
        .and_then(|v| v.get("code")?.as_str().map(str::to_owned));
    if operation == "set_account_roles_checked"
        && matches!(code.as_deref(), Some("PT409" | "revision_conflict"))
    {
        return json_response(
            StatusCode::CONFLICT,
            &json!({"error": "account_access_conflict"}),
            headers,
        );
    }
    let (out_status, err) = match code.as_deref() {
        Some("PT412" | "PT428") => (StatusCode::UNAUTHORIZED, "authentication_required"),
        Some("42501") => (StatusCode::FORBIDDEN, "permission_required"),
        Some("22023" | "23514" | "23505" | "invalid_arguments") => {
            (StatusCode::BAD_REQUEST, "invalid_request")
        }
        _ => (StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"),
    };
    json_response(out_status, &json!({ "error": err }), headers)
}

fn project(
    path: &str,
    method: &str,
    query: Option<&str>,
    payload: Value,
) -> Result<(&'static str, Value), (StatusCode, &'static str)> {
    match path {
        "/functions/v1/accounts/v1/me" => match method {
            "GET" => Ok(("account_me", json!({}))),
            "PATCH" => Ok(("save_account_profile", json!({"p_payload": payload}))),
            _ => Err((StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed")),
        },
        "/functions/v1/accounts/v1/roles" => {
            if method != "GET" {
                return Err((StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed"));
            }
            if query.is_some_and(|q| !q.is_empty()) {
                return Err((StatusCode::BAD_REQUEST, "invalid_request"));
            }
            Ok(("account_role_catalog", json!({})))
        }
        "/functions/v1/accounts/v1/users" => match method {
            "GET" => project_users_query(query),
            _ => Err((StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed")),
        },
        _ => project_target(path, method, payload),
    }
}

fn project_users_query(
    query: Option<&str>,
) -> Result<(&'static str, Value), (StatusCode, &'static str)> {
    let query = query.unwrap_or_default();
    if query.len() > MAX_QUERY {
        return Err((StatusCode::BAD_REQUEST, "invalid_request"));
    }
    let mut limit = None;
    let mut offset = None;
    let mut search = None;
    for (k, v) in form_urlencoded::parse(query.as_bytes()) {
        match k.as_ref() {
            "limit" if limit.is_none() => limit = Some(parse_nonneg_int(&v)?),
            "offset" if offset.is_none() => offset = Some(parse_nonneg_int(&v)?),
            "q" if search.is_none() => search = Some(v.into_owned()),
            _ => return Err((StatusCode::BAD_REQUEST, "invalid_request")),
        }
    }
    let limit = limit.unwrap_or(50);
    let offset = offset.unwrap_or(0);
    let search = search.unwrap_or_default();
    if !(1..=100).contains(&limit)
        || !(0..=100_000).contains(&offset)
        || search.encode_utf16().count() > 120
    {
        return Err((StatusCode::BAD_REQUEST, "invalid_request"));
    }
    Ok((
        "account_users",
        json!({"p_search": search, "p_limit": limit, "p_offset": offset}),
    ))
}

fn project_target(
    path: &str,
    method: &str,
    payload: Value,
) -> Result<(&'static str, Value), (StatusCode, &'static str)> {
    let invalid = || (StatusCode::BAD_REQUEST, "invalid_request");
    let mna = || (StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed");
    if let Some((user, org)) = path
        .strip_prefix("/functions/v1/accounts/v1/users/")
        .and_then(|tail| tail.split_once("/organisations/"))
    {
        if !is_uuid(user) || !is_uuid(org) || org.contains('/') {
            return Err(invalid());
        }
        let remove = match method {
            "PUT" => false,
            "DELETE" => true,
            _ => return Err(mna()),
        };
        return Ok((
            "manage_client_organisation",
            json!({"p_user_id": user, "p_organisation_id": org, "p_remove": remove}),
        ));
    }
    if let Some((user, kind)) = path
        .strip_prefix("/functions/v1/accounts/v1/users/")
        .and_then(|tail| tail.split_once('/'))
    {
        if !is_uuid(user) || user.contains('/') {
            return Err(invalid());
        }
        match kind {
            "roles" => {
                if method != "PUT" {
                    return Err(mna());
                }
                let req = serde_json::to_vec(&json!({"target": user, "input": payload}))
                    .map_err(|_| invalid())?;
                let cmd = role_command(&req);
                let name = cmd
                    .get("name")
                    .and_then(Value::as_str)
                    .ok_or_else(invalid)?;
                let args = cmd
                    .get("args")
                    .filter(|v| v.is_object())
                    .ok_or_else(invalid)?;
                if args.get("p_user_id").and_then(Value::as_str) != Some(user) {
                    return Err(invalid());
                }
                let op = match name {
                    "set_account_roles_checked" => "set_account_roles_checked",
                    "set_roles_with_participant_company" => "set_roles_with_participant_company",
                    "set_account_roles" => "set_account_roles",
                    "set_account_roles_with_organisation" => "set_account_roles_with_organisation",
                    _ => return Err((StatusCode::SERVICE_UNAVAILABLE, "service_unavailable")),
                };
                return Ok((op, args.clone()));
            }
            "status" => {
                if method != "PATCH" {
                    return Err(mna());
                }
                let fields = payload.as_object().ok_or_else(invalid)?;
                if fields.keys().any(|k| k != "active") {
                    return Err(invalid());
                }
                let active = payload
                    .get("active")
                    .and_then(Value::as_bool)
                    .ok_or_else(invalid)?;
                return Ok((
                    "set_user_active",
                    json!({"p_user_id": user, "p_active": active}),
                ));
            }
            _ => {}
        }
    }
    Err((StatusCode::NOT_FOUND, "not_found"))
}

fn parse_nonneg_int(s: &str) -> Result<i64, (StatusCode, &'static str)> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err((StatusCode::BAD_REQUEST, "invalid_request"));
    }
    s.parse()
        .map_err(|_| (StatusCode::BAD_REQUEST, "invalid_request"))
}
