//! Loopback and Unix-socket gateway serving `/functions/v1/*` directly from
//! `luminovia_backend` and proxying Supabase Auth, REST, Storage, and Realtime
//! traffic to the upstream local/candidate stack.
//!
//! Compiles under `--features finance-db` without requiring `calendar-api`.

mod accounts;
mod auth_login;
mod calendar;
mod calendar_runs;
mod comments;
mod deletions;
mod documents;
mod files;
mod integrations;
mod invitations;
mod mail_enquiries;
mod portal_api;
mod proxy;
mod reader_bridge;

use axum::{
    body::Body,
    http::{HeaderMap, HeaderValue, Method, Request, Response, StatusCode, header},
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use hyper::body::Incoming;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use reqwest::{Client, Url};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::io;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;
use tokio::net::TcpListener;
use zeroize::Zeroizing;

pub const MAX_BEARER_TOKEN: usize = 16 * 1024;
const USAGE: &str = "Usage: luminovia-ops --local-gateway (--listen ADDR | --unix-socket PATH) --upstream URL [--db-socket DIR --db-user USER --db-name DB --db-password-file FILE]";

pub struct GatewayState {
    pub http: Client,
    pub upstream: Url,
    pub service_key: Zeroizing<String>,
    pub anon_key: String,
    pub allowed_origins: BTreeSet<String>,
    pub primary_origin: String,
    pub mailpit_url: Option<String>,
    pub clamav_addr: Option<String>,
    pub enquiry_config: Option<luminovia_backend::website_enquiry_http::Configuration>,
    pub local_reset_supervisor: Option<String>,
    pub local_reset_starting: Arc<std::sync::atomic::AtomicBool>,
}

impl GatewayState {
    pub fn upstream_url(&self, path: &str, query: Option<&str>) -> Result<Url, ()> {
        let mut url = self.upstream.clone();
        url.set_path(path);
        url.set_query(query.filter(|q| !q.is_empty()));
        Ok(url)
    }

    /// Invokes a PostgREST RPC strictly under the caller's bearer token.
    pub async fn caller_rpc(
        &self,
        bearer: &str,
        operation: &str,
        args: &Value,
    ) -> Result<(u16, Value), u16> {
        let payload = serde_json::to_vec(args).map_err(|_| 400u16)?;
        let (status, _, bytes) = self
            .caller_rpc_raw(bearer, operation, payload.into())
            .await?;
        if status == 204 || bytes.is_empty() {
            return Ok((status, Value::Null));
        }
        let parsed = serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null);
        Ok((status, parsed))
    }

    pub async fn caller_rpc_raw(
        &self,
        bearer: &str,
        operation: &str,
        body: bytes::Bytes,
    ) -> Result<(u16, HeaderMap, bytes::Bytes), u16> {
        if !valid_bearer_token(bearer)
            || operation.is_empty()
            || !operation
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        {
            return Err(401);
        }
        let url = self
            .upstream_url(&format!("/rest/v1/rpc/{operation}"), None)
            .map_err(|_| 503u16)?;
        let resp = self
            .http
            .post(url)
            .timeout(Duration::from_secs(15))
            .header("apikey", &self.anon_key)
            .header(header::AUTHORIZATION, format!("Bearer {bearer}"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(body)
            .send()
            .await
            .map_err(|_| 503u16)?;
        let status = resp.status().as_u16();
        let headers = resp.headers().clone();
        let bytes = resp.bytes().await.map_err(|_| 503u16)?;
        Ok((status, headers, bytes))
    }

    pub async fn caller_rpc_ok(
        &self,
        bearer: &str,
        operation: &str,
        args: &Value,
    ) -> Result<Value, u16> {
        let (status, value) = self.caller_rpc(bearer, operation, args).await?;
        if (200..300).contains(&status) {
            return Ok(value);
        }
        let code = value.get("code").and_then(Value::as_str);
        if status == 409 || matches!(code, Some("PT409" | "23505" | "40001")) {
            return Err(409);
        }
        if status == 429 || code == Some("PT429") {
            return Err(429);
        }
        if matches!(status, 400 | 401 | 403 | 404 | 422) {
            return Err(status);
        }
        Err(503)
    }

    /// Invokes a PostgREST RPC under the service-role credential.
    pub async fn service_rpc(&self, operation: &str, args: &Value) -> Result<(u16, Value), u16> {
        let payload = serde_json::to_vec(args).map_err(|_| 400u16)?;
        let (status, _, bytes) = self.service_rpc_raw(operation, payload.into()).await?;
        if status == 204 || bytes.is_empty() {
            return Ok((status, Value::Null));
        }
        let parsed = serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null);
        Ok((status, parsed))
    }

    pub async fn service_rpc_raw(
        &self,
        operation: &str,
        body: bytes::Bytes,
    ) -> Result<(u16, HeaderMap, bytes::Bytes), u16> {
        if operation.is_empty()
            || !operation
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        {
            return Err(400);
        }
        let url = self
            .upstream_url(&format!("/rest/v1/rpc/{operation}"), None)
            .map_err(|_| 503u16)?;
        let resp = self
            .http
            .post(url)
            .timeout(Duration::from_secs(15))
            .header("apikey", self.service_key.as_str())
            .header(
                header::AUTHORIZATION,
                format!("Bearer {}", self.service_key.as_str()),
            )
            .header(header::CONTENT_TYPE, "application/json")
            .body(body)
            .send()
            .await
            .map_err(|_| 503u16)?;
        let status = resp.status().as_u16();
        let headers = resp.headers().clone();
        let bytes = resp.bytes().await.map_err(|_| 503u16)?;
        Ok((status, headers, bytes))
    }

    pub async fn service_rpc_ok(&self, operation: &str, args: &Value) -> Result<Value, u16> {
        let (status, value) = self.service_rpc(operation, args).await?;
        if (200..300).contains(&status) {
            return Ok(value);
        }
        let code = value.get("code").and_then(Value::as_str);
        if status == 409 || matches!(code, Some("PT409" | "23505" | "40001")) {
            return Err(409);
        }
        if status == 429 || code == Some("PT429") {
            return Err(429);
        }
        if matches!(status, 400 | 401 | 403 | 404 | 422) {
            return Err(status);
        }
        Err(503)
    }

    fn valid_rest_table(table: &str) -> bool {
        !table.is_empty()
            && table
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    }

    /// Reads at most one row from a PostgREST table under the caller's bearer token.
    pub async fn caller_rest_get_one(
        &self,
        bearer: &str,
        table: &str,
        query: &str,
    ) -> Result<Option<Value>, u16> {
        if !valid_bearer_token(bearer) || !Self::valid_rest_table(table) {
            return Err(400);
        }
        let url = self
            .upstream_url(&format!("/rest/v1/{table}"), Some(query))
            .map_err(|_| 503u16)?;
        let resp = self
            .http
            .get(url)
            .timeout(Duration::from_secs(15))
            .header("apikey", &self.anon_key)
            .header(header::AUTHORIZATION, format!("Bearer {bearer}"))
            .send()
            .await
            .map_err(|_| 503u16)?;
        let status = resp.status().as_u16();
        let bytes = resp.bytes().await.map_err(|_| 503u16)?;
        if !(200..300).contains(&status) {
            return Err(
                if matches!(status, 400 | 401 | 403 | 404 | 406 | 409 | 422) {
                    status
                } else {
                    503
                },
            );
        }
        let parsed = serde_json::from_slice::<Value>(&bytes).map_err(|_| 503u16)?;
        Ok(parsed.as_array().and_then(|rows| rows.first().cloned()))
    }

    /// Reads an array of rows from a PostgREST table under the caller's bearer token.
    pub async fn caller_rest_get(
        &self,
        bearer: &str,
        table: &str,
        query: &str,
    ) -> Result<Vec<Value>, u16> {
        if !valid_bearer_token(bearer) || !Self::valid_rest_table(table) {
            return Err(400);
        }
        let url = self
            .upstream_url(&format!("/rest/v1/{table}"), Some(query))
            .map_err(|_| 503u16)?;
        let resp = self
            .http
            .get(url)
            .timeout(Duration::from_secs(15))
            .header("apikey", &self.anon_key)
            .header(header::AUTHORIZATION, format!("Bearer {bearer}"))
            .send()
            .await
            .map_err(|_| 503u16)?;
        let status = resp.status().as_u16();
        let bytes = resp.bytes().await.map_err(|_| 503u16)?;
        if !(200..300).contains(&status) {
            return Err(
                if matches!(status, 400 | 401 | 403 | 404 | 406 | 409 | 422) {
                    status
                } else {
                    503
                },
            );
        }
        let parsed = serde_json::from_slice::<Value>(&bytes).map_err(|_| 503u16)?;
        parsed.as_array().cloned().ok_or(503)
    }

    /// Invokes a PostgREST RPC using the anonymous key (only for reviewed bootstrap reads).
    pub async fn anon_rpc(&self, operation: &str, args: &Value) -> Result<(u16, Value), u16> {
        let payload = serde_json::to_vec(args).map_err(|_| 400u16)?;
        let url = self
            .upstream_url(&format!("/rest/v1/rpc/{operation}"), None)
            .map_err(|_| 503u16)?;
        let resp = self
            .http
            .post(url)
            .timeout(Duration::from_secs(15))
            .header("apikey", &self.anon_key)
            .header(header::AUTHORIZATION, format!("Bearer {}", self.anon_key))
            .header(header::CONTENT_TYPE, "application/json")
            .body(payload)
            .send()
            .await
            .map_err(|_| 503u16)?;
        let status = resp.status().as_u16();
        let bytes = resp.bytes().await.map_err(|_| 503u16)?;
        if status == 204 || bytes.is_empty() {
            return Ok((status, Value::Null));
        }
        let parsed = serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null);
        Ok((status, parsed))
    }

    /// Reads at most one row from a PostgREST table using the service-role credential.
    pub async fn service_rest_get_one(
        &self,
        table: &str,
        query: &str,
    ) -> Result<Option<Value>, u16> {
        if !Self::valid_rest_table(table) {
            return Err(400);
        }
        let url = self
            .upstream_url(&format!("/rest/v1/{table}"), Some(query))
            .map_err(|_| 503u16)?;
        let resp = self
            .http
            .get(url)
            .timeout(Duration::from_secs(15))
            .header("apikey", self.service_key.as_str())
            .header(
                header::AUTHORIZATION,
                format!("Bearer {}", self.service_key.as_str()),
            )
            .send()
            .await
            .map_err(|_| 503u16)?;
        let status = resp.status().as_u16();
        let bytes = resp.bytes().await.map_err(|_| 503u16)?;
        if !(200..300).contains(&status) {
            return Err(
                if matches!(status, 400 | 401 | 403 | 404 | 406 | 409 | 422) {
                    status
                } else {
                    503
                },
            );
        }
        let parsed = serde_json::from_slice::<Value>(&bytes).map_err(|_| 503u16)?;
        Ok(parsed.as_array().and_then(|rows| rows.first().cloned()))
    }

    /// Inserts a row into a PostgREST table using the service-role credential.
    pub async fn service_rest_insert(&self, table: &str, row: &Value) -> Result<(), u16> {
        if !Self::valid_rest_table(table) {
            return Err(400);
        }
        let url = self
            .upstream_url(&format!("/rest/v1/{table}"), None)
            .map_err(|_| 503u16)?;
        let resp = self
            .http
            .post(url)
            .timeout(Duration::from_secs(15))
            .header("apikey", self.service_key.as_str())
            .header(
                header::AUTHORIZATION,
                format!("Bearer {}", self.service_key.as_str()),
            )
            .header("Prefer", "return=minimal")
            .json(row)
            .send()
            .await
            .map_err(|_| 503u16)?;
        let status = resp.status().as_u16();
        if (200..300).contains(&status) {
            Ok(())
        } else {
            Err(if matches!(status, 400 | 401 | 403 | 404 | 409 | 422) {
                status
            } else {
                503
            })
        }
    }

    /// Delegates file/upload/download service RPCs directly to the 784-migration
    /// `public.*` PostgREST functions (storage-only `private.*_worker_*` views are
    /// absent on standard local and candidate Supabase stacks).
    pub async fn file_worker_call(&self, name: &str, args: &Value) -> Result<Value, u16> {
        self.service_rpc_ok(name, args).await
    }

    /// Resolves the authenticated caller's UUID via GoTrue `/auth/v1/user` and
    /// confirms active portal access via the zero-arg `public.portal_access()` RPC.
    pub async fn authenticate(&self, bearer: &str) -> Result<Option<String>, ()> {
        if !valid_bearer_token(bearer) {
            return Ok(None);
        }
        let user_url = self.upstream_url("/auth/v1/user", None)?;
        let resp = self
            .http
            .get(user_url)
            .timeout(Duration::from_secs(10))
            .header("apikey", &self.anon_key)
            .header(header::AUTHORIZATION, format!("Bearer {bearer}"))
            .send()
            .await
            .map_err(|_| ())?;
        let status = resp.status().as_u16();
        if matches!(status, 401 | 403) {
            return Ok(None);
        }
        if !(200..300).contains(&status) {
            return Err(());
        }
        let payload: Value = resp.json().await.map_err(|_| ())?;
        let Some(user_id) = payload
            .get("id")
            .and_then(Value::as_str)
            .filter(|s| is_uuid(s))
        else {
            return Ok(None);
        };
        match self.caller_rpc(bearer, "portal_access", &json!({})).await {
            Ok((200..=299, Value::Bool(true))) => Ok(Some(user_id.to_ascii_lowercase())),
            Ok((200..=299, _)) | Ok((401 | 403, _)) | Err(401 | 403) => Ok(None),
            Ok(_) | Err(_) => Err(()),
        }
    }

    pub fn is_origin_allowed(&self, origin: &str) -> bool {
        self.allowed_origins.contains(origin)
    }

    /// Validates an optional or required `Origin` header against configured origins.
    pub fn check_origin(&self, headers: &HeaderMap, required: bool) -> Result<Option<String>, ()> {
        let mut values = headers.get_all(header::ORIGIN).iter();
        let Some(first) = values.next() else {
            return if required { Err(()) } else { Ok(None) };
        };
        if values.next().is_some() {
            return Err(());
        }
        let text = first.to_str().map_err(|_| ())?;
        if self.is_origin_allowed(text) {
            Ok(Some(text.to_owned()))
        } else {
            Err(())
        }
    }

    pub async fn is_internal_installation(&self) -> bool {
        let edition = self
            .service_rpc_ok("installation_capabilities", &json!({}))
            .await
            .ok()
            .and_then(|v| v.get("edition").and_then(Value::as_str).map(str::to_owned));
        edition.as_deref().is_none_or(|e| e == "internal")
    }
}

