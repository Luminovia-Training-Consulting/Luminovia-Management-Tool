//! Local gateway handler for `/functions/v1/files`:
//! - Public GET/HEAD `academy-pwa-manifest` and `academy-pwa-image`
//! - Academy branding uploads (`?mode=academy-logo` / `?mode=academy-pwa-icon`)
//! - Multipart upload quarantine/scan/promotion with `with_upload_lease`
//! - Authenticated downloads (standard, avatar, job source, peer feedback,
//!   expense receipts, SCORM/H5P packages, qualification/contract evidence)

use super::{
    GatewayState, bearer_token, cors_headers, empty_response, error_response,
    invalid_transport_headers, is_json_content_type, is_uuid, json_response, secure_headers,
    single_header,
};
use axum::{
    body::Body,
    http::{HeaderMap, HeaderValue, Method, Request, Response, StatusCode, header},
    response::IntoResponse,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use http_body_util::{BodyExt, Limited};
use hyper::body::Incoming;
use luminovia_db::invoice_repository::file_worker;
use luminovia_domain::{
    file_verification::FILE_VALIDATION_RECEIPT,
    problem::ApiError,
    upload_lease::{UploadLeaseDependencies, UploadLeaseError, UploadWrites, with_upload_lease},
    upload_policy::{Detection, MAX_FILE_SIZE, canonical_sha256, validate_file},
};
use reqwest::Url;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    io::Cursor,
    net::{IpAddr, SocketAddr},
    sync::Arc,
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::TcpStream,
    sync::Semaphore,
    time::timeout,
};
use unicode_normalization::UnicodeNormalization;

type Failure = (u16, &'static str);
const FAILED_UPLOAD: Failure = (503, "upload_failed");
const BAD: Failure = (400, "invalid_request");
const CONFLICT: Failure = (409, "idempotency_conflict");
const DENIED: Failure = (403, "access_denied");
const DELETION: Failure = (503, "deletion_unavailable");
const LOGO_LIMIT: usize = 256 * 1024;
const ICON_LIMIT: usize = 1_000_000;
const MAX_AVATAR: usize = 2 * 1024 * 1024;
const MAX_SOURCE_BYTES: usize = 10 * 1024 * 1024;
const MAX_ACCESS_BYTES: usize = 10 * 1024 * 1024;
const MAX_JSON_BODY: usize = 4096;
const DOCX: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";
const XLSX: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";
const PPTX: &str = "application/vnd.openxmlformats-officedocument.presentationml.presentation";

static UPLOAD_SLOT: Semaphore = Semaphore::const_new(3);

struct LeaseError(Failure);
impl UploadLeaseError for LeaseError {
    fn deletion_unavailable() -> Self {
        Self(DELETION)
    }
}

pub async fn handle(state: Arc<GatewayState>, request: Request<Incoming>) -> Response<Body> {
    if invalid_transport_headers(request.headers()) {
        return error_response(StatusCode::BAD_REQUEST, "invalid_request", HeaderMap::new());
    }
    if matches!(*request.method(), Method::GET | Method::HEAD) {
        let query_str = request.uri().query().unwrap_or_default();
        if let Some(resp) = handle_public_pwa_asset(&state, request.method(), query_str).await {
            return resp;
        }
    }
    let Ok(Some(origin)) = state.check_origin(request.headers(), true) else {
        return error_response(
            StatusCode::FORBIDDEN,
            "origin_not_allowed",
            HeaderMap::new(),
        );
    };
    let mut cors = cors_headers(
        &origin,
        "POST, OPTIONS",
        Some("Content-Disposition,X-Avatar-Version"),
    );
    match *request.method() {
        Method::OPTIONS => return empty_response(StatusCode::NO_CONTENT, cors),
        Method::POST => {}
        _ => {
            cors.insert(header::ALLOW, HeaderValue::from_static("POST, OPTIONS"));
            return error_response(StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed", cors);
        }
    }
    let Some(token) = bearer_token(request.headers()).map(str::to_owned) else {
        return error_response(StatusCode::UNAUTHORIZED, "authentication_required", cors);
    };
    let content_type = single_header(request.headers(), header::CONTENT_TYPE.as_str())
        .unwrap_or_default()
        .to_owned();
    let query_raw = request.uri().query().unwrap_or_default().to_owned();
    let query_search = if query_raw.is_empty() {
        String::new()
    } else {
        format!("?{query_raw}")
    };
    let parsed_query: Vec<(String, String)> = form_urlencoded::parse(query_raw.as_bytes())
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    let mode = parsed_query
        .iter()
        .find(|(k, _)| k == "mode")
        .map(|(_, v)| v.as_str())
        .unwrap_or_default();

    if matches!(mode, "academy-logo" | "academy-pwa-icon") {
        let logo = mode == "academy-logo";
        if content_type.len() > 256 || query_raw.len() > 256 {
            return error_response(StatusCode::BAD_REQUEST, "invalid_request", cors);
        }
        let raw =
            serde_json::to_vec(&json!({"mode": mode, "query": parsed_query})).unwrap_or_default();
        let Some(version) = file_worker::academy_asset_input(&raw)
            .as_i64()
            .and_then(|n| i32::try_from(n).ok())
        else {
            return error_response(StatusCode::BAD_REQUEST, "invalid_request", cors);
        };
        return match handle_branding(
            &state,
            &token,
            logo,
            version,
            &content_type,
            request.into_body(),
        )
        .await
        {
            Ok(data) => json_response(StatusCode::OK, &data, cors),
            Err((code, msg)) => error_response(
                StatusCode::from_u16(code).unwrap_or(StatusCode::SERVICE_UNAVAILABLE),
                msg,
                cors,
            ),
        };
    }

    let media = content_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if media == "multipart/form-data" {
        let mut document = None;
        return match process_upload(
            &state,
            &token,
            &query_search,
            &content_type,
            request.into_body(),
            &mut document,
        )
        .await
        {
            Ok(doc) => json_response(StatusCode::OK, &json!({"document": doc}), cors),
            Err((status, reason)) => {
                let mut headers = cors;
                secure_headers(&mut headers, None);
                let document_id = if matches!(reason, "scan_rejected" | "scanner_unavailable") {
                    document.as_ref().and_then(Value::as_str)
                } else {
                    None
                };
                ApiError::from_slug(
                    StatusCode::from_u16(status).unwrap_or(StatusCode::SERVICE_UNAVAILABLE),
                    reason,
                )
                .with_document_id(document_id)
                .with_headers(headers)
                .into_response()
            }
        };
    }

    if !is_json_content_type(request.headers()) {
        return error_response(StatusCode::UNSUPPORTED_MEDIA_TYPE, "json_required", cors);
    }
    let Ok(collected) = Limited::new(request.into_body(), MAX_JSON_BODY)
        .collect()
        .await
    else {
        return error_response(StatusCode::PAYLOAD_TOO_LARGE, "file_size", cors);
    };
    let Ok(input) = serde_json::from_slice::<Value>(&collected.to_bytes()) else {
        return error_response(StatusCode::BAD_REQUEST, "invalid_request", cors);
    };
    if !file_worker::file_download_request(&query_search, &input) {
        return error_response(StatusCode::BAD_REQUEST, "invalid_request", cors);
    }
    let actor = match state.authenticate(&token).await {
        Ok(Some(actor)) => actor,
        Ok(None) => {
            return error_response(StatusCode::UNAUTHORIZED, "authentication_required", cors);
        }
        Err(()) => {
            return error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "download_unavailable",
                cors,
            );
        }
    };
    match handle_download(&state, &token, &actor, &input).await {
        Ok((bytes, mime, filename_or_version)) => {
            if input["action"] == "job_source_available" && bytes.is_empty() {
                return empty_response(StatusCode::NO_CONTENT, cors);
            }
            let avatar = input["action"] == "avatar";
            let disposition = if avatar {
                "inline; filename=\"avatar.png\"".to_owned()
            } else {
                filename_or_version.clone()
            };
            let (Ok(mime_val), Ok(disp_val)) = (
                HeaderValue::from_str(&mime),
                HeaderValue::from_str(&disposition),
            ) else {
                return error_response(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "service_unavailable",
                    cors,
                );
            };
            let mut headers = cors;
            headers.insert(header::CONTENT_TYPE, mime_val);
            headers.insert(header::CONTENT_DISPOSITION, disp_val);
            headers.insert(
                header::HeaderName::from_static("content-security-policy"),
                HeaderValue::from_static("default-src 'none'; sandbox"),
            );
            if avatar {
                if !is_uuid(&filename_or_version) {
                    return error_response(
                        StatusCode::SERVICE_UNAVAILABLE,
                        "service_unavailable",
                        headers,
                    );
                }
                let Ok(version) = HeaderValue::from_str(&filename_or_version) else {
                    return error_response(
                        StatusCode::SERVICE_UNAVAILABLE,
                        "service_unavailable",
                        headers,
                    );
                };
                headers.insert(header::HeaderName::from_static("x-avatar-version"), version);
            }
            secure_headers(&mut headers, Some(&origin));
            let mut resp = Response::new(Body::from(bytes));
            *resp.status_mut() = StatusCode::OK;
            *resp.headers_mut() = headers;
            resp
        }
        Err((status, message)) => error_response(
            StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
            message,
            cors,
        ),
    }
}

async fn handle_public_pwa_asset(
    state: &GatewayState,
    method: &Method,
    query_str: &str,
) -> Option<Response<Body>> {
    let query: Vec<(String, String)> = form_urlencoded::parse(query_str.as_bytes())
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    let mode = query
        .iter()
        .find(|(k, _)| k == "mode")
        .map(|(_, v)| v.as_str())?;
    if !matches!(mode, "academy-pwa-manifest" | "academy-pwa-image") {
        return None;
    }
    let mut base_headers = HeaderMap::new();
    base_headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    base_headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    base_headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    let empty_with = |status: StatusCode| {
        let mut resp = Response::new(Body::empty());
        *resp.status_mut() = status;
        *resp.headers_mut() = base_headers.clone();
        resp
    };
    let manifest = mode == "academy-pwa-manifest";
    if manifest && query.len() != 1 {
        return Some(empty_with(StatusCode::NOT_FOUND));
    }
    let brand = if manifest {
        match state
            .service_rpc_ok("academy_pwa_manifest", &json!({}))
            .await
        {
            Ok(val) => Some(val),
            Err(_) => return Some(empty_with(StatusCode::SERVICE_UNAVAILABLE)),
        }
    } else {
        None
    };
    let proj_input = serde_json::to_vec(&json!({ "query": query, "brand": brand })).ok()?;
    let asset = file_worker::academy_public_asset(&proj_input);
    if asset.is_null() {
        return Some(empty_with(StatusCode::NOT_FOUND));
    }
    if manifest {
        let Some(m) = asset.get("manifest").filter(|v| !v.is_null()) else {
            return Some(empty_with(StatusCode::NOT_FOUND));
        };
        let Ok(bytes) = serde_json::to_vec(m) else {
            return Some(empty_with(StatusCode::SERVICE_UNAVAILABLE));
        };
        let mut h = base_headers;
        h.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/manifest+json; charset=utf-8"),
        );
        let mut resp = Response::new(if *method == Method::HEAD {
            Body::empty()
        } else {
            Body::from(bytes)
        });
        *resp.status_mut() = StatusCode::OK;
        *resp.headers_mut() = h;
        return Some(resp);
    }
    let Some(variant) = asset.get("variant").and_then(Value::as_str) else {
        return Some(empty_with(StatusCode::NOT_FOUND));
    };
    let version = asset.get("version").cloned().unwrap_or(Value::Null);
    let payload = match state
        .service_rpc_ok(
            "read_academy_pwa_icon",
            &json!({"p_variant": variant, "p_version": version}),
        )
        .await
    {
        Ok(val) => val,
        Err(_) => return Some(empty_with(StatusCode::SERVICE_UNAVAILABLE)),
    };
    let Some(b64) = payload
        .as_str()
        .filter(|s| s.len() >= 76 && s.len() <= 1_333_336)
    else {
        return Some(empty_with(StatusCode::NOT_FOUND));
    };
    let Ok(bytes) = STANDARD.decode(b64) else {
        return Some(empty_with(StatusCode::NOT_FOUND));
    };
    let mut h = base_headers;
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("image/png"));
    let mut resp = Response::new(if *method == Method::HEAD {
        Body::empty()
    } else {
        Body::from(bytes)
    });
    *resp.status_mut() = StatusCode::OK;
    *resp.headers_mut() = h;
    Some(resp)
}

