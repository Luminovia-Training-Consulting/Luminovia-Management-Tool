//! Only a session-authorized ticket can enter the private relay. A message
//! recipient, when requested, comes from the same verified Auth response.
mod relay {
    use hmac::{Hmac, KeyInit, Mac};
    use reqwest::Client;
    #[cfg(unix)]
    use reqwest::redirect::Policy;
    use serde::Deserialize;
    use serde_json::{Value, json};
    use sha2::Sha256;
    #[cfg(unix)]
    use std::{
        fs::{self, OpenOptions},
        io::Read,
        os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
        path::Path,
        time::Duration,
    };
    use zeroize::Zeroizing;

    #[cfg(unix)]
    const TOKEN_FILE: &str = "/run/credentials/luminovia-finance.service/mail-control.token";
    const ENDPOINT: &str = "http://127.0.0.1:18768/connection-test";
    const MAX_RESPONSE: usize = 16 * 1024;
    const SAFE_ERRORS: &[&str] = &[
        "connect_failed",
        "tls_failed",
        "authentication_failed",
        "protocol_failed",
        "timeout",
        "configuration_changed",
        "configuration_unavailable",
    ];

    pub(super) struct Relay {
        token: Zeroizing<Vec<u8>>,
        client: Client,
    }

    impl Relay {
        #[cfg(unix)]
        pub(super) fn load() -> Result<Self, &'static str> {
            // A service-private read-only mount can preserve mode 0400 on hosts
            // where systemd exposes credentials with a group-readable ACL mask.
            let token_file = std::env::var_os("LUMINOVIA_MAIL_CONTROL_TOKEN_FILE");
            let path = token_file
                .as_deref()
                .map_or(Path::new(TOKEN_FILE), Path::new);
            let before = fs::symlink_metadata(path).map_err(|_| "mail relay unavailable")?;
            if !path.is_absolute()
                || !before.file_type().is_file()
                || before.len() > 8193
                || before.permissions().mode() & 0o077 != 0
            {
                return Err("mail relay unavailable");
            }
            let file = OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW)
                .open(path)
                .map_err(|_| "mail relay unavailable")?;
            let opened = file.metadata().map_err(|_| "mail relay unavailable")?;
            if opened.len() > 8193
                || opened.permissions().mode() & 0o077 != 0
                || !opened.is_file()
                || opened.dev() != before.dev()
                || opened.ino() != before.ino()
            {
                return Err("mail relay unavailable");
            }
            let mut bytes = Zeroizing::new(Vec::with_capacity(8194));
            file.take(8194)
                .read_to_end(&mut bytes)
                .map_err(|_| "mail relay unavailable")?;
            if bytes.len() > 8193 || bytes.len() as u64 != opened.len() {
                return Err("mail relay unavailable");
            }
            if bytes.last() == Some(&b'\n') {
                bytes.pop();
                if bytes.last() == Some(&b'\r') {
                    bytes.pop();
                }
            }
            if !(20..=8192).contains(&bytes.len())
                || !bytes
                    .iter()
                    .copied()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"._~-".contains(&byte))
            {
                return Err("mail relay unavailable");
            }
            // Timeout hierarchy: relay probe (18s) < RELAY_TIMEOUT (24s) < server mail-admin
            // budget (32s) < OUTER_TIMEOUT (42s) < Caddy response_header_timeout (95s).
            const RELAY_TIMEOUT: Duration = Duration::from_secs(24);
            const RELAY_CONNECT_TIMEOUT: Duration = Duration::from_secs(2);

            let client = Client::builder()
                .no_proxy()
                .redirect(Policy::none())
                .connect_timeout(RELAY_CONNECT_TIMEOUT)
                .timeout(RELAY_TIMEOUT)
                .build()
                .map_err(|_| "mail relay unavailable")?;
            Ok(Self {
                token: bytes,
                client,
            })
        }

        // Systemd credential validation is available on Unix only.
        #[cfg(not(unix))]
        pub(super) fn load() -> Result<Self, &'static str> {
            Err("mail relay unavailable")
        }

        pub(super) async fn execute(&self, id: &str, recipient: Option<&str>) -> Result<Value, ()> {
            if id.parse::<luminovia_domain::identifiers::UserId>().is_err()
                || recipient.is_some_and(|email| !super::request::valid_email(email))
            {
                return Err(());
            }
            let mut payload = serde_json::Map::new();
            payload.insert("test_id".into(), json!(id));
            if let Some(recipient) = recipient {
                payload.insert("recipient".into(), json!(recipient));
            }
            // A ticket can only be claimed once. Authenticate the exact body
            // without sending a reusable control token over the local port.
            let body = serde_json::to_vec(&payload).map_err(|_| ())?;
            let mut mac = Hmac::<Sha256>::new_from_slice(self.token.as_slice()).map_err(|_| ())?;
            mac.update(b"mail-check-v1\0");
            mac.update(&body);
            let tag = luminovia_domain::hex::encode_lower(&mac.finalize().into_bytes());
            let response = self
                .client
                .post(ENDPOINT)
                .header("X-Mail-Check", &tag)
                .header(reqwest::header::CONTENT_TYPE, "application/json")
                .body(body)
                .send()
                .await
                .map_err(|_| ())?;
            if !response.status().is_success() {
                return Err(());
            }
            let mut signatures = response.headers().get_all("X-Mail-Result").iter();
            let signature = signatures.next().ok_or(())?.clone();
            if signatures.next().is_some() {
                return Err(());
            }
            let mut response = response;
            if response
                .content_length()
                .is_some_and(|size| size > MAX_RESPONSE as u64)
            {
                return Err(());
            }
            let mut bytes = Vec::new();
            while let Some(chunk) = response.chunk().await.map_err(|_| ())? {
                if bytes.len().saturating_add(chunk.len()) > MAX_RESPONSE {
                    return Err(());
                }
                bytes.extend_from_slice(&chunk);
            }
            let mut mac = Hmac::<Sha256>::new_from_slice(self.token.as_slice()).map_err(|_| ())?;
            mac.update(b"mail-result-v1\0");
            mac.update(tag.as_bytes());
            mac.update(&bytes);
            let encoded = signature.to_str().map_err(|_| ())?;
            if encoded.len() != 64 || !encoded.is_ascii() {
                return Err(());
            }
            let mut signature = [0u8; 32];
            for (i, byte) in signature.iter_mut().enumerate() {
                *byte = u8::from_str_radix(&encoded[i * 2..i * 2 + 2], 16).map_err(|_| ())?;
            }
            mac.verify_slice(&signature).map_err(|_| ())?;
            safe_reply(&bytes)
        }
    }

    pub(super) fn safe_reply(bytes: &[u8]) -> Result<Value, ()> {
        let reply: RelayReply = serde_json::from_slice(bytes).map_err(|_| ())?;
        if !matches!(reply.status.as_str(), "succeeded" | "failed") {
            return Err(());
        }
        let error_code = if reply.status == "failed" {
            reply
                .error_code
                .as_deref()
                .filter(|code| SAFE_ERRORS.contains(code))
        } else {
            None
        };
        Ok(json!({"status":reply.status,"error_code":error_code}))
    }

    #[derive(Deserialize)]
    struct RelayReply {
        status: String,
        error_code: Option<String>,
    }
}
mod request {
    use axum::http::{HeaderMap, Method, header};