pub fn single_header<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let mut values = headers.get_all(name).iter();
    let value = values.next()?;
    if values.next().is_some() {
        return None;
    }
    value.to_str().ok()
}

pub fn invalid_transport_headers(headers: &HeaderMap) -> bool {
    [
        header::ORIGIN,
        header::AUTHORIZATION,
        header::CONTENT_TYPE,
        header::CONTENT_ENCODING,
    ]
    .iter()
    .any(|name| headers.get_all(name).iter().nth(1).is_some())
        || headers.contains_key(header::CONTENT_ENCODING)
}

pub fn is_json_content_type(headers: &HeaderMap) -> bool {
    single_header(headers, header::CONTENT_TYPE.as_str())
        .and_then(|value| value.split(';').next().map(str::trim))
        .is_some_and(|value| value.eq_ignore_ascii_case("application/json"))
}

pub fn valid_bearer_token(value: &str) -> bool {
    luminovia_backend::bearer::is_valid_token(value)
        && value.len() <= MAX_BEARER_TOKEN
        && !value.starts_with("sb_secret_")
}

pub fn bearer_token(headers: &HeaderMap) -> Option<&str> {
    single_header(headers, header::AUTHORIZATION.as_str())
        .and_then(luminovia_backend::bearer::bearer_token)
        .filter(|value| valid_bearer_token(value))
}

