//! Native portal endpoints for verifiable completion certificates, EN 16931
//! e-invoices (XRechnung 3.0 / ZUGFeRD PDF/A-3b), SEPA `pain.001.001.09` payout
//! XML, German statutory dunning notice PDFs, and cached ECB FX reference rates.

use super::Failure;
use crate::finance::repository::DashboardRepository;
use axum::{
    body::{Body, Bytes, HttpBody as _},
    extract::Request,
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use http_body_util::{BodyExt as _, Limited};
use luminovia_domain::{
    certificate_verify::{self, CertificateClaims, VerificationStatus},
    dunning::{self, DunningAssessment, DunningError, DunningInput},
    ecb_fx::{self, FxRateSnapshot},
    einvoice::{self, EinvoiceError, EinvoiceProfile, En16931Invoice, En16931Party, En16931Totals},
    sepa::{self, SepaError, SepaPayoutBatch},
    tax_accounting::compute_tax_breakdown,
};
use luminovia_pdf::{
    documents::{
        CertificateDocument, DunningNoticeDocument, PdfBrand, ZugferdPdfDocument, ZugferdPdfLine,
        ZugferdPdfTaxGroup, render_certificate_pdf, render_dunning_notice_pdf,
        render_zugferd_invoice_pdf,
    },
    pdf::PdfError,
};
use moka::future::Cache;
use serde::{Deserialize, Serialize};
use std::{
    sync::{Mutex, OnceLock, PoisonError},
    time::{Duration, Instant},
};

pub(crate) const CERTIFICATE_VERIFY_PATH: &str = "/functions/v1/portal-api/v1/certificate_verify";
const CERTIFICATE_PDF_PATH: &str = "/functions/v1/portal-api/v1/certificate_pdf";
const INVOICE_E_DOCUMENT_PATH: &str = "/functions/v1/portal-api/v1/invoice_e_document";
const SEPA_PAYOUT_XML_PATH: &str = "/functions/v1/portal-api/v1/sepa_payout_xml";
const DUNNING_NOTICE_PDF_PATH: &str = "/functions/v1/portal-api/v1/dunning_notice_pdf";
const ECB_FX_RATES_PATH: &str = "/functions/v1/portal-api/v1/ecb_fx_rates";

const AUTH_TIMEOUT: Duration = Duration::from_secs(10);
const PDF_TIMEOUT: Duration = Duration::from_secs(20);
const ACCESS_RESPONSE_LIMIT: usize = 16 * 1024;
const SMALL_JSON_LIMIT: usize = 64 * 1024;
const LARGE_JSON_LIMIT: usize = 512 * 1024;
const MAX_VERIFY_QUERY_LEN: usize = 2048;
const MAX_FILENAME_SEGMENT: usize = 64;
const MAX_BANK_LINES: usize = 16;
const MAX_BANK_LINE_CHARS: usize = 200;
const MAX_HOURS_LABEL_CHARS: usize = 120;

const ECB_CACHE_KEY: &str = "daily";
const ECB_CACHE_TTL: Duration = Duration::from_secs(6 * 60 * 60);
const ECB_FAILURE_COOLDOWN: Duration = Duration::from_secs(5 * 60);
const ECB_FETCH_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Route {
    CertificateVerify,
    CertificatePdf,
    InvoiceEDocument,
    SepaPayoutXml,
    DunningNoticePdf,
    EcbFxRates,
}

fn match_route(path: &str) -> Option<Route> {
    match path {
        CERTIFICATE_VERIFY_PATH => Some(Route::CertificateVerify),
        CERTIFICATE_PDF_PATH => Some(Route::CertificatePdf),
        INVOICE_E_DOCUMENT_PATH => Some(Route::InvoiceEDocument),
        SEPA_PAYOUT_XML_PATH => Some(Route::SepaPayoutXml),
        DUNNING_NOTICE_PDF_PATH => Some(Route::DunningNoticePdf),
        ECB_FX_RATES_PATH => Some(Route::EcbFxRates),
        _ => None,
    }
}

pub(super) fn handles(path: &str) -> bool {
    match_route(path).is_some()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PdfBrandInput {
    name: String,
    short_name: String,
    accent_hex: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CertificatePdfRequest {
    certificate_id: String,
    holder_name: String,
    course_title: String,
    #[serde(default)]
    hours_label: Option<String>,
    issuer_name: String,
    issued_on: String,
    #[serde(default)]
    expires_on: Option<String>,
    locale: String,
    #[serde(default)]
    brand: Option<PdfBrandInput>,
}

#[derive(Serialize)]
struct CertificateVerifyResponse {
    valid: bool,
    certificate_id: String,
    holder_name: String,
    course_title: String,
    issuer_name: String,
    issued_on: String,
    expires_on: Option<String>,
    status: VerificationStatus,
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum EDocumentFormat {
    Xrechnung,
    Zugferd,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InvoiceEDocumentRequest {
    format: EDocumentFormat,
    invoice: En16931Invoice,
    #[serde(default)]
    brand: Option<PdfBrandInput>,
    #[serde(default)]
    bank_lines: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DunningNoticePdfRequest {
    dunning: DunningInput,
    #[serde(default)]
    bank_lines: Option<Vec<String>>,
    #[serde(default)]
    brand: Option<PdfBrandInput>,
}

#[derive(Deserialize)]
struct AccountingAccess {
    can_export_all_lecturers: bool,
    can_manage_customer_invoices: bool,
}

struct EcbFxState {
    cache: Cache<String, FxRateSnapshot>,
    circuit_open_until: Mutex<Option<Instant>>,
    client: Option<reqwest::Client>,
    url: String,
    failure_cooldown: Duration,
}

impl EcbFxState {
    fn new(url: String, failure_cooldown: Duration, cache_ttl: Duration) -> Self {
        let client = reqwest::Client::builder()
            .timeout(ECB_FETCH_TIMEOUT)
            .connect_timeout(ECB_FETCH_TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .ok();
        Self {
            cache: Cache::builder()
                .max_capacity(4)
                .time_to_live(cache_ttl)
                .build(),
            circuit_open_until: Mutex::new(None),
            client,
            url,
            failure_cooldown,
        }
    }

    fn is_circuit_open(&self) -> bool {
        let guard = self
            .circuit_open_until
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        guard.is_some_and(|until| until > Instant::now())
    }

    fn record_failure(&self) {
        let mut guard = self
            .circuit_open_until
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        *guard = Some(Instant::now() + self.failure_cooldown);
    }

    fn clear_failure(&self) {
        let mut guard = self
            .circuit_open_until
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        *guard = None;
    }
}

fn global_ecb_state() -> &'static EcbFxState {
    static STATE: OnceLock<EcbFxState> = OnceLock::new();
    STATE.get_or_init(|| {
        EcbFxState::new(
            ecb_fx::ECB_DAILY_XML_URL.to_owned(),
            ECB_FAILURE_COOLDOWN,
            ECB_CACHE_TTL,
        )
    })
}

/// Dispatch the 6 native certificate, e-invoicing, SEPA, dunning, and ECB FX
/// routes before `decision::resolve`. `apply_cors` must have already run.
pub(super) async fn dispatch(
    request: Request,
    next: Next,
    dashboard: &DashboardRepository,
    allowed_origin: &HeaderValue,
    headers: &mut HeaderMap,
    request_id: u64,
) -> Result<Response, Failure> {
    let Some(route) = match_route(request.uri().path()) else {
        return Err((StatusCode::NOT_FOUND, "not_found"));
    };
    let (allow, expected_method) = match route {
        Route::CertificateVerify | Route::EcbFxRates => ("GET, OPTIONS", Method::GET),
        Route::CertificatePdf
        | Route::InvoiceEDocument
        | Route::SepaPayoutXml
        | Route::DunningNoticePdf => ("POST, OPTIONS", Method::POST),
    };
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
    if *request.method() != expected_method {
        return Err((StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed"));
    }

    if route == Route::CertificateVerify {
        let key = certificate_signing_key()?;
        let today = today_utc_iso();
        return handle_certificate_verify(&request, &key, &today);
    }

    // All remaining routes require a live authenticated JWT (never `lvp_`).
    let auth = super::super::bearer(request.headers())
        .filter(|value| !value.as_bytes()[7..].starts_with(b"lvp_"))
        .ok_or((StatusCode::UNAUTHORIZED, "authentication_required"))?;
    authenticate_session(dashboard, auth.clone()).await?;

    match route {
        Route::CertificateVerify => Err((StatusCode::NOT_FOUND, "not_found")),
        Route::EcbFxRates => {
            reject_query(&request)?;
            let snapshot = fetch_ecb_fx_rates(global_ecb_state()).await;
            json_response(StatusCode::OK, &snapshot)
        }
        Route::CertificatePdf => {
            require_certificate_issuer_access(next, auth, request_id).await?;
            let key = certificate_signing_key()?;
            let origin = allowed_origin
                .to_str()
                .map_err(|_| (StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"))?;
            handle_certificate_pdf(request, &key, origin).await
        }
        Route::InvoiceEDocument => {
            require_finance_access(next, auth, request_id).await?;
            handle_invoice_e_document(request).await
        }
        Route::SepaPayoutXml => {
            require_finance_access(next, auth, request_id).await?;
            handle_sepa_payout_xml(request).await
        }
        Route::DunningNoticePdf => {
            require_finance_access(next, auth, request_id).await?;
            handle_dunning_notice_pdf(request).await
        }
    }
}

fn certificate_signing_key_from(
    primary: Option<&str>,
    fallback: Option<&str>,
) -> Result<[u8; 32], Failure> {
    let secret = primary
        .filter(|value| !value.trim().is_empty())
        .or_else(|| fallback.filter(|value| !value.trim().is_empty()))
        .ok_or((
            StatusCode::SERVICE_UNAVAILABLE,
            "certificate_signing_unconfigured",
        ))?;
    Ok(certificate_verify::derive_signing_key(secret.as_bytes()))
}

fn certificate_signing_key() -> Result<[u8; 32], Failure> {
    let primary = std::env::var("LUMINOVIA_CERTIFICATE_VERIFY_SECRET").ok();
    let fallback = std::env::var("CALENDAR_FEED_SECRET").ok();
    certificate_signing_key_from(primary.as_deref(), fallback.as_deref())
}

fn today_utc_iso() -> String {
    let today = jiff::tz::Offset::UTC
        .to_datetime(jiff::Timestamp::now())
        .date();
    format!(
        "{:04}-{:02}-{:02}",
        today.year(),
        today.month(),
        today.day()
    )
}

async fn authenticate_session(
    dashboard: &DashboardRepository,
    auth: HeaderValue,
) -> Result<(), Failure> {
    tokio::time::timeout(AUTH_TIMEOUT, dashboard.direct_session(auth))
        .await
        .map_err(|_| (StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"))?
        .map(|_| ())
        .map_err(|status| match status {
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
                (StatusCode::UNAUTHORIZED, "authentication_required")
            }
            _ => (StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"),
        })
}

async fn require_finance_access(
    next: Next,
    auth: HeaderValue,
    request_id: u64,
) -> Result<(), Failure> {
    let response = tokio::time::timeout(
        AUTH_TIMEOUT,
        super::forward(
            next,
            "accounting_access",
            auth,
            Bytes::from_static(b"{}"),
            true,
            request_id,
            true,
        ),
    )
    .await
    .map_err(|_| (StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"))??;

    match response.status() {
        StatusCode::OK => {}
        StatusCode::UNAUTHORIZED => {
            return Err((StatusCode::UNAUTHORIZED, "authentication_required"));
        }
        StatusCode::FORBIDDEN => {
            return Err((StatusCode::FORBIDDEN, "forbidden"));
        }
        _ => {
            return Err((StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"));
        }
    }

    let is_json = single_header(response.headers(), "content-type")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .is_some_and(|value| value.trim().eq_ignore_ascii_case("application/json"));
    if !is_json {
        return Err((StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"));
    }

    let bytes = axum::body::to_bytes(response.into_body(), ACCESS_RESPONSE_LIMIT)
        .await
        .map_err(|_| (StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"))?;
    let access: AccountingAccess = serde_json::from_slice(&bytes)
        .map_err(|_| (StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"))?;
    if !access.can_manage_customer_invoices && !access.can_export_all_lecturers {
        return Err((StatusCode::FORBIDDEN, "forbidden"));
    }
    Ok(())
}

async fn require_certificate_issuer_access(
    next: Next,
    auth: HeaderValue,
    request_id: u64,
) -> Result<(), Failure> {
    let response = tokio::time::timeout(
        AUTH_TIMEOUT,
        super::forward(
            next,
            "get_my_permissions",
            auth,
            Bytes::from_static(b"{}"),
            true,
            request_id,
            true,
        ),
    )
    .await
    .map_err(|_| (StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"))??;

    match response.status() {
        StatusCode::OK => {}
        StatusCode::UNAUTHORIZED => {
            return Err((StatusCode::UNAUTHORIZED, "authentication_required"));
        }
        StatusCode::FORBIDDEN => {
            return Err((StatusCode::FORBIDDEN, "forbidden"));
        }
        _ => {
            return Err((StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"));
        }
    }

    let is_json = single_header(response.headers(), "content-type")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .is_some_and(|value| value.trim().eq_ignore_ascii_case("application/json"));
    if !is_json {
        return Err((StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"));
    }

    let bytes = axum::body::to_bytes(response.into_body(), ACCESS_RESPONSE_LIMIT)
        .await
        .map_err(|_| (StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"))?;
    let permissions: Vec<String> = serde_json::from_slice(&bytes)
        .map_err(|_| (StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"))?;
    if !permissions
        .iter()
        .any(|p| p == "courses.manage" || p == "users.manage")
    {
        return Err((StatusCode::FORBIDDEN, "forbidden"));
    }
    Ok(())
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

fn validate_brand(brand: Option<PdfBrandInput>) -> Result<Option<PdfBrand>, Failure> {
    let Some(brand) = brand else {
        return Ok(None);
    };
    let name = brand.name.trim();
    let short_name = brand.short_name.trim();
    let accent = brand.accent_hex.trim();
    if name.is_empty()
        || short_name.is_empty()
        || name.chars().any(char::is_control)
        || short_name.chars().any(char::is_control)
        || accent.len() != 7
        || !accent.starts_with('#')
        || !accent[1..].bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return Err((StatusCode::UNPROCESSABLE_ENTITY, "invalid_brand"));
    }
    Ok(Some(PdfBrand {
        name: name.to_owned(),
        short_name: short_name.to_owned(),
        accent_hex: accent.to_ascii_lowercase(),
    }))
}

fn validate_bank_lines(lines: Option<Vec<String>>) -> Result<Vec<String>, Failure> {
    let Some(lines) = lines else {
        return Ok(Vec::new());
    };
    if lines.len() > MAX_BANK_LINES {
        return Err((StatusCode::UNPROCESSABLE_ENTITY, "invalid_bank_lines"));
    }
    let mut out = Vec::with_capacity(lines.len());
    for line in lines {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.chars().count() > MAX_BANK_LINE_CHARS
            || trimmed.chars().any(char::is_control)
        {
            return Err((StatusCode::UNPROCESSABLE_ENTITY, "invalid_bank_lines"));
        }
        out.push(trimmed.to_owned());
    }
    Ok(out)
}

fn safe_filename_segment(raw: &str, max_len: usize, fallback: &str) -> String {
    let mut out = String::with_capacity(raw.len().min(max_len));
    for ch in raw.chars() {
        if out.len() >= max_len {
            break;
        }
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.') {
            out.push(ch);
        } else if ch.is_ascii_whitespace() && !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let trimmed = out.trim_matches(|ch| ch == '.' || ch == '-');
    let collapsed = trimmed.replace("..", ".");
    if collapsed.is_empty() || collapsed == "." {
        fallback.to_owned()
    } else {
        collapsed
    }
}

fn content_disposition_header(filename: &str) -> Result<HeaderValue, Failure> {
    HeaderValue::from_str(&format!("attachment; filename=\"{filename}\""))
        .map_err(|_| (StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"))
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

fn attachment_response(
    content_type: &'static str,
    filename: &str,
    body: Vec<u8>,
) -> Result<Response, Failure> {
    let disposition = content_disposition_header(filename)?;
    let mut response = Response::new(Body::from(body));
    *response.status_mut() = StatusCode::OK;
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    headers.insert(header::CONTENT_DISPOSITION, disposition);
    Ok(response)
}

async fn compile_pdf<F>(job: F) -> Result<Vec<u8>, Failure>
where
    F: FnOnce() -> Result<Vec<u8>, PdfError> + Send + 'static,
{
    let joined = tokio::time::timeout(PDF_TIMEOUT, tokio::task::spawn_blocking(job))
        .await
        .map_err(|_| (StatusCode::GATEWAY_TIMEOUT, "pdf_timeout"))?
        .map_err(|_| (StatusCode::SERVICE_UNAVAILABLE, "pdf_unavailable"))?;
    joined.map_err(|err| match err {
        PdfError::UnsupportedGlyph => (StatusCode::UNPROCESSABLE_ENTITY, "unsupported_glyph"),
        PdfError::Unavailable => (StatusCode::SERVICE_UNAVAILABLE, "pdf_unavailable"),
    })
}

fn handle_certificate_verify(
    request: &Request,
    key: &[u8; 32],
    today_iso: &str,
) -> Result<Response, Failure> {
    const INVALID: Failure = (StatusCode::BAD_REQUEST, "invalid_request");
    let Some(query) = request.uri().query() else {
        return Err(INVALID);
    };
    if query.is_empty() || query.len() > MAX_VERIFY_QUERY_LEN {
        return Err(INVALID);
    }
    let mut token: Option<String> = None;
    for (name, value) in form_urlencoded::parse(query.as_bytes()) {
        if name != "token" || token.is_some() || value.is_empty() {
            return Err(INVALID);
        }
        token = Some(value.into_owned());
    }
    let Some(token) = token else {
        return Err(INVALID);
    };
    let cert = certificate_verify::verify_token(&token, key, today_iso)
        .map_err(|_| (StatusCode::NOT_FOUND, "certificate_invalid"))?;
    let payload = CertificateVerifyResponse {
        valid: cert.status == VerificationStatus::Valid,
        certificate_id: cert.certificate_id,
        holder_name: cert.holder_name,
        course_title: cert.course_title,
        issuer_name: cert.issuer_name,
        issued_on: cert.issued_on,
        expires_on: cert.expires_on,
        status: cert.status,
    };
    json_response(StatusCode::OK, &payload)
}

async fn handle_certificate_pdf(
    request: Request,
    key: &[u8; 32],
    allowed_origin: &str,
) -> Result<Response, Failure> {
    let req: CertificatePdfRequest = read_json_body(request, SMALL_JSON_LIMIT).await?;
    if !matches!(req.locale.as_str(), "de" | "en") {
        return Err((StatusCode::UNPROCESSABLE_ENTITY, "invalid_locale"));
    }
    if let Some(hours) = req.hours_label.as_deref()
        && (hours.trim().is_empty()
            || hours.chars().count() > MAX_HOURS_LABEL_CHARS
            || hours.chars().any(char::is_control))
    {
        return Err((StatusCode::UNPROCESSABLE_ENTITY, "invalid_certificate"));
    }
    let brand = validate_brand(req.brand)?;
    let claims = CertificateClaims {
        v: 1,
        cid: req.certificate_id.clone(),
        sub: req.holder_name.clone(),
        crs: req.course_title.clone(),
        iss: req.issuer_name.clone(),
        dt: req.issued_on.clone(),
        exp: req.expires_on.clone(),
    };
    let token = certificate_verify::sign_token(&claims, key)
        .map_err(|_| (StatusCode::UNPROCESSABLE_ENTITY, "invalid_certificate"))?;
    let token_header = HeaderValue::from_str(&token)
        .map_err(|_| (StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"))?;
    let verify_url = format!("{allowed_origin}/verify/{token}");
    let safe_id = safe_filename_segment(&req.certificate_id, MAX_FILENAME_SEGMENT, "document");
    let filename = format!("zertifikat-{safe_id}.pdf");

    let doc = CertificateDocument {
        certificate_id: req.certificate_id,
        holder_name: req.holder_name,
        course_title: req.course_title,
        hours_label: req.hours_label,
        issuer_name: req.issuer_name,
        issued_on: req.issued_on,
        expires_on: req.expires_on,
        verify_url,
        locale: req.locale,
        brand,
    };
    let pdf = compile_pdf(move || render_certificate_pdf(&doc)).await?;
    let mut response = attachment_response("application/pdf", &filename, pdf)?;
    response
        .headers_mut()
        .insert("x-certificate-verify-token", token_header);
    Ok(response)
}

fn einvoice_error_failure(err: &EinvoiceError) -> Failure {
    match err {
        EinvoiceError::InvalidInvoiceNumber => {
            (StatusCode::UNPROCESSABLE_ENTITY, "invalid_invoice_number")
        }
        EinvoiceError::UnsupportedTypeCode(_) => {
            (StatusCode::UNPROCESSABLE_ENTITY, "unsupported_invoice_type")
        }
        EinvoiceError::InvalidCurrency(_) => (StatusCode::UNPROCESSABLE_ENTITY, "invalid_currency"),
        EinvoiceError::InvalidDate { .. } => (StatusCode::UNPROCESSABLE_ENTITY, "invalid_date"),
        EinvoiceError::DueDateBeforeIssueDate { .. } => (
            StatusCode::UNPROCESSABLE_ENTITY,
            "due_date_before_issue_date",
        ),
        EinvoiceError::MissingBuyerReference => {
            (StatusCode::UNPROCESSABLE_ENTITY, "missing_buyer_reference")
        }
        EinvoiceError::EmptyPartyName { .. } => {
            (StatusCode::UNPROCESSABLE_ENTITY, "invalid_party_name")
        }
        EinvoiceError::InvalidCountryCode { .. } => {
            (StatusCode::UNPROCESSABLE_ENTITY, "invalid_country_code")
        }
        EinvoiceError::MissingSellerTaxIdentifier => (
            StatusCode::UNPROCESSABLE_ENTITY,
            "missing_seller_tax_identifier",
        ),
        EinvoiceError::InvalidVatId { .. } => (StatusCode::UNPROCESSABLE_ENTITY, "invalid_vat_id"),
        EinvoiceError::MissingBuyerVatIdForReverseCharge => {
            (StatusCode::UNPROCESSABLE_ENTITY, "missing_buyer_vat_id")
        }
        EinvoiceError::InvalidSellerIban => {
            (StatusCode::UNPROCESSABLE_ENTITY, "invalid_seller_iban")
        }
        EinvoiceError::InvalidSellerBic => (StatusCode::UNPROCESSABLE_ENTITY, "invalid_seller_bic"),
        EinvoiceError::MissingSellerContact => {
            (StatusCode::UNPROCESSABLE_ENTITY, "missing_seller_contact")
        }
        EinvoiceError::InvalidSellerContactPhone => (
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_seller_contact_phone",
        ),
        EinvoiceError::InvalidSellerContactEmail => (
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_seller_contact_email",
        ),
        EinvoiceError::MissingPartyAddressField { .. } => (
            StatusCode::UNPROCESSABLE_ENTITY,
            "missing_party_address_field",
        ),
        EinvoiceError::MissingElectronicAddress { .. } => (
            StatusCode::UNPROCESSABLE_ENTITY,
            "missing_electronic_address",
        ),
        EinvoiceError::InvalidEmail { .. } => (StatusCode::UNPROCESSABLE_ENTITY, "invalid_email"),
        EinvoiceError::MissingPaymentInstructions => (
            StatusCode::UNPROCESSABLE_ENTITY,
            "missing_payment_instructions",
        ),
        EinvoiceError::NegativeUnitPrice(_) => {
            (StatusCode::UNPROCESSABLE_ENTITY, "negative_unit_price")
        }
        EinvoiceError::InvalidSellerAbn(_) => {
            (StatusCode::UNPROCESSABLE_ENTITY, "invalid_seller_abn")
        }
        EinvoiceError::InvalidLineCount(_) => {
            (StatusCode::UNPROCESSABLE_ENTITY, "invalid_line_count")
        }
        EinvoiceError::EmptyLineId(_)
        | EinvoiceError::EmptyLineDescription(_)
        | EinvoiceError::InvalidLineUnitCode { .. }
        | EinvoiceError::NonPositiveQuantity(_) => {
            (StatusCode::UNPROCESSABLE_ENTITY, "invalid_line_item")
        }
        EinvoiceError::ArithmeticOverflow => {
            (StatusCode::UNPROCESSABLE_ENTITY, "arithmetic_overflow")
        }
        EinvoiceError::XmlWrite(_) => (StatusCode::SERVICE_UNAVAILABLE, "einvoice_render_failed"),
    }
}

fn party_address_lines(party: &En16931Party, include_tax: bool) -> Vec<String> {
    let mut lines = Vec::new();
    let name = party.name.trim();
    if !name.is_empty() {
        lines.push(name.to_owned());
    }
    let street = party.street.trim();
    if !street.is_empty() {
        lines.push(street.to_owned());
    }
    let city_line = format!("{} {}", party.postal_code.trim(), party.city.trim())
        .trim()
        .to_owned();
    if !city_line.is_empty() {
        lines.push(city_line);
    }
    let country = party.country_code.trim();
    if !country.is_empty() {
        lines.push(country.to_owned());
    }
    if include_tax {
        if let Some(vat_id) = party
            .vat_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            lines.push(format!("USt-IdNr.: {vat_id}"));
        }
        if let Some(tax_number) = party
            .tax_number
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if party.country_code.trim().eq_ignore_ascii_case("AU")
                && let Some(formatted) = luminovia_domain::tax_accounting::format_au_abn(tax_number)
            {
                lines.push(format!("ABN: {formatted}"));
            } else {
                lines.push(format!("Steuernr.: {tax_number}"));
            }
        }
    } else if let Some(vat_id) = party
        .vat_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        // § 14a Abs. 5 UStG requires the recipient's VAT ID on reverse-charge invoices.
        lines.push(format!("USt-IdNr.: {vat_id}"));
    }
    lines
}

fn line_net_cents(unit_price_cents: i64, quantity_milli: u64) -> Result<i64, Failure> {
    let abs_price = i128::from(unit_price_cents).unsigned_abs();
    let numerator = abs_price
        .checked_mul(u128::from(quantity_milli))
        .ok_or((StatusCode::UNPROCESSABLE_ENTITY, "arithmetic_overflow"))?;
    let rounded = numerator
        .checked_add(500)
        .ok_or((StatusCode::UNPROCESSABLE_ENTITY, "arithmetic_overflow"))?
        / 1_000;
    let abs_cents = i64::try_from(rounded)
        .map_err(|_| (StatusCode::UNPROCESSABLE_ENTITY, "arithmetic_overflow"))?;
    if unit_price_cents < 0 {
        abs_cents
            .checked_neg()
            .ok_or((StatusCode::UNPROCESSABLE_ENTITY, "arithmetic_overflow"))
    } else {
        Ok(abs_cents)
    }
}

fn format_rate_percent_plain(rate_bps: u32) -> String {
    format!("{}.{:02}", rate_bps / 100, rate_bps % 100)
}

fn build_zugferd_doc(
    invoice: &En16931Invoice,
    totals: &En16931Totals,
    factur_x_xml: String,
    brand: Option<PdfBrand>,
    supplied_bank_lines: Vec<String>,
) -> Result<ZugferdPdfDocument, Failure> {
    let currency = invoice.currency.trim();
    let document_title = if invoice.type_code.trim() == "381" {
        "Gutschrift"
    } else {
        "Rechnung"
    };
    let bank_lines = if !supplied_bank_lines.is_empty() {
        supplied_bank_lines
    } else {
        let mut derived = Vec::new();
        if let Some(iban) = invoice
            .seller
            .iban
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            derived.push(format!("IBAN: {iban}"));
        }
        if let Some(bic) = invoice
            .seller
            .bic
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            derived.push(format!("BIC: {}", bic.to_ascii_uppercase()));
        }
        derived
    };

    let mut lines = Vec::with_capacity(invoice.lines.len());
    for line in &invoice.lines {
        let net_cents = line_net_cents(line.unit_price_cents, line.quantity_milli)?;
        let breakdown = compute_tax_breakdown(net_cents, line.tax_rule);
        lines.push(ZugferdPdfLine {
            id: line.id.trim().to_owned(),
            description: line.description.trim().to_owned(),
            quantity_label: einvoice::format_quantity_milli(line.quantity_milli),
            unit_label: line.unit_code.trim().to_ascii_uppercase(),
            unit_price_label: format!(
                "{} {currency}",
                einvoice::format_cents(line.unit_price_cents)
            ),
            tax_rate_label: format!("{} %", format_rate_percent_plain(breakdown.rate_bps)),
            net_total_label: format!("{} {currency}", einvoice::format_cents(net_cents)),
        });
    }

    let tax_groups = totals
        .tax_groups
        .iter()
        .map(|group| ZugferdPdfTaxGroup {
            label: format!(
                "USt. {} % ({})",
                format_rate_percent_plain(group.rate_bps),
                group.category_code
            ),
            basis_label: format!("{} {currency}", einvoice::format_cents(group.basis_cents)),
            vat_label: format!("{} {currency}", einvoice::format_cents(group.tax_cents)),
            notice: group.exemption_reason.clone(),
        })
        .collect();

    Ok(ZugferdPdfDocument {
        invoice_number: invoice.invoice_number.trim().to_owned(),
        document_title: document_title.to_owned(),
        issue_date: invoice.issue_date.trim().to_owned(),
        due_date: invoice.due_date.trim().to_owned(),
        currency: currency.to_owned(),
        buyer_reference: invoice
            .buyer_reference
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        seller_lines: party_address_lines(&invoice.seller, true),
        buyer_lines: party_address_lines(&invoice.buyer, false),
        lines,
        tax_groups,
        net_total_label: format!(
            "{} {currency}",
            einvoice::format_cents(totals.line_extension_total_cents)
        ),
        vat_total_label: format!(
            "{} {currency}",
            einvoice::format_cents(totals.tax_total_cents)
        ),
        gross_total_label: format!(
            "{} {currency}",
            einvoice::format_cents(totals.grand_total_cents)
        ),
        payment_terms: invoice
            .payment_terms
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        bank_lines,
        notes: invoice
            .notes
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        factur_x_xml,
        brand,
    })
}

async fn handle_invoice_e_document(request: Request) -> Result<Response, Failure> {
    let req: InvoiceEDocumentRequest = read_json_body(request, LARGE_JSON_LIMIT).await?;
    let profile = match req.format {
        EDocumentFormat::Xrechnung => EinvoiceProfile::XRechnung30,
        EDocumentFormat::Zugferd => EinvoiceProfile::ZugferdEn16931,
    };
    let totals = einvoice::validate_en16931(&req.invoice, profile)
        .map_err(|err| einvoice_error_failure(&err))?;
    let xml = einvoice::render_cii_xml(&req.invoice, profile)
        .map_err(|err| einvoice_error_failure(&err))?;
    let safe_number =
        safe_filename_segment(&req.invoice.invoice_number, MAX_FILENAME_SEGMENT, "invoice");

    match req.format {
        EDocumentFormat::Xrechnung => {
            let filename = format!("xrechnung-{safe_number}.xml");
            attachment_response(
                "application/xml; charset=utf-8",
                &filename,
                xml.into_bytes(),
            )
        }
        EDocumentFormat::Zugferd => {
            let brand = validate_brand(req.brand)?;
            let bank_lines = validate_bank_lines(req.bank_lines)?;
            let doc = build_zugferd_doc(&req.invoice, &totals, xml, brand, bank_lines)?;
            let pdf = compile_pdf(move || render_zugferd_invoice_pdf(&doc)).await?;
            let filename = format!("zugferd-{safe_number}.pdf");
            attachment_response("application/pdf", &filename, pdf)
        }
    }
}

fn sepa_error_failure(err: &SepaError) -> Failure {
    match err {
        SepaError::InvalidIban(_) => (StatusCode::UNPROCESSABLE_ENTITY, "invalid_iban"),
        SepaError::InvalidBic(_) => (StatusCode::UNPROCESSABLE_ENTITY, "invalid_bic"),
        SepaError::InvalidBatch(_) => (StatusCode::UNPROCESSABLE_ENTITY, "invalid_sepa_batch"),
        SepaError::InvalidTransfer { .. } => {
            (StatusCode::UNPROCESSABLE_ENTITY, "invalid_sepa_transfer")
        }
        SepaError::DuplicateEndToEndId(_) => {
            (StatusCode::UNPROCESSABLE_ENTITY, "duplicate_end_to_end_id")
        }
        SepaError::ControlSumOverflow => (StatusCode::UNPROCESSABLE_ENTITY, "control_sum_overflow"),
        SepaError::XmlWrite(_) => (StatusCode::SERVICE_UNAVAILABLE, "sepa_render_failed"),
    }
}

async fn handle_sepa_payout_xml(request: Request) -> Result<Response, Failure> {
    let batch: SepaPayoutBatch = read_json_body(request, LARGE_JSON_LIMIT).await?;
    let xml = sepa::render_pain_001_001_09(&batch).map_err(|err| sepa_error_failure(&err))?;
    let safe_msg_id = safe_filename_segment(&batch.message_id, MAX_FILENAME_SEGMENT, "batch");
    let filename = format!("sepa-pain001-{safe_msg_id}.xml");
    attachment_response(
        "application/xml; charset=utf-8",
        &filename,
        xml.into_bytes(),
    )
}

fn dunning_error_failure(err: &DunningError) -> Failure {
    let slug = match err {
        DunningError::EmptyInvoiceNumber => "invalid_invoice_number",
        DunningError::EmptyRecipientName => "invalid_recipient_name",
        DunningError::InvalidCurrency => "invalid_currency",
        DunningError::NonPositivePrincipal => "invalid_principal",
        DunningError::NegativeDunningFee => "invalid_dunning_fee",
        DunningError::BaseRateOutOfRange(_) => "base_rate_out_of_range",
        DunningError::InvalidDate { .. } => "invalid_date",
        DunningError::NotOverdue { .. } => "invoice_not_overdue",
        DunningError::DateOverflow | DunningError::AmountOverflow => "arithmetic_overflow",
    };
    (StatusCode::UNPROCESSABLE_ENTITY, slug)
}

fn format_money_de(cents: i64, currency: &str) -> String {
    let sign = if cents < 0 { "-" } else { "" };
    let abs = cents.unsigned_abs();
    let digits = (abs / 100).to_string();
    let len = digits.len();
    let mut grouped = String::with_capacity(len + len / 3);
    for (idx, ch) in digits.chars().enumerate() {
        if idx > 0 && (len - idx).is_multiple_of(3) {
            grouped.push('.');
        }
        grouped.push(ch);
    }
    format!("{sign}{grouped},{:02} {currency}", abs % 100)
}

fn format_bps_de(bps: i32) -> String {
    let sign = if bps < 0 { "-" } else { "" };
    let abs = bps.unsigned_abs();
    format!("{sign}{},{:02} % p. a.", abs / 100, abs % 100)
}

fn build_dunning_doc(
    assessed: DunningAssessment,
    bank_lines: Vec<String>,
    brand: Option<PdfBrand>,
) -> DunningNoticeDocument {
    let b2b_flat_fee_label = (assessed.b2b_flat_fee_cents > 0)
        .then(|| format_money_de(assessed.b2b_flat_fee_cents, &assessed.currency));
    let currency = assessed.currency;
    DunningNoticeDocument {
        stage_number: assessed.stage_number,
        stage_label: assessed.stage_label_de,
        invoice_number: assessed.invoice_number,
        recipient_name: assessed.recipient_name,
        due_date: assessed.due_date,
        as_of_date: assessed.as_of_date,
        new_due_date: assessed.new_due_date,
        overdue_days: assessed.overdue_days,
        principal_label: format_money_de(assessed.principal_cents, &currency),
        dunning_fee_label: format_money_de(assessed.dunning_fee_cents, &currency),
        interest_label: format_money_de(assessed.interest_cents, &currency),
        interest_rate_label: format_bps_de(assessed.interest_rate_bps),
        b2b_flat_fee_label,
        total_due_label: format_money_de(assessed.total_due_cents, &currency),
        currency,
        subject: assessed.subject_de,
        body: assessed.body_de,
        bank_lines,
        brand,
    }
}

async fn handle_dunning_notice_pdf(request: Request) -> Result<Response, Failure> {
    let req: DunningNoticePdfRequest = read_json_body(request, SMALL_JSON_LIMIT).await?;
    let brand = validate_brand(req.brand)?;
    let bank_lines = validate_bank_lines(req.bank_lines)?;
    let assessed =
        dunning::evaluate_dunning(&req.dunning).map_err(|err| dunning_error_failure(&err))?;
    let safe_number =
        safe_filename_segment(&assessed.invoice_number, MAX_FILENAME_SEGMENT, "invoice");
    let filename = format!("mahnung-{safe_number}-stufe-{}.pdf", assessed.stage_number);
    let doc = build_dunning_doc(assessed, bank_lines, brand);
    let pdf = compile_pdf(move || render_dunning_notice_pdf(&doc)).await?;
    attachment_response("application/pdf", &filename, pdf)
}

async fn fetch_ecb_fx_rates(state: &EcbFxState) -> FxRateSnapshot {
    let result = state
        .cache
        .try_get_with(ECB_CACHE_KEY.to_owned(), async {
            if state.is_circuit_open() {
                return Err(());
            }
            match fetch_and_parse_ecb_xml(state).await {
                Ok(snapshot) => {
                    state.clear_failure();
                    Ok(snapshot)
                }
                Err(()) => {
                    state.record_failure();
                    tracing::warn!(
                        target: "luminovia_api::ecb_fx",
                        "ECB FX feed unavailable; serving cached fallback"
                    );
                    Err(())
                }
            }
        })
        .await;
    result.unwrap_or_else(|_| ecb_fx::fallback_snapshot())
}

async fn fetch_and_parse_ecb_xml(state: &EcbFxState) -> Result<FxRateSnapshot, ()> {
    let client = state.client.as_ref().ok_or(())?;
    let url = state.url.clone();
    let payload = tokio::time::timeout(ECB_FETCH_TIMEOUT, async move {
        let mut response = client.get(&url).send().await.map_err(|_| ())?;
        if !response.status().is_success() {
            return Err(());
        }
        if response
            .content_length()
            .is_some_and(|len| len > ecb_fx::MAX_ECB_XML_BYTES as u64)
        {
            return Err(());
        }
        let mut buf = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| ())? {
            if buf.len().saturating_add(chunk.len()) > ecb_fx::MAX_ECB_XML_BYTES {
                return Err(());
            }
            buf.extend_from_slice(&chunk);
        }
        Ok(buf)
    })
    .await
    .map_err(|_| ())??;
    ecb_fx::parse_ecb_daily_xml(&payload).map_err(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        Router,
        middleware::{self, Next},
        routing::{get, post},
    };
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    use luminovia_domain::{
        ecb_fx::FxSource, einvoice::En16931LineItem, sepa::SepaCreditTransfer,
        tax_accounting::TaxRule,
    };
    use serde_json::{Value, json};
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    use tokio::{net::TcpListener, sync::watch};
    use tower::ServiceExt as _;

    const ORIGIN: &str = "https://portal.example.invalid";
    const FOREIGN_ORIGIN: &str = "https://evil.example.invalid";
    const TEST_KEY_SECRET: &str = "test-certificate-verify-secret";
    const USER_ID: &str = "22222222-2222-4222-8222-222222222222";
    const SESSION_ID: &str = "33333333-3333-4333-8333-333333333333";

    const SAMPLE_ECB_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<gesmes:Envelope xmlns:gesmes="http://www.gesmes.org/xml/2002-08-01" xmlns="http://www.ecb.int/vocabulary/2002-08-01/eurofxref">
  <Cube>
    <Cube time="2026-12-20">
      <Cube currency="USD" rate="1.1125"/>
      <Cube currency="CHF" rate="0.9350"/>
      <Cube currency="AUD" rate="1.6600"/>
    </Cube>
  </Cube>
</gesmes:Envelope>"#;

    #[derive(Clone)]
    struct TestHarness {
        dashboard: DashboardRepository,
        allowed: HeaderValue,
        key: [u8; 32],
        today: String,
    }

    fn bearer_jwt(base: &str) -> String {
        let header = URL_SAFE_NO_PAD.encode(br#"{"alg":"HS256","typ":"JWT"}"#);
        let issuer = format!("{base}/auth/v1");
        let payload = URL_SAFE_NO_PAD.encode(
            serde_json::to_vec(&json!({
                "sub": USER_ID,
                "iss": issuer,
                "aud": "authenticated",
                "role": "authenticated",
                "session_id": SESSION_ID,
                "exp": 4_102_444_800u64,
                "aal": "aal2"
            }))
            .unwrap(),
        );
        format!("Bearer {header}.{payload}.sig")
    }

    async fn spawn_mock_gotrue() -> (String, watch::Sender<bool>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (stop_tx, mut stop_rx) = watch::channel(false);
        let app = Router::new().route(
            "/auth/v1/user",
            get(|| async {
                axum::Json(json!({
                    "id": USER_ID,
                    "role": "authenticated",
                    "aud": "authenticated",
                    "is_anonymous": false,
                    "email": "finance@example.invalid",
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

    fn build_router(
        harness: TestHarness,
        access_payload: Value,
        access_status: StatusCode,
    ) -> Router {
        build_router_with_permissions(
            harness,
            access_payload,
            access_status,
            json!(["courses.manage"]),
        )
    }

    fn build_router_with_permissions(
        harness: TestHarness,
        access_payload: Value,
        access_status: StatusCode,
        permissions_payload: Value,
    ) -> Router {
        let inner = Router::new()
            .route(
                "/rest/v1/rpc/accounting_access",
                post(move || {
                    let payload = access_payload.clone();
                    async move {
                        let mut resp = Response::new(Body::from(payload.to_string()));
                        *resp.status_mut() = access_status;
                        resp.headers_mut().insert(
                            header::CONTENT_TYPE,
                            HeaderValue::from_static("application/json"),
                        );
                        resp
                    }
                }),
            )
            .route(
                "/rest/v1/rpc/get_my_permissions",
                post(move || {
                    let payload = permissions_payload.clone();
                    async move {
                        let mut resp = Response::new(Body::from(payload.to_string()));
                        resp.headers_mut().insert(
                            header::CONTENT_TYPE,
                            HeaderValue::from_static("application/json"),
                        );
                        resp
                    }
                }),
            );
        Router::new()
            .fallback_service(inner)
            .layer(middleware::from_fn(move |request: Request, next: Next| {
                let harness = harness.clone();
                async move {
                    let mut headers = HeaderMap::new();
                    headers.insert(
                        header::CACHE_CONTROL,
                        HeaderValue::from_static("no-store, private"),
                    );
                    headers.insert(header::VARY, HeaderValue::from_static("Origin"));
                    let outcome = async {
                        super::super::apply_cors(
                            request.headers(),
                            &harness.allowed,
                            &mut headers,
                        )?;
                        let Some(route) = match_route(request.uri().path()) else {
                            return Err((StatusCode::NOT_FOUND, "not_found"));
                        };
                        let (allow, expected_method) = match route {
                            Route::CertificateVerify | Route::EcbFxRates => {
                                ("GET, OPTIONS", Method::GET)
                            }
                            Route::CertificatePdf
                            | Route::InvoiceEDocument
                            | Route::SepaPayoutXml
                            | Route::DunningNoticePdf => ("POST, OPTIONS", Method::POST),
                        };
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
                        if *request.method() != expected_method {
                            return Err((StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed"));
                        }
                        if route == Route::CertificateVerify {
                            return handle_certificate_verify(
                                &request,
                                &harness.key,
                                &harness.today,
                            );
                        }
                        let auth = crate::finance::bearer(request.headers())
                            .filter(|value| !value.as_bytes()[7..].starts_with(b"lvp_"))
                            .ok_or((StatusCode::UNAUTHORIZED, "authentication_required"))?;
                        authenticate_session(&harness.dashboard, auth.clone()).await?;
                        match route {
                            Route::CertificateVerify => Err((StatusCode::NOT_FOUND, "not_found")),
                            Route::CertificatePdf => {
                                require_certificate_issuer_access(next, auth, 42).await?;
                                handle_certificate_pdf(request, &harness.key, ORIGIN).await
                            }
                            Route::InvoiceEDocument => {
                                require_finance_access(next, auth, 42).await?;
                                handle_invoice_e_document(request).await
                            }
                            Route::SepaPayoutXml => {
                                require_finance_access(next, auth, 42).await?;
                                handle_sepa_payout_xml(request).await
                            }
                            Route::DunningNoticePdf => {
                                require_finance_access(next, auth, 42).await?;
                                handle_dunning_notice_pdf(request).await
                            }
                            Route::EcbFxRates => {
                                reject_query(&request)?;
                                json_response(StatusCode::OK, &ecb_fx::fallback_snapshot())
                            }
                        }
                    }
                    .await;

                    let mut response = match outcome {
                        Ok(resp) => resp,
                        Err((status, slug)) => {
                            luminovia_domain::problem::ApiError::from_slug(status, slug)
                                .with_request_id(42)
                                .into_response()
                        }
                    };
                    headers.insert("x-request-id", HeaderValue::from_static("42"));
                    response.headers_mut().extend(headers);
                    response
                }
            }))
    }

    fn test_harness(gotrue_base: &str) -> TestHarness {
        TestHarness {
            dashboard: DashboardRepository::new(gotrue_base, "sb_publishable_test").unwrap(),
            allowed: HeaderValue::from_static(ORIGIN),
            key: certificate_verify::derive_signing_key(TEST_KEY_SECRET.as_bytes()),
            today: "2026-12-25".to_owned(),
        }
    }

    fn sample_invoice(buyer_ref: Option<&str>) -> En16931Invoice {
        En16931Invoice {
            invoice_number: "RE-2026/0042".to_owned(),
            type_code: "380".to_owned(),
            issue_date: "2026-12-20".to_owned(),
            due_date: "2027-01-03".to_owned(),
            delivery_date: None,
            currency: "EUR".to_owned(),
            buyer_reference: buyer_ref.map(str::to_owned),
            seller: En16931Party {
                name: "Luminovia Training & Consulting GmbH".to_owned(),
                street: "Musterstraße 12".to_owned(),
                postal_code: "10115".to_owned(),
                city: "Berlin".to_owned(),
                country_code: "DE".to_owned(),
                vat_id: Some("DE123456789".to_owned()),
                tax_number: Some("27/123/45678".to_owned()),
                iban: Some("DE89 3704 0044 0532 0130 00".to_owned()),
                bic: Some("COBADEFFXXX".to_owned()),
                email: Some("billing@luminovia.example".to_owned()),
                contact_name: Some("Billing Team".to_owned()),
                contact_phone: Some("+49 30 123456".to_owned()),
                contact_email: Some("billing@luminovia.example".to_owned()),
                account_number: None,
            },
            buyer: En16931Party {
                name: "Beispiel AG".to_owned(),
                street: "Hauptstraße 1".to_owned(),
                postal_code: "80331".to_owned(),
                city: "München".to_owned(),
                country_code: "DE".to_owned(),
                vat_id: Some("DE987654321".to_owned()),
                tax_number: None,
                iban: None,
                bic: None,
                email: Some("ap@beispiel.example".to_owned()),
                contact_name: None,
                contact_phone: None,
                contact_email: None,
                account_number: None,
            },
            lines: vec![En16931LineItem {
                id: "1".to_owned(),
                description: "Führungstraining".to_owned(),
                quantity_milli: 2_000,
                unit_code: "DAY".to_owned(),
                unit_price_cents: 120_000,
                tax_rule: TaxRule::Standard19,
            }],
            payment_terms: Some("Zahlbar innerhalb von 14 Tagen.".to_owned()),
            notes: Some("Vielen Dank.".to_owned()),
        }
    }

    fn sample_sepa_batch() -> SepaPayoutBatch {
        SepaPayoutBatch {
            message_id: "MSG-2026-12-25-001".to_owned(),
            creation_date_time: "2026-12-25T10:30:00Z".to_owned(),
            requested_execution_date: "2026-12-28".to_owned(),
            debtor_name: "Luminovia Training & Consulting GmbH".to_owned(),
            debtor_iban: "DE89 3704 0044 0532 0130 00".to_owned(),
            debtor_bic: Some("COBADEFFXXX".to_owned()),
            batch_booking: true,
            transfers: vec![SepaCreditTransfer {
                end_to_end_id: "PAY-2026-1".to_owned(),
                creditor_name: "Müller Dozent".to_owned(),
                creditor_iban: "AT61 1904 3002 3457 3201".to_owned(),
                creditor_bic: Some("BKAUATWW".to_owned()),
                amount_cents: 150_000,
                remittance_info: "Honorar Dezember 2026".to_owned(),
            }],
        }
    }

    fn sample_dunning_input() -> DunningInput {
        DunningInput {
            invoice_number: "RE-2026-042".to_owned(),
            recipient_name: "Beispiel AG".to_owned(),
            currency: "EUR".to_owned(),
            principal_cents: 100_000,
            due_date: "2026-11-30".to_owned(),
            as_of_date: "2026-12-25".to_owned(),
            customer_type: luminovia_domain::dunning::CustomerType::Business,
            stage_override: None,
            base_rate_bps: None,
            dunning_fee_cents: None,
            include_b2b_flat_fee: true,
            payment_grace_days: None,
        }
    }

    fn allow_finance_json() -> Value {
        json!({
            "can_export_all_lecturers": false,
            "can_manage_customer_invoices": true,
            "can_export_customer": true,
            "can_review_company_invoice_intakes": false
        })
    }

    fn deny_finance_json() -> Value {
        json!({
            "can_export_all_lecturers": false,
            "can_manage_customer_invoices": false,
            "can_export_customer": true,
            "can_review_company_invoice_intakes": false
        })
    }

    #[tokio::test]
    async fn cors_preflight_methods_and_auth_guards_fail_closed() {
        let (gotrue, stop) = spawn_mock_gotrue().await;
        let app = build_router(test_harness(&gotrue), deny_finance_json(), StatusCode::OK);
        let jwt = bearer_jwt(&gotrue);

        // Preflight allowed origin
        let preflight = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::OPTIONS)
                    .uri(CERTIFICATE_VERIFY_PATH)
                    .header(header::ORIGIN, ORIGIN)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(preflight.status(), StatusCode::NO_CONTENT);
        assert_eq!(preflight.headers()[header::ALLOW], "GET, OPTIONS");
        assert_eq!(
            preflight.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN],
            ORIGIN
        );
        let exposed = preflight.headers()[header::ACCESS_CONTROL_EXPOSE_HEADERS]
            .to_str()
            .unwrap();
        assert!(exposed.contains("X-Certificate-Verify-Token"));
        assert!(exposed.contains("Content-Disposition"));

        // Foreign origin rejected on public and authenticated routes
        for path in [
            CERTIFICATE_VERIFY_PATH,
            CERTIFICATE_PDF_PATH,
            ECB_FX_RATES_PATH,
        ] {
            let denied = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method(Method::GET)
                        .uri(path)
                        .header(header::ORIGIN, FOREIGN_ORIGIN)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(denied.status(), StatusCode::FORBIDDEN);
        }

        // Wrong method -> 405 + Allow
        let wrong_get = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(CERTIFICATE_VERIFY_PATH)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(wrong_get.status(), StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(wrong_get.headers()[header::ALLOW], "GET, OPTIONS");

        let wrong_post = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::GET)
                    .uri(INVOICE_E_DOCUMENT_PATH)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(wrong_post.status(), StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(wrong_post.headers()[header::ALLOW], "POST, OPTIONS");

        // Missing bearer and lvp_ bearer rejected on all 5 authenticated routes
        let lvp = format!("Bearer lvp_{USER_ID}_{}", "a".repeat(64));
        for (method, path) in [
            (Method::POST, CERTIFICATE_PDF_PATH),
            (Method::POST, INVOICE_E_DOCUMENT_PATH),
            (Method::POST, SEPA_PAYOUT_XML_PATH),
            (Method::POST, DUNNING_NOTICE_PDF_PATH),
            (Method::GET, ECB_FX_RATES_PATH),
        ] {
            for auth in [None, Some(lvp.as_str())] {
                let mut builder = Request::builder().method(method.clone()).uri(path);
                if let Some(auth) = auth {
                    builder = builder.header(header::AUTHORIZATION, auth);
                }
                let resp = app
                    .clone()
                    .oneshot(builder.body(Body::empty()).unwrap())
                    .await
                    .unwrap();
                assert_eq!(resp.status(), StatusCode::UNAUTHORIZED, "{path}");
            }
        }

        // Fail-closed 403 when accounting_access denies finance rights
        for (path, payload) in [
            (
                INVOICE_E_DOCUMENT_PATH,
                json!({ "format": "xrechnung", "invoice": sample_invoice(Some("991-12345-67")) }),
            ),
            (
                SEPA_PAYOUT_XML_PATH,
                serde_json::to_value(sample_sepa_batch()).unwrap(),
            ),
            (
                DUNNING_NOTICE_PDF_PATH,
                json!({ "dunning": sample_dunning_input() }),
            ),
        ] {
            let resp = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method(Method::POST)
                        .uri(path)
                        .header(header::AUTHORIZATION, &jwt)
                        .header(header::CONTENT_TYPE, "application/json")
                        .body(Body::from(payload.to_string()))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(resp.status(), StatusCode::FORBIDDEN, "{path}");
        }

        let _ = stop.send(true);
    }

    #[tokio::test]
    async fn certificate_pdf_and_public_verify_round_trip() {
        let (gotrue, stop) = spawn_mock_gotrue().await;
        let harness = test_harness(&gotrue);
        let key = harness.key;
        let app = build_router(harness, deny_finance_json(), StatusCode::OK);
        let jwt = bearer_jwt(&gotrue);

        // Authenticated certificate PDF generation (does not require accounting_access)
        let pdf_req = json!({
            "certificate_id": "LUM-2026-0042",
            "holder_name": "Erika Mustermann",
            "course_title": "Arbeitssicherheit & Führung",
            "hours_label": "16 UE",
            "issuer_name": "Luminovia Training & Consulting GmbH",
            "issued_on": "2026-12-01",
            "expires_on": "2028-12-01",
            "locale": "de"
        });
        let pdf_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(CERTIFICATE_PDF_PATH)
                    .header(header::AUTHORIZATION, &jwt)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(pdf_req.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(pdf_resp.status(), StatusCode::OK);
        assert_eq!(pdf_resp.headers()[header::CONTENT_TYPE], "application/pdf");
        assert_eq!(
            pdf_resp.headers()[header::CONTENT_DISPOSITION],
            "attachment; filename=\"zertifikat-LUM-2026-0042.pdf\""
        );
        let token = pdf_resp.headers()["x-certificate-verify-token"]
            .to_str()
            .unwrap()
            .to_owned();
        let pdf_bytes = axum::body::to_bytes(pdf_resp.into_body(), 2 * 1024 * 1024)
            .await
            .unwrap();
        assert!(pdf_bytes.starts_with(b"%PDF-"));

        // Public verification of issued token (NO bearer)
        let verify_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::GET)
                    .uri(format!("{CERTIFICATE_VERIFY_PATH}?token={token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(verify_resp.status(), StatusCode::OK);
        let body: Value = serde_json::from_slice(
            &axum::body::to_bytes(verify_resp.into_body(), 8192)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(body["valid"], true);
        assert_eq!(body["status"], "valid");
        assert_eq!(body["certificate_id"], "LUM-2026-0042");
        assert_eq!(body["holder_name"], "Erika Mustermann");

        // Expired token returns 200 with valid=false and status=expired
        let expired_token = certificate_verify::sign_token(
            &CertificateClaims {
                v: 1,
                cid: "LUM-2025-0001".to_owned(),
                sub: "Max Mustermann".to_owned(),
                crs: "Compliance".to_owned(),
                iss: "Luminovia".to_owned(),
                dt: "2025-01-01".to_owned(),
                exp: Some("2026-01-01".to_owned()),
            },
            &key,
        )
        .unwrap();
        let exp_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::GET)
                    .uri(format!("{CERTIFICATE_VERIFY_PATH}?token={expired_token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(exp_resp.status(), StatusCode::OK);
        let exp_body: Value = serde_json::from_slice(
            &axum::body::to_bytes(exp_resp.into_body(), 8192)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(exp_body["valid"], false);
        assert_eq!(exp_body["status"], "expired");

        // Tampered token -> 404 RFC 9457
        let mut tampered = token.clone();
        tampered.pop();
        tampered.push(if token.ends_with('A') { 'B' } else { 'A' });
        let tampered_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::GET)
                    .uri(format!("{CERTIFICATE_VERIFY_PATH}?token={tampered}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(tampered_resp.status(), StatusCode::NOT_FOUND);

        // Missing, duplicate, or extra query params -> 400
        for bad_uri in [
            CERTIFICATE_VERIFY_PATH.to_owned(),
            format!("{CERTIFICATE_VERIFY_PATH}?other=1"),
            format!("{CERTIFICATE_VERIFY_PATH}?token={token}&extra=1"),
            format!("{CERTIFICATE_VERIFY_PATH}?token={token}&token={token}"),
        ] {
            let bad_resp = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method(Method::GET)
                        .uri(bad_uri)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(bad_resp.status(), StatusCode::BAD_REQUEST);
        }

        let _ = stop.send(true);
    }

    #[tokio::test]
    async fn einvoice_sepa_and_dunning_render_expected_artifacts() {
        let (gotrue, stop) = spawn_mock_gotrue().await;
        let app = build_router(test_harness(&gotrue), allow_finance_json(), StatusCode::OK);
        let jwt = bearer_jwt(&gotrue);

        // XRechnung 3.0 XML
        let xr_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(INVOICE_E_DOCUMENT_PATH)
                    .header(header::AUTHORIZATION, &jwt)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "format": "xrechnung",
                            "invoice": sample_invoice(Some("991-12345-67"))
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(xr_resp.status(), StatusCode::OK);
        assert_eq!(
            xr_resp.headers()[header::CONTENT_TYPE],
            "application/xml; charset=utf-8"
        );
        assert_eq!(
            xr_resp.headers()[header::CONTENT_DISPOSITION],
            "attachment; filename=\"xrechnung-RE-20260042.xml\""
        );
        let xr_xml = String::from_utf8(
            axum::body::to_bytes(xr_resp.into_body(), 1024 * 1024)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        assert!(xr_xml.contains("CrossIndustryInvoice"));
        assert!(xr_xml.contains("xrechnung_3.0"));

        // ZUGFeRD PDF/A-3b
        let zf_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(INVOICE_E_DOCUMENT_PATH)
                    .header(header::AUTHORIZATION, &jwt)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "format": "zugferd",
                            "invoice": sample_invoice(None)
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(zf_resp.status(), StatusCode::OK);
        assert_eq!(zf_resp.headers()[header::CONTENT_TYPE], "application/pdf");
        let zf_bytes = axum::body::to_bytes(zf_resp.into_body(), 2 * 1024 * 1024)
            .await
            .unwrap();
        assert!(zf_bytes.starts_with(b"%PDF-"));
        let zf_lossy = String::from_utf8_lossy(&zf_bytes);
        assert!(zf_lossy.contains("factur-x.xml"));
        assert!(
            zf_lossy.contains("<pdfaid:part>3</pdfaid:part>")
                || zf_lossy.contains("pdfaid:part=\"3\"")
        );

        // XRechnung without Leitweg-ID -> 422
        let bad_xr = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(INVOICE_E_DOCUMENT_PATH)
                    .header(header::AUTHORIZATION, &jwt)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "format": "xrechnung",
                            "invoice": sample_invoice(None)
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_xr.status(), StatusCode::UNPROCESSABLE_ENTITY);

        // SEPA pain.001.001.09 XML
        let sepa_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(SEPA_PAYOUT_XML_PATH)
                    .header(header::AUTHORIZATION, &jwt)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        serde_json::to_string(&sample_sepa_batch()).unwrap(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(sepa_resp.status(), StatusCode::OK);
        assert_eq!(
            sepa_resp.headers()[header::CONTENT_TYPE],
            "application/xml; charset=utf-8"
        );
        let sepa_xml = String::from_utf8(
            axum::body::to_bytes(sepa_resp.into_body(), 1024 * 1024)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        assert!(sepa_xml.contains("pain.001.001.09"));

        // Dunning notice PDF
        let dun_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(DUNNING_NOTICE_PDF_PATH)
                    .header(header::AUTHORIZATION, &jwt)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "dunning": sample_dunning_input(),
                            "bank_lines": ["IBAN: DE89370400440532013000"]
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(dun_resp.status(), StatusCode::OK);
        assert_eq!(dun_resp.headers()[header::CONTENT_TYPE], "application/pdf");
        assert_eq!(
            dun_resp.headers()[header::CONTENT_DISPOSITION],
            "attachment; filename=\"mahnung-RE-2026-042-stufe-2.pdf\""
        );
        let dun_bytes = axum::body::to_bytes(dun_resp.into_body(), 2 * 1024 * 1024)
            .await
            .unwrap();
        assert!(dun_bytes.starts_with(b"%PDF-"));

        let _ = stop.send(true);
    }

    #[tokio::test]
    async fn ecb_fx_rates_live_parse_cache_hit_and_circuit_breaker_fallback() {
        let hits = Arc::new(AtomicUsize::new(0));
        let fail_mode = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (stop_tx, mut stop_rx) = watch::channel(false);

        let hits_clone = Arc::clone(&hits);
        let fail_clone = Arc::clone(&fail_mode);
        let mock = Router::new().route(
            "/eurofxref-daily.xml",
            get(move || {
                let hits = Arc::clone(&hits_clone);
                let fail = Arc::clone(&fail_clone);
                async move {
                    hits.fetch_add(1, Ordering::SeqCst);
                    if fail.load(Ordering::SeqCst) {
                        return (StatusCode::BAD_GATEWAY, "upstream down").into_response();
                    }
                    (
                        StatusCode::OK,
                        [(header::CONTENT_TYPE, "application/xml")],
                        SAMPLE_ECB_XML,
                    )
                        .into_response()
                }
            }),
        );
        tokio::spawn(async move {
            let _ = axum::serve(listener, mock)
                .with_graceful_shutdown(async move {
                    let _ = stop_rx.changed().await;
                })
                .await;
        });

        let url = format!("http://{addr}/eurofxref-daily.xml");
        let state = EcbFxState::new(
            url.clone(),
            Duration::from_secs(300),
            Duration::from_secs(300),
        );

        // First call fetches live ECB XML
        let first = fetch_ecb_fx_rates(&state).await;
        assert_eq!(first.source, FxSource::EcbLive);
        assert_eq!(first.as_of, "2026-12-20");
        assert_eq!(
            first.rates.get("USD").map(|r| r.rate_micros),
            Some(1_112_500)
        );
        assert_eq!(hits.load(Ordering::SeqCst), 1);

        // Second call serves from cache without hitting upstream
        let second = fetch_ecb_fx_rates(&state).await;
        assert_eq!(second.source, FxSource::EcbLive);
        assert_eq!(hits.load(Ordering::SeqCst), 1);

        // Outage opens circuit breaker and serves fallback without retrying during cooldown
        fail_mode.store(true, Ordering::SeqCst);
        let outage_state = EcbFxState::new(
            url.clone(),
            Duration::from_secs(300),
            Duration::from_secs(300),
        );
        let fb1 = fetch_ecb_fx_rates(&outage_state).await;
        assert_eq!(fb1.source, FxSource::CachedFallback);
        assert_eq!(hits.load(Ordering::SeqCst), 2);

        let fb2 = fetch_ecb_fx_rates(&outage_state).await;
        assert_eq!(fb2.source, FxSource::CachedFallback);
        assert_eq!(hits.load(Ordering::SeqCst), 2);

        // Concurrent cold-cache fetches coalesce into a single upstream request via try_get_with
        fail_mode.store(false, Ordering::SeqCst);
        let concurrent_state = Arc::new(EcbFxState::new(
            url,
            Duration::from_secs(300),
            Duration::from_secs(300),
        ));
        let (r1, r2, r3, r4) = tokio::join!(
            fetch_ecb_fx_rates(&concurrent_state),
            fetch_ecb_fx_rates(&concurrent_state),
            fetch_ecb_fx_rates(&concurrent_state),
            fetch_ecb_fx_rates(&concurrent_state),
        );
        for snap in [r1, r2, r3, r4] {
            assert_eq!(snap.source, FxSource::EcbLive);
        }
        assert_eq!(hits.load(Ordering::SeqCst), 3);

        let _ = stop_tx.send(true);
    }

    #[tokio::test]
    async fn au_to_de_reverse_charge_xrechnung_and_zugferd_render_cleanly() {
        let (gotrue, stop) = spawn_mock_gotrue().await;
        let app = build_router(test_harness(&gotrue), allow_finance_json(), StatusCode::OK);
        let jwt = bearer_jwt(&gotrue);

        let au_invoice = En16931Invoice {
            invoice_number: "AU-2026-0001".to_owned(),
            type_code: "380".to_owned(),
            issue_date: "2026-12-20".to_owned(),
            due_date: "2027-01-03".to_owned(),
            delivery_date: Some("2026-12-18".to_owned()),
            currency: "EUR".to_owned(),
            buyer_reference: Some("DE-B2B-REF".to_owned()),
            seller: En16931Party {
                name: "Luminovia Training & Consulting".to_owned(),
                street: "123 George St".to_owned(),
                postal_code: "2000".to_owned(),
                city: "Sydney".to_owned(),
                country_code: "AU".to_owned(),
                vat_id: None,
                tax_number: Some("51 824 753 556".to_owned()),
                iban: Some("BE68 5390 0754 7034".to_owned()),
                bic: Some("TRWIBEB1XXX".to_owned()),
                email: Some("billing@luminovia.example".to_owned()),
                contact_name: Some("Finance Desk".to_owned()),
                contact_phone: Some("+61 2 9000 0000".to_owned()),
                contact_email: Some("billing@luminovia.example".to_owned()),
                account_number: None,
            },
            buyer: En16931Party {
                name: "Musterkunde GmbH".to_owned(),
                street: "Hauptstraße 1".to_owned(),
                postal_code: "80331".to_owned(),
                city: "München".to_owned(),
                country_code: "DE".to_owned(),
                vat_id: Some("DE123456789".to_owned()),
                tax_number: None,
                iban: None,
                bic: None,
                email: Some("ap@musterkunde.example".to_owned()),
                contact_name: None,
                contact_phone: None,
                contact_email: None,
                account_number: None,
            },
            lines: vec![En16931LineItem {
                id: "1".to_owned(),
                description: "Online-Beratung".to_owned(),
                quantity_milli: 1_000,
                unit_code: "C62".to_owned(),
                unit_price_cents: 100_000,
                tax_rule: TaxRule::ReverseCharge13b,
            }],
            payment_terms: Some("Payable within 14 days.".to_owned()),
            notes: None,
        };

        let seller_lines = party_address_lines(&au_invoice.seller, true);
        assert!(seller_lines.contains(&"ABN: 51 824 753 556".to_owned()));
        let buyer_lines = party_address_lines(&au_invoice.buyer, false);
        assert!(buyer_lines.contains(&"USt-IdNr.: DE123456789".to_owned()));

        let xr_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(INVOICE_E_DOCUMENT_PATH)
                    .header(header::AUTHORIZATION, &jwt)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({ "format": "xrechnung", "invoice": au_invoice }).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(xr_resp.status(), StatusCode::OK);
        let xr_xml = String::from_utf8(
            axum::body::to_bytes(xr_resp.into_body(), 1024 * 1024)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        assert!(xr_xml.contains("schemeID=\"0151\">51824753556"));
        assert!(xr_xml.contains("schemeID=\"FC\">ABN 51 824 753 556"));
        assert!(xr_xml.contains("Section 38-190(1) GST Act 1999"));
        assert!(!xr_xml.contains("/>"));

        let zf_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(INVOICE_E_DOCUMENT_PATH)
                    .header(header::AUTHORIZATION, &jwt)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({ "format": "zugferd", "invoice": au_invoice }).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(zf_resp.status(), StatusCode::OK);
        assert_eq!(zf_resp.headers()[header::CONTENT_TYPE], "application/pdf");
        let zf_bytes = axum::body::to_bytes(zf_resp.into_body(), 2 * 1024 * 1024)
            .await
            .unwrap();
        assert!(zf_bytes.starts_with(b"%PDF-"));
        assert!(String::from_utf8_lossy(&zf_bytes).contains("factur-x.xml"));

        let _ = stop.send(true);
    }

    #[test]
    fn filename_sanitization_strips_traversal_quotes_and_controls() {
        assert_eq!(
            safe_filename_segment("../../etc/passwd\" \r\n", 64, "fallback"),
            "etcpasswd"
        );
        assert_eq!(
            safe_filename_segment("RE 2026/0042", 64, "inv"),
            "RE-20260042"
        );
        assert_eq!(safe_filename_segment("///", 64, "inv"), "inv");
        assert_eq!(safe_filename_segment(&"a".repeat(100), 16, "inv").len(), 16);
    }

    #[test]
    fn certificate_signing_key_fails_closed_without_secret() {
        assert_eq!(
            certificate_signing_key_from(None, None),
            Err((
                StatusCode::SERVICE_UNAVAILABLE,
                "certificate_signing_unconfigured",
            ))
        );
        assert_eq!(
            certificate_signing_key_from(Some("   "), Some("")),
            Err((
                StatusCode::SERVICE_UNAVAILABLE,
                "certificate_signing_unconfigured",
            ))
        );
        assert_eq!(
            certificate_signing_key_from(Some("primary-secret"), Some("fallback-secret")).unwrap(),
            certificate_verify::derive_signing_key(b"primary-secret")
        );
        assert_eq!(
            certificate_signing_key_from(Some("  "), Some("fallback-secret")).unwrap(),
            certificate_verify::derive_signing_key(b"fallback-secret")
        );
    }

    #[tokio::test]
    async fn certificate_pdf_denies_non_staff_caller() {
        let (gotrue, stop) = spawn_mock_gotrue().await;
        let app = build_router_with_permissions(
            test_harness(&gotrue),
            deny_finance_json(),
            StatusCode::OK,
            json!([]),
        );
        let jwt = bearer_jwt(&gotrue);
        let resp = app
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(CERTIFICATE_PDF_PATH)
                    .header(header::AUTHORIZATION, &jwt)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({
                            "certificate_id": "LUM-2026-0042",
                            "holder_name": "Erika Mustermann",
                            "course_title": "Testkurs",
                            "issuer_name": "Luminovia",
                            "issued_on": "2026-12-01",
                            "locale": "de"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::FORBIDDEN);
        let _ = stop.send(true);
    }
}