async fn handle_branding(
    state: &GatewayState,
    token: &str,
    logo: bool,
    version: i32,
    content_type: &str,
    body: Incoming,
) -> Result<Value, Failure> {
    let fail = |code: u16| match code {
        409 => (409, if logo { "logo_changed" } else { "icon_changed" }),
        401 => (401, "authentication_required"),
        403 => (403, "access_denied"),
        _ => FAILED_UPLOAD,
    };
    let auth_rpc = if logo {
        "check_academy_logo_write"
    } else {
        "check_academy_pwa_icon_write"
    };
    let actor = state
        .caller_rpc_ok(
            token,
            auth_rpc,
            &json!({"p_expected_version": version, "p_include_actor": true}),
        )
        .await
        .map_err(fail)?
        .as_str()
        .filter(|s| is_uuid(s))
        .map(str::to_owned)
        .ok_or(FAILED_UPLOAD)?;

    if logo {
        if !content_type
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .eq_ignore_ascii_case("image/png")
        {
            return Err((415, "unsupported_type"));
        }
        let bytes = Limited::new(body, LOGO_LIMIT)
            .collect()
            .await
            .map_err(|_| (413, "file_size"))?
            .to_bytes();
        if bytes.len() > LOGO_LIMIT {
            return Err((413, "file_size"));
        }
        let Some((w, h)) = file_worker::validate_avatar_bytes(&bytes, LOGO_LIMIT + 1) else {
            return Err((415, "invalid_logo"));
        };
        if !(1..=512).contains(&w) || !(1..=512).contains(&h) {
            return Err((415, "invalid_logo"));
        }
        let after = state
            .caller_rpc_ok(
                token,
                auth_rpc,
                &json!({"p_expected_version": version, "p_include_actor": true}),
            )
            .await
            .map_err(fail)?;
        if after.as_str() != Some(actor.as_str()) {
            return Err(DENIED);
        }
        let mut hex = String::with_capacity(bytes.len() * 2);
        for b in bytes.iter() {
            use std::fmt::Write as _;
            let _ = write!(hex, "{b:02x}");
        }
        return state
            .service_rpc_ok(
                "publish_academy_scanned_logo",
                &json!({
                    "p_actor": actor,
                    "p_expected_version": version,
                    "p_png_hex": hex,
                    "p_scanner": FILE_VALIDATION_RECEIPT,
                }),
            )
            .await
            .map_err(fail);
    }

    if !content_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .eq_ignore_ascii_case("multipart/form-data")
    {
        return Err((415, "unsupported_type"));
    }
    let boundary = multer::parse_boundary(content_type).map_err(|_| BAD)?;
    let mut multipart = multer::Multipart::new(
        Limited::new(body, LOGO_LIMIT + 2 * ICON_LIMIT + 16_384).into_data_stream(),
        boundary,
    );
    let caps = [
        ("icon_192", LOGO_LIMIT, 192u32),
        ("icon_512", ICON_LIMIT, 512u32),
        ("maskable_512", ICON_LIMIT, 512u32),
    ];
    let mut results = BTreeMap::new();
    while let Some(mut field) = multipart.next_field().await.map_err(|_| BAD)? {
        let name = field.name().ok_or(BAD)?.to_owned();
        let (_, limit, edge) = caps.iter().find(|(n, _, _)| *n == name).ok_or(BAD)?;
        if field.file_name().is_none() || results.contains_key(&name) {
            return Err(BAD);
        }
        if field.content_type().map(|v| v.to_string()).as_deref() != Some("image/png") {
            return Err((415, "unsupported_type"));
        }
        let mut data = Vec::new();
        while let Some(chunk) = field.chunk().await.map_err(|_| BAD)? {
            if chunk.len() > limit.saturating_sub(data.len()) {
                return Err((413, "file_size"));
            }
            data.extend_from_slice(&chunk);
        }
        let Some((w, h)) = file_worker::validate_avatar_bytes(&data, limit + 1) else {
            return Err((415, "invalid_icon"));
        };
        if w != *edge || h != *edge {
            return Err((415, "invalid_icon"));
        }
        results.insert(name, STANDARD.encode(&data));
    }
    let mut take = |key: &str| results.remove(key).ok_or(BAD);
    let icon_192 = take("icon_192")?;
    let icon_512 = take("icon_512")?;
    let maskable_512 = take("maskable_512")?;
    let after = state
        .caller_rpc_ok(
            token,
            auth_rpc,
            &json!({"p_expected_version": version, "p_include_actor": true}),
        )
        .await
        .map_err(fail)?;
    if after.as_str() != Some(actor.as_str()) {
        return Err(DENIED);
    }
    state
        .service_rpc_ok(
            "publish_academy_scanned_pwa_icon",
            &json!({
                "p_actor": actor,
                "p_expected_version": version,
                "p_icon_192_base64": icon_192,
                "p_icon_512_base64": icon_512,
                "p_maskable_512_base64": maskable_512,
                "p_scanners": [FILE_VALIDATION_RECEIPT, FILE_VALIDATION_RECEIPT, FILE_VALIDATION_RECEIPT],
            }),
        )
        .await
        .map_err(fail)
}

struct UploadVersion<'a> {
    state: &'a GatewayState,
    token: &'a str,
    plan: &'a Value,
    doc: &'a str,
    version: &'a str,
    path: &'a str,
    digest: &'a str,
    mime: &'a str,
}

impl UploadLeaseDependencies for UploadVersion<'_> {
    type Lease = String;
    type Error = LeaseError;
    async fn begin(&self) -> Result<String, LeaseError> {
        if let Some(scan) = self.plan["scan"].as_str() {
            protected_scan(
                self.state,
                scan,
                self.doc,
                self.version,
                ScanStep {
                    action: "begin",
                    lease_id: None,
                    sha256: Some(self.digest),
                    scanner_version: None,
                },
            )
            .await
            .map_err(LeaseError)
        } else {
            let val = self
                .state
                .file_worker_call(
                    "deletion_upload_begin",
                    &json!({"p_document_id": self.doc, "p_version_id": self.version}),
                )
                .await
                .map_err(|code| LeaseError(worker_err(code)))?;
            val.as_str()
                .filter(|s| is_uuid(s))
                .map(str::to_owned)
                .ok_or(LeaseError(DELETION))
        }
    }
    async fn end(&self, lease: String) -> Result<(), LeaseError> {
        if let Some(scan) = self.plan["scan"].as_str() {
            protected_scan(
                self.state,
                scan,
                self.doc,
                self.version,
                ScanStep {
                    action: "end",
                    lease_id: Some(&lease),
                    sha256: None,
                    scanner_version: None,
                },
            )
            .await
            .map(|_| ())
            .map_err(LeaseError)
        } else {
            self.state
                .file_worker_call("deletion_upload_end", &json!({"p_lease_id": lease}))
                .await
                .map(|_| ())
                .map_err(|code| LeaseError(worker_err(code)))
        }
    }
}

