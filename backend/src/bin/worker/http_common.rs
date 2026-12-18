//! Shared HTTP header, CORS, bearer, UUID, and response helpers for worker adapters.
use axum::{
    body::Body,
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use http_body_util::Full;
use hyper::body::Bytes;
use serde_json::{Value, json};

pub(super) const MAX_BEARER_TOKEN: usize = 16 * 1024;

/// Reject ambiguous headers before passing credentials to any service.
pub(super) fn single_header<'a>(headers: &'a HeaderMap, name: &'static str) -> Option<&'a str> {
    let mut values = headers.get_all(name).iter();
    let value = values.next()?;
    if values.next().is_some() {
        return None;
    }
    value.to_str().ok()
}

pub(super) fn owned_header(headers: &HeaderMap, name: &'static str) -> Option<String> {
    single_header(headers, name).map(str::to_owned)
}

pub(super) fn invalid_transport_headers(headers: &HeaderMap) -> bool {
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

pub(super) fn is_json_content_type(headers: &HeaderMap) -> bool {
    single_header(headers, header::CONTENT_TYPE.as_str())
        .and_then(|value| value.split(';').next().map(str::trim))
        .is_some_and(|value| value.eq_ignore_ascii_case("application/json"))
}

pub(super) fn valid_bearer_token(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_BEARER_TOKEN
        && !value.starts_with("sb_secret_")
        && !value
            .bytes()
            .any(|byte| byte.is_ascii_whitespace() || byte.is_ascii_control())
}

pub(super) fn bearer_token(headers: &HeaderMap) -> Option<&str> {
    single_header(headers, header::AUTHORIZATION.as_str())
        .and_then(|value| value.strip_prefix("Bearer "))
        .filter(|value| valid_bearer_token(value))
}

/// Wire identifiers accept either hex case. Canonical lowercase identifiers
/// used in signed manifests have a separate, stricter contract.
pub(super) fn is_uuid(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(index, byte)| match index {
            8 | 13 | 18 | 23 => byte == b'-',
            _ => byte.is_ascii_hexdigit(),
        })
}

pub(super) fn cors_headers(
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
    if let Some(expose) = expose_headers {
        headers.insert(
            header::ACCESS_CONTROL_EXPOSE_HEADERS,
            HeaderValue::from_static(expose),
        );
    }
    headers.insert(header::VARY, HeaderValue::from_static("Origin"));
    headers
}

pub(super) fn secure_headers(headers: &mut HeaderMap, origin: Option<&str>) {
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
    headers.insert(header::VARY, HeaderValue::from_static("Origin"));
    if let Some(origin) = origin.and_then(|value| HeaderValue::from_str(value).ok()) {
        headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, origin);
    }
}

pub(super) fn full_response(
    status: StatusCode,
    body: Bytes,
    headers: HeaderMap,
) -> hyper::Response<Full<Bytes>> {
    let mut response = hyper::Response::new(Full::new(body));
    *response.status_mut() = status;
    *response.headers_mut() = headers;
    response
}

pub(super) fn json_response(
    status: StatusCode,
    value: &Value,
    mut headers: HeaderMap,
) -> hyper::Response<Full<Bytes>> {
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json; charset=utf-8"),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    full_response(status, Bytes::from(value.to_string()), headers)
}

pub(super) fn body_response(status: StatusCode, body: Body, headers: HeaderMap) -> Response {
    let mut response = Response::new(body);
    *response.status_mut() = status;
    *response.headers_mut() = headers;
    response
}

pub(super) fn secure_response(status: StatusCode, body: Body, mut headers: HeaderMap) -> Response {
    secure_headers(&mut headers, None);
    body_response(status, body, headers)
}