    use luminovia_db::invoice_repository::identity_worker::MailCheck;

    #[derive(Debug, PartialEq, Eq)]
    pub(super) enum Command {
        Status,
        Check(MailCheck),
    }

    pub(super) const MAX_BODY: usize = 2048;

    pub(super) fn is_json_content_type(headers: &HeaderMap) -> bool {
        headers.get_all(header::CONTENT_TYPE).iter().count() == 1
            && headers
                .get(header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.split(';').next())
                .is_some_and(|value| value.trim().eq_ignore_ascii_case("application/json"))
    }

    pub(super) fn parse(method: &Method, headers: &HeaderMap, body: &[u8]) -> Option<Command> {
        if method == Method::GET {
            return Some(Command::Status);
        }
        if method != Method::POST || !is_json_content_type(headers) {
            return None;
        }
        if body.len() > MAX_BODY {
            return None;
        }
        MailCheck::parse(body).map(Command::Check)
    }

    pub(super) fn valid_email(value: &str) -> bool {
        if value.len() > 254 || !value.is_ascii() {
            return false;
        }
        let Some((local, domain)) = value.split_once('@') else {
            return false;
        };
        if local.is_empty()
            || domain.is_empty()
            || domain.contains('@')
            || !local
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._%+-".contains(&b))
        {
            return false;
        }
        let Some((labels, tld)) = domain.rsplit_once('.') else {
            return false;
        };
        !labels.is_empty()
            && labels
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b))
            && (2..=63).contains(&tld.len())
            && tld.bytes().all(|b| b.is_ascii_alphabetic())
    }
}
use super::DashboardRepository;
use axum::{
    Extension, Json, Router,
    body::{Body, Bytes},
    extract::State,
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    response::{IntoResponse, Response},
    routing::any,
};
use luminovia_db::invoice_repository::identity_worker::MailCheck;
use luminovia_db::invoice_repository::{InvoiceRepository, PortalRequest, ReadError};
use luminovia_domain::problem::ApiError;
use request::Command;
use serde_json::{Value, json};
use std::sync::Arc;
use tokio::sync::Semaphore;

