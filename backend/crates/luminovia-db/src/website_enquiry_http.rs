//! Bounded HTTP boundary for authenticated website enquiry intake.
//!
//! The caller owns route registration and supplies the durable receive operation.
//! This module never embeds integration credentials or configures database access.

use std::{error::Error, future::Future, sync::Arc};

use axum::{
    Router,
    body::{Body, to_bytes},
    extract::{Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::any,
};
use hmac::{Hmac, KeyInit, Mac};
use http_body_util::LengthLimitError;
use serde_json::Value;
use sha2::{Digest, Sha256};

use luminovia_domain::{
    problem::ApiError,
    website_enquiry::{JsonValue, Object, validated_input},
};

pub const ROUTE: &str = "/functions/v1/website-enquiries";
const MAX_BODY_BYTES: usize = 24_000;
const TOKEN_HEADER: &str = "x-luminovia-integration-token";

#[derive(Clone)]
pub struct Configuration {
    pub enabled: bool,
    pub integration_token: String,
    pub website_origin: String,
    pub privacy_notice_version: String,
}

#[derive(Clone, Debug, Default)]
pub struct ReceiveResult {
    pub data: Option<String>,
    pub error: Option<ReceiveError>,
}

#[derive(Clone, Debug, Default)]
pub struct ReceiveError {
    pub code: Option<String>,
    pub message: Option<String>,
}

type Receiver<F> = Arc<F>;

/// Build a route tree which can be mounted by the owning HTTP application.
/// The injected operation receives only a server-derived sender digest, the
/// validated submission id, and the allowlisted normalized payload.
pub fn routes<F, Fut>(configuration: Configuration, receive: F) -> Router
where
    F: Fn(String, String, Value) -> Fut + Clone + Send + Sync + 'static,
    Fut: Future<Output = ReceiveResult> + Send + 'static,
{
    Router::new()
        .route(ROUTE, any(handle::<F, Fut>))
        .with_state((Arc::new(configuration), Arc::new(receive)))
}

/// Invoke the enquiry intake HTTP handler directly without constructing a router.
pub async fn handle_request<F, Fut>(
    configuration: Configuration,
    receive: F,
    request: Request,
) -> Response
where
    F: Fn(String, String, Value) -> Fut + Clone + Send + Sync + 'static,
    Fut: Future<Output = ReceiveResult> + Send + 'static,
{
    handle(State((Arc::new(configuration), Arc::new(receive))), request).await
}

async fn handle<F, Fut>(
    State((configuration, receive)): State<(Arc<Configuration>, Receiver<F>)>,
    request: Request,
) -> Response
where
    F: Fn(String, String, Value) -> Fut + Clone + Send + Sync + 'static,
    Fut: Future<Output = ReceiveResult> + Send + 'static,
{
    if request.method() != axum::http::Method::POST {
        return problem_response(StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed");
    }
    if request.uri().path() != ROUTE {
        return problem_response(StatusCode::BAD_REQUEST, "invalid_request");
    }
    if !valid_configuration(&configuration) {
        return problem_response(StatusCode::SERVICE_UNAVAILABLE, "integration_unavailable");
    }

    let headers = request.headers();
    // Fetch Headers.get() combines duplicate field-lines. A combined Origin
    // cannot equal the configured origin; a combined token cannot authenticate.
    if let Some(origin) = header_text(headers, header::ORIGIN)
        && origin != configuration.website_origin
    {
        return problem_response(StatusCode::FORBIDDEN, "origin_not_allowed");
    }
    let token = header_text(headers, TOKEN_HEADER).unwrap_or_default();
    if !valid_length(token, 32, 256) || !authenticated(token, &configuration.integration_token) {
        return problem_response(
            StatusCode::UNAUTHORIZED,
            "integration_authentication_required",
        );
    }

    let content_type = header_text(headers, header::CONTENT_TYPE);
    if !content_type
        .and_then(|value| value.split(';').next())
        .map(str::trim)
        .is_some_and(|value| value.eq_ignore_ascii_case("application/json"))
    {
        return problem_response(StatusCode::UNSUPPORTED_MEDIA_TYPE, "json_required");
    }

    if let Some(length) = header_text(headers, header::CONTENT_LENGTH) {
        let Ok(length) = length.parse::<usize>() else {
            return problem_response(StatusCode::BAD_REQUEST, "invalid_request");
        };
        if length > MAX_BODY_BYTES {
            return problem_response(StatusCode::PAYLOAD_TOO_LARGE, "invalid_request");
        }
    }

    let bytes = match to_bytes(request.into_body(), MAX_BODY_BYTES).await {
        Ok(bytes) => bytes,
        Err(error)
            if error
                .source()
                .is_some_and(|source| source.is::<LengthLimitError>()) =>
        {
            return problem_response(StatusCode::PAYLOAD_TOO_LARGE, "invalid_request");
        }
        Err(_) => {
            return problem_response(StatusCode::BAD_REQUEST, "invalid_request");
        }
    };
    let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes);
    let Ok(value) = serde_json::from_slice::<Value>(bytes) else {
        return problem_response(StatusCode::BAD_REQUEST, "invalid_request");
    };
    let Some(input) = parse_and_validate(&value) else {
        return problem_response(StatusCode::BAD_REQUEST, "invalid_request");
    };
    if input.payload.privacy_notice_version != configuration.privacy_notice_version {
        return problem_response(StatusCode::BAD_REQUEST, "invalid_request");
    }

    let sender = luminovia_domain::hex::encode_lower(&Sha256::digest(
        configuration.integration_token.as_bytes(),
    ));
    let payload = match serde_json::to_value(input.payload) {
        Ok(payload) => payload,
        Err(_) => return delivery_unavailable(),
    };
    let result = receive(sender, input.submission.to_owned(), payload).await;
    if result
        .error
        .as_ref()
        .and_then(|error| error.code.as_deref())
        == Some("54000")
    {
        return problem_response(StatusCode::TOO_MANY_REQUESTS, "rate_limited");
    }
    if result
        .error
        .as_ref()
        .and_then(|error| error.message.as_deref())
        == Some("Website enquiry retry conflict")
    {
        return problem_response(StatusCode::CONFLICT, "retry_conflict");
    }
    if result
        .error
        .as_ref()
        .and_then(|error| error.code.as_deref())
        == Some("22023")
    {
        return problem_response(StatusCode::BAD_REQUEST, "invalid_request");
    }
    if result.error.is_some() || !result.data.as_deref().is_some_and(valid_uuid) {
        return delivery_unavailable();
    }
    let Ok(body) = serde_json::to_string(&ReceiptBody {
        received: true,
        receipt: input.submission,
    }) else {
        return delivery_unavailable();
    };
    json_body_response(StatusCode::ACCEPTED, body)
}

fn parse_and_validate(value: &Value) -> Option<luminovia_domain::website_enquiry::Validated<'_>> {
    let values = value.as_object()?;
    let mut object = Object::new();
    for (key, value) in values {
        let value = match value {
            Value::String(value) => JsonValue::String(value),
            Value::Bool(value) => JsonValue::Boolean(*value),
            _ => JsonValue::Other,
        };
        object.insert(key.as_str(), value);
    }
    validated_input(&object, |zone| jiff::tz::TimeZone::get(zone).is_ok())
}