pub fn is_uuid(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(index, byte)| match index {
            8 | 13 | 18 | 23 => byte == b'-',
            _ => byte.is_ascii_hexdigit(),
        })
}

pub fn decode_jwt_sub(token: &str) -> Option<String> {
    let payload = token.split('.').nth(1)?;
    let bytes = URL_SAFE_NO_PAD.decode(payload).ok()?;
    let val: Value = serde_json::from_slice(&bytes).ok()?;
    val.get("sub").and_then(Value::as_str).map(str::to_owned)
}

pub fn cors_headers(
    origin: &str,
    methods: &'static str,
    expose_headers: Option<&'static str>,
) -> HeaderMap {
    let mut headers = HeaderMap::new();
    if let Ok(value) = HeaderValue::from_str(origin) {
        headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, value);
    }
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_HEADERS,
        HeaderValue::from_static("authorization,apikey,content-type,x-client-info"),
    );
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_METHODS,
        HeaderValue::from_static(methods),
    );
    headers.insert(
        header::ACCESS_CONTROL_MAX_AGE,
        HeaderValue::from_static("600"),
    );
    if let Some(expose) = expose_headers {
        headers.insert(
            header::ACCESS_CONTROL_EXPOSE_HEADERS,
            HeaderValue::from_static(expose),
        );
    }
    headers.insert(header::VARY, HeaderValue::from_static("Origin"));
    headers
}