struct Admin {
    auth: DashboardRepository,
    origin: HeaderValue,
    invitations: bool,
    relay: Option<relay::Relay>,
    capacity: Semaphore,
}
type AppState = (DashboardRepository, Arc<Semaphore>);
pub(super) fn configure(
    router: Router<AppState>,
    base: &str,
    auth: DashboardRepository,
) -> Result<Router<AppState>, &'static str> {
    let invalid = "Invalid mail administration configuration";
    let invitations = match std::env::var("LUMINOVIA_MAIL_ADMIN_INVITES").as_deref() {
        Err(std::env::VarError::NotPresent) => return Ok(router),
        Ok("true") => true,
        Ok("false") => false,
        _ => return Err(invalid),
    };
    let origin = luminovia_auth::account_auth::endpoint(base)
        .ok_or(invalid)?
        .origin()
        .ascii_serialization();
    let admin = Admin {
        auth,
        origin: HeaderValue::from_str(&origin).map_err(|_| invalid)?,
        invitations,
        // Status remains available when the optional test relay is down, as
        // it does in the Edge handler. POST checks fail closed below.
        relay: relay::Relay::load()
            .map_err(|_| {
                eprintln!(
                    "Mail connection checks disabled: relay credentials or client unavailable"
                );
            })
            .ok(),
        capacity: Semaphore::new(4),
    };
    Ok(router.route(
        "/functions/v1/mail-admin",
        any(handle).with_state(Arc::new(admin)),
    ))
}

type Failure = (StatusCode, &'static str);
const UNAVAILABLE: Failure = (StatusCode::SERVICE_UNAVAILABLE, "test_unavailable");
const UNAUTHORIZED: Failure = (StatusCode::UNAUTHORIZED, "authentication_required");
const DENIED: Failure = (StatusCode::FORBIDDEN, "permission_denied");
fn problem_response((status, error): Failure, request_id: u64) -> Response {
    let mut response = ApiError::from_slug(status, error)
        .with_request_id(request_id)
        .into_response();
    if status == StatusCode::METHOD_NOT_ALLOWED {
        response.headers_mut().insert(
            header::ALLOW,
            HeaderValue::from_static("GET, POST, OPTIONS"),
        );
    }
    response
}

fn origin_denied(request_id: u64) -> Response {
    ApiError::from_slug(StatusCode::FORBIDDEN, "origin_not_allowed")
        .with_request_id(request_id)
        .with_header(header::CACHE_CONTROL, HeaderValue::from_static("no-store"))
        .with_header(header::VARY, HeaderValue::from_static("Origin"))
        .into_response()
}

fn apply_response_headers(output: &mut HeaderMap, method: &Method, origin: Option<&HeaderValue>) {
    output.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    output.insert(header::VARY, HeaderValue::from_static("Origin"));
    if let Some(origin) = origin {
        output.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, origin.clone());
        if *method == Method::OPTIONS {
            output.insert(
                header::ACCESS_CONTROL_ALLOW_METHODS,
                HeaderValue::from_static("GET, POST, OPTIONS"),
            );
            output.insert(
                header::ACCESS_CONTROL_ALLOW_HEADERS,
                HeaderValue::from_static("authorization, apikey, content-type, x-client-info"),
            );
            output.insert(
                header::ACCESS_CONTROL_MAX_AGE,
                HeaderValue::from_static("600"),
            );
        }
    }
}

