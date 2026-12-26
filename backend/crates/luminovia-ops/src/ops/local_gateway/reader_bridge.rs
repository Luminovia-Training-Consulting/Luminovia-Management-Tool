//! HTTP/PostgREST bridge for read-only `luminovia-reader` RPC routes on the local gateway.
//!
//! Mirrors the production `InvoiceRepository` read projections (`portal.rs`,
//! `profiles/directory.rs`, `catalogue/directory.rs`, `catalogue/library.rs`,
//! `files_admin/index.rs`, and `preferences/planner/window.rs`) strictly over
//! PostgREST HTTP with the caller's bearer JWT so `data_access_inventory` stays
//! SQLx-free and PostgreSQL RLS remains enforced.

use super::{
    GatewayState, bearer_token, decode_jwt_sub, error_response, is_uuid, json_response, proxy,
    secure_headers,
};
use axum::{
    body::Body,
    http::{HeaderMap, Request, Response, StatusCode},
};
use http_body_util::{BodyExt, Limited};
use hyper::body::Incoming;
use serde_json::{Map, Value, json};
use std::sync::Arc;

const MAX_READER_BODY: usize = 64 * 1024;

fn encode_query_value(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for byte in raw.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn require_uuid(value: Option<&Value>) -> Result<String, u16> {
    let raw = value.and_then(Value::as_str).ok_or(400u16)?;
    if !is_uuid(raw) {
        return Err(400);
    }
    Ok(raw.to_ascii_lowercase())
}

fn optional_uuid(value: Option<&Value>) -> Result<Option<String>, u16> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(v) => require_uuid(Some(v)).map(Some),
    }
}

fn optional_str(value: Option<&Value>) -> Result<Option<&str>, u16> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => {
            if s.contains('\0') {
                return Err(400);
            }
            Ok(Some(s.as_str()))
        }
        Some(_) => Err(400),
    }
}

fn require_sha256(value: Option<&Value>) -> Result<String, u16> {
    let raw = value.and_then(Value::as_str).ok_or(400u16)?;
    if raw.len() != 64 || !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(400);
    }
    Ok(raw.to_ascii_lowercase())
}

fn uuid_in_list(values: Option<&Value>) -> Result<String, u16> {
    let items = values.and_then(Value::as_array).ok_or(400u16)?;
    if items.is_empty() || items.len() > 50 {
        return Err(400);
    }
    let mut ids = Vec::with_capacity(items.len());
    for item in items {
        ids.push(require_uuid(Some(item))?);
    }
    Ok(ids.join(","))
}

fn is_valid_timestamp(raw: &str) -> bool {
    !raw.is_empty()
        && raw.len() <= 64
        && raw.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || matches!(b, b'-' | b':' | b'.' | b'+' | b'T' | b't' | b'Z' | b'z')
        })
}

fn require_timestamp(value: Option<&Value>) -> Result<String, u16> {
    let raw = value.and_then(Value::as_str).ok_or(400u16)?;
    if !is_valid_timestamp(raw) {
        return Err(400);
    }
    Ok(raw.to_owned())
}

fn optional_timestamp(value: Option<&Value>) -> Result<Option<String>, u16> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(v) => require_timestamp(Some(v)).map(Some),
    }
}

fn err_status(code: u16) -> StatusCode {
    StatusCode::from_u16(code).unwrap_or(StatusCode::SERVICE_UNAVAILABLE)
}

fn err_code(code: u16) -> &'static str {
    match code {
        400 | 422 => "invalid_request",
        401 => "unauthorized",
        403 => "forbidden",
        404 => "not_found",
        409 => "conflict",
        _ => "unavailable",
    }
}

fn cors_for_request(state: &GatewayState, req_headers: &HeaderMap) -> HeaderMap {
    let mut headers = HeaderMap::new();
    if let Ok(Some(origin)) = state.check_origin(req_headers, false)
        && let Ok(val) = axum::http::HeaderValue::from_str(&origin)
    {
        headers.insert(axum::http::header::ACCESS_CONTROL_ALLOW_ORIGIN, val);
        headers.insert(
            axum::http::header::VARY,
            axum::http::HeaderValue::from_static("Origin"),
        );
    }
    headers
}

fn respond_result(res: Result<Value, u16>, mut headers: HeaderMap) -> Response<Body> {
    secure_headers(&mut headers, None);
    match res {
        Ok(value) => json_response(StatusCode::OK, &value, headers),
        Err(code) => error_response(err_status(code), err_code(code), headers),
    }
}

async fn read_auth_json(
    state: &GatewayState,
    request: Request<Incoming>,
) -> Result<(String, Map<String, Value>, HeaderMap), Response<Body>> {
    let mut headers = cors_for_request(state, request.headers());
    secure_headers(&mut headers, None);
    let Some(token) = bearer_token(request.headers()).map(str::to_owned) else {
        return Err(error_response(
            StatusCode::UNAUTHORIZED,
            "unauthorized",
            headers,
        ));
    };
    let bytes = Limited::new(request.into_body(), MAX_READER_BODY)
        .collect()
        .await
        .map_err(|_| error_response(StatusCode::BAD_REQUEST, "invalid_request", headers.clone()))?
        .to_bytes();
    let parsed: Value = if bytes.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(&bytes).map_err(|_| {
            error_response(StatusCode::BAD_REQUEST, "invalid_request", headers.clone())
        })?
    };
    let Some(map) = parsed.as_object().cloned() else {
        return Err(error_response(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            headers,
        ));
    };
    Ok((token, map, headers))
}