pub fn secure_headers(headers: &mut HeaderMap, origin: Option<&str>) {
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("no-store, private"),
    );
    headers.insert(header::PRAGMA, HeaderValue::from_static("no-cache"));
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers
        .entry(header::VARY)
        .or_insert_with(|| HeaderValue::from_static("Origin"));
    if let Some(origin) = origin.and_then(|value| HeaderValue::from_str(value).ok()) {
        headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, origin);
    }
}

pub fn json_response(status: StatusCode, value: &Value, mut headers: HeaderMap) -> Response<Body> {
    let bytes = serde_json::to_vec(value)
        .unwrap_or_else(|_| b"{\"error\":\"service_unavailable\"}".to_vec());
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json; charset=utf-8"),
    );
    secure_headers(&mut headers, None);
    let mut resp = Response::new(Body::from(bytes));
    *resp.status_mut() = status;
    *resp.headers_mut() = headers;
    resp
}

pub fn empty_response(status: StatusCode, mut headers: HeaderMap) -> Response<Body> {
    secure_headers(&mut headers, None);
    let mut resp = Response::new(Body::empty());
    *resp.status_mut() = status;
    *resp.headers_mut() = headers;
    resp
}

pub fn error_response(status: StatusCode, code: &str, headers: HeaderMap) -> Response<Body> {
    json_response(status, &json!({ "error": code }), headers)
}

