//! Native local handler for `/functions/v1/accounts/v1/deletions/*`.
//! Mirrors `worker/deletion_http.rs`, `deletion_flow.rs`, and the legacy
//! permit-based deletion orchestration against the upstream stack.

use super::{
    GatewayState, bearer_token, cors_headers, empty_response, invalid_transport_headers,
    is_json_content_type, is_uuid, json_response, secure_headers,
};
use axum::{
    body::Body,
    http::{HeaderMap, HeaderValue, Method, Request, Response, StatusCode, header},
};
use http_body_util::{BodyExt, Limited};
use hyper::body::Incoming;
use serde_json::{Value, json};
use std::sync::Arc;

const PREFIX: &str = "/functions/v1/accounts/v1/deletions/";
const MAX_BODY: usize = 16 * 1024;

pub async fn handle(state: Arc<GatewayState>, request: Request<Incoming>) -> Response<Body> {
    let uri = request.uri().clone();
    let method = request.method().clone();
    if invalid_transport_headers(request.headers()) || uri.path().contains('%') {
        return json_response(
            StatusCode::BAD_REQUEST,
            &json!({"error": "invalid_request"}),
            HeaderMap::new(),
        );
    }
    let Some(path) = uri.path().strip_prefix(PREFIX).map(str::to_owned) else {
        return json_response(
            StatusCode::NOT_FOUND,
            &json!({"error": "not_found"}),
            HeaderMap::new(),
        );
    };
    let mut headers = match state.check_origin(request.headers(), false) {
        Ok(Some(origin)) => cors_headers(&origin, "GET, POST, DELETE, OPTIONS", None),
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

    match state.caller_rpc(&bearer, "account_me", &json!({})).await {
        Ok((200..=299, val)) if val.is_object() => {}
        Ok((401 | 403, _)) | Err(401 | 403) | Ok(_) => {
            return json_response(
                StatusCode::UNAUTHORIZED,
                &json!({"error": "authentication_required"}),
                headers,
            );
        }
        Err(_) => {
            return json_response(
                StatusCode::SERVICE_UNAVAILABLE,
                &json!({"error": "service_unavailable"}),
                headers,
            );
        }
    }

    if !valid_path(&path) {
        return json_response(
            StatusCode::NOT_FOUND,
            &json!({"error": "not_found"}),
            headers,
        );
    }
    if !matches!(method, Method::GET | Method::POST | Method::DELETE) {
        headers.insert(
            header::ALLOW,
            HeaderValue::from_static("GET, POST, DELETE, OPTIONS"),
        );
        return json_response(
            StatusCode::METHOD_NOT_ALLOWED,
            &json!({"error": "method_not_allowed"}),
            headers,
        );
    }

    let input = if matches!(method, Method::POST | Method::DELETE) {
        if !is_json_content_type(request.headers()) {
            return json_response(
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                &json!({"error": "json_required"}),
                headers,
            );
        }
        match Limited::new(request.into_body(), MAX_BODY).collect().await {
            Ok(c) => match serde_json::from_slice::<Value>(&c.to_bytes()) {
                Ok(v) if v.is_object() => v,
                _ => {
                    return json_response(
                        StatusCode::BAD_REQUEST,
                        &json!({"error": "invalid_request"}),
                        headers,
                    );
                }
            },
            Err(_) => {
                return json_response(
                    StatusCode::PAYLOAD_TOO_LARGE,
                    &json!({"error": "request_too_large"}),
                    headers,
                );
            }
        }
    } else {
        Value::Null
    };

    let query = uri.query().unwrap_or_default();
    let (status, body) =
        route_deletion(&state, &bearer, method.as_str(), &path, query, &input).await;
    json_response(
        StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
        &body,
        headers,
    )
}

fn valid_path(path: &str) -> bool {
    matches!(
        path,
        "access" | "operations" | "resources" | "preview" | "confirm"
    ) || path.strip_prefix("operations/").is_some_and(is_uuid)
}

fn valid_kind(kind: &str) -> bool {
    !kind.is_empty()
        && kind.len() <= 40
        && kind.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
}

async fn route_deletion(
    state: &GatewayState,
    bearer: &str,
    method: &str,
    path: &str,
    query: &str,
    input: &Value,
) -> (u16, Value) {
    let (op, args) = match (path, method) {
        ("access", "GET") => ("deletion_access", json!({})),
        ("operations", "GET") => ("deletion_operations", json!({})),
        ("resources", "GET") => {
            let Some(a) = parse_resources_query(query) else {
                return mapped(400);
            };
            ("deletion_resources", a)
        }
        ("preview", "POST") => {
            if input.as_object().map(|m| m.len()) != Some(2)
                || !input["kind"].as_str().is_some_and(valid_kind)
                || !input["id"].as_str().is_some_and(is_uuid)
            {
                return mapped(400);
            }
            (
                "deletion_preview",
                json!({"p_kind": input["kind"], "p_id": input["id"]}),
            )
        }
        ("confirm", "POST" | "DELETE") => {
            if input.as_object().map(|m| m.len()) != Some(3)
                || !input["plan_id"].as_str().is_some_and(is_uuid)
                || !input["request_id"].as_str().is_some_and(is_uuid)
                || input["confirmation"] != "DELETE"
            {
                return mapped(400);
            }
            (
                "deletion_confirm",
                json!({
                    "p_plan_id": input["plan_id"],
                    "p_request_id": input["request_id"],
                    "p_confirmation": "DELETE"
                }),
            )
        }
        ("access" | "operations" | "resources" | "preview" | "confirm", _) => {
            return (405, json!({"error": "method_not_allowed"}));
        }
        _ => {
            let Some(id) = path.strip_prefix("operations/") else {
                return (404, json!({"error": "not_found"}));
            };
            if method != "POST" {
                return (405, json!({"error": "method_not_allowed"}));
            }
            if !is_uuid(id) || !input.as_object().is_some_and(|m| m.is_empty()) {
                return mapped(400);
            }
            return match execute_deletion(state, bearer, id).await {
                Ok(done) => {
                    let status = if done["status"] == "completed" {
                        200
                    } else {
                        202
                    };
                    (status, done)
                }
                Err(code) => mapped(code),
            };
        }
    };

    let (status, payload) = match state.caller_rpc(bearer, op, &args).await {
        Ok(r) => r,
        Err(c) => return mapped(c),
    };
    if !(200..300).contains(&status) {
        return map_rpc_error(status, &payload);
    }
    if op == "deletion_confirm" {
        let Some(op_id) = payload["operation_id"].as_str().filter(|s| is_uuid(s)) else {
            return mapped(503);
        };
        if payload["status"] == "completed" {
            return (200, payload);
        }
        let mut fallback = payload.clone();
        return match execute_deletion(state, bearer, op_id).await {
            Ok(done) if done["kind"] == payload["kind"] && done["id"] == payload["id"] => {
                let s = if done["status"] == "completed" {
                    200
                } else {
                    202
                };
                (s, done)
            }
            Err(403) => mapped(403),
            Err(_) => {
                fallback["status"] = json!("pending");
                (202, fallback)
            }
            Ok(_) => mapped(503),
        };
    }
    (200, payload)
}

async fn execute_deletion(state: &GatewayState, bearer: &str, op_id: &str) -> Result<Value, u16> {
    let authorize = || async {
        let (s, v) = state
            .caller_rpc(
                bearer,
                "deletion_execution",
                &json!({"p_operation_id": op_id}),
            )
            .await?;
        if !(200..300).contains(&s) {
            let code = v.get("code").and_then(Value::as_str);
            return Err(match (s, code) {
                (401, _) => 401,
                (403, _) | (_, Some("42501")) => 403,
                (409, _) | (_, Some("PT409")) => 409,
                _ => 503,
            });
        }
        v.get("permit_id")
            .and_then(Value::as_str)
            .filter(|id| is_uuid(id))
            .map(str::to_owned)
            .ok_or(503u16)
    };

    let mut permit = authorize().await?;
    let work = state
        .service_rpc_ok(
            "_deletion_work_or_finish_course",
            &json!({"p_operation_id": op_id, "p_permit_id": permit}),
        )
        .await?;
    let result = json!({
        "operation_id": work["operation_id"],
        "status": work["status"],
        "kind": work["kind"],
        "id": work["id"],
    });
    if work["status"] == "completed" {
        return Ok(result);
    }
    if work["pending_uploads"].as_i64().unwrap_or(0) > 0 {
        let mut pending = result;
        pending["status"] = json!("pending");
        return Ok(pending);
    }

    if let Some(objects) = work["objects"].as_array() {
        for obj in objects {
            let (Some(bucket), Some(path)) = (obj["bucket"].as_str(), obj["path"].as_str()) else {
                return Err(503);
            };
            if !matches!(bucket, "portal-clean" | "portal-quarantine") || path.is_empty() {
                return Err(503);
            }
            let _ = authorize().await?;
            remove_storage_object(state, bucket, path).await?;
        }
    }

    permit = authorize().await?;
    state
        .service_rpc_ok(
            "_deletion_apply",
            &json!({"p_operation_id": op_id, "p_permit_id": permit}),
        )
        .await?;

    if let Some(auth_uid) = work["auth_user_id"].as_str().filter(|s| is_uuid(s)) {
        let _ = authorize().await?;
        remove_auth_user(state, auth_uid).await?;
    }

    permit = authorize().await?;
    let completed = state
        .service_rpc_ok(
            "_deletion_complete",
            &json!({
                "p_operation_id": op_id,
                "p_permit_id": permit,
                "p_storage_removed": true,
                "p_auth_removed": true,
            }),
        )
        .await?;
    if completed["status"] != "completed" {
        return Err(503);
    }
    Ok(completed)
}

async fn remove_storage_object(state: &GatewayState, bucket: &str, path: &str) -> Result<(), u16> {
    let mut del_url = state.upstream.clone();
    {
        let mut segs = del_url.path_segments_mut().map_err(|_| 503u16)?;
        segs.pop_if_empty();
        segs.extend(["storage", "v1", "object", bucket]);
        for part in path.split('/') {
            segs.push(part);
        }
    }
    let del_resp = state
        .http
        .delete(del_url)
        .header("apikey", state.service_key.as_str())
        .bearer_auth(state.service_key.as_str())
        .send()
        .await
        .map_err(|_| 503u16)?;
    let ds = del_resp.status().as_u16();
    if matches!(ds, 400 | 404) {
        let body: Value = del_resp.json().await.unwrap_or(Value::Null);
        if body["code"] != "NoSuchKey"
            && !(body["statusCode"] == "404" && body["error"] == "not_found")
        {
            return Err(503);
        }
    } else if !(200..300).contains(&ds) {
        return Err(503);
    }

    let mut info_url = state.upstream.clone();
    {
        let mut segs = info_url.path_segments_mut().map_err(|_| 503u16)?;
        segs.pop_if_empty();
        segs.extend(["storage", "v1", "object", "info", bucket]);
        for part in path.split('/') {
            segs.push(part);
        }
    }
    let info_resp = state
        .http
        .get(info_url)
        .header("apikey", state.service_key.as_str())
        .bearer_auth(state.service_key.as_str())
        .send()
        .await
        .map_err(|_| 503u16)?;
    if matches!(
        info_resp.status(),
        StatusCode::NOT_FOUND | StatusCode::BAD_REQUEST
    ) {
        let body: Value = info_resp.json().await.unwrap_or(Value::Null);
        if body["code"] == "NoSuchKey"
            || (body["statusCode"] == "404" && body["error"] == "not_found")
        {
            return Ok(());
        }
    }
    Err(503)
}

async fn remove_auth_user(state: &GatewayState, uid: &str) -> Result<(), u16> {
    let url = state
        .upstream_url(&format!("/auth/v1/admin/users/{uid}"), None)
        .map_err(|_| 503u16)?;
    let check = state
        .http
        .get(url.clone())
        .header("apikey", state.service_key.as_str())
        .bearer_auth(state.service_key.as_str())
        .send()
        .await
        .map_err(|_| 503u16)?;
    if check.status() == StatusCode::NOT_FOUND {
        return Ok(());
    }
    if !check.status().is_success() {
        return Err(503);
    }
    let del = state
        .http
        .delete(url.clone())
        .header("apikey", state.service_key.as_str())
        .bearer_auth(state.service_key.as_str())
        .send()
        .await
        .map_err(|_| 503u16)?;
    if !del.status().is_success() && del.status() != StatusCode::NOT_FOUND {
        return Err(503);
    }
    let confirm = state
        .http
        .get(url)
        .header("apikey", state.service_key.as_str())
        .bearer_auth(state.service_key.as_str())
        .send()
        .await
        .map_err(|_| 503u16)?;
    if confirm.status() == StatusCode::NOT_FOUND {
        return Ok(());
    }
    Err(503)
}

fn parse_resources_query(query: &str) -> Option<Value> {
    let mut kind = None;
    let mut search = None;
    let mut cursor = None;
    let mut limit = None;
    for (k, v) in form_urlencoded::parse(query.trim_start_matches('?').as_bytes()) {
        match k.as_ref() {
            "kind" => {
                kind.get_or_insert_with(|| v.into_owned());
            }
            "q" => {
                search.get_or_insert_with(|| v.into_owned());
            }
            "cursor" => {
                cursor.get_or_insert_with(|| v.into_owned());
            }
            "limit" => {
                limit.get_or_insert_with(|| v.into_owned());
            }
            _ => {}
        }
    }
    let kind = kind?;
    let search = search.unwrap_or_default();
    let limit: i64 = match limit {
        None => 25,
        Some(s) => s.parse().ok()?,
    };
    if !valid_kind(&kind)
        || search.encode_utf16().take(121).count() > 120
        || cursor.as_deref().is_some_and(|c| !is_uuid(c))
        || !(1..=100).contains(&limit)
    {
        return None;
    }
    let mut args = json!({ "p_kind": kind, "p_query": search, "p_limit": limit });
    if let Some(c) = cursor {
        args["p_cursor"] = json!(c);
    }
    Some(args)
}

fn map_rpc_error(status: u16, payload: &Value) -> (u16, Value) {
    let code = payload.get("code").and_then(Value::as_str);
    match code {
        Some("42501") => mapped(403),
        Some("PT409" | "23505" | "40001") => mapped(409),
        Some("22023" | "23514") => mapped(400),
        Some("PT412" | "PT428") => mapped(401),
        _ => mapped(status),
    }
}

fn mapped(status: u16) -> (u16, Value) {
    match status {
        400 => (400, json!({"error": "invalid_request"})),
        401 => (401, json!({"error": "authentication_required"})),
        403 => (403, json!({"error": "permission_required"})),
        404 => (404, json!({"error": "not_found"})),
        409 => (409, json!({"error": "deletion_conflict"})),
        _ => (503, json!({"error": "deletion_unavailable"})),
    }
}