fn pick_fields(row: &Value, fields: &[&str]) -> Map<String, Value> {
    let mut out = Map::new();
    for field in fields {
        out.insert(
            (*field).to_owned(),
            row.get(*field).cloned().unwrap_or(Value::Null),
        );
    }
    out
}

/// Bridges `/rest/v1/rpc/installation_capabilities` so authenticated `participant`
/// users receive the same bootstrap flags as `luminovia-api` (`portal.rs:73-77`)
/// while `guest`-only accounts remain denied.
pub async fn handle_installation_capabilities(
    state: Arc<GatewayState>,
    request: Request<Incoming>,
) -> Response<Body> {
    let Some(token) = bearer_token(request.headers()).map(str::to_owned) else {
        return proxy::handle(state, request).await;
    };
    let mut headers = cors_for_request(&state, request.headers());
    secure_headers(&mut headers, None);
    match state
        .caller_rpc(&token, "installation_capabilities", &json!({}))
        .await
    {
        Ok((status, value)) if (200..300).contains(&status) => {
            return json_response(StatusCode::OK, &value, headers);
        }
        Ok((403, _)) | Err(403) => {}
        Ok((status, _)) => return error_response(err_status(status), err_code(status), headers),
        Err(code) => return error_response(err_status(code), err_code(code), headers),
    }

    let admitted = matches!(
        state.caller_rpc(&token, "portal_access", &json!({})).await,
        Ok((200..=299, Value::Bool(true)))
    );
    if !admitted {
        return error_response(StatusCode::FORBIDDEN, "forbidden", headers);
    }
    let Some(sub) = decode_jwt_sub(&token).filter(|s| is_uuid(s)) else {
        return error_response(StatusCode::FORBIDDEN, "forbidden", headers);
    };
    let query = format!("select=role&user_id=eq.{}", sub.to_ascii_lowercase());
    let roles = match state.caller_rest_get(&token, "user_roles", &query).await {
        Ok(rows) => rows,
        Err(code) => return error_response(err_status(code), err_code(code), headers),
    };
    let is_participant = roles
        .iter()
        .any(|row| row.get("role").and_then(Value::as_str) == Some("participant"));
    if !is_participant {
        return error_response(StatusCode::FORBIDDEN, "forbidden", headers);
    }
    match state
        .anon_rpc("installation_capabilities", &json!({}))
        .await
    {
        Ok((status, value)) if (200..300).contains(&status) => {
            json_response(StatusCode::OK, &value, headers)
        }
        Ok((status, _)) => error_response(err_status(status), err_code(status), headers),
        Err(code) => error_response(err_status(code), err_code(code), headers),
    }
}

fn build_portal_bootstrap_payload(
    permissions: Value,
    capabilities: Value,
    directory: Value,
    preferences: Value,
    avatar: Value,
) -> Value {
    json!({
        "access": true,
        "permissions": permissions,
        "capabilities": capabilities,
        "directory": directory,
        "preferences": preferences,
        "avatar": avatar,
    })
}

/// Bridges `/rest/v1/rpc/portal_bootstrap` (GET/HEAD/POST) for the local gateway
/// strictly over PostgREST HTTP with the caller's bearer JWT.
pub async fn handle_portal_bootstrap(
    state: Arc<GatewayState>,
    request: Request<Incoming>,
) -> Response<Body> {
    let is_head = *request.method() == axum::http::Method::HEAD;
    let is_post = *request.method() == axum::http::Method::POST;
    let mut headers = cors_for_request(&state, request.headers());
    secure_headers(&mut headers, None);
    let Some(token) = bearer_token(request.headers()).map(str::to_owned) else {
        return error_response(StatusCode::UNAUTHORIZED, "unauthorized", headers);
    };
    if is_post {
        let bytes = match Limited::new(request.into_body(), MAX_READER_BODY)
            .collect()
            .await
        {
            Ok(collected) => collected.to_bytes(),
            Err(_) => return error_response(StatusCode::BAD_REQUEST, "invalid_request", headers),
        };
        if !bytes.is_empty() {
            let parsed: Value = match serde_json::from_slice(&bytes) {
                Ok(val) => val,
                Err(_) => {
                    return error_response(StatusCode::BAD_REQUEST, "invalid_request", headers);
                }
            };
            if !parsed.as_object().is_some_and(Map::is_empty) {
                return error_response(StatusCode::BAD_REQUEST, "invalid_request", headers);
            }
        }
    }
    match state.caller_rpc(&token, "portal_access", &json!({})).await {
        Ok((200..=299, Value::Bool(true))) => {}
        Ok((401, _)) | Err(401) => {
            return error_response(StatusCode::UNAUTHORIZED, "unauthorized", headers);
        }
        Ok((200..=299, Value::Bool(false))) | Ok((403, _)) | Err(403) => {
            return error_response(StatusCode::FORBIDDEN, "forbidden", headers);
        }
        Ok((status, _)) => return error_response(err_status(status), err_code(status), headers),
        Err(code) => return error_response(err_status(code), err_code(code), headers),
    }
    let permissions = match state
        .caller_rpc(&token, "get_my_permissions", &json!({}))
        .await
    {
        Ok((200..=299, perms @ Value::Array(_))) => perms,
        Ok((200..=299, _)) => {
            return error_response(StatusCode::SERVICE_UNAVAILABLE, "unavailable", headers);
        }
        Ok((status, _)) => return error_response(err_status(status), err_code(status), headers),
        Err(code) => return error_response(err_status(code), err_code(code), headers),
    };
    let sub = decode_jwt_sub(&token).filter(|s| is_uuid(s));
    let (roles, directory) = match sub.as_deref() {
        Some(uid) => {
            let query = format!(
                "select=role&user_id=eq.{}&order=role.asc",
                uid.to_ascii_lowercase()
            );
            match state.caller_rest_get(&token, "user_roles", &query).await {
                Ok(rows) => {
                    let collected: Vec<Value> = rows
                        .into_iter()
                        .filter_map(|r| r.get("role").cloned())
                        .collect();
                    (collected.clone(), Value::Array(collected))
                }
                Err(403) => (Vec::new(), Value::Null),
                Err(code) => return error_response(err_status(code), err_code(code), headers),
            }
        }
        None => (Vec::new(), Value::Null),
    };
    let is_participant = roles
        .iter()
        .any(|role| role.as_str() == Some("participant"));
    let capabilities = match state
        .caller_rpc(&token, "installation_capabilities", &json!({}))
        .await
    {
        Ok((200..=299, val)) => val,
        Ok((403, _)) | Err(403) if is_participant => {
            match state
                .anon_rpc("installation_capabilities", &json!({}))
                .await
            {
                Ok((200..=299, val)) => val,
                Ok((status, _)) => {
                    return error_response(err_status(status), err_code(status), headers);
                }
                Err(code) => return error_response(err_status(code), err_code(code), headers),
            }
        }
        Ok((status, _)) => return error_response(err_status(status), err_code(status), headers),
        Err(code) => return error_response(err_status(code), err_code(code), headers),
    };
    let preferences = match state
        .caller_rpc(&token, "dashboard_preferences", &json!({}))
        .await
    {
        Ok((200..=299, val)) => val,
        _ => Value::Null,
    };
    let avatar = match sub.as_deref() {
        Some(uid) => match state
            .caller_rpc(
                &token,
                "profile_avatar",
                &json!({ "p_user_id": uid.to_ascii_lowercase() }),
            )
            .await
        {
            Ok((200..=299, val)) => val,
            _ => Value::Null,
        },
        None => Value::Null,
    };
    if is_head {
        headers.insert(
            axum::http::header::CONTENT_TYPE,
            axum::http::HeaderValue::from_static("application/json"),
        );
        let mut resp = Response::new(Body::empty());
        *resp.status_mut() = StatusCode::OK;
        *resp.headers_mut() = headers;
        return resp;
    }
    let payload =
        build_portal_bootstrap_payload(permissions, capabilities, directory, preferences, avatar);
    json_response(StatusCode::OK, &payload, headers)
}