async fn dispatch_request(state: Arc<GatewayState>, request: Request<Incoming>) -> Response<Body> {
    let path = request.uri().path().to_owned();
    if path == "/health/live" {
        if matches!(*request.method(), Method::GET | Method::HEAD) {
            let mut resp = Response::new(if *request.method() == Method::HEAD {
                Body::empty()
            } else {
                Body::from("ok\n")
            });
            *resp.status_mut() = StatusCode::OK;
            resp.headers_mut()
                .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            resp.headers_mut().insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/plain; charset=utf-8"),
            );
            return resp;
        }
        let mut h = HeaderMap::new();
        h.insert(header::ALLOW, HeaderValue::from_static("GET, HEAD"));
        return error_response(StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed", h);
    }

    if path == "/functions/v1/human-recovery" {
        return auth_login::handle_recovery().await;
    }
    if path == "/functions/v1/human-login" {
        return auth_login::handle_login(state, request).await;
    }
    if path == "/functions/v1/files" {
        return files::handle(state, request).await;
    }
    if path == "/functions/v1/course-documents" {
        return documents::handle(state, request).await;
    }
    if path == "/functions/v1/calendar-feed" {
        return calendar::handle(state, request).await;
    }
    if path == "/functions/v1/invite-lecturer" {
        return invitations::handle_invite_lecturer(state, request).await;
    }
    if path == "/functions/v1/accounts/openapi.json" {
        return accounts::handle_openapi(state, request).await;
    }
    if path.starts_with("/functions/v1/accounts/v1/deletions/")
        || path == "/functions/v1/accounts/v1/deletions"
    {
        return deletions::handle(state, request).await;
    }
    if path.starts_with("/functions/v1/accounts/v1/") {
        if invitations::is_account_invite_route(request.method(), &path) {
            return invitations::handle_account_route(state, request).await;
        }
        return accounts::handle(state, request).await;
    }
    if path.starts_with("/functions/v1/portal-api/v1/") {
        return portal_api::handle(state, request).await;
    }
    if path == "/functions/v1/company-integration"
        || path == "/functions/v1/company-integration/enrolments"
        || path == "/functions/v1/company-integration/participation"
    {
        return integrations::handle_company(state, request).await;
    }
    if path == "/functions/v1/learning-lti" || path.starts_with("/functions/v1/learning-lti/") {
        return integrations::handle_lti(state, request).await;
    }
    if path == "/functions/v1/mail-admin" {
        return mail_enquiries::handle_mail_admin(state, request).await;
    }
    if path == "/functions/v1/website-enquiries" {
        return mail_enquiries::handle_website_enquiries(state, request).await;
    }
    if path == "/__portal/local-reset" {
        return handle_local_reset(state, request).await;
    }
    if path == "/functions/v1" || path.starts_with("/functions/v1/") {
        return error_response(StatusCode::NOT_FOUND, "not_found", HeaderMap::new());
    }
    if path == "/rest/v1/rpc/calendar_course_runs" {
        return calendar_runs::handle(state, request).await;
    }
    if *request.method() == Method::POST {
        match path.as_str() {
            "/rest/v1/rpc/add_resource_comment" | "/rest/v1/rpc/edit_resource_comment" => {
                return comments::handle_write(state, request).await;
            }
            "/rest/v1/rpc/resource_comments" => {
                return comments::handle_list(state, request).await;
            }
            "/rest/v1/rpc/installation_capabilities" => {
                return reader_bridge::handle_installation_capabilities(state, request).await;
            }
            "/rest/v1/rpc/session_directory" => {
                return reader_bridge::handle_session_directory(state, request).await;
            }
            "/rest/v1/rpc/organisation_directory" => {
                return reader_bridge::handle_organisation_directory(state, request).await;
            }
            "/rest/v1/rpc/document_index" => {
                return reader_bridge::handle_document_index(state, request).await;
            }
            "/rest/v1/rpc/course_library" => {
                return reader_bridge::handle_course_library(state, request).await;
            }
            "/rest/v1/rpc/personal_calendar_window" => {
                return reader_bridge::handle_personal_calendar_window(state, request).await;
            }
            _ => {}
        }
    }
    proxy::handle(state, request).await
}