async fn process_upload(
    state: &GatewayState,
    token: &str,
    query: &str,
    content_type: &str,
    body: Incoming,
    document: &mut Option<Value>,
) -> Result<Value, Failure> {
    let _permit = timeout(Duration::from_secs(10), UPLOAD_SLOT.acquire())
        .await
        .map_err(|_| (429, "upload_busy"))?
        .map_err(|_| FAILED_UPLOAD)?;
    let actor = state
        .authenticate(token)
        .await
        .map_err(|_| FAILED_UPLOAD)?
        .ok_or((401, "authentication_required"))?;
    let (limit, archive) = file_worker::multipart_limits(query).ok_or(BAD)?;
    let form = parse_multipart(Body::new(body), content_type, limit).await?;
    let size = form.bytes.len();
    let plan =
        file_worker::upload_input_parts(query, &form.name, &form.mime, &form.fields).ok_or(BAD)?;
    let avatar = plan["kind"] == "avatar";
    if size == 0 || size > limit || (avatar && size >= 1_000_000) {
        return Err((413, "file_size"));
    }
    let invalid = (415, "unsupported_type");
    let expected = plan["expectedMime"].as_str().ok_or(invalid)?;
    if plan["pdf"] == true && expected != "application/pdf" {
        return Err(invalid);
    }
    let name = form.name;
    let declared = form.mime;
    let (bytes, name, digest, mime) = tokio::task::spawn_blocking(move || {
        let bytes = form.bytes;
        let detection = if archive.is_none() {
            detect_format(&bytes)
        } else {
            Detection::NoMatch
        };
        let mime =
            validate_file(&bytes, &name, &declared, detection, archive).map_err(|_| invalid)?;
        if avatar
            && (mime != "image/png"
                || file_worker::validate_avatar_bytes(&bytes, 1_000_000).is_none())
        {
            return Err((400, "avatar_image_invalid"));
        }
        let digest = luminovia_domain::hex::encode_lower(&Sha256::digest(&bytes));
        Ok((bytes, name, digest, mime))
    })
    .await
    .map_err(|_| FAILED_UPLOAD)??;
    if mime != expected {
        return Err(invalid);
    }
    let reserve = &plan["reservation"];
    let mut args = reserve["args"].clone();
    args["p_name"] = json!(name);
    args["p_size"] = json!(size);
    args["p_client_id"] = plan["clientId"].clone();
    if reserve["mime"] == true {
        args["p_mime"] = json!(mime);
    }
    if reserve["digest"] == true {
        args["p_sha256"] = json!(digest);
    }
    let reservation = state
        .caller_rpc_ok(token, reserve["operation"].as_str().ok_or(BAD)?, &args)
        .await
        .map_err(|e| match e {
            409 => CONFLICT,
            400 | 401 | 403 => (403, "upload_not_allowed"),
            _ => FAILED_UPLOAD,
        })?;
    let doc = reservation["document_id"]
        .as_str()
        .filter(|s| is_uuid(s))
        .ok_or(FAILED_UPLOAD)?;
    let version = reservation["version_id"]
        .as_str()
        .filter(|s| is_uuid(s))
        .ok_or(FAILED_UPLOAD)?;
    let path = reservation["object_path"].as_str().ok_or(FAILED_UPLOAD)?;
    if reserve["digest"] == true && path != format!("{actor}/{doc}/{version}") {
        return Err(FAILED_UPLOAD);
    }
    *document = Some(json!(doc));
    let item = UploadVersion {
        state,
        token,
        plan: &plan,
        doc,
        version,
        path,
        digest: &digest,
        mime,
    };
    let (visible, settled) = item.current_state().await?;
    if settled {
        return item.finish().await;
    }
    let source = &item;
    with_upload_lease(source, |lease, writes| async move {
        source
            .write(&lease, writes, bytes, visible["kind"] == "invoice")
            .await
            .map_err(LeaseError)
    })
    .await
    .map_err(|e| e.0)
}

impl UploadVersion<'_> {
    async fn current_state(&self) -> Result<(Value, bool), Failure> {
        let (doc, observed) = if let Some(lookup) = self.plan.get("lookup").filter(|v| !v.is_null())
        {
            let op = lookup["operation"].as_str().ok_or(FAILED_UPLOAD)?;
            let mut args = lookup["args"].as_object().cloned().unwrap_or_default();
            args.insert("p_document_id".into(), json!(self.doc));
            args.insert("p_version_id".into(), json!(self.version));
            let mut status = self
                .state
                .caller_rpc_ok(self.token, op, &Value::Object(args))
                .await
                .map_err(|_| DENIED)?;
            let doc = status
                .get_mut("document")
                .filter(|v| v.is_object())
                .map(Value::take)
                .ok_or(DENIED)?;
            if lookup["kind"]
                .as_str()
                .is_some_and(|kind| doc["kind"].as_str() != Some(kind))
            {
                return Err(DENIED);
            }
            (
                doc.clone(),
                json!({"sha256": status["sha256"], "status": doc["status"]}),
            )
        } else {
            let doc = read_document_row(self.state, self.token, self.doc)
                .await
                .map_err(|_| DENIED)?;
            let observed = read_version_row(self.state, self.token, self.doc, self.version)
                .await
                .map_err(|_| FAILED_UPLOAD)?;
            (doc, observed)
        };
        if doc["id"] != self.doc {
            return Err(DENIED);
        }
        let settled = upload_terminal(&doc, &observed, self.version, self.digest)?;
        Ok((doc, settled))
    }

    async fn finish(&self) -> Result<Value, Failure> {
        let _ = storage_remove(self.state, false, self.path).await;
        match self.current_state().await? {
            (doc, true) => Ok(doc),
            _ => Err(FAILED_UPLOAD),
        }
    }

    async fn record(
        &self,
        lease: &str,
        action: &str,
        scanner: Option<&str>,
        invoice: bool,
    ) -> Result<(), Failure> {
        let hash = matches!(action, "clean" | "rejected").then_some(self.digest);
        if let Some(scan) = self.plan["scan"].as_str() {
            if action == "start" {
                return Ok(());
            }
            protected_scan(
                self.state,
                scan,
                self.doc,
                self.version,
                ScanStep {
                    action,
                    lease_id: Some(lease),
                    sha256: hash,
                    scanner_version: scanner,
                },
            )
            .await?;
        } else {
            let mut args = json!({
                "p_document_id": self.doc,
                "p_version_id": self.version,
                "p_lease_id": lease
            });
            if action != "start" {
                args["p_sha256"] = json!(hash);
                args["p_scanner_version"] = json!(scanner);
            }
            let op = match action {
                "start" => "start_document_upload_scan",
                "clean" if invoice => "complete_invoice_upload",
                "clean" => "complete_document_upload",
                "scan_error" | "rejected" => {
                    args["p_outcome"] = json!(action);
                    "record_document_upload_scan_failure"
                }
                _ => return Err(FAILED_UPLOAD),
            };
            self.state
                .file_worker_call(op, &args)
                .await
                .map_err(worker_err)?;
        }
        Ok(())
    }

    async fn write(
        &self,
        lease: &str,
        writes: UploadWrites,
        bytes: Vec<u8>,
        invoice: bool,
    ) -> Result<Value, Failure> {
        if self.plan["scan"].is_null() && self.current_state().await?.1 {
            return self.finish().await;
        }
        let size = bytes.len();
        let stored = bytes::Bytes::from(bytes);
        let map = |e: u16| if e == 409 { CONFLICT } else { FAILED_UPLOAD };
        if !object_matches(
            self.state,
            "portal-quarantine",
            self.path,
            size,
            self.digest,
        )
        .await
        .map_err(map)?
        {
            let ack = writes.begin().map_err(|_| DELETION)?;
            storage_upload(self.state, false, self.path, self.mime, stored.clone())
                .await
                .map_err(|_| FAILED_UPLOAD)?;
            ack.acknowledge();
            if !object_matches(
                self.state,
                "portal-quarantine",
                self.path,
                size,
                self.digest,
            )
            .await
            .map_err(map)?
            {
                return Err(FAILED_UPLOAD);
            }
        }
        self.record(lease, "start", None, invoice).await?;
        let verdict = scan_bytes(self.state.clamav_addr.as_deref(), &stored).await;
        let (latest, settled) = self.current_state().await?;
        if settled {
            return self.finish().await;
        }
        if (latest["kind"] == "invoice") != invoice {
            return Err(DENIED);
        }
        let version = match verdict {
            Err(()) => {
                self.record(lease, "scan_error", None, invoice).await?;
                return Err((503, "scanner_unavailable"));
            }
            Ok((false, v)) => {
                self.record(lease, "rejected", Some(&v), invoice).await?;
                return Err((422, "scan_rejected"));
            }
            Ok((true, v)) => v,
        };
        if invoice
            && self
                .state
                .caller_rpc_ok(
                    self.token,
                    "can_finalize_invoice_upload",
                    &json!({"p_document_id": self.doc, "p_version_id": self.version}),
                )
                .await
                .map_err(|_| DENIED)?
                != true
        {
            return Err(DENIED);
        }
        if object_matches(self.state, "portal-clean", self.path, size, self.digest)
            .await
            .map_err(map)?
        {
            drop(stored);
        } else {
            let ack = writes.begin().map_err(|_| DELETION)?;
            storage_upload(self.state, true, self.path, self.mime, stored)
                .await
                .map_err(|_| FAILED_UPLOAD)?;
            ack.acknowledge();
        }
        if let Err(failure) = self.record(lease, "clean", Some(&version), invoice).await {
            if self.plan["submissionRun"].is_string() && failure.0 == 403 {
                let ack = writes.begin().map_err(|_| DELETION)?;
                storage_remove(self.state, true, self.path)
                    .await
                    .map_err(|_| DELETION)?;
                ack.acknowledge();
            }
            return Err(failure);
        }
        self.finish().await
    }
}

