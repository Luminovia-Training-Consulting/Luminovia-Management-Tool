//! Shared Auth/REST/RPC/Storage/Realtime fixtures mirroring
//! `scripts/testing/api.mjs`, `password-only.mjs`, `company-participant.mjs`,
//! and `realtime.mjs`.

use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue, ORIGIN};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha1::{Digest, Sha1};
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::process::Command;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::{sleep, timeout};

use super::util::{
    QaError, load_env_file, parse_loopback_http_url, parse_loopback_url, random_uuid,
    test_workspace_root,
};

type CleanupFuture = Pin<Box<dyn Future<Output = Result<(), QaError>> + Send>>;

/// Canonical app, Mailpit, and Auth confirmation endpoints exposed by [`ApiFixture`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveryEndpoints {
    pub app_origin: String,
    pub mailpit_origin: String,
    pub confirmation_url: String,
}

/// Signed-in Auth session metadata.
#[derive(Debug, Clone)]
pub struct AuthSession {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub user_id: String,
    pub user: Value,
}

/// MFA assurance level projection matching `getAuthenticatorAssuranceLevel`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MfaAssuranceLevel {
    pub current_level: Option<String>,
    pub next_level: Option<String>,
}

/// MFA factors projection matching `listFactors`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MfaFactors {
    pub all: Vec<Value>,
    pub totp: Vec<Value>,
    pub phone: Vec<Value>,
    pub webauthn: Vec<Value>,
    pub recovery_code: Vec<Value>,
}

/// Structured PostgREST / GoTrue error payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiErrorBody {
    pub code: Option<String>,
    pub message: String,
    pub details: Option<String>,
    pub hint: Option<String>,
}

/// Uniform response envelope matching `@supabase/supabase-js` (`status`, `data`, `error`).
#[derive(Debug, Clone)]
pub struct ApiResponse<T = Value> {
    pub status: u16,
    pub data: Option<T>,
    pub error: Option<ApiErrorBody>,
}

impl<T> ApiResponse<T> {
    pub fn is_ok(&self) -> bool {
        self.error.is_none()
    }

    pub fn error_code(&self) -> Option<&str> {
        self.error.as_ref().and_then(|e| e.code.as_deref())
    }

    pub fn into_result(self, label: &str) -> Result<T, QaError> {
        if let Some(err) = self.error {
            return Err(QaError::http(
                self.status,
                err.code,
                format!("{label}: {}", err.message),
            ));
        }
        self.data.ok_or_else(|| {
            QaError::http(self.status, None, format!("{label}: missing response data"))
        })
    }
}

/// Requires actual API success and returns response data, mirroring `checked` in `api.mjs`.
pub fn checked<T>(response: ApiResponse<T>, label: &str) -> Result<T, QaError> {
    response.into_result(label)
}

/// Lightweight reqwest-backed Supabase REST/RPC/Auth/Storage/Edge client.
#[derive(Clone)]
pub struct SupabaseClient {
    http: reqwest::Client,
    url: String,
    api_key: String,
    bearer_token: Arc<Mutex<String>>,
    session: Arc<Mutex<Option<AuthSession>>>,
}

impl SupabaseClient {
    pub fn new(url: &str, api_key: &str) -> Result<Self, QaError> {
        let mut builder = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(30));
        if let Some(cert_path) = std::env::var_os("SSL_CERT_FILE").filter(|s| !s.is_empty()) {
            let pem = std::fs::read(std::path::Path::new(&cert_path))?;
            let cert = reqwest::Certificate::from_pem(&pem)?;
            builder = builder.add_root_certificate(cert);
        }
        let http = builder.build()?;
        Ok(Self {
            http,
            url: url.trim_end_matches('/').to_owned(),
            api_key: api_key.to_owned(),
            bearer_token: Arc::new(Mutex::new(api_key.to_owned())),
            session: Arc::new(Mutex::new(None)),
        })
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn api_key(&self) -> &str {
        &self.api_key
    }

    pub fn access_token(&self) -> String {
        self.bearer_token
            .lock()
            .expect("bearer_token mutex")
            .clone()
    }

    pub fn set_access_token(&self, token: &str) {
        *self.bearer_token.lock().expect("bearer_token mutex") = token.to_owned();
    }

    pub fn session(&self) -> Option<AuthSession> {
        self.session.lock().expect("session mutex").clone()
    }

    fn auth_headers(&self) -> Result<HeaderMap, QaError> {
        let mut headers = HeaderMap::new();
        headers.insert(
            HeaderName::from_static("apikey"),
            HeaderValue::from_str(&self.api_key)
                .map_err(|e| QaError::new(format!("Invalid apikey header: {e}")))?,
        );
        let token = self.access_token();
        headers.insert(
            AUTHORIZATION,
            HeaderValue::from_str(&format!("Bearer {token}"))
                .map_err(|e| QaError::new(format!("Invalid authorization header: {e}")))?,
        );
        Ok(headers)
    }