async fn handle_local_reset(
    state: Arc<GatewayState>,
    request: Request<Incoming>,
) -> Response<Body> {
    use super::{admin_reset, local_ops};
    use http_body_util::{BodyExt, Limited};
    use std::sync::atomic::Ordering;

    let mut headers = HeaderMap::new();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    let unavailable = |headers: HeaderMap| {
        json_response(
            StatusCode::FORBIDDEN,
            &json!({"error": "unavailable"}),
            headers,
        )
    };
    let Some(supervisor) = state.local_reset_supervisor.as_deref() else {
        return unavailable(headers);
    };
    let Ok(checkout) = std::env::current_dir() else {
        return unavailable(headers);
    };
    let Ok(config) = local_ops::local_reset_target(&checkout) else {
        return unavailable(headers);
    };
    let Ok(site_url) = Url::parse(&config.site) else {
        return unavailable(headers);
    };
    let expected_host = site_url.authority();
    let expected_origin = site_url.origin().ascii_serialization();
    let owns_instance = |cfg_id: &str| {
        local_ops::read_state(&checkout).is_some_and(|rt| {
            rt.session.as_deref() == Some(supervisor)
                && rt.project_id.as_deref() == Some(cfg_id)
                && rt.phase.as_deref() == Some("ready")
                && local_ops::process_is_ours(&rt, &checkout)
        })
    };
    let host_ok = request
        .headers()
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        == Some(expected_host);
    let cross_site = request
        .headers()
        .get("sec-fetch-site")
        .and_then(|v| v.to_str().ok())
        == Some("cross-site");
    if !host_ok || cross_site || !owns_instance(&config.id) {
        return unavailable(headers);
    }

    if *request.method() == Method::GET {
        return json_response(StatusCode::OK, &json!({"project": config.id}), headers);
    }
    if *request.method() != Method::POST {
        return unavailable(headers);
    }
    let origin_ok = request
        .headers()
        .get(header::ORIGIN)
        .and_then(|v| v.to_str().ok())
        == Some(expected_origin.as_str());
    let content_type_ok = request
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        == Some("application/json");
    if !origin_ok || !content_type_ok {
        return unavailable(headers);
    }
    let Some(token) = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(admin_reset::extract_bearer_token)
        .map(str::to_owned)
    else {
        return json_response(
            StatusCode::UNAUTHORIZED,
            &json!({"error": "denied"}),
            headers,
        );
    };
    if local_ops::read_local_reset_receipt(&checkout, &config.id).as_deref() == Some("running")
        || state.local_reset_starting.swap(true, Ordering::AcqRel)
    {
        return json_response(
            StatusCode::CONFLICT,
            &json!({"error": "in_progress"}),
            headers,
        );
    }
    struct StartingGuard {
        flag: Arc<std::sync::atomic::AtomicBool>,
        keep: bool,
    }
    impl Drop for StartingGuard {
        fn drop(&mut self) {
            if !self.keep {
                self.flag.store(false, Ordering::Release);
            }
        }
    }
    let mut guard = StartingGuard {
        flag: Arc::clone(&state.local_reset_starting),
        keep: false,
    };

    let raw = match Limited::new(request.into_body(), 4096).collect().await {
        Ok(c) => c.to_bytes(),
        Err(_) => {
            return json_response(
                StatusCode::BAD_REQUEST,
                &json!({"error": "invalid_confirmation"}),
                headers,
            );
        }
    };
    let Some(body) = admin_reset::parse_reset_body(&raw) else {
        return json_response(
            StatusCode::BAD_REQUEST,
            &json!({"error": "invalid_confirmation"}),
            headers,
        );
    };
    match admin_reset::authorize_reset_live(
        state.upstream.as_str().trim_end_matches('/'),
        &state.anon_key,
        &token,
        &body.password,
    )
    .await
    {
        Ok(true) => {}
        Ok(false) => {
            return json_response(StatusCode::FORBIDDEN, &json!({"error": "denied"}), headers);
        }
        Err(_) => {
            return json_response(
                StatusCode::SERVICE_UNAVAILABLE,
                &json!({"error": "unavailable"}),
                headers,
            );
        }
    }
    if !owns_instance(&config.id)
        || local_ops::local_reset_target(&checkout)
            .map(|c| c.id)
            .ok()
            .as_deref()
            != Some(config.id.as_str())
    {
        return json_response(
            StatusCode::CONFLICT,
            &json!({"error": "unavailable"}),
            headers,
        );
    }

    let Ok(exe) = std::env::current_exe() else {
        return json_response(
            StatusCode::SERVICE_UNAVAILABLE,
            &json!({"error": "unavailable"}),
            headers,
        );
    };
    let Ok(receipt_id) = luminovia_backend::identifiers::random_uuid_v4() else {
        return json_response(
            StatusCode::SERVICE_UNAVAILABLE,
            &json!({"error": "unavailable"}),
            headers,
        );
    };
    let mut cmd = tokio::process::Command::new(exe);
    cmd.args(["--admin-local-reset", "worker", &config.id, &receipt_id])
        .current_dir(&checkout)
        .env_clear()
        .envs(local_ops::clean_environment())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(unix)]
    cmd.process_group(0);
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(_) => {
            return json_response(
                StatusCode::SERVICE_UNAVAILABLE,
                &json!({"error": "unavailable"}),
                headers,
            );
        }
    };
    guard.keep = true;
    let flag = Arc::clone(&state.local_reset_starting);
    tokio::spawn(async move {
        let _ = child.wait().await;
        flag.store(false, Ordering::Release);
    });
    json_response(
        StatusCode::ACCEPTED,
        &json!({"receipt": receipt_id}),
        headers,
    )
}

