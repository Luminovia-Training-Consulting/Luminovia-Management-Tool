//! Native LTI Deep Linking return endpoint. JWT verification and selection
//! validation are delegated to the launch worker's existing operations.
use super::dispatch::Worker;
use axum::{
    body::Body,
    http::{HeaderValue, header},
    response::Response,
};
use http_body_util::BodyExt;
use hyper::{Request, body::Incoming};
use luminovia_backend::invoice_repository::launch_worker;
use reqwest::Url;
use serde_json::{Value, json};

const MAX_BODY: usize = 16_384;
const DATA_VALUE_CLAIM: &str = "https://purl.imsglobal.org/spec/lti-dl/claim/data";
const CONTENT_ITEMS_CLAIM: &str = "https://purl.imsglobal.org/spec/lti-dl/claim/content_items";
const DEPLOYMENT_CLAIM: &str = "https://purl.imsglobal.org/spec/lti/claim/deployment_id";
const MESSAGE_CLAIM: &str = "https://purl.imsglobal.org/spec/lti/claim/message_type";
const VERSION_CLAIM: &str = "https://purl.imsglobal.org/spec/lti/claim/version";

enum ReadBody {
    Bytes(Vec<u8>),
    TooLarge,
    Invalid,
}

pub(super) async fn handle(
    worker: &Worker,
    base: &str,
    issuer: &str,
    origin: &str,
    request: Request<Incoming>,
) -> Response {
    if request.uri().authority().is_some()
        || request.uri().scheme().is_some()
        || request.uri().path() != "/functions/v1/learning-lti/deep-link-return"
    {
        return reply(404);
    }
    if !valid_base(base) || !valid_origin(origin) || issuer.is_empty() {
        return service_unavailable();
    }
    if request.method() != hyper::Method::POST {
        return reply(405);
    }
    let content_type = {
        let mut values = request.headers().get_all(header::CONTENT_TYPE).iter();
        let Some(value) = values.next() else {
            return reply(400);
        };
        if values.next().is_some() {
            return reply(400);
        }
        let Ok(value) = value.to_str() else {
            return reply(400);
        };
        value
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase()
    };
    if content_type != "application/x-www-form-urlencoded" {
        return reply(400);
    }
    let bytes = match read_body(request.into_body()).await {
        ReadBody::Bytes(bytes) => bytes,
        ReadBody::TooLarge => return reply(413),
        ReadBody::Invalid => return reply(400),
    };
    let Ok(form_text) = std::str::from_utf8(&bytes) else {
        return reply(400);
    };
    let fields = form_urlencoded::parse(form_text.as_bytes())
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect::<Vec<_>>();
    drop(bytes);
    let mut credentials = fields.iter().filter(|(key, _)| key == "JWT");
    let Some((_, credential)) = credentials.next() else {
        return reply(400);
    };
    if credentials.next().is_some() || !bounded(credential, 12_288) {
        return reply(400);
    }

    // The platform issuer is the JWT audience. The launch worker performs
    // signature, expiry, registration and deployment-key verification.
    let verified = worker
        .registration(launch_worker::Registration::Verify {
            p_assertion: credential.to_owned(),
            p_audience: issuer.to_owned(),
        })
        .await;
    let Ok(verified) = verified else {
        return reply(403);
    };
    let (Some(registration), Some(claims), Some(expiry)) = (
        verified.get("registration").and_then(Value::as_object),
        verified.get("claims").and_then(Value::as_object),
        verified.get("expiresAt").and_then(Value::as_str),
    ) else {
        return reply(403);
    };
    let (Some(deployment), Some(version), Some(message_data)) = (
        registration.get("id").and_then(Value::as_str),
        registration.get("version").and_then(Value::as_i64),
        claims.get(MESSAGE_CLAIM),
    ) else {
        return reply(403);
    };
    if !valid_uuid(deployment)
        || !(0..=i32::MAX as i64).contains(&version)
        || expiry.parse::<jiff::Timestamp>().is_err()
    {
        return reply(403);
    }
    let fields = json!({
        "registration":deployment,
        "deployment":claims.get(DEPLOYMENT_CLAIM),
        "message":message_data,
        "version":claims.get(VERSION_CLAIM),
        "data":claims.get(DATA_VALUE_CLAIM),
        "items":claims.get(CONTENT_ITEMS_CLAIM)
    });
    let Some(selection) = launch_worker::project_protocol_value("deep_link_response", &fields)
    else {
        return reply(400);
    };
    if selection.get("authorized").and_then(Value::as_bool) != Some(true) {
        return reply(403);
    }
    let (Some(data), Some(item)) = (
        selection.get("data").and_then(Value::as_str),
        selection.get("item"),
    ) else {
        return reply(403);
    };
    if !lower_hex_64(data) {
        return reply(403);
    }
    let received = match worker
        .receive(launch_worker::Receive {
            p_deployment: deployment.to_owned(),
            p_version: version as i32,
            p_data: data.to_owned(),
            p_item: item.clone(),
        })
        .await
    {
        Ok(value) => value,
        Err(_) => return reply(403),
    };
    let (Some(id), Some(received_origin)) = (
        received.get("id").and_then(Value::as_str),
        received.get("origin").and_then(Value::as_str),
    ) else {
        return reply(403);
    };
    if !valid_uuid(id) || received_origin != origin || !valid_origin(origin) {
        return reply(403);
    }
    let Ok(mut location) = Url::parse(origin) else {
        return reply(403);
    };
    location.set_path("/lti/selection");
    location.set_query(None);
    location.set_fragment(Some(id));
    let Ok(location) = HeaderValue::from_str(location.as_str()) else {
        return reply(403);
    };
    let mut response = Response::new(Body::empty());
    *response.status_mut() = axum::http::StatusCode::SEE_OTHER;
    response.headers_mut().insert(header::LOCATION, location);
    response
}