/// One protected-scan lifecycle step for a document version.
struct ScanStep<'a> {
    action: &'a str,
    lease_id: Option<&'a str>,
    sha256: Option<&'a str>,
    scanner_version: Option<&'a str>,
}

async fn protected_scan(
    state: &GatewayState,
    operation: &str,
    document_id: &str,
    version_id: &str,
    step: ScanStep<'_>,
) -> Result<String, Failure> {
    let ScanStep {
        action,
        lease_id,
        sha256,
        scanner_version,
    } = step;
    if !matches!(
        operation,
        "learning_upload_scan" | "course_submission_scan" | "academy_course_material_scan"
    ) || !matches!(
        action,
        "begin" | "end" | "scan_error" | "rejected" | "clean"
    ) {
        return Err(BAD);
    }
    let val = state
        .file_worker_call(
            operation,
            &json!({
                "p_document_id": document_id,
                "p_version_id": version_id,
                "p_action": action,
                "p_lease_id": lease_id,
                "p_sha256": sha256,
                "p_scanner_version": scanner_version
            }),
        )
        .await
        .map_err(worker_err)?;
    val.as_str()
        .filter(|s| is_uuid(s) && lease_id.is_none_or(|l| l == *s))
        .map(str::to_owned)
        .ok_or(DELETION)
}

fn worker_err(code: u16) -> Failure {
    match code {
        403 => (403, "access_denied"),
        409 => (409, "version_superseded"),
        _ => DELETION,
    }
}

fn upload_terminal(
    doc: &Value,
    observed: &Value,
    version: &str,
    digest: &str,
) -> Result<bool, Failure> {
    if doc["current_version_id"].as_str() != Some(version) {
        return Err((409, "version_superseded"));
    }
    if observed.is_null() {
        return Err(FAILED_UPLOAD);
    }
    if observed["sha256"].as_str().is_some_and(|sha| sha != digest) {
        return Err(CONFLICT);
    }
    match doc["status"].as_str() {
        Some("clean") if observed["status"] == "clean" && observed["sha256"].as_str().is_some() => {
            Ok(true)
        }
        Some("clean") => Err(FAILED_UPLOAD),
        Some("rejected") => Err((422, "scan_rejected")),
        _ if observed["status"] == "clean" || observed["status"] == "rejected" => {
            Err(FAILED_UPLOAD)
        }
        _ => Ok(false),
    }
}

async fn scan_bytes(clamav_addr: Option<&str>, bytes: &[u8]) -> Result<(bool, String), ()> {
    if bytes.is_empty() || bytes.len() > MAX_FILE_SIZE {
        return Err(());
    }
    let Some(raw_addr) = clamav_addr else {
        return Ok((true, FILE_VALIDATION_RECEIPT.to_owned()));
    };
    let addr: SocketAddr = raw_addr.parse().map_err(|_| ())?;
    let ip = addr.ip();
    let private = ip.is_loopback()
        || match ip {
            IpAddr::V4(v) => v.is_private() || v.is_link_local(),
            IpAddr::V6(v) => v.is_unique_local() || v.is_unicast_link_local(),
        };
    if addr.port() != 3310 || !private {
        return Err(());
    }
    timeout(Duration::from_secs(30), async {
        let mut s = TcpStream::connect(addr).await.map_err(|_| ())?;
        s.write_all(b"zVERSION\0").await.map_err(|_| ())?;
        let version = read_clam_reply(&mut s).await?;
        if version.len() > 512 || !file_worker::scanner_version_valid(&version) {
            return Err(());
        }
        drop(s);
        let mut s = TcpStream::connect(addr).await.map_err(|_| ())?;
        send_clam_stream(&mut s, bytes).await.map_err(|_| ())?;
        let line = read_clam_reply(&mut s).await?;
        let clean = if line == "stream: OK" {
            true
        } else {
            match line
                .strip_prefix("stream: ")
                .and_then(|v| v.strip_suffix(" FOUND"))
            {
                Some(name) if !name.trim().is_empty() => false,
                _ => return Err(()),
            }
        };
        Ok((clean, version))
    })
    .await
    .map_err(|_| ())?
}

async fn read_clam_reply(s: &mut (impl AsyncRead + Unpin)) -> Result<String, ()> {
    let mut buffer = [0u8; 4096];
    let mut used = 0;
    while used < buffer.len() {
        let count = s.read(&mut buffer[used..]).await.map_err(|_| ())?;
        if count == 0 {
            return Err(());
        }
        let block = &buffer[used..used + count];
        if let Some(end) = block.iter().position(|byte| byte.is_ascii_control()) {
            if block[end] != 0 || end + 1 != count {
                return Err(());
            }
            return std::str::from_utf8(&buffer[..used + end])
                .map(str::to_owned)
                .map_err(|_| ());
        }
        used += count;
    }
    Err(())
}

async fn send_clam_stream(s: &mut (impl AsyncWrite + Unpin), bytes: &[u8]) -> std::io::Result<()> {
    s.write_all(b"zINSTREAM\0").await?;
    for chunk in bytes.chunks(64 * 1024) {
        s.write_all(&(chunk.len() as u32).to_be_bytes()).await?;
        s.write_all(chunk).await?;
    }
    s.write_all(&0u32.to_be_bytes()).await
}

async fn handle_download(
    state: &GatewayState,
    token: &str,
    actor: &str,
    input: &Value,
) -> Result<(Vec<u8>, String, String), Failure> {
    match input["action"].as_str().unwrap_or_default() {
        "download" => download_standard(state, token, actor, input).await,
        "avatar" => download_avatar(state, token, actor, input).await,
        "job_source_available" | "job_source_download" => {
            download_job_source(state, token, actor, input).await
        }
        "course_peer_feedback_download"
        | "expense_receipt_download"
        | "course_scorm_download"
        | "course_h5p_download" => download_access(state, token, actor, input).await,
        "qualification_evidence_download"
        | "contract_review_download"
        | "organisation_contract_download" => download_evidence(state, token, actor, input).await,
        _ => Err(BAD),
    }
}

async fn download_standard(
    state: &GatewayState,
    token: &str,
    actor: &str,
    input: &Value,
) -> Result<(Vec<u8>, String, String), Failure> {
    let id = input
        .get("id")
        .and_then(Value::as_str)
        .filter(|v| is_uuid(v))
        .ok_or(BAD)?;
    let requested_version = match input.get("version_id") {
        None => None,
        Some(value) => match value.as_str().filter(|v| is_uuid(v)) {
            Some(v) => Some(v),
            None => return Err(BAD),
        },
    };
    let document = read_document_row(state, token, id)
        .await
        .map_err(|_| DENIED)?;
    if !document.is_object() {
        return Err(DENIED);
    }
    let document_id = document["id"]
        .as_str()
        .filter(|v| v.eq_ignore_ascii_case(id))
        .ok_or(DENIED)?;
    let version_id = requested_version
        .or_else(|| document["current_version_id"].as_str())
        .filter(|v| is_uuid(v))
        .ok_or((409, "file_not_clean"))?;
    let version = read_version_row(state, token, document_id, version_id)
        .await
        .map_err(|_| (503, "download_unavailable"))?;
    if !version.is_object()
        || version["status"] != "clean"
        || !version["id"]
            .as_str()
            .is_some_and(|v| v.eq_ignore_ascii_case(version_id))
    {
        return Err((409, "file_not_clean"));
    }
    let object_path = version["object_path"]
        .as_str()
        .filter(|p| !p.is_empty())
        .ok_or((409, "file_not_clean"))?;
    let size = version["size_bytes"]
        .as_u64()
        .and_then(|s| usize::try_from(s).ok())
        .filter(|s| (1..=MAX_FILE_SIZE).contains(s))
        .ok_or((409, "file_not_clean"))?;
    let sha256 = match &version["sha256"] {
        Value::Null => None,
        Value::String(v) if canonical_sha256(v) => Some(v.as_str()),
        _ => return Err((409, "file_not_clean")),
    };
    let original_name = version["original_name"]
        .as_str()
        .ok_or((503, "download_unavailable"))?;
    let mime = version["mime_type"]
        .as_str()
        .filter(|m| !m.is_empty())
        .ok_or((503, "download_unavailable"))?;

    let bytes = download_verified_object(state, object_path, size, true, sha256)
        .await
        .map_err(|code| match code {
            409 => (409, "file_not_clean"),
            404 => (404, "file_not_found"),
            _ => (503, "download_unavailable"),
        })?;
    let current = read_document_row(state, token, document_id)
        .await
        .map_err(|_| DENIED)?;
    if !current.is_object()
        || !current["id"]
            .as_str()
            .is_some_and(|v| v.eq_ignore_ascii_case(document_id))
    {
        return Err(DENIED);
    }
    let admin_download = matches!(
        current["scope"].as_str(),
        Some("personal" | "job_before" | "job_after")
    ) && matches!(
        current["kind"].as_str(),
        Some("material" | "invoice" | "participant_submission")
    );
    if admin_download {
        state
            .file_worker_call(
                "record_admin_file_download",
                &json!({"p_actor_id": actor, "p_resource_id": document_id}),
            )
            .await
            .map_err(|_| (503, "download_unavailable"))?;
    } else {
        state
            .service_rest_insert(
                "audit_events",
                &json!({
                    "actor_id": actor,
                    "action": "document.downloaded",
                    "resource_id": document_id,
                }),
            )
            .await
            .map_err(|_| (503, "download_unavailable"))?;
    }
    let latest = read_version_row(state, token, document_id, version_id)
        .await
        .map_err(|_| (503, "download_unavailable"))?;
    let same = latest.is_object()
        && latest["status"] == "clean"
        && [
            "id",
            "object_path",
            "size_bytes",
            "sha256",
            "original_name",
            "mime_type",
        ]
        .iter()
        .all(|k| version.get(*k) == latest.get(*k));
    if !same {
        return Err(DENIED);
    }
    Ok((bytes, mime.to_owned(), download_disposition(original_name)))
}