pub fn valid_configuration(configuration: &Configuration) -> bool {
    configuration.enabled
        && valid_length(&configuration.integration_token, 32, 256)
        && valid_origin(&configuration.website_origin)
        && valid_length(&configuration.privacy_notice_version, 1, 120)
}

fn valid_length(value: &str, min: usize, max: usize) -> bool {
    let length = value.encode_utf16().count();
    (min..=max).contains(&length)
}

fn valid_origin(value: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(value) else {
        return false;
    };
    let scheme = url.scheme();
    let local_http = scheme == "http"
        && url
            .host_str()
            .is_some_and(|host| ["127.0.0.1", "localhost", "::1", "[::1]"].contains(&host));
    (scheme == "https" || local_http) && url.origin().ascii_serialization() == value
}

fn header_text(headers: &HeaderMap, name: impl axum::http::header::AsHeaderName) -> Option<&str> {
    let values = headers.get_all(name);
    let mut values = values.iter();
    let first = values.next()?;
    if values.next().is_some() {
        return Some("");
    }
    Some(first.to_str().unwrap_or(""))
}

fn authenticated(supplied: &str, expected: &str) -> bool {
    fn tag(token: &[u8]) -> Hmac<Sha256> {
        let Ok(mut mac) = Hmac::<Sha256>::new_from_slice(b"website-enquiry-auth-v1") else {
            panic!("HMAC-SHA256 accepts fixed key size");
        };
        mac.update(token);
        mac
    }
    let expected = tag(expected.as_bytes()).finalize().into_bytes();
    tag(supplied.as_bytes()).verify_slice(&expected).is_ok()
}