    async fn parse_api_response(resp: reqwest::Response) -> Result<ApiResponse<Value>, QaError> {
        let status = resp.status().as_u16();
        let bytes = resp.bytes().await?;
        if (200..300).contains(&status) {
            if status == 204 || bytes.is_empty() {
                return Ok(ApiResponse {
                    status,
                    data: Some(Value::Null),
                    error: None,
                });
            }
            let data: Value = serde_json::from_slice(&bytes)
                .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into_owned()));
            return Ok(ApiResponse {
                status,
                data: Some(data),
                error: None,
            });
        }
        let err = parse_error_body(status, &bytes);
        Ok(ApiResponse {
            status,
            data: None,
            error: Some(err),
        })
    }

    /// Invokes `POST /rest/v1/rpc/{name}` with JSON body `args`.
    pub async fn rpc(&self, name: &str, args: Value) -> Result<ApiResponse<Value>, QaError> {
        let endpoint = format!("{}/rest/v1/rpc/{name}", self.url);
        let mut headers = self.auth_headers()?;
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        let resp = self
            .http
            .post(endpoint)
            .headers(headers)
            .json(&args)
            .send()
            .await?;
        Self::parse_api_response(resp).await
    }

    /// Invokes `POST /rest/v1/rpc/{name}` with an empty `{}` argument object.
    pub async fn rpc_empty(&self, name: &str) -> Result<ApiResponse<Value>, QaError> {
        self.rpc(name, json!({})).await
    }

    /// Invokes `GET /rest/v1/rpc/{name}?...` for read-only RPCs.
    pub async fn rpc_get(
        &self,
        name: &str,
        params: &[(&str, &str)],
    ) -> Result<ApiResponse<Value>, QaError> {
        let mut endpoint = format!("{}/rest/v1/rpc/{name}", self.url);
        if !params.is_empty() {
            let qs = form_urlencoded::Serializer::new(String::new())
                .extend_pairs(params.iter().copied())
                .finish();
            endpoint.push('?');
            endpoint.push_str(&qs);
        }
        let headers = self.auth_headers()?;
        let resp = self.http.get(endpoint).headers(headers).send().await?;
        Self::parse_api_response(resp).await
    }

    /// Starts a PostgREST table query in the `public` schema.
    pub fn from(&self, table: &str) -> PostgrestQuery {
        PostgrestQuery::new(self.clone(), "public", table)
    }

    /// Starts a PostgREST table query in a named schema (e.g., `"private"`).
    pub fn schema(&self, schema: &str) -> SchemaScope {
        SchemaScope {
            client: self.clone(),
            schema: schema.to_owned(),
        }
    }

    /// Sends a JSON or empty request to `/functions/v1/...` or any relative path.
    pub async fn request_json(
        &self,
        method: reqwest::Method,
        relative_path: &str,
        origin: Option<&str>,
        extra_headers: Option<&HeaderMap>,
        body: Option<Value>,
    ) -> Result<ApiResponse<Value>, QaError> {
        let path = if relative_path.starts_with('/') {
            relative_path.to_owned()
        } else {
            format!("/{relative_path}")
        };
        let endpoint = format!("{}{path}", self.url);
        let mut headers = self.auth_headers()?;
        if let Some(orig) = origin {
            headers.insert(
                ORIGIN,
                HeaderValue::from_str(orig)
                    .map_err(|e| QaError::new(format!("Invalid Origin header: {e}")))?,
            );
        }
        if let Some(extra) = extra_headers {
            for (k, v) in extra {
                headers.insert(k.clone(), v.clone());
            }
        }
        let mut req = self.http.request(method, endpoint).headers(headers);
        if let Some(json_body) = body {
            req = req.json(&json_body);
        }
        let resp = req.send().await?;
        Self::parse_api_response(resp).await
    }

    /// Sends a raw byte request (e.g. multipart upload or PDF/CSV download) and
    /// returns `(status, response_headers, response_bytes)`.
    pub async fn request_raw(
        &self,
        method: reqwest::Method,
        relative_path: &str,
        headers_override: HeaderMap,
        body: Option<Vec<u8>>,
    ) -> Result<(u16, HeaderMap, Vec<u8>), QaError> {
        let path = if relative_path.starts_with('/') {
            relative_path.to_owned()
        } else {
            format!("/{relative_path}")
        };
        let endpoint = format!("{}{path}", self.url);
        let mut headers = self.auth_headers()?;
        for (k, v) in headers_override {
            if let Some(name) = k {
                headers.insert(name, v);
            }
        }
        let mut req = self.http.request(method, endpoint).headers(headers);
        if let Some(bytes) = body {
            req = req.body(bytes);
        }
        let resp = req.send().await?;
        let status = resp.status().as_u16();
        let resp_headers = resp.headers().clone();
        let resp_bytes = resp.bytes().await?.to_vec();
        Ok((status, resp_headers, resp_bytes))
    }

    /// Signs in via GoTrue password grant (`/auth/v1/token?grant_type=password`),
    /// updating this client's bearer token and cached session.
    pub async fn sign_in_with_password(
        &self,
        email: &str,
        password: &str,
    ) -> Result<ApiResponse<AuthSession>, QaError> {
        let endpoint = format!("{}/auth/v1/token?grant_type=password", self.url);
        let mut headers = HeaderMap::new();
        headers.insert(
            HeaderName::from_static("apikey"),
            HeaderValue::from_str(&self.api_key)
                .map_err(|e| QaError::new(format!("Invalid apikey: {e}")))?,
        );
        let resp = self
            .http
            .post(endpoint)
            .headers(headers)
            .json(&json!({ "email": email, "password": password }))
            .send()
            .await?;
        let status = resp.status().as_u16();
        let bytes = resp.bytes().await?;
        if !(200..300).contains(&status) {
            return Ok(ApiResponse {
                status,
                data: None,
                error: Some(parse_error_body(status, &bytes)),
            });
        }
        let payload: Value = serde_json::from_slice(&bytes)?;
        let access_token = payload
            .get("access_token")
            .and_then(Value::as_str)
            .ok_or_else(|| QaError::new("GoTrue password login missing access_token"))?
            .to_owned();
        let refresh_token = payload
            .get("refresh_token")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let user = payload.get("user").cloned().unwrap_or(Value::Null);
        let user_id = user
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let session = AuthSession {
            access_token: access_token.clone(),
            refresh_token,
            user_id,
            user,
        };
        self.set_access_token(&access_token);
        *self.session.lock().expect("session mutex") = Some(session.clone());
        Ok(ApiResponse {
            status,
            data: Some(session),
            error: None,
        })
    }

    /// Reads the current authenticated GoTrue user (`GET /auth/v1/user`).
    pub async fn get_user(&self) -> Result<ApiResponse<Value>, QaError> {
        let endpoint = format!("{}/auth/v1/user", self.url);
        let headers = self.auth_headers()?;
        let resp = self.http.get(endpoint).headers(headers).send().await?;
        Self::parse_api_response(resp).await
    }

    /// Creates a user via GoTrue Admin API (`POST /auth/v1/admin/users`).
    pub async fn admin_create_user(
        &self,
        email: &str,
        password: &str,
        email_confirm: bool,
    ) -> Result<ApiResponse<Value>, QaError> {
        let endpoint = format!("{}/auth/v1/admin/users", self.url);
        let headers = self.auth_headers()?;
        let resp = self
            .http
            .post(endpoint)
            .headers(headers)
            .json(&json!({
                "email": email,
                "password": password,
                "email_confirm": email_confirm,
            }))
            .send()
            .await?;
        Self::parse_api_response(resp).await
    }

    /// Deletes a user via GoTrue Admin API (`DELETE /auth/v1/admin/users/{id}`).
    pub async fn admin_delete_user(&self, user_id: &str) -> Result<ApiResponse<Value>, QaError> {
        let endpoint = format!("{}/auth/v1/admin/users/{user_id}", self.url);
        let headers = self.auth_headers()?;
        let resp = self.http.delete(endpoint).headers(headers).send().await?;
        Self::parse_api_response(resp).await
    }

    /// Mirrors `client.auth.mfa.getAuthenticatorAssuranceLevel()`.
    pub async fn mfa_assurance_level(&self) -> Result<ApiResponse<MfaAssuranceLevel>, QaError> {
        let token = self.access_token();
        let claims = decode_jwt_payload(&token)?;
        let current_level = claims.get("aal").and_then(Value::as_str).map(str::to_owned);
        let mut next_level = current_level.clone();
        let user_resp = self.get_user().await?;
        if let Some(err) = user_resp.error {
            return Ok(ApiResponse {
                status: user_resp.status,
                data: None,
                error: Some(err),
            });
        }
        let factors = user_resp
            .data
            .as_ref()
            .and_then(|u| u.get("factors"))
            .and_then(Value::as_array);
        if let Some(list) = factors
            && list
                .iter()
                .any(|f| f.get("status").and_then(Value::as_str) == Some("verified"))
        {
            next_level = Some("aal2".to_owned());
        }
        Ok(ApiResponse {
            status: 200,
            data: Some(MfaAssuranceLevel {
                current_level,
                next_level,
            }),
            error: None,
        })
    }

    /// Mirrors `client.auth.mfa.listFactors()`.
    pub async fn mfa_list_factors(&self) -> Result<ApiResponse<MfaFactors>, QaError> {
        let user_resp = self.get_user().await?;
        if let Some(err) = user_resp.error {
            return Ok(ApiResponse {
                status: user_resp.status,
                data: None,
                error: Some(err),
            });
        }
        let mut out = MfaFactors::default();
        if let Some(list) = user_resp
            .data
            .as_ref()
            .and_then(|u| u.get("factors"))
            .and_then(Value::as_array)
        {
            for factor in list {
                out.all.push(factor.clone());
                if factor.get("status").and_then(Value::as_str) == Some("verified") {
                    match factor.get("factor_type").and_then(Value::as_str) {
                        Some("totp") => out.totp.push(factor.clone()),
                        Some("phone") => out.phone.push(factor.clone()),
                        Some("webauthn") => out.webauthn.push(factor.clone()),
                        Some("recovery_code") => out.recovery_code.push(factor.clone()),
                        _ => {}
                    }
                }
            }
        }
        Ok(ApiResponse {
            status: 200,
            data: Some(out),
            error: None,
        })
    }

    /// Uploads bytes to Supabase Storage (`POST /storage/v1/object/{bucket}/{path}`).
    pub async fn storage_upload(
        &self,
        bucket: &str,
        object_path: &str,
        content_type: &str,
        bytes: Vec<u8>,
    ) -> Result<ApiResponse<Value>, QaError> {
        let endpoint = format!("{}/storage/v1/object/{bucket}/{object_path}", self.url);
        let mut headers = self.auth_headers()?;
        headers.insert(
            CONTENT_TYPE,
            HeaderValue::from_str(content_type)
                .map_err(|e| QaError::new(format!("Invalid content type: {e}")))?,
        );
        let resp = self
            .http
            .post(endpoint)
            .headers(headers)
            .body(bytes)
            .send()
            .await?;
        Self::parse_api_response(resp).await
    }

    /// Downloads bytes from Supabase Storage (`GET /storage/v1/object/{bucket}/{path}`).
    pub async fn storage_download(
        &self,
        bucket: &str,
        object_path: &str,
    ) -> Result<(u16, Vec<u8>), QaError> {
        let endpoint = format!("{}/storage/v1/object/{bucket}/{object_path}", self.url);
        let headers = self.auth_headers()?;
        let resp = self.http.get(endpoint).headers(headers).send().await?;
        let status = resp.status().as_u16();
        let bytes = resp.bytes().await?.to_vec();
        Ok((status, bytes))
    }

    /// Deletes objects from Supabase Storage (`DELETE /storage/v1/object/{bucket}`).
    pub async fn storage_remove(
        &self,
        bucket: &str,
        paths: &[&str],
    ) -> Result<ApiResponse<Value>, QaError> {
        let endpoint = format!("{}/storage/v1/object/{bucket}", self.url);
        let headers = self.auth_headers()?;
        let resp = self
            .http
            .delete(endpoint)
            .headers(headers)
            .json(&json!({ "prefixes": paths }))
            .send()
            .await?;
        Self::parse_api_response(resp).await
    }
}