async fn download_avatar(
    state: &GatewayState,
    token: &str,
    _actor: &str,
    input: &Value,
) -> Result<(Vec<u8>, String, String), Failure> {
    let target = input
        .get("user_id")
        .and_then(Value::as_str)
        .filter(|v| is_uuid(v))
        .ok_or(BAD)?;
    let expected = input
        .get("version_id")
        .and_then(Value::as_str)
        .filter(|v| is_uuid(v));
    if input.get("version_id").is_some() && expected.is_none() {
        return Err(BAD);
    }
    let select = || async {
        let val = state
            .caller_rpc_ok(token, "profile_avatar", &json!({"p_user_id": target}))
            .await?;
        Ok::<_, u16>(
            val.get("version_id")
                .and_then(Value::as_str)
                .filter(|v| is_uuid(v))
                .map(str::to_owned),
        )
    };
    let selected = select()
        .await
        .map_err(|s| (s, "avatar_unavailable"))?
        .ok_or((404, "avatar_unavailable"))?;
    if expected.is_some_and(|v| v != selected) {
        return Err((409, "avatar_changed"));
    }
    let metadata = read_evidence_metadata(state, "avatar", None, &selected, None, None)
        .await
        .map_err(|s| (s, "avatar_unavailable"))?;
    let document = metadata.get("document").unwrap_or(&Value::Null);
    let path = metadata
        .get("object_path")
        .and_then(Value::as_str)
        .filter(|v| !v.is_empty())
        .ok_or((404, "avatar_unavailable"))?;
    if metadata.get("id").and_then(Value::as_str) != Some(selected.as_str())
        || metadata.get("status").and_then(Value::as_str) != Some("clean")
        || metadata.get("mime_type").and_then(Value::as_str) != Some("image/png")
        || document.get("owner_id").and_then(Value::as_str) != Some(target)
        || document.get("scope").and_then(Value::as_str) != Some("personal")
        || document.get("kind").and_then(Value::as_str) != Some("avatar")
        || !document.get("deleted_at").is_some_and(Value::is_null)
    {
        return Err(DENIED);
    }
    let size = metadata
        .get("size_bytes")
        .and_then(Value::as_u64)
        .filter(|s| *s > 0 && *s <= MAX_AVATAR as u64)
        .ok_or((404, "avatar_unavailable"))? as usize;
    if select()
        .await
        .map_err(|s| (s, "avatar_unavailable"))?
        .as_deref()
        != Some(selected.as_str())
    {
        return Err((409, "avatar_changed"));
    }
    let bytes = download_verified_object(state, path, MAX_AVATAR + 1, false, None)
        .await
        .map_err(|s| (s, "avatar_unavailable"))?;
    if bytes.len() != size {
        return Err((404, "avatar_unavailable"));
    }
    if file_worker::validate_avatar_bytes(&bytes, MAX_AVATAR + 1).is_none() {
        return Err((422, "avatar_image_invalid"));
    }
    if select()
        .await
        .map_err(|s| (s, "avatar_unavailable"))?
        .as_deref()
        != Some(selected.as_str())
    {
        return Err(DENIED);
    }
    Ok((bytes, "image/png".to_owned(), selected))
}

async fn download_job_source(
    state: &GatewayState,
    token: &str,
    actor: &str,
    input: &Value,
) -> Result<(Vec<u8>, String, String), Failure> {
    let job_id = input
        .get("job_id")
        .and_then(Value::as_str)
        .filter(|v| is_uuid(v))
        .ok_or(BAD)?;
    let source_id = input
        .get("source_id")
        .and_then(Value::as_str)
        .filter(|v| is_uuid(v))
        .ok_or(BAD)?;
    let available_only = input["action"] == "job_source_available";
    let select = || async {
        let val = read_job_source_metadata(state, token, actor, job_id, source_id)
            .await
            .ok()?;
        let obj = val.as_object()?;
        let sha = obj.get("sha256")?.as_str()?;
        let file_name = obj.get("file_name")?.as_str()?;
        if !canonical_sha256(sha) || safe_name(file_name).is_empty() {
            return None;
        }
        let max_bytes = obj.get("max_bytes").cloned();
        let limit = match max_bytes.as_ref() {
            None | Some(Value::Null) => MAX_SOURCE_BYTES,
            Some(Value::Number(n)) => {
                let v = usize::try_from(n.as_u64()?).ok()?;
                if v == 0 || v > MAX_SOURCE_BYTES {
                    return None;
                }
                v
            }
            _ => return None,
        };
        Some((sha.to_owned(), file_name.to_owned(), max_bytes, limit))
    };
    let Some(orig) = select().await else {
        return Err(DENIED);
    };
    let path = format!("course-sources/{}.pdf", orig.0);
    if available_only {
        let exists = storage_exists(state, &path).await.unwrap_or(false);
        if select().await.as_ref().map(|v| (&v.0, &v.1, &v.2)) != Some((&orig.0, &orig.1, &orig.2))
        {
            return Err(DENIED);
        }
        if !exists {
            return Err((404, "file_not_found"));
        }
        return Ok((Vec::new(), String::new(), String::new()));
    }
    let bytes = download_verified_object(state, &path, orig.3, false, Some(&orig.0))
        .await
        .map_err(|code| match code {
            404 => (404, "file_not_found"),
            409 => (409, "file_not_clean"),
            _ => (503, "download_unavailable"),
        })?;
    if bytes.is_empty() {
        return Err((409, "file_not_clean"));
    }
    if select().await.as_ref().map(|v| (&v.0, &v.1, &v.2)) != Some((&orig.0, &orig.1, &orig.2)) {
        return Err(DENIED);
    }
    state
        .service_rest_insert(
            "audit_events",
            &json!({
                "actor_id": actor,
                "action": "job.source_downloaded",
                "resource_id": job_id,
                "details": { "source_id": source_id },
            }),
        )
        .await
        .map_err(|_| (503, "download_unavailable"))?;
    if select().await.as_ref().map(|v| (&v.0, &v.1, &v.2)) != Some((&orig.0, &orig.1, &orig.2)) {
        return Err(DENIED);
    }
    Ok((
        bytes,
        "application/pdf".to_owned(),
        download_disposition(&orig.1),
    ))
}