pub async fn handle_session_directory(
    state: Arc<GatewayState>,
    request: Request<Incoming>,
) -> Response<Body> {
    let (token, args, headers) = match read_auth_json(&state, request).await {
        Ok(triple) => triple,
        Err(resp) => return resp,
    };
    respond_result(session_directory(&state, &token, &args).await, headers)
}

async fn session_directory(
    state: &GatewayState,
    token: &str,
    args: &Map<String, Value>,
) -> Result<Value, u16> {
    match args.get("p_lookup").and_then(Value::as_str) {
        Some("roles") => {
            let user = require_uuid(args.get("user"))?;
            let query = format!("select=role&user_id=eq.{user}&order=role.asc");
            let rows = state.caller_rest_get(token, "user_roles", &query).await?;
            Ok(Value::Array(
                rows.into_iter()
                    .filter_map(|r| r.get("role").cloned())
                    .collect(),
            ))
        }
        Some("profile") => {
            let user = require_uuid(args.get("user"))?;
            let details = args
                .get("details")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let cols = if details {
                "id,display_name,active,luminovia_user_id,bio_de,bio_en,phone,time_zone,locale"
            } else {
                "id,display_name,active"
            };
            let query = format!("select={cols}&id=eq.{user}&limit=1");
            let Some(row) = state.caller_rest_get_one(token, "profiles", &query).await? else {
                return Ok(Value::Null);
            };
            Ok(Value::Object(pick_fields(
                &row,
                if details {
                    &[
                        "id",
                        "display_name",
                        "active",
                        "luminovia_user_id",
                        "bio_de",
                        "bio_en",
                        "phone",
                        "time_zone",
                        "locale",
                    ]
                } else {
                    &["id", "display_name", "active"]
                },
            )))
        }
        Some("expertise") => {
            let user = require_uuid(args.get("user"))?;
            let after = optional_uuid(args.get("after"))?;
            let mut query = format!(
                "select=user_id,topic_id,verified,valid_until&user_id=eq.{user}&order=topic_id.asc&limit=250"
            );
            if let Some(cursor) = after {
                query.push_str(&format!("&topic_id=gt.{cursor}"));
            }
            let rows = state
                .caller_rest_get(token, "lecturer_topics", &query)
                .await?;
            Ok(Value::Array(
                rows.iter()
                    .map(|r| {
                        Value::Object(pick_fields(
                            r,
                            &["user_id", "topic_id", "verified", "valid_until"],
                        ))
                    })
                    .collect(),
            ))
        }
        Some("topics") => {
            let after = optional_uuid(args.get("after"))?;
            let parents = args
                .get("parents")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let cols = if parents {
                "id,label_de,label_en,archived_at"
            } else {
                "id,label_de,label_en,archived_at,kind,parent_id,description_de,description_en,aliases,version"
            };
            let mut query = format!("select={cols}&order=id.asc&limit=250");
            if let Some(cursor) = after {
                query.push_str(&format!("&id=gt.{cursor}"));
            }
            let rows = state.caller_rest_get(token, "topics", &query).await?;
            let fields: &[&str] = if parents {
                &["id", "label_de", "label_en", "archived_at"]
            } else {
                &[
                    "id",
                    "label_de",
                    "label_en",
                    "archived_at",
                    "kind",
                    "parent_id",
                    "description_de",
                    "description_en",
                    "aliases",
                    "version",
                ]
            };
            Ok(Value::Array(
                rows.iter()
                    .map(|r| Value::Object(pick_fields(r, fields)))
                    .collect(),
            ))
        }
        _ => Err(400),
    }
}