/// Builds a `multipart/form-data` request body without needing `reqwest`'s
/// optional `multipart` feature.
pub fn multipart_body(
    boundary: &str,
    fields: &[(&str, &str)],
    files: &[(&str, &str, &str, &[u8])],
) -> Vec<u8> {
    let mut body = Vec::new();
    for &(name, val) in fields {
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n{val}\r\n").as_bytes(),
        );
    }
    for &(name, filename, content_type, data) in files {
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(
            format!(
                "Content-Disposition: form-data; name=\"{name}\"; filename=\"{filename}\"\r\n\
                 Content-Type: {content_type}\r\n\r\n"
            )
            .as_bytes(),
        );
        body.extend_from_slice(data);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    body
}

fn decode_jwt_payload(jwt: &str) -> Result<Value, QaError> {
    let mut parts = jwt.split('.');
    let _header = parts.next();
    let payload_b64 = parts
        .next()
        .ok_or_else(|| QaError::new("Invalid JWT format"))?;
    let bytes = URL_SAFE_NO_PAD
        .decode(payload_b64)
        .map_err(|err| QaError::new(format!("Invalid JWT base64url: {err}")))?;
    Ok(serde_json::from_slice(&bytes)?)
}

fn parse_error_body(status: u16, bytes: &[u8]) -> ApiErrorBody {
    if let Ok(val) = serde_json::from_slice::<Value>(bytes) {
        let code = val
            .get("code")
            .and_then(|v| {
                v.as_str()
                    .map(str::to_owned)
                    .or_else(|| v.as_i64().map(|n| n.to_string()))
            })
            .or_else(|| val.get("error").and_then(Value::as_str).map(str::to_owned));
        let message = val
            .get("message")
            .or_else(|| val.get("msg"))
            .or_else(|| val.get("error_description"))
            .or_else(|| val.get("detail"))
            .or_else(|| val.get("error"))
            .and_then(Value::as_str)
            .map(str::to_owned)
            .unwrap_or_else(|| format!("HTTP {status}"));
        let details = val
            .get("details")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let hint = val.get("hint").and_then(Value::as_str).map(str::to_owned);
        return ApiErrorBody {
            code,
            message,
            details,
            hint,
        };
    }
    let text = String::from_utf8_lossy(bytes).into_owned();
    ApiErrorBody {
        code: None,
        message: if text.is_empty() {
            format!("HTTP {status}")
        } else {
            text
        },
        details: None,
        hint: None,
    }
}

/// Schema-scoped PostgREST builder created by [`SupabaseClient::schema`].
pub struct SchemaScope {
    client: SupabaseClient,
    schema: String,
}

impl SchemaScope {
    pub fn from(&self, table: &str) -> PostgrestQuery {
        PostgrestQuery::new(self.client.clone(), &self.schema, table)
    }
}

#[derive(Clone, Copy)]
enum QueryMethod {
    Select,
    Insert,
    Update,
    Delete,
}

/// Fluent PostgREST table query builder mirroring `supabase.from(...)`.
pub struct PostgrestQuery {
    client: SupabaseClient,
    schema: String,
    table: String,
    method: QueryMethod,
    select_cols: Option<String>,
    body: Option<Value>,
    filters: Vec<(String, String)>,
    single: bool,
    prefer_representation: bool,
}

impl PostgrestQuery {
    fn new(client: SupabaseClient, schema: &str, table: &str) -> Self {
        Self {
            client,
            schema: schema.to_owned(),
            table: table.to_owned(),
            method: QueryMethod::Select,
            select_cols: None,
            body: None,
            filters: Vec::new(),
            single: false,
            prefer_representation: false,
        }
    }

    pub fn select(mut self, cols: &str) -> Self {
        self.select_cols = Some(cols.to_owned());
        self
    }

    pub fn insert(mut self, body: Value) -> Self {
        self.method = QueryMethod::Insert;
        self.body = Some(body);
        self.prefer_representation = true;
        self
    }

    pub fn update(mut self, body: Value) -> Self {
        self.method = QueryMethod::Update;
        self.body = Some(body);
        self.prefer_representation = true;
        self
    }

    pub fn delete(mut self) -> Self {
        self.method = QueryMethod::Delete;
        self.prefer_representation = true;
        self
    }

    pub fn eq(mut self, col: &str, val: &str) -> Self {
        self.filters.push((col.to_owned(), format!("eq.{val}")));
        self
    }

    pub fn neq(mut self, col: &str, val: &str) -> Self {
        self.filters.push((col.to_owned(), format!("neq.{val}")));
        self
    }

    pub fn filter_null(mut self, col: &str) -> Self {
        self.filters.push((col.to_owned(), "is.null".to_owned()));
        self
    }

    pub fn in_list(mut self, col: &str, vals: &[&str]) -> Self {
        let joined = vals.join(",");
        self.filters
            .push((col.to_owned(), format!("in.({joined})")));
        self
    }

    pub fn order(mut self, col: &str, ascending: bool) -> Self {
        let dir = if ascending { "asc" } else { "desc" };
        let clause = format!("{col}.{dir}");
        if let Some((_, existing)) = self.filters.iter_mut().find(|(k, _)| k == "order") {
            existing.push(',');
            existing.push_str(&clause);
        } else {
            self.filters.push(("order".to_owned(), clause));
        }
        self
    }

    pub fn limit(mut self, count: usize) -> Self {
        self.filters.push(("limit".to_owned(), count.to_string()));
        self
    }

    pub fn single(mut self) -> Self {
        self.single = true;
        self
    }

    pub async fn execute(self) -> Result<ApiResponse<Value>, QaError> {
        let mut pairs: Vec<(String, String)> = Vec::new();
        if let Some(cols) = &self.select_cols {
            pairs.push(("select".to_owned(), cols.clone()));
        }
        pairs.extend(self.filters);
        let mut endpoint = format!("{}/rest/v1/{}", self.client.url, self.table);
        if !pairs.is_empty() {
            let mut ser = form_urlencoded::Serializer::new(String::new());
            for (k, v) in &pairs {
                ser.append_pair(k, v);
            }
            endpoint.push('?');
            endpoint.push_str(&ser.finish());
        }
        let mut headers = self.client.auth_headers()?;
        if self.schema != "public" {
            let profile_val = HeaderValue::from_str(&self.schema)
                .map_err(|e| QaError::new(format!("Invalid schema header: {e}")))?;
            match self.method {
                QueryMethod::Select => {
                    headers.insert(HeaderName::from_static("accept-profile"), profile_val);
                }
                QueryMethod::Insert | QueryMethod::Update | QueryMethod::Delete => {
                    headers.insert(HeaderName::from_static("content-profile"), profile_val);
                }
            }
        }
        if self.single {
            headers.insert(
                reqwest::header::ACCEPT,
                HeaderValue::from_static("application/vnd.pgrst.object+json"),
            );
        }
        if self.prefer_representation {
            headers.insert(
                HeaderName::from_static("prefer"),
                HeaderValue::from_static("return=representation"),
            );
        }
        let req_method = match self.method {
            QueryMethod::Select => reqwest::Method::GET,
            QueryMethod::Insert => reqwest::Method::POST,
            QueryMethod::Update => reqwest::Method::PATCH,
            QueryMethod::Delete => reqwest::Method::DELETE,
        };
        let mut req = self
            .client
            .http
            .request(req_method, endpoint)
            .headers(headers);
        if let Some(body) = self.body {
            req = req.json(&body);
        }
        let resp = req.send().await?;
        SupabaseClient::parse_api_response(resp).await
    }
}