async fn download_access(
    state: &GatewayState,
    token: &str,
    actor: &str,
    input: &Value,
) -> Result<(Vec<u8>, String, String), Failure> {
    let object = input.as_object().ok_or(BAD)?;
    let action = input["action"].as_str().ok_or(BAD)?;
    let uuid_lc = |v: &Value| {
        v.as_str()
            .filter(|s| is_uuid(s))
            .map(str::to_ascii_lowercase)
    };
    let check_grant = |grant: &Value,
                       version: &str,
                       mimes: &[&str],
                       min: usize|
     -> Result<(String, String, usize), Failure> {
        let sha = grant["sha256"]
            .as_str()
            .filter(|s| canonical_sha256(s))
            .ok_or(DENIED)?;
        let mime = if mimes.is_empty() {
            "application/zip"
        } else {
            grant["mime_type"].as_str().ok_or(DENIED)?
        };
        let size = grant["size_bytes"]
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .ok_or(DENIED)?;
        if grant["version_id"] != version
            || (!mimes.is_empty() && !mimes.contains(&mime))
            || size < min
            || size > MAX_ACCESS_BYTES
        {
            return Err(DENIED);
        }
        Ok((sha.to_owned(), mime.to_owned(), size))
    };
    let same_grant = |a: &Value, b: &Value| {
        b.is_object()
            && ["version_id", "sha256", "name", "mime_type", "size_bytes"]
                .iter()
                .all(|k| a.get(*k) == b.get(*k))
    };

    match action {
        "course_peer_feedback_download" => {
            if object.len() != 4 {
                return Err(BAD);
            }
            let run = uuid_lc(&input["run_id"]).ok_or(BAD)?;
            let version = uuid_lc(&input["version_id"]).ok_or(BAD)?;
            let round = input["round"]
                .as_u64()
                .filter(|&n| (1..=999_999_999).contains(&n))
                .ok_or(BAD)?;
            let args = json!({"p_run_id": run, "p_round_number": round, "p_version_id": version});
            let grant = state
                .caller_rpc_ok(token, "course_peer_feedback_attachment", &args)
                .await
                .map_err(|_| DENIED)?;
            let (sha, mime, size) =
                check_grant(&grant, &version, &["application/pdf", "text/plain"], 1)?;
            let path = state
                .file_worker_call(
                    "learning_file_storage_path",
                    &json!({"p_kind":"peer_feedback","p_version_id":version,"p_sha256":sha,"p_run_id":run,"p_round_number":round}),
                )
                .await
                .ok()
                .and_then(|v| v.as_str().filter(|s| !s.is_empty()).map(str::to_owned))
                .ok_or(DENIED)?;
            let bytes = download_verified_object(state, &path, size, true, Some(&sha))
                .await
                .map_err(|c| {
                    if c == 409 {
                        (503, "download_integrity_failed")
                    } else {
                        (503, "download_unavailable")
                    }
                })?;
            let after = state
                .caller_rpc_ok(token, "course_peer_feedback_attachment", &args)
                .await
                .map_err(|_| DENIED)?;
            if !same_grant(&grant, &after) {
                return Err(DENIED);
            }
            let name = if mime == "application/pdf" {
                "peer-attachment.pdf"
            } else {
                "peer-attachment.txt"
            };
            Ok((bytes, mime, download_disposition(name)))
        }
        "expense_receipt_download" => {
            if object.len() != 3 {
                return Err(BAD);
            }
            let expense = uuid_lc(&input["expense_id"]).ok_or(BAD)?;
            let version = uuid_lc(&input["version_id"]).ok_or(BAD)?;
            let args = json!({"p_expense_id": expense, "p_version_id": version});
            let grant = state
                .caller_rpc_ok(token, "expense_receipt_download", &args)
                .await
                .map_err(|_| DENIED)?;
            let (sha, mime, size) = check_grant(
                &grant,
                &version,
                &["application/pdf", "image/jpeg", "image/png", "image/webp"],
                1,
            )?;
            let evidence = read_evidence_metadata(
                state,
                "expense",
                Some(&expense),
                &version,
                Some(&sha),
                None,
            )
            .await
            .map_err(|_| DENIED)?;
            let path = evidence["object_path"]
                .as_str()
                .filter(|s| !s.is_empty())
                .ok_or(DENIED)?;
            let bytes = download_verified_object(state, path, size, true, Some(&sha))
                .await
                .map_err(|c| {
                    if c == 409 {
                        (503, "download_integrity_failed")
                    } else {
                        (503, "download_unavailable")
                    }
                })?;
            let current = state
                .caller_rpc_ok(token, "expense_receipt_download", &args)
                .await
                .map_err(|_| DENIED)?;
            if !same_grant(&grant, &current) {
                return Err(DENIED);
            }
            record_evidence_audit(state, actor, "expense", &expense, Some(&version))
                .await
                .map_err(|_| (503, "download_unavailable"))?;
            let final_grant = state
                .caller_rpc_ok(token, "expense_receipt_download", &args)
                .await
                .map_err(|_| DENIED)?;
            if !same_grant(&grant, &final_grant) {
                return Err(DENIED);
            }
            let name = grant["name"].as_str().ok_or(DENIED)?;
            Ok((bytes, mime, download_disposition(name)))
        }
        "course_scorm_download" | "course_h5p_download" => {
            if object.len() != 3 {
                return Err(BAD);
            }
            let run = uuid_lc(&input["run_id"]).ok_or(BAD)?;
            let version = uuid_lc(&input["version_id"]).ok_or(BAD)?;
            let (kind, rpc) = if action == "course_h5p_download" {
                ("h5p_package", "course_h5p_download")
            } else {
                ("scorm_package", "course_scorm_download")
            };
            let args = json!({"p_run_id": run, "p_version_id": version});
            let grant = state
                .caller_rpc_ok(token, rpc, &args)
                .await
                .map_err(|_| DENIED)?;
            let (sha, _mime, size) = check_grant(&grant, &version, &[], 4)?;
            let path = state
                .file_worker_call(
                    "learning_file_storage_path",
                    &json!({"p_kind":kind,"p_version_id":version,"p_sha256":sha,"p_run_id":run,"p_round_number":null}),
                )
                .await
                .ok()
                .and_then(|v| v.as_str().filter(|s| !s.is_empty()).map(str::to_owned))
                .ok_or(DENIED)?;
            let bytes = download_verified_object(state, &path, size, true, Some(&sha))
                .await
                .map_err(|c| {
                    if c == 409 {
                        (503, "download_integrity_failed")
                    } else {
                        (503, "download_unavailable")
                    }
                })?;
            let after = state
                .caller_rpc_ok(token, rpc, &args)
                .await
                .map_err(|_| DENIED)?;
            if !same_grant(&grant, &after) {
                return Err(DENIED);
            }
            let name = grant["name"].as_str().ok_or(DENIED)?;
            Ok((bytes, "application/zip".into(), download_disposition(name)))
        }
        _ => Err(BAD),
    }
}

async fn download_evidence(
    state: &GatewayState,
    token: &str,
    actor: &str,
    input: &Value,
) -> Result<(Vec<u8>, String, String), Failure> {
    let id = |name: &str| input[name].as_str().filter(|s| is_uuid(s)).ok_or(DENIED);
    let (kind, target, rpc, args, owner): (&str, String, &str, Value, Option<&str>) =
        match input["action"].as_str() {
            Some("qualification_evidence_download") => (
                "certificate",
                id("evidence_id")?.into(),
                "qualification_evidence_access",
                json!({"p_evidence_id": input["evidence_id"]}),
                None,
            ),
            Some("organisation_contract_download") => (
                "organisation_contract",
                id("id")?.into(),
                "organisation_contract_download",
                json!({"p_organisation_id": id("organisation_id")?, "p_document_id": id("id")?.to_ascii_lowercase()}),
                None,
            ),
            Some("contract_review_download") => (
                "contract",
                id("version_id")?.to_ascii_lowercase(),
                "contract_registration_candidates",
                json!({"p_user_id": id("user_id")?, "p_version_id": id("version_id")?.to_ascii_lowercase()}),
                Some(id("user_id")?),
            ),
            _ => return Err(DENIED),
        };
    let select = || async {
        let mut grant = state
            .caller_rpc_ok(token, rpc, &args)
            .await
            .map_err(|_| DENIED)?;
        if let Some(expected_owner) = owner {
            if grant.as_array().map(Vec::len) != Some(1)
                || grant[0]["user_id"] != expected_owner.to_ascii_lowercase()
                || grant[0]["version_id"] != target
            {
                return Err(DENIED);
            }
            grant = grant[0].take();
        }
        if !grant["version_id"].as_str().is_some_and(is_uuid) {
            return Err(DENIED);
        }
        Ok(grant)
    };
    let selection = select().await?;
    let version_id = selection["version_id"]
        .as_str()
        .filter(|s| is_uuid(s))
        .ok_or(DENIED)?;
    let row = read_evidence_metadata(
        state,
        kind,
        Some(&target),
        version_id,
        None,
        Some(&selection),
    )
    .await
    .map_err(|_| DENIED)?;
    if row["grant_verified"] != true
        || row["status"] != "clean"
        || row["id"] != selection["version_id"]
    {
        return Err(DENIED);
    }
    let size = row["size_bytes"]
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .ok_or(DENIED)?;
    let mime = row["mime_type"].as_str().ok_or(DENIED)?;
    if kind != "certificate" && mime != "application/pdf" {
        return Err(DENIED);
    }
    let sha256 = row["sha256"]
        .as_str()
        .filter(|s| canonical_sha256(s))
        .ok_or(DENIED)?;
    let disposition = download_disposition(row["original_name"].as_str().ok_or(DENIED)?);
    let bytes = download_verified_object(
        state,
        row["object_path"].as_str().ok_or(DENIED)?,
        size,
        true,
        Some(sha256),
    )
    .await
    .map_err(|_| (503, "download_unavailable"))?;
    if select().await? != selection {
        return Err(DENIED);
    }
    record_evidence_audit(state, actor, kind, &target, Some(version_id))
        .await
        .map_err(|_| (503, "download_unavailable"))?;
    if select().await? != selection {
        return Err(DENIED);
    }
    Ok((bytes, mime.into(), disposition))
}

fn object_url(state: &GatewayState, bucket: &str, path: &str, info: bool) -> Result<Url, u16> {
    if !matches!(bucket, "portal-clean" | "portal-quarantine")
        || path.is_empty()
        || path.len() > 2048
        || path.contains(['\\', '?', '#'])
        || path.chars().any(char::is_control)
        || path.split('/').any(|p| matches!(p, "" | "." | ".."))
    {
        return Err(503);
    }
    let mut url = state.upstream_url("/", None).map_err(|_| 503u16)?;
    {
        let mut segments = url.path_segments_mut().map_err(|_| 503u16)?;
        segments.pop_if_empty();
        segments.extend(["storage", "v1", "object"]);
        if info {
            segments.push("info");
        }
        segments.push(bucket);
        for part in path.split('/') {
            segments.push(part);
        }
    }
    Ok(url)
}