pub async fn handle_organisation_directory(
    state: Arc<GatewayState>,
    request: Request<Incoming>,
) -> Response<Body> {
    let (token, args, headers) = match read_auth_json(&state, request).await {
        Ok(triple) => triple,
        Err(resp) => return resp,
    };
    respond_result(organisation_directory(&state, &token, &args).await, headers)
}

async fn organisation_directory(
    state: &GatewayState,
    token: &str,
    args: &Map<String, Value>,
) -> Result<Value, u16> {
    match args.get("p_lookup").and_then(Value::as_str) {
        Some("companies") => {
            let after = optional_uuid(args.get("after"))?;
            let active = args.get("active").and_then(Value::as_bool).unwrap_or(false);
            let cols = if active {
                "id,name"
            } else {
                "id,name,country,time_zone,industry,city,tags,archived_at"
            };
            let mut query = format!("select={cols}&order=id.asc&limit=250");
            if active {
                query.push_str("&archived_at=is.null");
            }
            if let Some(cursor) = after {
                query.push_str(&format!("&id=gt.{cursor}"));
            }
            let rows = state
                .caller_rest_get(token, "organisations", &query)
                .await?;
            let fields: &[&str] = if active {
                &["id", "name"]
            } else {
                &[
                    "id",
                    "name",
                    "country",
                    "time_zone",
                    "industry",
                    "city",
                    "tags",
                    "archived_at",
                ]
            };
            Ok(Value::Array(
                rows.iter()
                    .map(|r| Value::Object(pick_fields(r, fields)))
                    .collect(),
            ))
        }
        Some("zone") => {
            let company = require_uuid(args.get("company"))?;
            let query = format!("select=time_zone&id=eq.{company}&limit=1");
            let row = state
                .caller_rest_get_one(token, "organisations", &query)
                .await?;
            Ok(row
                .and_then(|r| r.get("time_zone").cloned())
                .unwrap_or(Value::Null))
        }
        Some("contacts") => {
            let company = require_uuid(args.get("company"))?;
            let after = optional_uuid(args.get("after"))?;
            let mut query = format!(
                "select=id,organisation_id,name,position,email,phone,notes,archived_at&organisation_id=eq.{company}&order=id.asc&limit=250"
            );
            if let Some(cursor) = after {
                query.push_str(&format!("&id=gt.{cursor}"));
            }
            let rows = state
                .caller_rest_get(token, "organisation_contacts", &query)
                .await?;
            Ok(Value::Array(
                rows.iter()
                    .map(|r| {
                        Value::Object(pick_fields(
                            r,
                            &[
                                "id",
                                "organisation_id",
                                "name",
                                "position",
                                "email",
                                "phone",
                                "notes",
                                "archived_at",
                            ],
                        ))
                    })
                    .collect(),
            ))
        }
        Some("notes") => {
            let company = require_uuid(args.get("company"))?;
            let query = format!("select=private_notes&organisation_id=eq.{company}&limit=1");
            let row = state
                .caller_rest_get_one(token, "organisation_private_details", &query)
                .await?;
            Ok(row
                .and_then(|r| r.get("private_notes").cloned())
                .filter(|v| !v.is_null())
                .unwrap_or_else(|| json!("")))
        }
        Some("memberships") => {
            let user = require_uuid(args.get("user"))?;
            let query = format!(
                "select=organisation_id&user_id=eq.{user}&removed_at=is.null&order=organisation_id.asc&limit=10000"
            );
            let rows = state
                .caller_rest_get(token, "client_organisation_memberships", &query)
                .await?;
            Ok(Value::Array(
                rows.iter()
                    .map(|r| Value::Object(pick_fields(r, &["organisation_id"])))
                    .collect(),
            ))
        }
        Some("intake") => {
            let user = require_uuid(args.get("user"))?;
            let query = format!(
                "select=organisations(id,name)&user_id=eq.{user}&removed_at=is.null&order=organisation_id.asc&limit=10000"
            );
            let rows = state
                .caller_rest_get(token, "client_organisation_memberships", &query)
                .await?;
            let mut out = Vec::new();
            for row in rows {
                if let Some(org) = row.get("organisations").filter(|v| v.is_object()) {
                    out.push(Value::Object(pick_fields(org, &["id", "name"])));
                }
            }
            Ok(Value::Array(out))
        }
        _ => Err(400),
    }
}

pub async fn handle_document_index(
    state: Arc<GatewayState>,
    request: Request<Incoming>,
) -> Response<Body> {
    let (token, args, headers) = match read_auth_json(&state, request).await {
        Ok(triple) => triple,
        Err(resp) => return resp,
    };
    respond_result(document_index(&state, &token, &args).await, headers)
}

const DOC_FIELDS: &[&str] = &[
    "id",
    "owner_id",
    "uploaded_by",
    "scope",
    "kind",
    "room_id",
    "job_id",
    "original_name",
    "mime_type",
    "status",
    "current_version_id",
    "size_bytes",
    "created_at",
    "deleted_at",
];