async fn read_body(mut body: Incoming) -> ReadBody {
    let mut bytes = Vec::new();
    while let Some(frame) = body.frame().await {
        let Ok(frame) = frame else {
            return ReadBody::Invalid;
        };
        if let Some(data) = frame.data_ref() {
            if bytes.len().saturating_add(data.len()) > MAX_BODY {
                return ReadBody::TooLarge;
            }
            bytes.extend_from_slice(data);
        }
    }
    ReadBody::Bytes(bytes)
}

fn bounded(value: &str, limit: usize) -> bool {
    !value.is_empty()
        && value.encode_utf16().count() <= limit
        && !value.bytes().any(|byte| byte < 32 || byte == 127)
}

fn lower_hex_64(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn valid_uuid(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(index, byte)| match index {
            8 | 13 | 18 | 23 => byte == b'-',
            _ => byte.is_ascii_hexdigit(),
        })
}

fn valid_origin(value: &str) -> bool {
    let Ok(url) = Url::parse(value) else {
        return false;
    };
    url.scheme() == "https"
        && url.origin().ascii_serialization() == value
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
}

fn valid_base(value: &str) -> bool {
    let Ok(url) = Url::parse(value) else {
        return false;
    };
    url.scheme() == "https"
        && url.path().ends_with("/functions/v1/learning-lti")
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
}

fn reply(status: u16) -> Response {
    super::lti_http::json(status, json!({"error":"lti_deep_link"}))
}

fn service_unavailable() -> Response {
    super::lti_http::json(503, json!({"error":"lti_deep_link"}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounds_and_identifiers() {
        assert!(bounded("a", 1));
        assert!(!bounded("", 1));
        assert!(!bounded("ab", 1));
        assert!(!bounded("a\nb", 8));
        assert!(lower_hex_64(&"a".repeat(64)));
        assert!(!lower_hex_64(&"A".repeat(64)));
        assert!(valid_uuid("9fd005da-8c5f-4f15-9f89-6dd06139ac2e"));
        assert!(!valid_uuid("9fd005da-8c5f-4f15-9f89-6dd06139ac2Z"));
    }
    #[test]
    fn origins_and_base() {
        assert!(valid_origin("https://portal.example.invalid"));
        assert!(!valid_origin("http://portal.example.invalid"));
        assert!(!valid_origin("https://portal.example.invalid/path"));
        assert!(valid_base(
            "https://portal.example.invalid/functions/v1/learning-lti"
        ));
        assert!(!valid_base(
            "http://portal.example.invalid/functions/v1/learning-lti"
        ));
    }
}