async fn storage_upload(
    state: &GatewayState,
    clean: bool,
    path: &str,
    mime: &str,
    bytes: bytes::Bytes,
) -> Result<(), u16> {
    let bucket = if clean {
        "portal-clean"
    } else {
        "portal-quarantine"
    };
    let url = object_url(state, bucket, path, false)?;
    let resp = state
        .http
        .post(url)
        .timeout(Duration::from_secs(28))
        .header("apikey", state.service_key.as_str())
        .header(
            header::AUTHORIZATION,
            format!("Bearer {}", state.service_key.as_str()),
        )
        .header(header::CONTENT_TYPE, mime)
        .header("x-upsert", "false")
        .header("cache-control", "max-age=0")
        .body(bytes)
        .send()
        .await
        .map_err(|_| 503u16)?;
    if resp.status().is_success() {
        Ok(())
    } else {
        Err(503)
    }
}

async fn storage_remove(state: &GatewayState, clean: bool, path: &str) -> Result<(), u16> {
    let bucket = if clean {
        "portal-clean"
    } else {
        "portal-quarantine"
    };
    let url = object_url(state, bucket, path, false)?;
    let resp = state
        .http
        .delete(url)
        .timeout(Duration::from_secs(8))
        .header("apikey", state.service_key.as_str())
        .header(
            header::AUTHORIZATION,
            format!("Bearer {}", state.service_key.as_str()),
        )
        .send()
        .await
        .map_err(|_| 503u16)?;
    if matches!(
        resp.status(),
        reqwest::StatusCode::NOT_FOUND | reqwest::StatusCode::BAD_REQUEST
    ) {
        return storage_missing(resp).await;
    }
    if resp.status().is_success() {
        Ok(())
    } else {
        Err(503)
    }
}

async fn storage_exists(state: &GatewayState, path: &str) -> Result<bool, u16> {
    let url = object_url(state, "portal-clean", path, true)?;
    let resp = state
        .http
        .get(url)
        .timeout(Duration::from_secs(8))
        .header("apikey", state.service_key.as_str())
        .header(
            header::AUTHORIZATION,
            format!("Bearer {}", state.service_key.as_str()),
        )
        .send()
        .await
        .map_err(|_| 503u16)?;
    match resp.status().as_u16() {
        200 => Ok(true),
        400 | 404 => storage_missing(resp).await.map(|_| false),
        _ => Err(503),
    }
}

async fn storage_missing(resp: reqwest::Response) -> Result<(), u16> {
    let bytes = resp.bytes().await.map_err(|_| 503u16)?;
    let body: Value = serde_json::from_slice(&bytes).map_err(|_| 503u16)?;
    if body["code"] == "NoSuchKey" || (body["statusCode"] == "404" && body["error"] == "not_found")
    {
        Ok(())
    } else {
        Err(503)
    }
}

async fn object_matches(
    state: &GatewayState,
    bucket: &str,
    path: &str,
    size: usize,
    expected: &str,
) -> Result<bool, u16> {
    if !canonical_sha256(expected) {
        return Err(409);
    }
    let url = object_url(state, bucket, path, false)?;
    let mut resp = state
        .http
        .get(url)
        .timeout(Duration::from_secs(28))
        .header("apikey", state.service_key.as_str())
        .header(
            header::AUTHORIZATION,
            format!("Bearer {}", state.service_key.as_str()),
        )
        .send()
        .await
        .map_err(|_| 503u16)?;
    match resp.status().as_u16() {
        200 => {}
        400 | 404 => return storage_missing(resp).await.map(|_| false),
        _ => return Err(503),
    }
    let mut hasher = Sha256::new();
    let mut total = 0usize;
    while let Some(chunk) = resp.chunk().await.map_err(|_| 503u16)? {
        total = total.checked_add(chunk.len()).ok_or(409u16)?;
        if total > size {
            return Err(409);
        }
        hasher.update(&chunk);
    }
    let actual = luminovia_domain::hex::encode_lower(&hasher.finalize());
    if total != size || !actual.eq_ignore_ascii_case(expected) {
        return Err(409);
    }
    Ok(true)
}

pub(super) async fn download_verified_object(
    state: &GatewayState,
    path: &str,
    maximum: usize,
    exact: bool,
    expected: Option<&str>,
) -> Result<Vec<u8>, u16> {
    if !(1..=MAX_FILE_SIZE).contains(&maximum) {
        return Err(503);
    }
    if expected.is_some_and(|sha| !canonical_sha256(sha)) {
        return Err(409);
    }
    let url = object_url(state, "portal-clean", path, false)?;
    let mut resp = state
        .http
        .get(url)
        .timeout(Duration::from_secs(28))
        .header("apikey", state.service_key.as_str())
        .header(
            header::AUTHORIZATION,
            format!("Bearer {}", state.service_key.as_str()),
        )
        .send()
        .await
        .map_err(|_| 503u16)?;
    match resp.status().as_u16() {
        200 => {}
        404 => return Err(404),
        400 => {
            storage_missing(resp).await?;
            return Err(404);
        }
        _ => return Err(503),
    }
    let mut hasher = expected.map(|sha| (Sha256::new(), sha));
    let mut bytes = Vec::with_capacity(maximum.min(64 * 1024));
    while let Some(chunk) = resp.chunk().await.map_err(|_| 503u16)? {
        if bytes.len().saturating_add(chunk.len()) > maximum {
            return Err(409);
        }
        if let Some((h, _)) = &mut hasher {
            h.update(&chunk);
        }
        bytes.extend_from_slice(&chunk);
    }
    if exact && bytes.len() != maximum {
        return Err(409);
    }
    if let Some((h, sha)) = hasher {
        let actual = luminovia_domain::hex::encode_lower(&h.finalize());
        if !actual.eq_ignore_ascii_case(sha) {
            return Err(409);
        }
    }
    Ok(bytes)
}

struct ParsedForm {
    bytes: Vec<u8>,
    name: String,
    mime: String,
    fields: Vec<(String, Option<String>)>,
}

async fn parse_multipart(
    body: Body,
    content_type: &str,
    limit: usize,
) -> Result<ParsedForm, Failure> {
    let boundary = multer::parse_boundary(content_type).map_err(|_| BAD)?;
    let stream = Limited::new(body, limit.saturating_add(16_384)).into_data_stream();
    let mut multipart = multer::Multipart::new(stream, boundary);
    let mut bytes = None;
    let mut name = None;
    let mut mime = None;
    let mut fields = Vec::<(String, Option<String>)>::new();
    let mut seen = BTreeSet::new();
    let mut metadata_size = 0usize;
    while let Some(mut field) = multipart.next_field().await.map_err(|_| BAD)? {
        let field_name = field.name().ok_or(BAD)?.to_owned();
        if field_name.is_empty() || field_name.len() > 128 || !seen.insert(field_name.clone()) {
            return Err(BAD);
        }
        if field_name == "file" {
            let file_name = field.file_name().ok_or(BAD)?;
            let safe = safe_name(file_name);
            if safe.is_empty() {
                return Err(BAD);
            }
            let declared = field
                .content_type()
                .map(|v| v.to_string())
                .unwrap_or_default();
            let mut data = Vec::new();
            while let Some(chunk) = field.chunk().await.map_err(|_| BAD)? {
                if chunk.len() > limit.saturating_sub(data.len()) {
                    return Err((413, "file_size"));
                }
                data.extend_from_slice(&chunk);
            }
            bytes = Some(data);
            name = Some(safe);
            mime = Some(declared);
        } else {
            let mut data = Vec::new();
            while let Some(chunk) = field.chunk().await.map_err(|_| BAD)? {
                metadata_size = metadata_size
                    .checked_add(chunk.len())
                    .ok_or((413, "file_size"))?;
                if metadata_size > 16_384 || chunk.len() > 8192usize.saturating_sub(data.len()) {
                    return Err((413, "file_size"));
                }
                data.extend_from_slice(&chunk);
            }
            let value = String::from_utf8(data).map_err(|_| BAD)?;
            fields.push((field_name, Some(value)));
        }
    }
    let bytes = bytes.ok_or(BAD)?;
    fields.push(("file".into(), None));
    Ok(ParsedForm {
        bytes,
        name: name.ok_or(BAD)?,
        mime: mime.unwrap_or_default(),
        fields,
    })
}