async fn document_index(
    state: &GatewayState,
    token: &str,
    args: &Map<String, Value>,
) -> Result<Value, u16> {
    match args.get("p_lookup").and_then(Value::as_str) {
        Some("page") => {
            let owner = optional_uuid(args.get("owner"))?;
            let kind = optional_str(args.get("kind"))?;
            if kind.is_some_and(|k| k.len() > 64) {
                return Err(400);
            }
            let job = optional_uuid(args.get("job"))?;
            let before_at = optional_timestamp(args.get("before_at"))?;
            let before_id = optional_uuid(args.get("before_id"))?;
            if before_at.is_some() != before_id.is_some() {
                return Err(400);
            }
            let mut query = format!(
                "select={}&deleted_at=is.null&order=created_at.desc,id.desc&limit=250",
                DOC_FIELDS.join(",")
            );
            if let Some(v) = owner {
                query.push_str(&format!("&owner_id=eq.{v}"));
            }
            if let Some(v) = kind {
                query.push_str(&format!("&kind=eq.{}", encode_query_value(v)));
            }
            if let Some(v) = job {
                query.push_str(&format!("&job_id=eq.{v}"));
            }
            if let (Some(at), Some(id)) = (before_at, before_id) {
                let enc = encode_query_value(&at);
                query.push_str(&format!(
                    "&or=(created_at.lt.{enc},and(created_at.eq.{enc},id.lt.{id}))"
                ));
            }
            let rows = state.caller_rest_get(token, "documents", &query).await?;
            Ok(Value::Array(
                rows.iter()
                    .map(|r| Value::Object(pick_fields(r, DOC_FIELDS)))
                    .collect(),
            ))
        }
        Some("documents") => {
            let ids = uuid_in_list(args.get("ids"))?;
            let query = format!(
                "select={}&deleted_at=is.null&id=in.({ids})",
                DOC_FIELDS.join(",")
            );
            let rows = state.caller_rest_get(token, "documents", &query).await?;
            Ok(Value::Array(
                rows.iter()
                    .map(|r| Value::Object(pick_fields(r, DOC_FIELDS)))
                    .collect(),
            ))
        }
        Some("versions") => {
            let document = require_uuid(args.get("document"))?;
            let version = optional_uuid(args.get("version"))?;
            let before = args.get("before").and_then(Value::as_i64);
            if version.is_some() && before.is_some() {
                return Err(400);
            }
            let mut query = format!(
                "select=id,version,status,created_at,original_name,sha256&document_id=eq.{document}&order=version.desc&limit=250"
            );
            if let Some(v) = version {
                query.push_str(&format!("&id=eq.{v}"));
            }
            if let Some(b) = before {
                query.push_str(&format!("&version=lt.{b}"));
            }
            let rows = state
                .caller_rest_get(token, "document_versions", &query)
                .await?;
            Ok(Value::Array(
                rows.iter()
                    .map(|r| {
                        Value::Object(pick_fields(
                            r,
                            &[
                                "id",
                                "version",
                                "status",
                                "created_at",
                                "original_name",
                                "sha256",
                            ],
                        ))
                    })
                    .collect(),
            ))
        }
        Some("pdfs") => {
            let ids = uuid_in_list(args.get("ids"))?;
            let query = format!(
                "select=id,document_id&id=in.({ids})&status=eq.clean&mime_type=eq.application%2Fpdf"
            );
            let rows = state
                .caller_rest_get(token, "document_versions", &query)
                .await?;
            Ok(Value::Array(
                rows.iter()
                    .map(|r| Value::Object(pick_fields(r, &["id", "document_id"])))
                    .collect(),
            ))
        }
        Some("job_pdf") => {
            let job = require_uuid(args.get("job"))?;
            let sha = require_sha256(args.get("sha256"))?;
            let query = format!(
                "select=id,document_id,documents!inner(job_id,deleted_at)&documents.job_id=eq.{job}&documents.deleted_at=is.null&sha256=eq.{sha}&status=eq.clean&mime_type=eq.application%2Fpdf&order=id.asc&limit=1"
            );
            let row = state
                .caller_rest_get_one(token, "document_versions", &query)
                .await?;
            Ok(row
                .map(|r| Value::Object(pick_fields(&r, &["id", "document_id"])))
                .unwrap_or(Value::Null))
        }
        Some("own_pdf") => {
            let owner = require_uuid(args.get("owner"))?;
            let sha = require_sha256(args.get("sha256"))?;
            let bytes = args.get("bytes").and_then(Value::as_i64).ok_or(400u16)?;
            if bytes < 1 {
                return Err(400);
            }
            let query = format!(
                "select=id,document_id,documents!inner(owner_id,deleted_at,size_bytes)&documents.owner_id=eq.{owner}&documents.deleted_at=is.null&documents.size_bytes=eq.{bytes}&sha256=eq.{sha}&status=eq.clean&mime_type=eq.application%2Fpdf&order=document_id.asc&limit=1"
            );
            let row = state
                .caller_rest_get_one(token, "document_versions", &query)
                .await?;
            Ok(row
                .and_then(|r| r.get("id").cloned())
                .unwrap_or(Value::Null))
        }
        Some("retry") => {
            let _owner = require_uuid(args.get("owner"))?;
            let _client = require_uuid(args.get("client"))?;
            let scope = args.get("scope").and_then(Value::as_str).ok_or(400u16)?;
            if !matches!(scope, "job_before" | "job_after") {
                return Err(400);
            }
            Ok(Value::Null)
        }
        _ => Err(400),
    }
}