struct CliArgs {
    listen: Option<SocketAddr>,
    unix_socket: Option<PathBuf>,
    upstream: Url,
}

fn parse_args(args: &[String]) -> Result<CliArgs, String> {
    let mut listen = None;
    let mut unix_socket = None;
    let mut upstream = None;

    let mut i = 0;
    while i < args.len() {
        let flag = args[i].as_str();
        let next = |idx: &mut usize| -> Result<String, String> {
            *idx += 1;
            args.get(*idx)
                .cloned()
                .ok_or_else(|| format!("missing value for {flag}"))
        };
        match flag {
            "--listen" => {
                let addr: SocketAddr = next(&mut i)?
                    .parse()
                    .map_err(|_| "invalid --listen socket address".to_owned())?;
                if !addr.ip().is_loopback() || addr.port() == 0 {
                    return Err("--listen must be a loopback IP with nonzero port".to_owned());
                }
                listen = Some(addr);
            }
            "--unix-socket" => {
                let p = PathBuf::from(next(&mut i)?);
                if !p.is_absolute() {
                    return Err("--unix-socket must be an absolute path".to_owned());
                }
                unix_socket = Some(p);
            }
            "--upstream" => {
                let url =
                    Url::parse(&next(&mut i)?).map_err(|_| "invalid --upstream URL".to_owned())?;
                let host_ok = matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
                if !matches!(url.scheme(), "http" | "https")
                    || !host_ok
                    || !url.username().is_empty()
                    || url.password().is_some()
                {
                    return Err(
                        "--upstream must be a credential-free loopback HTTP(S) URL".to_owned()
                    );
                }
                upstream = Some(url);
            }
            "--db-socket" | "--db-user" | "--db-name" | "--db-password-file" => {
                let _ = next(&mut i)?;
            }
            other => return Err(format!("unknown option: {other}")),
        }
        i += 1;
    }

    if listen.is_some() == unix_socket.is_some() {
        return Err("Specify exactly one of --listen or --unix-socket".to_owned());
    }
    Ok(CliArgs {
        listen,
        unix_socket,
        upstream: upstream.ok_or_else(|| "Missing required --upstream URL".to_owned())?,
    })
}

fn build_http_client() -> Result<Client, String> {
    let mut builder = Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(180));
    if let Some(cert_path) = std::env::var_os("SSL_CERT_FILE").filter(|s| !s.is_empty()) {
        let pem = std::fs::read(std::path::Path::new(&cert_path))
            .map_err(|e| format!("failed to read SSL_CERT_FILE: {e}"))?;
        let cert = reqwest::Certificate::from_pem(&pem)
            .map_err(|e| format!("invalid SSL_CERT_FILE PEM: {e}"))?;
        builder = builder.add_root_certificate(cert);
    }
    builder
        .build()
        .map_err(|e| format!("failed to build HTTP client: {e}"))
}