fn safe_name(input: &str) -> String {
    let mut name: String = input
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .chars()
        .filter(|c| {
            !c.is_control() && !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .nfc()
        .collect();
    let trimmed = name.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    if trimmed.len() != name.len() {
        name = trimmed.to_owned();
    }
    if name.encode_utf16().take(201).count() <= 200 {
        return name;
    }
    let suffix = name
        .rsplit_once('.')
        .filter(|(_, ext)| {
            (1..=8).contains(&ext.len()) && ext.bytes().all(|b| b.is_ascii_alphanumeric())
        })
        .map(|(_, ext)| format!(".{ext}"))
        .unwrap_or_default();
    let mut remaining = 200 - suffix.len();
    let end = name
        .char_indices()
        .find_map(|(i, c)| {
            if c.len_utf16() > remaining {
                return Some(i);
            }
            remaining -= c.len_utf16();
            None
        })
        .unwrap_or(name.len());
    name.truncate(end);
    name.push_str(&suffix);
    name
}

fn download_disposition(input: &str) -> String {
    let name = safe_name(input);
    let mut encoded = String::new();
    for byte in name.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(*byte, b'-' | b'_' | b'.' | b'!' | b'~') {
            encoded.push(*byte as char);
        } else {
            use std::fmt::Write as _;
            let _ = write!(encoded, "%{byte:02X}");
        }
    }
    format!("attachment; filename*=UTF-8''{encoded}")
}

fn detect_format(bytes: &[u8]) -> Detection {
    if bytes.is_empty() || bytes.len() > MAX_FILE_SIZE {
        return Detection::Error;
    }
    let mime = if bytes.starts_with(b"%PDF-") {
        Some("application/pdf")
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    };
    if let Some(mime) = mime {
        return Detection::Matched(mime);
    }
    if bytes.starts_with(b"PK\x03\x04") {
        return match office_mime(bytes) {
            Ok(Some(mime)) => Detection::Matched(mime),
            Ok(None) => Detection::NoMatch,
            Err(()) => Detection::Error,
        };
    }
    Detection::NoMatch
}

fn office_mime(bytes: &[u8]) -> Result<Option<&'static str>, ()> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| ())?;
    if zip.len() > 4096
        || zip.has_duplicate_names()
        || zip.has_overlapping_entries().map_err(|_| ())?
    {
        return Err(());
    }
    let mut names = HashSet::with_capacity(zip.len());
    let (mut ct, mut doc, mut sheet, mut deck) = (false, false, false, false);
    for i in 0..zip.len() {
        let file = zip.by_index_raw(i).map_err(|_| ())?;
        let decoded = file.name().map_err(|_| ())?;
        let name = decoded.as_ref();
        let safe_path = {
            let p = name.strip_suffix('/').unwrap_or(name);
            !p.contains(['\\', '\0']) && p.split('/').all(|s| !matches!(s, "" | ".." | "."))
        };
        if file.encrypted()
            || file.is_symlink()
            || file.size() > 32 * 1024 * 1024
            || !safe_path
            || !names.insert(name.to_owned())
        {
            return Err(());
        }
        if name.eq_ignore_ascii_case("vbaproject.bin")
            || name.to_ascii_lowercase().contains("/vbaproject.bin")
        {
            return Ok(None);
        }
        match name {
            "[Content_Types].xml" => ct = true,
            "word/document.xml" => doc = true,
            "xl/workbook.xml" => sheet = true,
            "ppt/presentation.xml" => deck = true,
            _ => {}
        }
    }
    if !ct {
        return Ok(None);
    }
    Ok(match (doc, sheet, deck) {
        (true, false, false) => Some(DOCX),
        (false, true, false) => Some(XLSX),
        (false, false, true) => Some(PPTX),
        _ => None,
    })
}

async fn read_document_row(
    state: &GatewayState,
    token: &str,
    document_id: &str,
) -> Result<Value, u16> {
    state
        .caller_rest_get_one(
            token,
            "documents",
            &format!(
                "select=id,owner_id,uploaded_by,scope,kind,room_id,job_id,original_name,mime_type,size_bytes,status,current_version_id,created_at,deleted_at&id=eq.{document_id}"
            ),
        )
        .await?
        .ok_or(404)
}

async fn read_version_row(
    state: &GatewayState,
    token: &str,
    document_id: &str,
    version_id: &str,
) -> Result<Value, u16> {
    state
        .caller_rest_get_one(
            token,
            "document_versions",
            &format!(
                "select=id,object_path,status,original_name,mime_type,size_bytes,sha256&id=eq.{version_id}&document_id=eq.{document_id}"
            ),
        )
        .await?
        .ok_or(404)
}

fn validate_evidence_grant(
    kind: &str,
    target: Option<&str>,
    version_id: &str,
    row: &Value,
    doc: &Value,
    grant: Option<&Value>,
) -> bool {
    if row["status"] != "clean" || !doc["deleted_at"].is_null() {
        return false;
    }
    let Some(g) = grant.filter(|v| v.is_object()) else {
        return match kind {
            "avatar" => doc["kind"] == "avatar" && doc["scope"] == "personal",
            "expense" => doc["kind"] == "expense_receipt",
            _ => false,
        };
    };
    let Some(target) = target else {
        return false;
    };
    let size_ok = row["size_bytes"]
        .as_u64()
        .is_some_and(|size| size > 0 && size <= MAX_FILE_SIZE as u64);
    let sha_ok = row["sha256"].as_str().is_some_and(canonical_sha256);
    if !size_ok
        || !sha_ok
        || g["sha256"] != row["sha256"]
        || g["version_id"] != version_id
        || g["document_id"] != row["document_id"]
    {
        return false;
    }
    match kind {
        "certificate" => {
            g["id"] == target
                && g["name"] == row["original_name"]
                && g["user_id"] == doc["owner_id"]
                && doc["scope"] == "personal"
                && doc["kind"] == "certificate"
        }
        "contract" => {
            version_id == target
                && g["user_id"] == doc["owner_id"]
                && g["file_name"] == row["original_name"]
                && row["mime_type"] == "application/pdf"
                && doc["scope"] == "personal"
                && doc["kind"] == "contract"
        }
        "organisation_contract" => {
            g["document_id"] == target
                && g["file_name"] == row["original_name"]
                && row["mime_type"] == "application/pdf"
                && doc["kind"] == "organisation_contract"
        }
        _ => false,
    }
}

async fn read_evidence_metadata(
    state: &GatewayState,
    kind: &str,
    target: Option<&str>,
    version_id: &str,
    expected_sha: Option<&str>,
    grant: Option<&Value>,
) -> Result<Value, u16> {
    let mut row = state
        .service_rest_get_one(
            "document_versions",
            &format!(
                "select=id,document_id,object_path,status,mime_type,original_name,size_bytes,sha256&id=eq.{version_id}"
            ),
        )
        .await?
        .ok_or(404u16)?;
    let document_id = row
        .get("document_id")
        .and_then(Value::as_str)
        .filter(|s| is_uuid(s))
        .ok_or(404u16)?
        .to_owned();
    let doc = state
        .service_rest_get_one(
            "documents",
            &format!("select=owner_id,scope,kind,deleted_at&id=eq.{document_id}"),
        )
        .await?
        .ok_or(404u16)?;
    if row["status"] != "clean" || !doc["deleted_at"].is_null() {
        return Err(403);
    }
    if let Some(sha) = expected_sha
        && row.get("sha256").and_then(Value::as_str) != Some(sha)
    {
        return Err(403);
    }
    if !validate_evidence_grant(kind, target, version_id, &row, &doc, grant) {
        return Err(403);
    }
    row["document"] = doc;
    row["grant_verified"] = Value::Bool(true);
    Ok(row)
}

async fn read_job_source_metadata(
    state: &GatewayState,
    token: &str,
    actor: &str,
    job_id: &str,
    source_id: &str,
) -> Result<Value, u16> {
    let reference = state
        .caller_rpc_ok(
            token,
            "job_building_block_reference",
            &json!({"p_job_id": job_id}),
        )
        .await?;
    let bb_id = reference
        .get("building_block_id")
        .and_then(Value::as_str)
        .filter(|s| is_uuid(s))
        .ok_or(403u16)?;
    let perms = state
        .caller_rpc_ok(token, "get_my_permissions", &json!({}))
        .await?;
    let manages_jobs = perms
        .as_array()
        .is_some_and(|rows| rows.iter().any(|r| r.as_str() == Some("jobs.manage")));
    if !manages_jobs {
        let claim = state
            .caller_rest_get_one(
                token,
                "job_claims",
                &format!(
                    "select=id&job_id=eq.{job_id}&lecturer_id=eq.{actor}&status=eq.confirmed&limit=1"
                ),
            )
            .await?;
        if claim.is_none() {
            return Err(403);
        }
    }
    state
        .caller_rest_get_one(
            token,
            "building_block_sources",
            &format!("select=sha256,file_name&id=eq.{source_id}&building_block_id=eq.{bb_id}"),
        )
        .await?
        .ok_or(403)
}

async fn record_evidence_audit(
    state: &GatewayState,
    actor: &str,
    kind: &str,
    resource_id: &str,
    version_id: Option<&str>,
) -> Result<(), u16> {
    let action = match kind {
        "certificate" => "qualification.evidence_downloaded",
        "contract" => "contract.review_downloaded",
        "organisation_contract" => "organisation.contract_downloaded",
        "expense" => "expense.receipt_downloaded",
        _ => return Err(400),
    };
    let mut row = json!({
        "actor_id": actor,
        "action": action,
        "resource_id": resource_id,
    });
    if kind != "contract"
        && let Some(ver) = version_id
    {
        row["details"] = json!({"version_id": ver});
    }
    state.service_rest_insert("audit_events", &row).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evidence_grant_validation_matches_production_rules() {
        let sha = "a".repeat(64);
        let row = json!({
            "document_id": "doc-1",
            "status": "clean",
            "size_bytes": 128,
            "sha256": sha,
            "original_name": "cert.pdf",
            "mime_type": "application/pdf",
        });
        let doc = json!({
            "owner_id": "user-1",
            "scope": "personal",
            "kind": "certificate",
            "deleted_at": null,
        });
        let good_grant = json!({
            "id": "ev-1",
            "document_id": "doc-1",
            "version_id": "ver-1",
            "sha256": sha,
            "name": "cert.pdf",
            "user_id": "user-1",
        });
        assert!(validate_evidence_grant(
            "certificate",
            Some("ev-1"),
            "ver-1",
            &row,
            &doc,
            Some(&good_grant)
        ));
        let mut missing_sha = good_grant.clone();
        missing_sha.as_object_mut().unwrap().remove("sha256");
        assert!(!validate_evidence_grant(
            "certificate",
            Some("ev-1"),
            "ver-1",
            &row,
            &doc,
            Some(&missing_sha)
        ));
        assert!(!validate_evidence_grant(
            "unknown_kind",
            Some("ev-1"),
            "ver-1",
            &row,
            &doc,
            None
        ));
    }
}