pub async fn handle_personal_calendar_window(
    state: Arc<GatewayState>,
    request: Request<Incoming>,
) -> Response<Body> {
    let (token, args, headers) = match read_auth_json(&state, request).await {
        Ok(triple) => triple,
        Err(resp) => return resp,
    };
    respond_result(
        personal_calendar_window(&state, &token, &args).await,
        headers,
    )
}

async fn personal_calendar_window(
    state: &GatewayState,
    token: &str,
    args: &Map<String, Value>,
) -> Result<Value, u16> {
    let actor = require_uuid(args.get("p_actor"))?;
    let kind = args.get("p_kind").and_then(Value::as_str).ok_or(400u16)?;
    let from = require_timestamp(args.get("p_from"))?;
    let to = require_timestamp(args.get("p_to"))?;
    let after_at = optional_timestamp(args.get("p_after_at"))?;
    let after_id = optional_uuid(args.get("p_after_id"))?;
    if after_at.is_some() != after_id.is_some() {
        return Err(400);
    }
    let from_enc = encode_query_value(&from);
    let to_enc = encode_query_value(&to);
    let cursor = match (after_at, after_id) {
        (Some(at), Some(id)) => {
            let at_enc = encode_query_value(&at);
            format!("&or=(starts_at.gt.{at_enc},and(starts_at.eq.{at_enc},id.gt.{id}))")
        }
        _ => String::new(),
    };

    match kind {
        "personal" => {
            let fields = &[
                "id",
                "starts_at",
                "ends_at",
                "title",
                "user_id",
                "description",
                "meeting_url",
                "time_zone",
                "recurrence_series_id",
                "edit_version",
            ];
            let query = format!(
                "select={}&user_id=eq.{actor}&starts_at=lt.{to_enc}&ends_at=gt.{from_enc}{cursor}&order=starts_at.asc,id.asc&limit=251",
                fields.join(",")
            );
            let rows = state
                .caller_rest_get(token, "personal_events", &query)
                .await?;
            let has_more = rows.len() > 250;
            let items: Vec<Value> = rows
                .iter()
                .take(250)
                .map(|r| Value::Object(pick_fields(r, fields)))
                .collect();
            Ok(json!({ "items": items, "has_more": has_more }))
        }
        "assignments" => {
            let query = format!(
                "select=id,starts_at,ends_at,job_claims!inner(job_id,status,jobs(title,customer_name,course_run_id,course_runs(organisation_id,organisations(name),course_templates(title))))&lecturer_id=eq.{actor}&released_at=is.null&job_claims.status=eq.confirmed&starts_at=lt.{to_enc}&ends_at=gt.{from_enc}{cursor}&order=starts_at.asc,id.asc&limit=251"
            );
            let rows = state
                .caller_rest_get(token, "assignment_sessions", &query)
                .await?;
            let has_more = rows.len() > 250;
            let items: Vec<Value> = rows
                .iter()
                .take(250)
                .map(|r| {
                    let claim = r.get("job_claims");
                    let job = claim.and_then(|c| c.get("jobs"));
                    let course_run = job.and_then(|j| j.get("course_runs"));
                    let job_title = job
                        .and_then(|j| j.get("title"))
                        .and_then(Value::as_str)
                        .map(str::to_owned);
                    let template_title = course_run
                        .and_then(|cr| cr.get("course_templates"))
                        .and_then(|ct| ct.get("title"))
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned);
                    let title = template_title
                        .or(job_title)
                        .map_or(Value::Null, Value::String);
                    let job_id = claim
                        .and_then(|c| c.get("job_id"))
                        .cloned()
                        .unwrap_or(Value::Null);
                    let course_run_id = job
                        .and_then(|j| j.get("course_run_id"))
                        .cloned()
                        .unwrap_or(Value::Null);
                    let organisation_id = course_run
                        .and_then(|cr| cr.get("organisation_id"))
                        .cloned()
                        .unwrap_or(Value::Null);
                    let organisation_name = course_run
                        .and_then(|cr| cr.get("organisations"))
                        .and_then(|o| o.get("name"))
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                        .or_else(|| {
                            job.and_then(|j| j.get("customer_name"))
                                .and_then(Value::as_str)
                                .map(str::to_owned)
                        })
                        .map_or(Value::Null, Value::String);
                    json!({
                        "id": r.get("id").cloned().unwrap_or(Value::Null),
                        "starts_at": r.get("starts_at").cloned().unwrap_or(Value::Null),
                        "ends_at": r.get("ends_at").cloned().unwrap_or(Value::Null),
                        "job_claims": {
                            "job_id": job_id,
                            "title": title,
                            "course_run_id": course_run_id,
                            "organisation_id": organisation_id,
                            "organisation_name": organisation_name
                        }
                    })
                })
                .collect();
            Ok(json!({ "items": items, "has_more": has_more }))
        }
        _ => Err(400),
    }
}

pub async fn handle_course_library(
    state: Arc<GatewayState>,
    request: Request<Incoming>,
) -> Response<Body> {
    let (token, args, headers) = match read_auth_json(&state, request).await {
        Ok(triple) => triple,
        Err(resp) => return resp,
    };
    respond_result(course_library(&state, &token, &args).await, headers)
}