fn check_bearer(headers: &HeaderMap) -> Result<HeaderValue, Failure> {
    super::bearer(headers)
        .filter(|v| v.as_bytes().starts_with(b"Bearer ") && v.as_bytes().len() >= 27)
        .ok_or(UNAUTHORIZED)
}

async fn handle(
    State(admin): State<Arc<Admin>>,
    Extension(reader): Extension<InvoiceRepository>,
    Extension(id): Extension<crate::server::RequestId>,
    method: Method,
    headers: HeaderMap,
    body: Body,
) -> Response {
    let mut origins = headers.get_all(header::ORIGIN).iter();
    let origin = origins.next();
    if origin.is_some_and(|value| value != admin.origin) || origins.next().is_some() {
        return origin_denied(id.0);
    }
    let body_bytes = if method == Method::POST {
        if let Err(err) = check_bearer(&headers) {
            let mut response = problem_response(err, id.0);
            apply_response_headers(response.headers_mut(), &method, origin);
            return response;
        }
        if !request::is_json_content_type(&headers) {
            let mut response = problem_response((StatusCode::BAD_REQUEST, "invalid_request"), id.0);
            apply_response_headers(response.headers_mut(), &method, origin);
            return response;
        }
        match axum::body::to_bytes(body, request::MAX_BODY).await {
            Ok(bytes) => bytes,
            Err(_) => {
                let mut response =
                    problem_response((StatusCode::BAD_REQUEST, "invalid_request"), id.0);
                apply_response_headers(response.headers_mut(), &method, origin);
                return response;
            }
        }
    } else {
        Bytes::new()
    };
    respond(
        &admin.origin,
        &method,
        &headers,
        &body_bytes,
        id.0,
        async |bearer, command| admin.dispatch(&reader, bearer, command).await,
    )
    .await
}

async fn respond(
    allowed: &HeaderValue,
    method: &Method,
    headers: &HeaderMap,
    body: &[u8],
    request_id: u64,
    dispatch: impl AsyncFnOnce(HeaderValue, Command) -> Result<Value, Failure>,
) -> Response {
    let mut origins = headers.get_all(header::ORIGIN).iter();
    let origin = origins.next();
    if origin.is_some_and(|value| value != allowed) || origins.next().is_some() {
        return origin_denied(request_id);
    }
    let mut response = if *method == Method::OPTIONS {
        StatusCode::NO_CONTENT.into_response()
    } else {
        let result = match admission(method, headers, body) {
            Ok((bearer, command)) => dispatch(bearer, command).await,
            Err(error) => Err(error),
        };
        match result {
            Ok(data) => Json(data).into_response(),
            Err(err) => problem_response(err, request_id),
        }
    };
    apply_response_headers(response.headers_mut(), method, origin);
    response
}