/// Fictional signed-in role actor created by [`ApiFixture::actor`].
#[derive(Clone)]
pub struct TestActor {
    pub id: String,
    pub email: String,
    pub client: SupabaseClient,
}

/// Returns authenticated gateway headers (`Origin`, `apikey`, `Authorization`)
/// for `actor`, mirroring `testActorHeaders` in `scripts/testing/api.mjs`.
pub fn test_actor_headers(actor: &TestActor, origin: &str) -> Result<HeaderMap, QaError> {
    let session = actor
        .client
        .session()
        .ok_or_else(|| QaError::new("The API actor must have an active test session."))?;
    let mut headers = HeaderMap::new();
    headers.insert(
        ORIGIN,
        HeaderValue::from_str(origin).map_err(|e| QaError::new(format!("Invalid origin: {e}")))?,
    );
    headers.insert(
        HeaderName::from_static("apikey"),
        HeaderValue::from_str(actor.client.api_key())
            .map_err(|e| QaError::new(format!("Invalid apikey: {e}")))?,
    );
    headers.insert(
        AUTHORIZATION,
        HeaderValue::from_str(&format!("Bearer {}", session.access_token))
            .map_err(|e| QaError::new(format!("Invalid bearer token: {e}")))?,
    );
    Ok(headers)
}

/// Confirms password-only AAL1 authentication state with zero MFA factors,
/// mirroring `assertPasswordOnly` in `scripts/testing/password-only.mjs`.
pub async fn assert_password_only(client: &SupabaseClient) -> Result<(), QaError> {
    let assurance = checked(
        client.mfa_assurance_level().await?,
        "Read authenticator assurance level",
    )?;
    if assurance.current_level.as_deref() != Some("aal1") {
        return Err(QaError::new(format!(
            "Expected currentLevel aal1, got {:?}",
            assurance.current_level
        )));
    }
    let factors = checked(client.mfa_list_factors().await?, "List MFA factors")?;
    if !factors.all.is_empty()
        || !factors.totp.is_empty()
        || !factors.phone.is_empty()
        || !factors.webauthn.is_empty()
        || !factors.recovery_code.is_empty()
    {
        return Err(QaError::new(format!(
            "Expected zero MFA factors for password-only session, got {}",
            factors.all.len()
        )));
    }
    Ok(())
}

/// Owned disposable API test fixture mirroring `ApiFixture` in `scripts/testing/api.mjs`.
pub struct ApiFixture {
    pub service: SupabaseClient,
    pub suffix: String,
    pub url: String,
    pub anon_key: String,
    pub recovery_endpoints: RecoveryEndpoints,
    fixture_password: String,
    project: String,
    users: Arc<Mutex<Vec<String>>>,
    cleanups: Arc<Mutex<Vec<CleanupFuture>>>,
}

fn parse_toml_project_id(config: &str) -> Option<String> {
    for line in config.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("project_id") {
            let after_eq = rest.trim_start().strip_prefix('=')?.trim();
            if let Some(inner) = after_eq.strip_prefix('"').and_then(|s| s.strip_suffix('"'))
                && let Some(hex) = inner.strip_prefix("luminovia-portal-test-")
                && !hex.is_empty()
                && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
            {
                return Some(inner.to_owned());
            }
        }
    }
    None
}

fn parse_toml_section_value(config: &str, section: &str, key: &str) -> Option<String> {
    let header = format!("[{section}]");
    let mut in_section = false;
    for line in config.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            in_section = trimmed == header;
            continue;
        }
        if !in_section || trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=')
            && k.trim() == key
        {
            let v = v.trim();
            if let Some(inner) = v.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
                return Some(inner.to_owned());
            }
            return Some(v.to_owned());
        }
    }
    None
}