async fn course_library(
    state: &GatewayState,
    token: &str,
    args: &Map<String, Value>,
) -> Result<Value, u16> {
    match args.get("p_lookup").and_then(Value::as_str) {
        Some("runs") => course_library_runs(state, token, args).await,
        Some("codes") => {
            let after = optional_uuid(args.get("after"))?;
            let mut query = "select=id,code&order=id.asc&limit=250".to_owned();
            if let Some(cursor) = after {
                query.push_str(&format!("&id=gt.{cursor}"));
            }
            let rows = state
                .caller_rest_get(token, "building_blocks", &query)
                .await?;
            Ok(Value::Array(
                rows.iter()
                    .map(|r| Value::Object(pick_fields(r, &["id", "code"])))
                    .collect(),
            ))
        }
        Some("block") => {
            let block = require_uuid(args.get("block"))?;
            let query =
                format!("select=id,code,duration_days,duration_hours,notes&id=eq.{block}&limit=1");
            let Some(row) = state
                .caller_rest_get_one(token, "building_blocks", &query)
                .await?
            else {
                return Ok(Value::Null);
            };
            let src_query = format!(
                "select=id,file_name,sha256,page_count,content_pages,created_on,revision_on,is_primary&building_block_id=eq.{block}&order=is_primary.desc,revision_on.desc,id.asc&limit=500"
            );
            let sources = state
                .caller_rest_get(token, "building_block_sources", &src_query)
                .await?;
            let mut item = pick_fields(
                &row,
                &["id", "code", "duration_days", "duration_hours", "notes"],
            );
            item.insert(
                "building_block_sources".to_owned(),
                Value::Array(
                    sources
                        .iter()
                        .map(|s| {
                            Value::Object(pick_fields(
                                s,
                                &[
                                    "id",
                                    "file_name",
                                    "sha256",
                                    "page_count",
                                    "content_pages",
                                    "created_on",
                                    "revision_on",
                                    "is_primary",
                                ],
                            ))
                        })
                        .collect(),
                ),
            );
            Ok(Value::Object(item))
        }
        Some("reference") => {
            let template = require_uuid(args.get("template"))?;
            let query = format!(
                "select=building_block_id,building_block_source_id&id=eq.{template}&limit=1"
            );
            let row = state
                .caller_rest_get_one(token, "course_templates", &query)
                .await?;
            Ok(row
                .map(|r| {
                    Value::Object(pick_fields(
                        &r,
                        &["building_block_id", "building_block_source_id"],
                    ))
                })
                .unwrap_or(Value::Null))
        }
        Some("templates") => {
            let after = optional_uuid(args.get("after"))?;
            let company = optional_uuid(args.get("company"))?;
            let fields = &[
                "id",
                "title",
                "description",
                "syllabus",
                "prerequisites",
                "exam_required",
                "archived_at",
                "owner_organisation_id",
                "building_block_id",
                "building_block_source_id",
            ];
            let mut query = format!(
                "select={},course_template_topics(topic_id)&order=id.asc&limit=250",
                fields.join(",")
            );
            if let Some(c) = company {
                query.push_str(&format!("&owner_organisation_id=eq.{c}"));
            }
            if let Some(cursor) = after {
                query.push_str(&format!("&id=gt.{cursor}"));
            }
            let rows = state
                .caller_rest_get(token, "course_templates", &query)
                .await?;
            let mut out = Vec::with_capacity(rows.len());
            for row in rows {
                let mut item = pick_fields(&row, fields);
                let topics = row
                    .get("course_template_topics")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                item.insert("course_template_topics".to_owned(), Value::Array(topics));
                out.push(Value::Object(item));
            }
            Ok(Value::Array(out))
        }
        Some("linked") => {
            let template = require_uuid(args.get("template"))?;
            let before_at = optional_timestamp(args.get("before_at"))?;
            let before_id = optional_uuid(args.get("before_id"))?;
            if before_at.is_some() != before_id.is_some() {
                return Err(400);
            }
            let mut query = format!(
                "select=id,created_at,time_zone,course_sessions(starts_at)&template_id=eq.{template}&order=created_at.desc,id.desc&limit=50"
            );
            if let (Some(at), Some(id)) = (before_at, before_id) {
                let enc = encode_query_value(&at);
                query.push_str(&format!(
                    "&or=(created_at.lt.{enc},and(created_at.eq.{enc},id.lt.{id}))"
                ));
            }
            let rows = state.caller_rest_get(token, "course_runs", &query).await?;
            let mut out = Vec::with_capacity(rows.len());
            for row in rows {
                let mut item = pick_fields(&row, &["id", "created_at", "time_zone"]);
                let mut starts: Vec<String> = row
                    .get("course_sessions")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|s| {
                        s.get("starts_at")
                            .and_then(Value::as_str)
                            .map(str::to_owned)
                    })
                    .collect();
                starts.sort();
                let first: Vec<Value> = starts
                    .into_iter()
                    .take(1)
                    .map(|at| json!({ "starts_at": at }))
                    .collect();
                item.insert("course_sessions".to_owned(), Value::Array(first));
                out.push(Value::Object(item));
            }
            Ok(Value::Array(out))
        }
        _ => Err(400),
    }
}