fn admission(
    method: &Method,
    headers: &HeaderMap,
    body: &[u8],
) -> Result<(HeaderValue, Command), Failure> {
    if !matches!(*method, Method::GET | Method::POST) {
        return Err((StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed"));
    }
    let bearer = check_bearer(headers)?;
    let command = request::parse(method, headers, body)
        .ok_or((StatusCode::BAD_REQUEST, "invalid_request"))?;
    Ok((bearer, command))
}

impl Admin {
    async fn dispatch(
        &self,
        reader: &InvoiceRepository,
        bearer: HeaderValue,
        command: Command,
    ) -> Result<Value, Failure> {
        let _permit = self.capacity.try_acquire().map_err(|_| UNAVAILABLE)?;
        let (session, email) = self.auth.session_with_email(bearer).await.map_err(|s| {
            if matches!(s, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) {
                UNAUTHORIZED
            } else {
                UNAVAILABLE
            }
        })?;
        match command {
            Command::Status => {
                reader
                    .authorize_mail_status(session)
                    .await
                    .map_err(database_error)?;
                Ok(status_flags(self.relay.is_some(), self.invitations))
            }
            Command::Check(check) => {
                let relay = self.relay.as_ref().ok_or(UNAVAILABLE)?;
                let recipient = recipient(check, email.as_deref())?;
                let query = PortalRequest::parse(
                    "/rest/v1/rpc/queue_mail_connection_test",
                    match check {
                        MailCheck::Imap => br#"{"p_protocol":"imap"}"#,
                        _ => br#"{"p_protocol":"smtp"}"#,
                    },
                )
                .ok_or(UNAVAILABLE)?;
                let result = query
                    .execute(reader, session)
                    .await
                    .map_err(database_error)?;
                let ticket: &str = serde_json::from_slice(&result).map_err(|_| UNAVAILABLE)?;
                relay
                    .execute(ticket, recipient)
                    .await
                    .map_err(|_| UNAVAILABLE)
            }
        }
    }
}

fn database_error(error: ReadError) -> Failure {
    if matches!(error, ReadError::Denied) {
        DENIED
    } else {
        UNAVAILABLE
    }
}

fn status_flags(relay: bool, invitations: bool) -> Value {
    json!({"relay_configured":relay,"invitations_enabled":invitations})
}

fn recipient(check: MailCheck, confirmed: Option<&str>) -> Result<Option<&str>, Failure> {
    if check != MailCheck::SmtpToSelf {
        return Ok(None);
    }
    confirmed
        .filter(|v| request::valid_email(v))
        .map(Some)
        .ok_or((StatusCode::BAD_REQUEST, "confirmed_email_required"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_is_read_only_and_returns_only_runtime_flags() {
        assert_eq!(
            request::parse(&Method::GET, &HeaderMap::new(), b""),
            Some(Command::Status)
        );
        assert_eq!(
            status_flags(false, true),
            json!({"relay_configured":false,"invitations_enabled":true})
        );
        assert_eq!(database_error(ReadError::Denied), DENIED);
        assert_eq!(database_error(ReadError::Unavailable), UNAVAILABLE);
    }

    #[test]
    fn mail_checks_require_one_json_content_type_and_bounded_body() {
        let mut headers = HeaderMap::new();
        let raw = br#"{"protocol":"smtp"}"#;
        assert_eq!(request::parse(&Method::POST, &headers, raw), None);
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("Application/JSON; charset=utf-8"),
        );
        let mut payload = raw.to_vec();
        payload.resize(2048, b' ');
        assert_eq!(
            request::parse(&Method::POST, &headers, &payload),
            Some(Command::Check(MailCheck::Smtp))
        );
        payload.push(b' ');
        assert_eq!(request::parse(&Method::POST, &headers, &payload), None);
        headers.append(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        assert_eq!(request::parse(&Method::POST, &headers, raw), None);
    }

    #[test]
    fn only_explicit_smtp_delivery_uses_a_confirmed_address() {
        let address = Some("me+test@example.org");
        assert_eq!(recipient(MailCheck::SmtpToSelf, address), Ok(address));
        for command in [MailCheck::Smtp, MailCheck::Imap] {
            assert_eq!(recipient(command, address), Ok(None));
        }
        for invalid in [
            None,
            Some("user"),
            Some("test@example.org\r\nBcc: other@example.org"),
        ] {
            assert_eq!(
                recipient(MailCheck::SmtpToSelf, invalid),
                Err((StatusCode::BAD_REQUEST, "confirmed_email_required"))
            );
        }
    }

    #[test]
    fn private_relay_diagnostics_are_never_returned() {
        for (status, code, expected) in [
            (
                "failed",
                "authentication_failed",
                Some("authentication_failed"),
            ),
            ("failed", "private-provider-password", None),
            ("succeeded", "timeout", None),
        ] {
            let bytes =
                serde_json::to_vec(&json!({"status":status,"error_code":code,"password":"secret"}))
                    .unwrap();
            assert_eq!(
                relay::safe_reply(&bytes).unwrap(),
                json!({"status":status,"error_code":expected})
            );
        }
        assert!(relay::safe_reply(br#"{"status":"unknown"}"#).is_err());
    }

    #[tokio::test]
    async fn origin_and_credentials_are_checked_before_any_queue_or_auth_operation() {
        let origin = HeaderValue::from_static("https://cms.example.org");
        let mut headers = HeaderMap::new();
        headers.insert(header::ORIGIN, origin.clone());
        let request = async |method: Method, headers: &HeaderMap| {
            respond(
                &origin,
                &method,
                headers,
                br#"{"protocol":"smtp"}"#,
                17,
                async |_, _| panic!("unexpected dispatch"),
            )
            .await
        };
        let assert_problem = async |response: Response, status: StatusCode, slug: &str| {
            assert_eq!(response.status(), status);
            assert_eq!(
                response.headers()[header::CONTENT_TYPE],
                luminovia_domain::problem::PROBLEM_JSON
            );
            assert_eq!(response.headers()["x-request-id"], "17");
            let bytes = axum::body::to_bytes(response.into_body(), 1024)
                .await
                .unwrap();
            let body: Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(body["status"], status.as_u16());
            assert_eq!(body["detail"], slug);
            assert_eq!(body["error"], slug);
            assert_eq!(body["code"], slug);
            assert_eq!(body["request_id"], 17);
            assert_eq!(body["instance"], "urn:luminovia:request:17");
            assert_eq!(
                body["type"],
                format!("urn:luminovia:problem:{}", slug.replace('_', "-"))
            );
        };
        let reply = request(Method::OPTIONS, &headers).await;
        assert_eq!(reply.status(), StatusCode::NO_CONTENT);
        assert_eq!(reply.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN], origin);
        assert_eq!(reply.headers()[header::CACHE_CONTROL], "no-store");
        assert_problem(
            request(Method::GET, &headers).await,
            StatusCode::UNAUTHORIZED,
            "authentication_required",
        )
        .await;
        let wrong_method = request(Method::DELETE, &headers).await;
        assert_eq!(wrong_method.headers()[header::ALLOW], "GET, POST, OPTIONS");
        assert_problem(
            wrong_method,
            StatusCode::METHOD_NOT_ALLOWED,
            "method_not_allowed",
        )
        .await;
        headers.insert(
            header::AUTHORIZATION,
            HeaderValue::from_static("Bearer 12345678901234567890"),
        );
        assert_problem(
            request(Method::POST, &headers).await,
            StatusCode::BAD_REQUEST,
            "invalid_request",
        )
        .await;
        let response = respond(
            &origin,
            &Method::GET,
            &headers,
            b"",
            17,
            async |bearer, command| {
                assert_eq!(command, Command::Status);
                assert!(bearer.is_sensitive());
                Err(DENIED)
            },
        )
        .await;
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        assert_problem(response, StatusCode::FORBIDDEN, "permission_denied").await;
        headers.append(header::ORIGIN, origin.clone());
        assert_problem(
            request(Method::OPTIONS, &headers).await,
            StatusCode::FORBIDDEN,
            "origin_not_allowed",
        )
        .await;
        headers.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://other.example.org"),
        );
        let reply = request(Method::GET, &headers).await;
        assert!(
            !reply
                .headers()
                .contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN)
        );
        assert_problem(reply, StatusCode::FORBIDDEN, "origin_not_allowed").await;
    }
}