fn valid_uuid(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 36
        && [8, 13, 18, 23].iter().all(|index| bytes[*index] == b'-')
        && bytes
            .iter()
            .enumerate()
            .all(|(index, byte)| [8, 13, 18, 23].contains(&index) || byte.is_ascii_hexdigit())
        && matches!(bytes[14], b'1'..=b'8')
        && matches!(bytes[19], b'8' | b'9' | b'a' | b'b' | b'A' | b'B')
}

#[derive(serde::Serialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "WebsiteEnquiryReceiptBody"))]
pub(crate) struct ReceiptBody<'a> {
    received: bool,
    receipt: &'a str,
}

fn privacy_headers() -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("no-store, private"),
    );
    headers.insert(header::PRAGMA, HeaderValue::from_static("no-cache"));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers
}

fn problem_response(status: StatusCode, slug: &str) -> Response {
    ApiError::from_slug(status, slug)
        .with_headers(privacy_headers())
        .into_response()
}

fn json_body_response(status: StatusCode, body: String) -> Response {
    let mut headers = privacy_headers();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    let mut response = Response::new(Body::from(body));
    *response.status_mut() = status;
    *response.headers_mut() = headers;
    response
}

fn delivery_unavailable() -> Response {
    problem_response(StatusCode::SERVICE_UNAVAILABLE, "delivery_unavailable")
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::Body, http::Request};
    use luminovia_domain::problem::PROBLEM_JSON;
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering};

    const TOKEN: &str = "fictional-integration-token-0123456789-abcdefgh";
    const ID: &str = "11111111-1111-4111-8111-111111111111";
    const RECEIPT: &str = "22222222-2222-4222-8222-222222222222";

    fn config() -> Configuration {
        Configuration {
            enabled: true,
            integration_token: TOKEN.into(),
            website_origin: "https://example.invalid".into(),
            privacy_notice_version: "fictional-v1".into(),
        }
    }

    fn payload() -> String {
        json!({
            "submission_id": ID,
            "company_name": "Fictional Academy",
            "contact_name": "Fictional Contact",
            "email": "CONTACT@EXAMPLE.INVALID",
            "phone": "",
            "topic": "Fictional training",
            "message": "Fictional enquiry",
            "preferred_dates": "",
            "duration": "2 days",
            "delivery_type": "online",
            "time_zone": "Europe/Berlin",
            "locale": "en",
            "privacy_notice_version": "fictional-v1",
            "consent": true,
            "website": ""
        })
        .to_string()
    }

    fn request(method: &str, body: String) -> Request<Body> {
        Request::builder()
            .method(method)
            .uri(ROUTE)
            .header(header::CONTENT_TYPE, "application/json; charset=utf-8")
            .header(header::ORIGIN, "https://example.invalid")
            .header(TOKEN_HEADER, TOKEN)
            .body(Body::from(body))
            .unwrap()
    }

    #[tokio::test]
    async fn authorized_valid_request_calls_once_and_returns_only_its_receipt() {
        let calls = Arc::new(AtomicUsize::new(0));
        let observed = calls.clone();
        let response = handle(
            State((
                Arc::new(config()),
                Arc::new(move |sender: String, submission: String, payload: Value| {
                    let observed = observed.clone();
                    async move {
                        observed.fetch_add(1, Ordering::SeqCst);
                        assert_eq!(submission, ID);
                        assert_eq!(payload["email"], "contact@example.invalid");
                        assert_eq!(
                            sender,
                            luminovia_domain::hex::encode_lower(&Sha256::digest(TOKEN.as_bytes()))
                        );
                        ReceiveResult {
                            data: Some(RECEIPT.into()),
                            ..Default::default()
                        }
                    }
                }),
            )),
            request("POST", format!("{} \r\n", payload())),
        )
        .await;
        assert_eq!(response.status(), StatusCode::ACCEPTED);
        let body = to_bytes(response.into_body(), 1024).await.unwrap();
        assert_eq!(
            String::from_utf8(body.to_vec()).unwrap(),
            format!(r#"{{"received":true,"receipt":"{ID}"}}"#)
        );
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn exported_router_returns_privacy_headers() {
        let app = routes(config(), |_, _, _| async {
            ReceiveResult {
                data: Some(RECEIPT.into()),
                ..Default::default()
            }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let response = reqwest::Client::builder()
            .no_proxy()
            .build()
            .unwrap()
            .post(format!("http://{address}{ROUTE}"))
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::ORIGIN, "https://example.invalid")
            .header(TOKEN_HEADER, TOKEN)
            .body(payload())
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::ACCEPTED);
        assert_eq!(response.headers()[header::CONTENT_TYPE], "application/json");
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "no-store, private"
        );
        assert_eq!(response.headers()[header::PRAGMA], "no-cache");
        assert_eq!(
            response.headers()[header::X_CONTENT_TYPE_OPTIONS],
            "nosniff"
        );
        assert_eq!(response.headers()[header::REFERRER_POLICY], "no-referrer");
        server.abort();
        let _ = server.await;
    }

    #[tokio::test]
    async fn checks_method_configuration_origin_token_and_media_in_edge_order() {
        let receive = |_, _, _| async { ReceiveResult::default() };
        let response = handle(
            State((
                Arc::new(Configuration {
                    enabled: false,
                    ..config()
                }),
                Arc::new(receive),
            )),
            request("GET", "".into()),
        )
        .await;
        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);

        let mut req = request("POST", payload());
        req.headers_mut().insert(
            header::ORIGIN,
            HeaderValue::from_static("https://other.invalid"),
        );
        assert_eq!(
            handle(State((Arc::new(config()), Arc::new(receive))), req)
                .await
                .status(),
            StatusCode::FORBIDDEN
        );

        let mut req = request("POST", payload());
        req.headers_mut().append(
            header::ORIGIN,
            HeaderValue::from_static("https://example.invalid"),
        );
        assert_eq!(
            handle(State((Arc::new(config()), Arc::new(receive))), req)
                .await
                .status(),
            StatusCode::FORBIDDEN
        );

        let mut req = request("POST", payload());
        req.headers_mut()
            .insert(header::ORIGIN, HeaderValue::from_bytes(&[0xff]).unwrap());
        assert_eq!(
            handle(State((Arc::new(config()), Arc::new(receive))), req)
                .await
                .status(),
            StatusCode::FORBIDDEN
        );

        let mut req = request("POST", payload());
        req.headers_mut()
            .insert(TOKEN_HEADER, HeaderValue::from_static("wrong"));
        req.headers_mut()
            .insert(header::CONTENT_TYPE, HeaderValue::from_static("text/plain"));
        assert_eq!(
            handle(State((Arc::new(config()), Arc::new(receive))), req)
                .await
                .status(),
            StatusCode::UNAUTHORIZED
        );

        let mut req = request("POST", payload());
        req.headers_mut()
            .insert(header::CONTENT_TYPE, HeaderValue::from_static("text/plain"));
        assert_eq!(
            handle(State((Arc::new(config()), Arc::new(receive))), req)
                .await
                .status(),
            StatusCode::UNSUPPORTED_MEDIA_TYPE
        );
    }

    #[tokio::test]
    async fn rejects_oversize_malformed_junk_and_duplicate_headers_without_calling_receive() {
        let calls = Arc::new(AtomicUsize::new(0));
        let observed = calls.clone();
        let receive = move |_, _, _| {
            observed.fetch_add(1, Ordering::SeqCst);
            async {
                ReceiveResult {
                    data: Some(RECEIPT.into()),
                    ..Default::default()
                }
            }
        };
        for body in ["{".to_owned(), format!("{}x", payload()), "[]".into()] {
            let response = handle(
                State((Arc::new(config()), Arc::new(receive.clone()))),
                request("POST", body),
            )
            .await;
            assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        }
        let invalid_utf8 = Request::builder()
            .method("POST")
            .uri(ROUTE)
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::ORIGIN, "https://example.invalid")
            .header(TOKEN_HEADER, TOKEN)
            .body(Body::from(vec![0xff]))
            .unwrap();
        assert_eq!(
            handle(
                State((Arc::new(config()), Arc::new(receive.clone()))),
                invalid_utf8
            )
            .await
            .status(),
            StatusCode::BAD_REQUEST
        );
        let mut declared_oversize = request("POST", "".into());
        declared_oversize
            .headers_mut()
            .insert(header::CONTENT_LENGTH, HeaderValue::from_static("24001"));
        assert_eq!(
            handle(
                State((Arc::new(config()), Arc::new(receive.clone()))),
                declared_oversize
            )
            .await
            .status(),
            StatusCode::PAYLOAD_TOO_LARGE
        );
        let mut duplicate = request("POST", payload());
        duplicate
            .headers_mut()
            .append(TOKEN_HEADER, HeaderValue::from_static(TOKEN));
        assert_eq!(
            handle(
                State((Arc::new(config()), Arc::new(receive.clone()))),
                duplicate
            )
            .await
            .status(),
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            handle(
                State((Arc::new(config()), Arc::new(receive))),
                request("POST", "x".repeat(MAX_BODY_BYTES + 1))
            )
            .await
            .status(),
            StatusCode::PAYLOAD_TOO_LARGE
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn disabled_or_weak_configuration_never_reaches_receiver() {
        let receive = |_, _, _| async { panic!("receiver must not run for invalid configuration") };
        let configurations = [
            Configuration {
                enabled: false,
                ..config()
            },
            Configuration {
                integration_token: "weak".into(),
                ..config()
            },
            Configuration {
                website_origin: "*".into(),
                ..config()
            },
            Configuration {
                website_origin: "https://example.invalid/path".into(),
                ..config()
            },
            Configuration {
                privacy_notice_version: String::new(),
                ..config()
            },
        ];
        for configuration in configurations {
            let response = handle(
                State((Arc::new(configuration), Arc::new(receive))),
                request("POST", payload()),
            )
            .await;
            assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        }
    }

    #[tokio::test]
    async fn invalid_payloads_and_wrong_notice_are_rejected_before_delivery() {
        let calls = Arc::new(AtomicUsize::new(0));
        let observed = calls.clone();
        let receive = move |_, _, _| {
            observed.fetch_add(1, Ordering::SeqCst);
            async {
                ReceiveResult {
                    data: Some(RECEIPT.into()),
                    ..Default::default()
                }
            }
        };
        let valid: Value = serde_json::from_str(&payload()).unwrap();
        for (key, value) in [
            ("consent", json!(false)),
            ("website", json!("spam")),
            ("time_zone", json!("not/a-zone")),
            ("privacy_notice_version", json!("old")),
        ] {
            let mut input = valid.clone();
            assert_ne!(input[key], value);
            input[key] = value;
            let body = input.to_string();
            let response = handle(
                State((Arc::new(config()), Arc::new(receive.clone()))),
                request("POST", body),
            )
            .await;
            assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        }
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn maps_receive_results_in_edge_precedence_and_never_exposes_database_receipt() {
        let results = [
            (
                ReceiveResult {
                    error: Some(ReceiveError {
                        code: Some("54000".into()),
                        message: Some("Website enquiry retry conflict".into()),
                    }),
                    ..Default::default()
                },
                StatusCode::TOO_MANY_REQUESTS,
            ),
            (
                ReceiveResult {
                    error: Some(ReceiveError {
                        code: Some("22023".into()),
                        message: Some("Website enquiry retry conflict".into()),
                    }),
                    ..Default::default()
                },
                StatusCode::CONFLICT,
            ),
            (
                ReceiveResult {
                    error: Some(ReceiveError {
                        code: Some("22023".into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                StatusCode::BAD_REQUEST,
            ),
            (
                ReceiveResult {
                    data: Some("bad".into()),
                    ..Default::default()
                },
                StatusCode::SERVICE_UNAVAILABLE,
            ),
        ];
        for (result, expected) in results {
            let response = handle(
                State((
                    Arc::new(config()),
                    Arc::new(move |_, _, _| {
                        let result = result.clone();
                        async move { result }
                    }),
                )),
                request("POST", payload()),
            )
            .await;
            assert_eq!(response.status(), expected);
            assert_eq!(response.headers()[header::CONTENT_TYPE], PROBLEM_JSON);
            assert_eq!(
                response.headers()[header::CACHE_CONTROL],
                "no-store, private"
            );
            assert_eq!(response.headers()[header::PRAGMA], "no-cache");
            assert_eq!(
                response.headers()[header::X_CONTENT_TYPE_OPTIONS],
                "nosniff"
            );
            assert_eq!(response.headers()[header::REFERRER_POLICY], "no-referrer");
            let body = to_bytes(response.into_body(), 1024).await.unwrap();
            assert!(!String::from_utf8_lossy(&body).contains(RECEIPT));
            let parsed: Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(parsed["status"], expected.as_u16());
            assert!(
                parsed["type"]
                    .as_str()
                    .is_some_and(|t| t.starts_with("urn:luminovia:problem:"))
            );
            assert_eq!(parsed["error"], parsed["code"]);
        }
    }

    #[test]
    fn origin_and_digest_helpers_match_canonical_boundary() {
        assert!(valid_origin("https://example.invalid"));
        assert!(valid_origin("http://localhost:3000"));
        assert!(valid_origin("http://[::1]"));
        assert!(valid_origin("http://127.0.0.1:3000"));
        assert!(!valid_origin("https://example.invalid/"));
        assert!(!valid_origin("https://example.invalid/path"));
        assert!(!valid_origin("https://EXAMPLE.INVALID"));
        assert!(!valid_origin("https://example.invalid:443"));
        assert!(!valid_origin("http://[::1]:80"));
        assert!(!valid_origin("http://example.invalid"));
        assert!(!authenticated(TOKEN, "different"));
    }

    #[tokio::test]
    async fn accepts_text_decoder_bom_and_last_duplicate_json_property() {
        let calls = Arc::new(AtomicUsize::new(0));
        let observed = calls.clone();
        let body = payload();
        let body = format!(
            "{},\"email\":\"WRONG@EXAMPLE.INVALID\"}}",
            body.trim_end_matches('}')
        );
        let mut body = body.into_bytes();
        body.splice(0..0, [0xef, 0xbb, 0xbf]);
        let response = handle(
            State((
                Arc::new(config()),
                Arc::new(move |_: String, _: String, payload: Value| {
                    observed.fetch_add(1, Ordering::SeqCst);
                    async move {
                        assert_eq!(payload["email"], "wrong@example.invalid");
                        ReceiveResult {
                            data: Some(RECEIPT.into()),
                            ..Default::default()
                        }
                    }
                }),
            )),
            request("POST", String::from_utf8(body).unwrap()),
        )
        .await;
        assert_eq!(response.status(), StatusCode::ACCEPTED);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }
}