async fn docker_port(args: &[&str]) -> Result<String, QaError> {
    let out = Command::new("docker")
        .arg("port")
        .args(args)
        .output()
        .await?;
    if !out.status.success() {
        return Err(QaError::new(format!(
            "docker port {:?} failed: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        )));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

async fn docker_inspect_labels(container: &str) -> Result<Value, QaError> {
    let out = Command::new("docker")
        .args(["inspect", "--format", "{{json .Config.Labels}}", container])
        .output()
        .await?;
    if !out.status.success() {
        return Err(QaError::new(format!(
            "docker inspect {container} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        )));
    }
    Ok(serde_json::from_slice(&out.stdout)?)
}

fn valid_actor_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    (1..=41).contains(&bytes.len())
        && bytes[0].is_ascii_alphabetic()
        && bytes[1..]
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || *b == b'-')
}

impl ApiFixture {
    async fn init() -> Result<Self, QaError> {
        if std::env::var("PORTAL_TEST_MODE").ok().as_deref() != Some("1") {
            return Err(QaError::new(
                "Only ./portal test owns mutating API fixtures.",
            ));
        }
        let root = test_workspace_root();
        let config = std::fs::read_to_string(root.join("supabase/config.toml"))?;
        let project = parse_toml_project_id(&config).ok_or_else(|| {
            QaError::new("Only the canonical random disposable project is permitted.")
        })?;
        let env_path = root.join(".env.test.local");
        let file_env = if env_path.is_file() {
            load_env_file(&env_path)?
        } else {
            BTreeMap::new()
        };
        let get_env = |key: &str| -> Option<String> {
            file_env
                .get(key)
                .cloned()
                .or_else(|| std::env::var(key).ok())
                .filter(|v| !v.is_empty())
        };
        let service_role_key = get_env("SUPABASE_SERVICE_ROLE_KEY").ok_or_else(|| {
            QaError::new("The isolated API fixture requires its local service key.")
        })?;
        let api_key = get_env("SUPABASE_ANON_KEY")
            .ok_or_else(|| QaError::new("The isolated API fixture requires its local anon key."))?;
        let fixture_password = get_env("E2E_PASSWORD").ok_or_else(|| {
            QaError::new("The isolated API fixture requires its fictional account password.")
        })?;
        let url = get_env("SUPABASE_URL").ok_or_else(|| QaError::new("Loopback API required."))?;
        let candidate_owner = get_env("PORTAL_CANDIDATE_OWNER");

        let recovery_endpoints = if let Some(owner) = candidate_owner {
            let hex = project
                .strip_prefix("luminovia-portal-test-")
                .unwrap_or_default();
            if hex.len() != 24 || !hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
                return Err(QaError::new("Candidate fixture project mismatch."));
            }
            if owner != project {
                return Err(QaError::new("Candidate fixture owner mismatch."));
            }
            let parsed_https = parse_loopback_url(&url, "SUPABASE_URL", true)?;
            if !parsed_https.origin.starts_with("https://") || parsed_https.port <= 1024 {
                return Err(QaError::new("Candidate fixture API mismatch."));
            }
            let labels = docker_inspect_labels(&format!("supabase_db_{project}")).await?;
            if labels["org.luminovia.candidate"].as_str() != Some(project.as_str()) {
                return Err(QaError::new(
                    "Candidate fixture database ownership mismatch.",
                ));
            }
            let app_origin_raw = get_env("PORTAL_APP_ORIGIN")
                .ok_or_else(|| QaError::new("Candidate fixture requires PORTAL_APP_ORIGIN."))?;
            let mail_origin_raw = get_env("E2E_MAILPIT_URL")
                .ok_or_else(|| QaError::new("Candidate fixture requires E2E_MAILPIT_URL."))?;
            let app_parsed = parse_loopback_url(&app_origin_raw, "PORTAL_APP_ORIGIN", true)?;
            let mail_parsed = parse_loopback_url(&mail_origin_raw, "E2E_MAILPIT_URL", true)?;
            if !app_parsed.origin.starts_with("https://")
                || app_parsed.port <= 1024
                || !mail_parsed.origin.starts_with("https://")
                || mail_parsed.port <= 1024
            {
                return Err(QaError::new("Candidate fixture recovery origins invalid."));
            }
            RecoveryEndpoints {
                confirmation_url: format!("{}/backend/auth/v1/verify", app_parsed.origin),
                app_origin: app_parsed.origin,
                mailpit_origin: mail_parsed.origin,
            }
        } else {
            let parsed_url = parse_loopback_http_url(&url, "SUPABASE_URL")?;
            let confirmation_origin =
                match get_env("PORTAL_UPSTREAM_SUPABASE_URL").filter(|s| !s.trim().is_empty()) {
                    Some(upstream) => {
                        parse_loopback_http_url(&upstream, "PORTAL_UPSTREAM_SUPABASE_URL")?.origin
                    }
                    None => parsed_url.origin.clone(),
                };
            let mut endpoints = RecoveryEndpoints {
                app_origin: "http://127.0.0.1:5273".to_owned(),
                mailpit_origin: "http://127.0.0.1:55324".to_owned(),
                confirmation_url: format!("{confirmation_origin}/auth/v1/verify"),
            };

            if std::env::var("PORTAL_TEST_RANDOM_SERVICE_PORTS")
                .ok()
                .as_deref()
                == Some("1")
            {
                let hex = project
                    .strip_prefix("luminovia-portal-test-")
                    .unwrap_or_default();
                if hex.len() != 8 {
                    return Err(QaError::new(
                        "Random service ports require a 8-hex disposable project id.",
                    ));
                }
                let api_port: u16 = parse_toml_section_value(&config, "api", "port")
                    .and_then(|s| s.parse().ok())
                    .ok_or_else(|| QaError::new("Missing [api].port in supabase/config.toml"))?;
                let mail_port: u16 = parse_toml_section_value(&config, "local_smtp", "port")
                    .and_then(|s| s.parse().ok())
                    .ok_or_else(|| {
                        QaError::new("Missing [local_smtp].port in supabase/config.toml")
                    })?;
                let site_url =
                    parse_toml_section_value(&config, "auth", "site_url").ok_or_else(|| {
                        QaError::new("Missing [auth].site_url in supabase/config.toml")
                    })?;
                if site_url != endpoints.app_origin {
                    return Err(QaError::new("Unexpected [auth].site_url for isolated QA"));
                }
                if url.trim_end_matches('/') != format!("http://127.0.0.1:{api_port}") {
                    return Err(QaError::new("SUPABASE_URL does not match [api].port"));
                }
                let gateway = format!("supabase_kong_{project}");
                let bound = docker_port(&[&gateway, "8000/tcp"]).await?;
                if bound.trim() != format!("127.0.0.1:{api_port}") {
                    return Err(QaError::new(
                        "The API port must belong to the disposable project gateway.",
                    ));
                }
                let mailpit = format!("supabase_inbucket_{project}");
                let mail_ports = docker_port(&[&mailpit]).await?;
                let expected_suffix = format!(" -> 127.0.0.1:{mail_port}");
                if !mail_ports
                    .lines()
                    .any(|line| line.trim().ends_with(&expected_suffix))
                {
                    return Err(QaError::new(
                        "The mail port must belong to the disposable project.",
                    ));
                }
                endpoints.mailpit_origin = format!("http://127.0.0.1:{mail_port}");
            } else if parsed_url.port != 55321 {
                return Err(QaError::new("Dedicated canonical API port required."));
            }
            endpoints
        };

        let service = SupabaseClient::new(&url, &service_role_key)?;
        Ok(Self {
            service,
            suffix: random_uuid(),
            url,
            anon_key: api_key,
            recovery_endpoints,
            fixture_password,
            project,
            users: Arc::new(Mutex::new(Vec::new())),
            cleanups: Arc::new(Mutex::new(Vec::new())),
        })
    }

    /// Creates an anonymous (unauthenticated) client targeting this fixture's API.
    pub fn anon_client(&self) -> Result<SupabaseClient, QaError> {
        SupabaseClient::new(&self.url, &self.anon_key)
    }

    /// Registers a LIFO cleanup future executed before user accounts are deleted.
    pub fn defer<F>(&self, callback: F)
    where
        F: Future<Output = Result<(), QaError>> + Send + 'static,
    {
        self.cleanups
            .lock()
            .expect("cleanups mutex")
            .push(Box::pin(callback));
    }

    /// Executes SQL in the owned disposable database (`supabase_db_{project}` or
    /// `PORTAL_TEST_DATABASE_URL` / `DATABASE_URL` if configured).
    pub async fn sql(&self, text: &str) -> Result<String, QaError> {
        let env_url = std::env::var("PORTAL_TEST_DATABASE_URL")
            .ok()
            .or_else(|| std::env::var("DATABASE_URL").ok())
            .filter(|s| !s.trim().is_empty());
        if let Some(db_url) = env_url {
            return super::db::execute_url_sql(&db_url, "postgres", text).await;
        }
        let container = format!("supabase_db_{}", self.project);
        super::db::container_sql(&container, "postgres", text, false).await
    }

    /// Creates and signs in a fictional Auth actor with the given role.
    pub async fn actor(&self, name: &str, role: &str) -> Result<TestActor, QaError> {
        self.actor_with_locale(name, role, None).await
    }

    /// Creates and signs in a fictional Auth actor with optional locale (`"de"` | `"en"`).
    pub async fn actor_with_locale(
        &self,
        name: &str,
        role: &str,
        locale: Option<&str>,
    ) -> Result<TestActor, QaError> {
        if !valid_actor_name(name) {
            return Err(QaError::new(format!("Invalid actor name: {name}")));
        }
        let email = format!("m4-{name}-{}@example.invalid", self.suffix);
        let created = checked(
            self.service
                .admin_create_user(&email, &self.fixture_password, true)
                .await?,
            "Create fictional API actor",
        )?;
        let user_id = created
            .get("id")
            .or_else(|| created.get("user").and_then(|u| u.get("id")))
            .and_then(Value::as_str)
            .ok_or_else(|| QaError::new("The fictional Auth actor must be created successfully."))?
            .to_owned();
        self.users
            .lock()
            .expect("users mutex")
            .push(user_id.clone());

        checked(
            self.service
                .from("user_roles")
                .insert(json!({ "user_id": user_id, "role": role }))
                .execute()
                .await?,
            "Assign fictional role",
        )?;
        let mut profile_patch = json!({ "display_name": format!("Fictional {name}") });
        if let Some(loc) = locale {
            profile_patch["locale"] = json!(loc);
        }
        checked(
            self.service
                .from("profiles")
                .update(profile_patch)
                .eq("id", &user_id)
                .execute()
                .await?,
            "Name fictional actor",
        )?;

        let client = SupabaseClient::new(&self.url, &self.anon_key)?;
        checked(
            client
                .sign_in_with_password(&email, &self.fixture_password)
                .await?,
            "Sign in with actual Auth",
        )?;
        Ok(TestActor {
            id: user_id,
            email,
            client,
        })
    }

    /// Creates a disposable active contract fixture for a fictional lecturer and
    /// registers LIFO cleanup.
    pub async fn seed_active_contract(&self, owner_id: &str) -> Result<String, QaError> {
        let id = random_uuid();
        checked(
            self.service
                .from("contracts")
                .insert(json!({
                    "id": id,
                    "user_id": owner_id,
                    "status": "active",
                    "effective_from": "2000-01-01T00:00:00Z",
                    "expires_at": "2100-01-01T00:00:00Z",
                    "version": 1,
                    "title": "Fictional isolated API test agreement",
                }))
                .execute()
                .await?,
            "Create disposable active contract fixture",
        )?;
        let service = self.service.clone();
        let contract_id = id.clone();
        self.defer(async move {
            checked(
                service
                    .from("contracts")
                    .delete()
                    .eq("id", &contract_id)
                    .execute()
                    .await?,
                "Remove disposable active contract fixture",
            )?;
            Ok(())
        });
        Ok(id)
    }

    /// Creates clean personal CV metadata for a fictional lecturer and registers
    /// LIFO cleanup.
    pub async fn seed_clean_cv(&self, owner_id: &str) -> Result<(), QaError> {
        let document_id = random_uuid();
        let version_id = random_uuid();
        let client_id = random_uuid();
        checked(
            self.service
                .from("documents")
                .insert(json!({
                    "id": document_id,
                    "owner_id": owner_id,
                    "uploaded_by": owner_id,
                    "scope": "personal",
                    "kind": "cv",
                    "original_name": "Fictional verified lecturer CV.pdf",
                    "mime_type": "application/pdf",
                    "size_bytes": 1,
                    "status": "clean",
                    "client_id": client_id,
                }))
                .execute()
                .await?,
            "Create disposable lecturer CV fixture",
        )?;
        checked(
            self.service
                .from("document_versions")
                .insert(json!({
                    "id": version_id,
                    "document_id": document_id,
                    "uploaded_by": owner_id,
                    "client_id": client_id,
                    "version": 1,
                    "object_path": format!("test-fixtures/cv/{version_id}.pdf"),
                    "original_name": "Fictional verified lecturer CV.pdf",
                    "mime_type": "application/pdf",
                    "size_bytes": 1,
                    "sha256": "a".repeat(64),
                    "scanner_version": "isolated-api-fixture",
                    "status": "clean",
                }))
                .execute()
                .await?,
            "Create disposable scanned CV version fixture",
        )?;
        checked(
            self.service
                .from("documents")
                .update(json!({ "current_version_id": version_id }))
                .eq("id", &document_id)
                .execute()
                .await?,
            "Set current disposable CV version",
        )?;
        let service = self.service.clone();
        self.defer(async move {
            checked(
                service
                    .from("documents")
                    .update(json!({ "current_version_id": Value::Null }))
                    .eq("id", &document_id)
                    .execute()
                    .await?,
                "Release disposable CV version reference",
            )?;
            checked(
                service
                    .from("document_versions")
                    .delete()
                    .eq("id", &version_id)
                    .execute()
                    .await?,
                "Remove disposable CV version",
            )?;
            checked(
                service
                    .from("documents")
                    .delete()
                    .eq("id", &document_id)
                    .execute()
                    .await?,
                "Remove disposable CV fixture",
            )?;
            Ok(())
        });
        Ok(())
    }

    /// Confirms the supported password-only Auth state.
    pub async fn password_only(&self, client: &SupabaseClient) -> Result<(), QaError> {
        assert_password_only(client).await
    }

    /// Connects a fictional participant-only Auth session to a Premium fixture
    /// organisation, mirroring `enablePremiumAndLinkParticipant` in
    /// `scripts/testing/company-participant.mjs`.
    pub async fn enable_premium_and_link_participant(
        &self,
        admin: &TestActor,
        company: &TestActor,
        learner: &TestActor,
        organisation: &str,
    ) -> Result<(), QaError> {
        checked(
            admin
                .client
                .rpc(
                    "set_company_premium",
                    json!({
                        "p_organisation_id": organisation,
                        "p_enabled": true,
                        "p_expected_version": 0,
                        "p_request_id": random_uuid(),
                    }),
                )
                .await?,
            "Enable fictional company's Premium LMS",
        )?;
        let identity = checked(
            self.service
                .from("profiles")
                .select("luminovia_user_id")
                .eq("id", &learner.id)
                .single()
                .execute()
                .await?,
            "Read fictional participant's Luminovia User ID",
        )?;
        let lv_id = identity
            .get("luminovia_user_id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                QaError::new("The fictional participant must have a Luminovia User ID.")
            })?;
        let req_res = checked(
            company
                .client
                .rpc(
                    "request_company_participant_link",
                    json!({
                        "p_organisation_id": organisation,
                        "p_luminovia_user_id": lv_id,
                        "p_request_id": random_uuid(),
                    }),
                )
                .await?,
            "Request scoped participant association",
        )?;
        if req_res != json!({ "status": "request_submitted" }) {
            return Err(QaError::new(format!(
                "Unexpected link request response: {req_res}"
            )));
        }
        let invitations = checked(
            learner
                .client
                .rpc_empty("my_company_participant_invitations")
                .await?,
            "Read own current company association request",
        )?;
        let arr = invitations
            .as_array()
            .ok_or_else(|| QaError::new("The participant invitation RPC returns a JSON array."))?;
        let invitation = arr
            .iter()
            .find(|row| row.get("organisation_id").and_then(Value::as_str) == Some(organisation))
            .ok_or_else(|| {
                QaError::new(
                    "The submitted participant association must appear in own invitations.",
                )
            })?;
        if invitation.get("source").and_then(Value::as_str) != Some("luminovia_user_id") {
            return Err(QaError::new(
                "Participant invitation source must be luminovia_user_id",
            ));
        }
        let version = invitation
            .get("version")
            .and_then(Value::as_i64)
            .ok_or_else(|| QaError::new("Invitation missing integer version"))?;
        let accept_res = checked(
            learner
                .client
                .rpc(
                    "accept_company_participant_invitation",
                    json!({
                        "p_organisation_id": organisation,
                        "p_expected_version": version,
                        "p_request_id": random_uuid(),
                    }),
                )
                .await?,
            "Accept association as the actual participant",
        )?;
        if accept_res
            != json!({
                "status": "accepted",
                "organisation_id": organisation,
                "version": version + 1,
            })
        {
            return Err(QaError::new(format!(
                "Unexpected accept response: {accept_res}"
            )));
        }
        Ok(())
    }

    async fn teardown(&self) -> Vec<QaError> {
        let mut errors = Vec::new();
        let deferred = {
            let mut guard = self.cleanups.lock().expect("cleanups mutex");
            std::mem::take(&mut *guard)
        };
        for cb in deferred.into_iter().rev() {
            if let Err(err) = cb.await {
                errors.push(err);
            }
        }
        let users = {
            let mut guard = self.users.lock().expect("users mutex");
            std::mem::take(&mut *guard)
        };
        if !users.is_empty() {
            let user_refs: Vec<&str> = users.iter().map(String::as_str).collect();
            match self
                .service
                .from("audit_events")
                .delete()
                .in_list("actor_id", &user_refs)
                .execute()
                .await
            {
                Ok(resp) => {
                    if let Err(err) = checked(resp, "Remove own test audit") {
                        errors.push(err);
                    }
                }
                Err(err) => errors.push(err),
            }
            for id in users {
                match self.service.admin_delete_user(&id).await {
                    Ok(resp) => {
                        if let Err(err) = checked(resp, "Remove own fictional account") {
                            errors.push(err);
                        }
                    }
                    Err(err) => errors.push(err),
                }
            }
        }
        errors
    }
}

/// Guards test mode, random project, and loopback API ports before running
/// `check(&fixture)`, cleaning up LIFO resources and fictional users afterward,
/// mirroring `withApiFixture` in `scripts/testing/api.mjs`.
pub async fn with_api_fixture<T, F, Fut>(run: F) -> Result<T, QaError>
where
    F: FnOnce(Arc<ApiFixture>) -> Fut,
    Fut: Future<Output = Result<T, QaError>>,
{
    let fixture = Arc::new(ApiFixture::init().await?);
    let outcome = super::util::CatchUnwindFuture(Box::pin(run(Arc::clone(&fixture)))).await;
    let cleanup_errors = fixture.teardown().await;
    let outcome = match outcome {
        Ok(res) => res,
        Err(payload) => std::panic::resume_unwind(payload),
    };
    if !cleanup_errors.is_empty() {
        let mut combined = String::from("Scoped API cleanup did not fully succeed:");
        if let Err(ref primary) = outcome {
            combined.push_str(&format!("\n- primary error: {primary}"));
        }
        for err in cleanup_errors {
            combined.push_str(&format!("\n- cleanup error: {err}"));
        }
        return Err(QaError::new(combined));
    }
    outcome
}

// ---------------------------------------------------------------------------
// Realtime (Phoenix Channels over RFC 6455 WebSocket)
// ---------------------------------------------------------------------------

trait AsyncStream: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> AsyncStream for T {}

struct WsConnection {
    reader: tokio::io::ReadHalf<Box<dyn AsyncStream>>,
    writer: tokio::io::WriteHalf<Box<dyn AsyncStream>>,
}

impl WsConnection {
    async fn connect(ws_url: &str) -> Result<Self, QaError> {
        let (is_tls, rest) = if let Some(r) = ws_url.strip_prefix("wss://") {
            (true, r)
        } else if let Some(r) = ws_url.strip_prefix("ws://") {
            (false, r)
        } else {
            return Err(QaError::new(format!("Unsupported WebSocket URL: {ws_url}")));
        };
        let (authority, path_and_query) = match rest.find('/') {
            Some(idx) => (&rest[..idx], &rest[idx..]),
            None => (rest, "/"),
        };
        let default_port = if is_tls { 443 } else { 80 };
        let (host, port) = if let Some(after) = authority.strip_prefix('[') {
            let close = after
                .find(']')
                .ok_or_else(|| QaError::new("Invalid IPv6 host in WebSocket URL"))?;
            let h = &after[..close];
            let p = after[close + 1..]
                .strip_prefix(':')
                .and_then(|s| s.parse::<u16>().ok())
                .unwrap_or(default_port);
            (h.to_owned(), p)
        } else if let Some((h, p)) = authority.split_once(':') {
            let port = p
                .parse::<u16>()
                .map_err(|_| QaError::new("Invalid port in WebSocket URL"))?;
            (h.to_owned(), port)
        } else {
            (authority.to_owned(), default_port)
        };

        let tcp = TcpStream::connect((host.as_str(), port)).await?;
        let mut stream: Box<dyn AsyncStream> = if is_tls {
            use rustls::pki_types::{CertificateDer, ServerName, pem::PemObject};
            use rustls_platform_verifier::BuilderVerifierExt;
            let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
            let builder = rustls::ClientConfig::builder_with_provider(provider.clone())
                .with_safe_default_protocol_versions()
                .map_err(|e| QaError::new(format!("TLS init failed: {e}")))?;
            let config = if let Some(cert_path) =
                std::env::var_os("SSL_CERT_FILE").filter(|s| !s.is_empty())
            {
                let pem = std::fs::read(std::path::Path::new(&cert_path))?;
                let extra_certs = <CertificateDer<'static> as PemObject>::pem_slice_iter(&pem)
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|e| QaError::new(format!("Invalid SSL_CERT_FILE PEM: {e}")))?;
                if extra_certs.is_empty() {
                    return Err(QaError::new(
                        "Invalid SSL_CERT_FILE PEM: no certificates found",
                    ));
                }
                let verifier =
                    rustls_platform_verifier::Verifier::new_with_extra_roots(extra_certs, provider)
                        .map_err(|e| QaError::new(format!("TLS init failed: {e}")))?;
                builder
                    .dangerous()
                    .with_custom_certificate_verifier(Arc::new(verifier))
                    .with_no_client_auth()
            } else {
                builder
                    .with_platform_verifier()
                    .map_err(|e| QaError::new(format!("TLS init failed: {e}")))?
                    .with_no_client_auth()
            };
            let server_name = ServerName::try_from(host)
                .map_err(|e| QaError::new(format!("Invalid TLS server name: {e}")))?;
            let connector = tokio_rustls::TlsConnector::from(Arc::new(config));
            let tls = connector
                .connect(server_name, tcp)
                .await
                .map_err(|e| QaError::new(format!("TLS connect failed: {e}")))?;
            Box::new(tls)
        } else {
            Box::new(tcp)
        };

        let mut key_bytes = [0_u8; 16];
        getrandom::fill(&mut key_bytes).map_err(|e| QaError::new(format!("CSPRNG error: {e}")))?;
        let sec_key = STANDARD.encode(key_bytes);

        let handshake = format!(
            "GET {path_and_query} HTTP/1.1\r\n\
             Host: {authority}\r\n\
             Upgrade: websocket\r\n\
             Connection: Upgrade\r\n\
             Sec-WebSocket-Key: {sec_key}\r\n\
             Sec-WebSocket-Version: 13\r\n\r\n"
        );
        stream.write_all(handshake.as_bytes()).await?;
        stream.flush().await?;

        let mut resp_buf = Vec::new();
        let mut byte = [0_u8; 1];
        loop {
            let n = stream.read(&mut byte).await?;
            if n == 0 {
                return Err(QaError::new("WebSocket handshake closed early"));
            }
            resp_buf.push(byte[0]);
            if resp_buf.ends_with(b"\r\n\r\n") {
                break;
            }
            if resp_buf.len() > 16384 {
                return Err(QaError::new("WebSocket handshake response too large"));
            }
        }
        let header_text = String::from_utf8_lossy(&resp_buf);
        let status_line = header_text.lines().next().unwrap_or_default();
        if !status_line.contains(" 101 ") {
            return Err(QaError::new(format!(
                "WebSocket upgrade rejected: {status_line}"
            )));
        }

        let mut sha = Sha1::new();
        sha.update(sec_key.as_bytes());
        sha.update(b"258EAFA5-E914-47DA-95CA-C5AB0DC85B11");
        let expected_accept = STANDARD.encode(sha.finalize());
        let accept_ok = header_text.lines().any(|line| {
            line.split_once(':').is_some_and(|(k, v)| {
                k.trim().eq_ignore_ascii_case("sec-websocket-accept") && v.trim() == expected_accept
            })
        });
        if !accept_ok {
            return Err(QaError::new("Invalid Sec-WebSocket-Accept header"));
        }

        let (reader, writer) = tokio::io::split(stream);
        Ok(Self { reader, writer })
    }
}

async fn write_ws_frame<W: AsyncWrite + Unpin>(
    writer: &mut W,
    opcode: u8,
    payload: &[u8],
) -> Result<(), QaError> {
    let mut header = Vec::with_capacity(14);
    header.push(0x80 | (opcode & 0x0f));
    let len = payload.len();
    if len < 126 {
        header.push(0x80 | (len as u8));
    } else if len <= u16::MAX as usize {
        header.push(0x80 | 126);
        header.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        header.push(0x80 | 127);
        header.extend_from_slice(&(len as u64).to_be_bytes());
    }
    let mut mask = [0_u8; 4];
    getrandom::fill(&mut mask).map_err(|e| QaError::new(format!("CSPRNG error: {e}")))?;
    header.extend_from_slice(&mask);
    writer.write_all(&header).await?;
    let mut masked = payload.to_vec();
    for (idx, b) in masked.iter_mut().enumerate() {
        *b ^= mask[idx % 4];
    }
    writer.write_all(&masked).await?;
    writer.flush().await?;
    Ok(())
}

async fn read_ws_frame<R: AsyncRead + Unpin>(
    reader: &mut R,
) -> Result<(bool, u8, Vec<u8>), QaError> {
    let mut head = [0_u8; 2];
    reader.read_exact(&mut head).await?;
    let fin = (head[0] & 0x80) != 0;
    let opcode = head[0] & 0x0f;
    let masked = (head[1] & 0x80) != 0;
    let len_code = head[1] & 0x7f;
    let payload_len = match len_code {
        0..=125 => len_code as usize,
        126 => {
            let mut ext = [0_u8; 2];
            reader.read_exact(&mut ext).await?;
            u16::from_be_bytes(ext) as usize
        }
        127 => {
            let mut ext = [0_u8; 8];
            reader.read_exact(&mut ext).await?;
            let n = u64::from_be_bytes(ext);
            usize::try_from(n).map_err(|_| QaError::new("WebSocket frame too large"))?
        }
        _ => unreachable!(),
    };
    if payload_len > 16 * 1024 * 1024 {
        return Err(QaError::new("WebSocket frame exceeds 16 MiB limit"));
    }
    let mut mask = [0_u8; 4];
    if masked {
        reader.read_exact(&mut mask).await?;
    }
    let mut payload = vec![0_u8; payload_len];
    reader.read_exact(&mut payload).await?;
    if masked {
        for (idx, b) in payload.iter_mut().enumerate() {
            *b ^= mask[idx % 4];
        }
    }
    Ok((fin, opcode, payload))
}

/// Active Realtime Postgres Changes subscription handle. Automatically closes the
/// WebSocket task on drop or [`RealtimeSubscription::unsubscribe`].
pub struct RealtimeSubscription {
    tx: mpsc::Sender<(u8, Vec<u8>)>,
    task: JoinHandle<()>,
}

impl RealtimeSubscription {
    pub async fn unsubscribe(self) {
        let _ = self.tx.send((0x08, Vec::new())).await;
        self.task.abort();
    }
}

impl Drop for RealtimeSubscription {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Subscribes to Supabase Realtime `postgres_changes` for `room_id=eq.{room}`
/// and waits for server filter registration, mirroring `subscribeToRoom` in
/// `scripts/testing/realtime.mjs`.
pub async fn subscribe_to_room(
    client: &SupabaseClient,
    room: &str,
    table: &str,
    event_types: &[&str],
    events: Arc<Mutex<Vec<Value>>>,
) -> Result<RealtimeSubscription, QaError> {
    let ws_base = if let Some(rest) = client.url().strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = client.url().strip_prefix("http://") {
        format!("ws://{rest}")
    } else {
        return Err(QaError::new("Invalid Supabase URL for Realtime"));
    };
    let ws_url = format!(
        "{ws_base}/realtime/v1/websocket?apikey={}&vsn=1.0.0",
        client.api_key()
    );
    let conn = WsConnection::connect(&ws_url).await?;
    let (mut ws_reader, mut ws_writer) = (conn.reader, conn.writer);

    let (out_tx, mut out_rx) = mpsc::channel::<(u8, Vec<u8>)>(64);
    let writer_handle = tokio::spawn(async move {
        while let Some((opcode, payload)) = out_rx.recv().await {
            if write_ws_frame(&mut ws_writer, opcode, &payload)
                .await
                .is_err()
            {
                break;
            }
            if opcode == 0x08 {
                break;
            }
        }
    });

    let topic = format!("realtime:qa-room-{}", random_uuid());
    let join_ref = "1";
    let pg_filters: Vec<Value> = event_types
        .iter()
        .map(|ev| {
            json!({
                "event": ev,
                "schema": "public",
                "table": table,
                "filter": format!("room_id=eq.{room}"),
            })
        })
        .collect();
    let join_msg = json!({
        "topic": topic,
        "event": "phx_join",
        "payload": {
            "config": {
                "broadcast": { "ack": false, "self": false },
                "presence": { "key": "", "enabled": false },
                "private": false,
                "postgres_changes": pg_filters,
                "postgres_changes_options": { "wait": true, "timeout": 15000 },
            },
            "access_token": client.access_token(),
        },
        "ref": join_ref,
    });
    out_tx
        .send((0x01, join_msg.to_string().into_bytes()))
        .await
        .map_err(|_| QaError::new("Realtime writer closed"))?;

    let (sub_tx, sub_rx) = tokio::sync::oneshot::channel::<Result<(), QaError>>();
    let mut sub_tx = Some(sub_tx);
    let expected_events: Vec<String> = event_types.iter().map(|s| s.to_ascii_lowercase()).collect();
    let out_tx_clone = out_tx.clone();
    let topic_clone = topic.clone();

    let task = tokio::spawn(async move {
        let mut bound_ids: Vec<i64> = Vec::new();
        let mut frag_buf: Vec<u8> = Vec::new();
        let mut hb_interval = tokio::time::interval(Duration::from_secs(25));
        hb_interval.tick().await;
        let mut hb_ref = 2_u64;

        loop {
            tokio::select! {
                _ = hb_interval.tick() => {
                    let hb = json!({
                        "topic": "phoenix",
                        "event": "heartbeat",
                        "payload": {},
                        "ref": hb_ref.to_string(),
                    });
                    hb_ref += 1;
                    if out_tx_clone.send((0x01, hb.to_string().into_bytes())).await.is_err() {
                        break;
                    }
                }
                frame = read_ws_frame(&mut ws_reader) => {
                    let Ok((fin, opcode, payload)) = frame else {
                        if let Some(tx) = sub_tx.take() {
                            let _ = tx.send(Err(QaError::new("Realtime socket closed before subscription")));
                        }
                        break;
                    };
                    match opcode {
                        0x08 => {
                            if let Some(tx) = sub_tx.take() {
                                let _ = tx.send(Err(QaError::new("Realtime channel closed")));
                            }
                            break;
                        }
                        0x09 => {
                            let _ = out_tx_clone.send((0x0A, payload)).await;
                        }
                        0x01 | 0x00 => {
                            frag_buf.extend_from_slice(&payload);
                            if !fin {
                                continue;
                            }
                            let text = String::from_utf8_lossy(&frag_buf).into_owned();
                            frag_buf.clear();
                            let Ok(msg) = serde_json::from_str::<Value>(&text) else {
                                continue;
                            };
                            let msg_event = msg.get("event").and_then(Value::as_str).unwrap_or_default();
                            let msg_ref = msg.get("ref").and_then(Value::as_str);
                            let msg_topic = msg.get("topic").and_then(Value::as_str).unwrap_or_default();

                            if msg_event == "phx_reply" && msg_ref == Some(join_ref) && msg_topic == topic_clone {
                                let status = msg.get("payload").and_then(|p| p.get("status")).and_then(Value::as_str);
                                if status == Some("ok") {
                                    if let Some(changes) = msg
                                        .get("payload")
                                        .and_then(|p| p.get("response"))
                                        .and_then(|r| r.get("postgres_changes"))
                                        .and_then(Value::as_array)
                                    {
                                        bound_ids = changes
                                            .iter()
                                            .filter_map(|item| item.get("id").and_then(Value::as_i64))
                                            .collect();
                                    }
                                    if let Some(tx) = sub_tx.take() {
                                        let _ = tx.send(Ok(()));
                                    }
                                } else {
                                    let reason = msg
                                        .get("payload")
                                        .and_then(|p| p.get("response"))
                                        .map(Value::to_string)
                                        .unwrap_or_else(|| "CHANNEL_ERROR".to_owned());
                                    if let Some(tx) = sub_tx.take() {
                                        let _ = tx.send(Err(QaError::new(reason)));
                                    }
                                    break;
                                }
                            } else if msg_event == "postgres_changes" && msg_topic == topic_clone {
                                let ids_match = msg
                                    .get("payload")
                                    .and_then(|p| p.get("ids"))
                                    .and_then(Value::as_array)
                                    .is_some_and(|ids| {
                                        bound_ids.is_empty()
                                            || ids.iter().filter_map(Value::as_i64).any(|id| bound_ids.contains(&id))
                                    });
                                let change_type = msg
                                    .get("payload")
                                    .and_then(|p| p.get("data"))
                                    .and_then(|d| d.get("type"))
                                    .and_then(Value::as_str)
                                    .map(str::to_ascii_lowercase);
                                if ids_match
                                    && change_type.as_ref().is_some_and(|ct| {
                                        expected_events.iter().any(|e| e == "*" || e == ct)
                                    })
                                    && let Some(record) = msg
                                        .get("payload")
                                        .and_then(|p| p.get("data"))
                                        .and_then(|d| d.get("record"))
                                        .cloned()
                                {
                                    events.lock().expect("events mutex").push(record);
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        writer_handle.abort();
    });

    match timeout(Duration::from_secs(25), sub_rx).await {
        Ok(Ok(Ok(()))) => Ok(RealtimeSubscription { tx: out_tx, task }),
        Ok(Ok(Err(err))) => {
            task.abort();
            Err(err)
        }
        Ok(Err(_)) => {
            task.abort();
            Err(QaError::new(format!(
                "Realtime subscription closed: {table}"
            )))
        }
        Err(_) => {
            task.abort();
            Err(QaError::new(format!(
                "Realtime subscription timeout: {table}"
            )))
        }
    }
}

/// Polls `predicate` every 50ms until it returns `true` or `timeout_dur`
/// elapses, mirroring `eventually` in `scripts/testing/realtime.mjs`.
pub async fn eventually<F>(
    mut predicate: F,
    label: &str,
    timeout_dur: Option<Duration>,
) -> Result<(), QaError>
where
    F: FnMut() -> bool,
{
    let deadline = Instant::now() + timeout_dur.unwrap_or_else(|| Duration::from_secs(10));
    while Instant::now() < deadline {
        if predicate() {
            return Ok(());
        }
        sleep(Duration::from_millis(50)).await;
    }
    Err(QaError::new(label))
}