fn build_state(cli: &CliArgs) -> Result<Arc<GatewayState>, String> {
    let service_key = Zeroizing::new(
        std::env::var("SUPABASE_SERVICE_ROLE_KEY")
            .ok()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "Missing SUPABASE_SERVICE_ROLE_KEY".to_owned())?,
    );
    let anon_key = std::env::var("SUPABASE_ANON_KEY")
        .ok()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Missing SUPABASE_ANON_KEY".to_owned())?;

    let primary_origin = std::env::var("PORTAL_APP_ORIGIN")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "http://127.0.0.1:5173".to_owned());
    let mut allowed_origins = BTreeSet::new();
    allowed_origins.insert(primary_origin.trim_end_matches('/').to_owned());
    if let Ok(extra) = std::env::var("PORTAL_ALLOWED_ORIGINS") {
        for item in extra.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            allowed_origins.insert(item.trim_end_matches('/').to_owned());
        }
    }
    if let Ok(parsed) = Url::parse(&primary_origin)
        && parsed.host_str() == Some("127.0.0.1")
        && let Some(port) = parsed.port()
    {
        allowed_origins.insert(format!("{}://localhost:{port}", parsed.scheme()));
    }

    let mailpit_url = std::env::var("E2E_MAILPIT_URL")
        .ok()
        .map(|s| s.trim_end_matches('/').to_owned())
        .filter(|s| !s.is_empty());
    let clamav_addr = std::env::var("LUMINOVIA_UPLOAD_CLAMAV_ADDR")
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());

    let enquiry_config = match (
        std::env::var("LUMINOVIA_WEBSITE_ENQUIRY_ENABLED")
            .ok()
            .as_deref(),
        std::env::var("LUMINOVIA_WEBSITE_ENQUIRY_TOKEN").ok(),
        std::env::var("LUMINOVIA_WEBSITE_ENQUIRY_ORIGIN").ok(),
        std::env::var("LUMINOVIA_WEBSITE_ENQUIRY_PRIVACY_VERSION").ok(),
    ) {
        (Some("1" | "true"), Some(token), Some(origin), Some(privacy))
            if !token.is_empty() && !origin.is_empty() && !privacy.is_empty() =>
        {
            Some(luminovia_backend::website_enquiry_http::Configuration {
                enabled: true,
                integration_token: token,
                website_origin: origin,
                privacy_notice_version: privacy,
            })
        }
        _ => None,
    };

    let local_reset_supervisor = std::env::var("PORTAL_LOCAL_RESET_SUPERVISOR")
        .ok()
        .filter(|s| !s.is_empty());

    Ok(Arc::new(GatewayState {
        http: build_http_client()?,
        upstream: cli.upstream.clone(),
        service_key,
        anon_key,
        allowed_origins,
        primary_origin: primary_origin.trim_end_matches('/').to_owned(),
        mailpit_url,
        clamav_addr,
        enquiry_config,
        local_reset_supervisor,
        local_reset_starting: Arc::new(std::sync::atomic::AtomicBool::new(false)),
    }))
}

async fn shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        if let (Ok(mut term), Ok(mut intr)) = (
            signal(SignalKind::terminate()),
            signal(SignalKind::interrupt()),
        ) {
            tokio::select! {
                _ = term.recv() => {},
                _ = intr.recv() => {},
            }
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}

async fn serve_stream<S>(stream: S, state: Arc<GatewayState>)
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    let svc = service_fn(move |req| {
        let state = Arc::clone(&state);
        async move { Ok::<_, io::Error>(dispatch_request(state, req).await) }
    });
    let _ = http1::Builder::new()
        .preserve_header_case(false)
        .keep_alive(true)
        .timer(hyper_util::rt::TokioTimer::new())
        .header_read_timeout(Duration::from_secs(15))
        .serve_connection(TokioIo::new(stream), svc)
        .with_upgrades()
        .await;
}

/// CLI entrypoint for `--local-gateway`.
pub async fn run_local_gateway(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let cli = match parse_args(args) {
        Ok(c) => c,
        Err(err) => {
            eprintln!("{err}\n{USAGE}");
            return ExitCode::FAILURE;
        }
    };
    let state = match build_state(&cli) {
        Ok(s) => s,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::FAILURE;
        }
    };

    if let Some(addr) = cli.listen {
        let listener = match TcpListener::bind(addr).await {
            Ok(l) => l,
            Err(err) => {
                eprintln!("failed to bind {addr}: {err}");
                return ExitCode::FAILURE;
            }
        };
        let stop = shutdown_signal();
        tokio::pin!(stop);
        loop {
            tokio::select! {
                _ = &mut stop => break,
                accepted = listener.accept() => {
                    if let Ok((stream, _)) = accepted {
                        tokio::spawn(serve_stream(stream, Arc::clone(&state)));
                    }
                }
            }
        }
        return ExitCode::SUCCESS;
    }

    #[cfg(unix)]
    {
        if let Some(sock_path) = cli.unix_socket {
            use std::os::unix::fs::PermissionsExt;
            if let Some(parent) = sock_path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::remove_file(&sock_path);
            let listener = match tokio::net::UnixListener::bind(&sock_path) {
                Ok(l) => l,
                Err(err) => {
                    eprintln!("failed to bind {}: {err}", sock_path.display());
                    return ExitCode::FAILURE;
                }
            };
            let _ = std::fs::set_permissions(&sock_path, std::fs::Permissions::from_mode(0o666));
            let stop = shutdown_signal();
            tokio::pin!(stop);
            loop {
                tokio::select! {
                    _ = &mut stop => break,
                    accepted = listener.accept() => {
                        if let Ok((stream, _)) = accepted {
                            tokio::spawn(serve_stream(stream, Arc::clone(&state)));
                        }
                    }
                }
            }
            drop(listener);
            let _ = std::fs::remove_file(&sock_path);
            return ExitCode::SUCCESS;
        }
        ExitCode::FAILURE
    }

    #[cfg(not(unix))]
    {
        let _ = cli.unix_socket;
        eprintln!("--unix-socket is only supported on Unix");
        ExitCode::FAILURE
    }
}