pub(super) fn secure_error(
    status: StatusCode,
    reason: &str,
    headers: Option<HeaderMap>,
) -> Response {
    let mut response = (status, axum::Json(json!({"error": reason}))).into_response();
    secure_headers(response.headers_mut(), None);
    if let Some(headers) = headers {
        for (name, value) in headers {
            if let Some(name) = name {
                response.headers_mut().insert(name, value);
            }
        }
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use http_body_util::BodyExt;

    #[test]
    fn single_and_owned_header_reject_missing_duplicate_and_non_utf8() {
        let mut headers = HeaderMap::new();
        assert_eq!(single_header(&headers, "origin"), None);
        headers.insert("origin", HeaderValue::from_static("https://portal.test"));
        assert_eq!(
            single_header(&headers, "origin"),
            Some("https://portal.test")
        );
        assert_eq!(
            owned_header(&headers, "origin").as_deref(),
            Some("https://portal.test")
        );
        headers.append("origin", HeaderValue::from_static("https://other.test"));
        assert_eq!(single_header(&headers, "origin"), None);
        assert_eq!(owned_header(&headers, "origin"), None);
        headers.insert("origin", HeaderValue::from_bytes(&[0xff]).unwrap());
        assert_eq!(single_header(&headers, "origin"), None);
    }

    #[test]
    fn invalid_transport_headers_rejects_content_encoding_and_duplicates() {
        let mut headers = HeaderMap::new();
        headers.insert(header::ORIGIN, HeaderValue::from_static("https://a.test"));
        assert!(!invalid_transport_headers(&headers));

        let mut dup = headers.clone();
        dup.append(header::ORIGIN, HeaderValue::from_static("https://b.test"));
        assert!(invalid_transport_headers(&dup));

        let mut encoded = headers;
        encoded.insert(header::CONTENT_ENCODING, HeaderValue::from_static("gzip"));
        assert!(invalid_transport_headers(&encoded));
    }

    #[test]
    fn is_json_content_type_accepts_parameters_and_rejects_duplicates() {
        let mut headers = HeaderMap::new();
        assert!(!is_json_content_type(&headers));
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("Application/JSON; charset=utf-8"),
        );
        assert!(is_json_content_type(&headers));

        headers.append(header::CONTENT_TYPE, HeaderValue::from_static("text/plain"));
        assert!(!is_json_content_type(&headers));

        headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("text/plain"));
        assert!(!is_json_content_type(&headers));
    }

    #[test]
    fn bearer_token_enforces_prefix_length_secret_and_whitespace_rules() {
        let mut headers = HeaderMap::new();
        assert_eq!(bearer_token(&headers), None);

        headers.insert(header::AUTHORIZATION, HeaderValue::from_static("Basic abc"));
        assert_eq!(bearer_token(&headers), None);

        headers.insert(header::AUTHORIZATION, HeaderValue::from_static("Bearer "));
        assert_eq!(bearer_token(&headers), None);

        headers.insert(
            header::AUTHORIZATION,
            HeaderValue::from_static("Bearer sb_secret_123"),
        );
        assert_eq!(bearer_token(&headers), None);

        headers.insert(
            header::AUTHORIZATION,
            HeaderValue::from_static("Bearer bad token"),
        );
        assert_eq!(bearer_token(&headers), None);

        let oversized = format!("Bearer {}", "a".repeat(MAX_BEARER_TOKEN + 1));
        headers.insert(
            header::AUTHORIZATION,
            HeaderValue::from_str(&oversized).unwrap(),
        );
        assert_eq!(bearer_token(&headers), None);

        let max_valid = format!("Bearer {}", "a".repeat(MAX_BEARER_TOKEN));
        headers.insert(
            header::AUTHORIZATION,
            HeaderValue::from_str(&max_valid).unwrap(),
        );
        assert!(bearer_token(&headers).is_some());

        headers.append(
            header::AUTHORIZATION,
            HeaderValue::from_static("Bearer second"),
        );
        assert_eq!(bearer_token(&headers), None);
    }

    #[test]
    fn is_uuid_accepts_both_cases_and_rejects_malformed() {
        let valid = "e47665a1-a823-4a05-ac77-729327b03923";
        assert!(is_uuid(valid));
        assert!(is_uuid(&valid.to_uppercase()));
        for invalid in [
            valid.replace('-', ""),
            valid.replace('-', "_"),
            format!("{valid}0"),
            valid.replace('e', "g"),
        ] {
            assert!(!is_uuid(&invalid));
        }
    }

    #[test]
    fn cors_and_secure_headers_preserve_expected_contract() {
        let mut headers = cors_headers(
            "https://portal.test",
            "POST, OPTIONS",
            Some("Content-Disposition,X-Avatar-Version"),
        );
        assert_eq!(
            headers[header::ACCESS_CONTROL_ALLOW_ORIGIN],
            "https://portal.test"
        );
        assert_eq!(
            headers[header::ACCESS_CONTROL_ALLOW_HEADERS],
            "authorization,apikey,content-type,x-client-info"
        );
        assert_eq!(
            headers[header::ACCESS_CONTROL_ALLOW_METHODS],
            "POST, OPTIONS"
        );
        assert_eq!(
            headers[header::ACCESS_CONTROL_EXPOSE_HEADERS],
            "Content-Disposition,X-Avatar-Version"
        );
        assert_eq!(headers[header::VARY], "Origin");

        secure_headers(&mut headers, None);
        assert_eq!(headers[header::CACHE_CONTROL], "no-store, private");
        assert_eq!(headers[header::PRAGMA], "no-cache");
        assert_eq!(headers[header::REFERRER_POLICY], "no-referrer");
        assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        assert_eq!(headers.get_all(header::VARY).iter().count(), 1);
    }

    #[tokio::test]
    async fn response_builders_emit_expected_status_headers_and_bodies() {
        let mut extra = HeaderMap::new();
        extra.insert(header::VARY, HeaderValue::from_static("Origin"));
        let reply = json_response(StatusCode::CREATED, &json!({"ok": true}), extra);
        assert_eq!(reply.status(), StatusCode::CREATED);
        assert_eq!(
            reply.headers()[header::CONTENT_TYPE],
            "application/json; charset=utf-8"
        );
        assert_eq!(reply.headers()[header::CACHE_CONTROL], "no-store");
        assert_eq!(reply.headers()[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        assert_eq!(reply.headers()[header::VARY], "Origin");
        let bytes = reply.into_body().collect().await.unwrap().to_bytes();
        assert_eq!(
            serde_json::from_slice::<Value>(&bytes).unwrap(),
            json!({"ok": true})
        );

        let cors = cors_headers("https://portal.test", "POST, OPTIONS", None);
        let err = secure_error(StatusCode::FORBIDDEN, "origin_not_allowed", Some(cors));
        assert_eq!(err.status(), StatusCode::FORBIDDEN);
        assert_eq!(err.headers()[header::CACHE_CONTROL], "no-store, private");
        assert_eq!(
            err.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN],
            "https://portal.test"
        );
        let bytes = err.into_body().collect().await.unwrap().to_bytes();
        assert_eq!(
            serde_json::from_slice::<Value>(&bytes).unwrap(),
            json!({"error": "origin_not_allowed"})
        );
    }
}