async fn course_library_runs(
    state: &GatewayState,
    token: &str,
    args: &Map<String, Value>,
) -> Result<Value, u16> {
    let actor = require_uuid(args.get("actor"))?;
    let company = optional_uuid(args.get("company"))?;
    let run = optional_uuid(args.get("run"))?;
    let before_at = optional_timestamp(args.get("before_at"))?;
    let before_id = optional_uuid(args.get("before_id"))?;
    if before_at.is_some() != before_id.is_some() || (run.is_some() && before_at.is_some()) {
        return Err(400);
    }
    let assignments = args
        .get("assignments")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let own = args.get("own").and_then(Value::as_bool).unwrap_or(false);
    let internal = args
        .get("internal")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let run_fields = &[
        "id",
        "published",
        "own_lecturers_only",
        "archived_at",
        "created_at",
        "template_id",
        "organisation_id",
        "time_zone",
        "delivery_type",
        "venue",
        "teaching_language",
        "creation_origin",
    ];
    let mut query = format!(
        "select={},course_sessions(id,starts_at,ends_at),jobs(id,title,status,company_internal,claim_deadline,capacity,job_sessions(starts_at),job_claims(lecturer_id,status,profiles(display_name)))&order=created_at.desc,id.asc&limit=50",
        run_fields.join(",")
    );
    if let Some(r) = run {
        query.push_str(&format!("&id=eq.{r}"));
    }
    if let Some(c) = company {
        query.push_str(&format!("&organisation_id=eq.{c}"));
    }
    if let (Some(at), Some(id)) = (before_at, before_id) {
        let enc = encode_query_value(&at);
        query.push_str(&format!(
            "&or=(created_at.lt.{enc},and(created_at.eq.{enc},id.gt.{id}))"
        ));
    }
    let rows = state.caller_rest_get(token, "course_runs", &query).await?;
    let mut out = Vec::new();
    for row in rows {
        let mut item = pick_fields(&row, run_fields);
        let sessions = row
            .get("course_sessions")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let raw_jobs = row
            .get("jobs")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut jobs = Vec::new();
        let mut has_internal_mine = false;
        for job in raw_jobs {
            let is_internal = job
                .get("company_internal")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let claims = job
                .get("job_claims")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let confirmed_claims: Vec<Value> = claims
                .into_iter()
                .filter(|c| c.get("status").and_then(Value::as_str) == Some("confirmed"))
                .collect();
            let mine = confirmed_claims.iter().any(|c| {
                c.get("lecturer_id")
                    .and_then(Value::as_str)
                    .is_some_and(|id| id.eq_ignore_ascii_case(&actor))
            });
            if is_internal && mine {
                has_internal_mine = true;
            }
            let mut starts: Vec<String> = job
                .get("job_sessions")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|s| {
                    s.get("starts_at")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                })
                .collect();
            starts.sort();
            let first_session: Vec<Value> = starts
                .into_iter()
                .take(1)
                .map(|at| json!({ "starts_at": at }))
                .collect();
            let mut j = pick_fields(
                &job,
                &[
                    "id",
                    "title",
                    "status",
                    "company_internal",
                    "claim_deadline",
                ],
            );
            j.insert("first_session".to_owned(), Value::Array(first_session));
            if assignments {
                j.insert(
                    "capacity".to_owned(),
                    job.get("capacity").cloned().unwrap_or(Value::Null),
                );
                let formatted: Vec<Value> = confirmed_claims
                    .into_iter()
                    .map(|c| {
                        json!({
                            "lecturer_id": c.get("lecturer_id").cloned().unwrap_or(Value::Null),
                            "profiles": c.get("profiles").cloned().unwrap_or(Value::Null),
                            "status": "confirmed"
                        })
                    })
                    .collect();
                j.insert("job_claims".to_owned(), Value::Array(formatted));
            } else if own {
                let own_claim = if mine {
                    json!([{ "lecturer_id": actor }])
                } else {
                    json!([])
                };
                j.insert("own_claim".to_owned(), own_claim);
            }
            jobs.push(Value::Object(j));
        }
        if internal && !has_internal_mine {
            continue;
        }
        item.insert("course_sessions".to_owned(), Value::Array(sessions));
        item.insert("jobs".to_owned(), Value::Array(jobs));
        out.push(Value::Object(item));
    }
    Ok(Value::Array(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_query_values_and_validates_identifiers() {
        assert_eq!(
            encode_query_value("2026-12-21T10:00:00+00:00"),
            "2026-12-21T10%3A00%3A00%2B00%3A00"
        );
        assert!(is_valid_timestamp("2026-12-21T10:00:00.123456Z"));
        assert!(!is_valid_timestamp("2026-12-21;drop table"));
        assert_eq!(
            require_uuid(Some(&json!("12345678-1234-1234-1234-1234567890AB"))).unwrap(),
            "12345678-1234-1234-1234-1234567890ab"
        );
        assert_eq!(require_uuid(Some(&json!("not-a-uuid"))), Err(400));
        assert_eq!(
            uuid_in_list(Some(&json!(["12345678-1234-1234-1234-1234567890ab"]))),
            Ok("12345678-1234-1234-1234-1234567890ab".to_owned())
        );
        assert_eq!(uuid_in_list(Some(&json!([]))), Err(400));
        assert_eq!(
            require_sha256(Some(&json!(
                "0123456789abcdef0123456789abcdef0123456789abcdef0123456789ABCDEF"
            )))
            .unwrap()
            .len(),
            64
        );
        assert_eq!(require_sha256(Some(&json!("short"))), Err(400));
    }

    #[test]
    fn pick_fields_fills_missing_with_null() {
        let row = json!({ "id": "abc", "name": "Test", "extra": "hidden" });
        let picked = pick_fields(&row, &["id", "name", "missing"]);
        assert_eq!(
            Value::Object(picked),
            json!({ "id": "abc", "name": "Test", "missing": null })
        );
    }

    #[test]
    fn portal_bootstrap_payload_matches_expected_shape() {
        let payload = build_portal_bootstrap_payload(
            json!(["courses.manage"]),
            json!({ "edition": "internal", "lms_available": true }),
            json!(["lecturer"]),
            Value::Null,
            Value::Null,
        );
        assert_eq!(
            payload,
            json!({
                "access": true,
                "permissions": ["courses.manage"],
                "capabilities": { "edition": "internal", "lms_available": true },
                "directory": ["lecturer"],
                "preferences": null,
                "avatar": null,
            })
        );
    }
}
