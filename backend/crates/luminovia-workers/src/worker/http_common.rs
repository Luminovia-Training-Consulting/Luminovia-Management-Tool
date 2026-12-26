//! Shared HTTP header, CORS, bearer, UUID, and response helpers for worker adapters.
use axum::{
    body::Body,
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use http_body_util::Full;
use hyper::body::Bytes;
use luminovia_domain::{
    api_key_prefix,
    problem::{ApiError, PROBLEM_JSON},
};
use serde_json::Value;

pub(super) const MAX_BEARER_TOKEN: usize = 16 * 1024;
pub(super) const MEDIA_EXPOSE_HEADERS: &str =
    "Content-Disposition,X-Avatar-Version,Accept-Ranges,Content-Range";

/// Classification of the HTTP `Range` header field across all occurrences.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RangeHeader<'a> {
    Missing,
    Single(&'a str),
    Duplicate,
    InvalidEncoding,
}

pub(super) fn extract_range_header(headers: &HeaderMap) -> RangeHeader<'_> {
    let mut values = headers.get_all(header::RANGE).iter();
    let Some(first) = values.next() else {
        return RangeHeader::Missing;
    };
    if values.next().is_some() {
        return RangeHeader::Duplicate;
    }
    match first.to_str() {
        Ok(value) => RangeHeader::Single(value),
        Err(_) => RangeHeader::InvalidEncoding,
    }
}

/// Outcome of parsing a single RFC 9110 §14.1.2 byte-range specifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ByteRangeParse {
    /// Satisfiable inclusive range `start..=end` clamped to `total - 1`.
    Range { start: u64, end: u64 },
    /// Syntactically valid `bytes=` range that cannot be satisfied for `total`.
    Unsatisfiable,
    /// Invalid syntax, unsupported unit, or multi-range request (RFC 9110 §14.2: ignore).
    Invalid,
}

fn parse_u64_digits(raw: &str) -> Option<u64> {
    if raw.is_empty() || !raw.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    raw.parse::<u64>().ok()
}

/// Parse a single RFC 9110 §14.1.2 `bytes=` range against representation length `total`.
pub(super) fn parse_single_byte_range(header: &str, total: u64) -> ByteRangeParse {
    let trimmed = header.trim_matches([' ', '\t']);
    let Some((unit, spec)) = trimmed.split_once('=') else {
        return ByteRangeParse::Invalid;
    };
    if !unit.eq_ignore_ascii_case("bytes") || spec.contains(',') {
        return ByteRangeParse::Invalid;
    }
    let Some((start_raw, end_raw)) = spec.split_once('-') else {
        return ByteRangeParse::Invalid;
    };
    if end_raw.contains('-') {
        return ByteRangeParse::Invalid;
    }
    match (start_raw, end_raw) {
        ("", "") => ByteRangeParse::Invalid,
        ("", suffix_raw) => {
            let Some(suffix) = parse_u64_digits(suffix_raw) else {
                return ByteRangeParse::Invalid;
            };
            if suffix == 0 || total == 0 {
                return ByteRangeParse::Unsatisfiable;
            }
            ByteRangeParse::Range {
                start: total.saturating_sub(suffix),
                end: total - 1,
            }
        }
        (start_raw, "") => {
            let Some(start) = parse_u64_digits(start_raw) else {
                return ByteRangeParse::Invalid;
            };
            if total == 0 || start >= total {
                return ByteRangeParse::Unsatisfiable;
            }
            ByteRangeParse::Range {
                start,
                end: total - 1,
            }
        }
        (start_raw, end_raw) => {
            let (Some(start), Some(end)) = (parse_u64_digits(start_raw), parse_u64_digits(end_raw))
            else {
                return ByteRangeParse::Invalid;
            };
            if start > end {
                return ByteRangeParse::Invalid;
            }
            if total == 0 || start >= total {
                return ByteRangeParse::Unsatisfiable;
            }
            ByteRangeParse::Range {
                start,
                end: end.min(total - 1),
            }
        }
    }
}

/// Return whether a MIME type supports HTTP byte-range media streaming.
pub(super) fn is_streamable_media_mime(mime: &str) -> bool {
    let base = mime.split(';').next().unwrap_or_default().trim();
    if base.eq_ignore_ascii_case("video/mp4")
        || base.eq_ignore_ascii_case("video/webm")
        || base.eq_ignore_ascii_case("video/ogg")
    {
        return true;
    }
    base.split_once('/').is_some_and(|(top, sub)| {
        top.eq_ignore_ascii_case("audio") && !sub.is_empty() && !sub.contains('/')
    })
}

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
    luminovia_domain::bearer::is_valid_token(value)
        && value.len() <= MAX_BEARER_TOKEN
        && !value.starts_with(api_key_prefix::SECRET)
}

pub(super) fn bearer_token(headers: &HeaderMap) -> Option<&str> {
    single_header(headers, header::AUTHORIZATION.as_str())
        .and_then(luminovia_domain::bearer::bearer_token)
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

const PROBLEM_FALLBACK: &[u8] = br#"{"type":"urn:luminovia:problem:internal-error","title":"Internal Server Error","status":500,"detail":"internal_error","error":"internal_error","code":"internal_error","message":"internal_error"}"#;

pub(super) fn problem_full_response(
    error: &ApiError,
    mut headers: HeaderMap,
) -> hyper::Response<Full<Bytes>> {
    let (status, bytes) = match serde_json::to_vec(&error.problem_details()) {
        Ok(bytes) => (error.status_code(), bytes),
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, PROBLEM_FALLBACK.to_vec()),
    };
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(PROBLEM_JSON));
    headers
        .entry(header::CACHE_CONTROL)
        .or_insert_with(|| HeaderValue::from_static("no-store"));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    full_response(status, Bytes::from(bytes), headers)
}

pub(super) fn secure_error(
    status: StatusCode,
    reason: &str,
    headers: Option<HeaderMap>,
) -> Response {
    let mut err = ApiError::from_slug(status, reason);
    if let Some(headers) = headers {
        err = err.with_headers(headers);
    }
    let mut response = err.into_response();
    secure_headers(response.headers_mut(), None);
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use http_body_util::BodyExt;
    use serde_json::json;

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
        assert_eq!(err.headers()[header::CONTENT_TYPE], PROBLEM_JSON);
        assert_eq!(err.headers()[header::CACHE_CONTROL], "no-store, private");
        assert_eq!(err.headers()[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        assert_eq!(
            err.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN],
            "https://portal.test"
        );
        let bytes = err.into_body().collect().await.unwrap().to_bytes();
        assert_eq!(
            serde_json::from_slice::<Value>(&bytes).unwrap(),
            json!({
                "type": "urn:luminovia:problem:origin-not-allowed",
                "title": "Forbidden",
                "status": 403,
                "detail": "origin_not_allowed",
                "error": "origin_not_allowed",
                "code": "origin_not_allowed",
                "message": "origin_not_allowed",
            })
        );

        let mut private = cors_headers("https://portal.test", "GET, OPTIONS", None);
        secure_headers(&mut private, None);
        let full = problem_full_response(
            &ApiError::from_slug(StatusCode::NOT_FOUND, "not_found"),
            private,
        );
        assert_eq!(full.status(), StatusCode::NOT_FOUND);
        assert_eq!(full.headers()[header::CONTENT_TYPE], PROBLEM_JSON);
        assert_eq!(full.headers()[header::CACHE_CONTROL], "no-store, private");
        assert_eq!(full.headers()[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        assert_eq!(
            full.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN],
            "https://portal.test"
        );
        let bytes = full.into_body().collect().await.unwrap().to_bytes();
        assert_eq!(
            serde_json::from_slice::<Value>(&bytes).unwrap(),
            json!({
                "type": "urn:luminovia:problem:not-found",
                "title": "Not Found",
                "status": 404,
                "detail": "not_found",
                "error": "not_found",
                "code": "not_found",
                "message": "not_found",
            })
        );
    }

    #[test]
    fn parse_single_byte_range_handles_rfc9110_forms_and_rejections() {
        assert_eq!(
            parse_single_byte_range("bytes=0-0", 10),
            ByteRangeParse::Range { start: 0, end: 0 }
        );
        assert_eq!(
            parse_single_byte_range("bytes=2-5", 10),
            ByteRangeParse::Range { start: 2, end: 5 }
        );
        assert_eq!(
            parse_single_byte_range(" BYTES=5-999\t", 10),
            ByteRangeParse::Range { start: 5, end: 9 }
        );
        assert_eq!(
            parse_single_byte_range("bytes=000-003", 10),
            ByteRangeParse::Range { start: 0, end: 3 }
        );
        assert_eq!(
            parse_single_byte_range("bytes=7-", 10),
            ByteRangeParse::Range { start: 7, end: 9 }
        );
        assert_eq!(
            parse_single_byte_range("bytes=-4", 10),
            ByteRangeParse::Range { start: 6, end: 9 }
        );
        assert_eq!(
            parse_single_byte_range("bytes=-25", 10),
            ByteRangeParse::Range { start: 0, end: 9 }
        );

        // Unsatisfiable ranges -> 416.
        for (raw, total) in [
            ("bytes=10-12", 10),
            ("bytes=10-", 10),
            ("bytes=-0", 10),
            ("bytes=0-0", 0),
            ("bytes=0-", 0),
            ("bytes=-5", 0),
        ] {
            assert_eq!(
                parse_single_byte_range(raw, total),
                ByteRangeParse::Unsatisfiable,
                "{raw} / {total}"
            );
        }

        // Invalid syntax / multi-range / unsupported units -> ignored (200 OK).
        for invalid in [
            "",
            "bytes=",
            "bytes=-",
            "bytes=0-1, 3-4",
            "bytes=0-1,",
            "bytes=1-2-3",
            "bytes=6-3",
            "bytes= 0-1",
            "bytes=0 -1",
            "bytes=+0-1",
            "bytes=-abc",
            "bytes=999999999999999999999999-",
            "items=0-2",
            "0-2",
        ] {
            assert_eq!(
                parse_single_byte_range(invalid, 10),
                ByteRangeParse::Invalid,
                "{invalid}"
            );
        }
        assert_eq!(
            parse_single_byte_range("bytes=5-2", 0),
            ByteRangeParse::Invalid
        );
    }

    #[test]
    fn extract_range_header_distinguishes_missing_single_duplicate_and_invalid_encoding() {
        let mut headers = HeaderMap::new();
        assert_eq!(extract_range_header(&headers), RangeHeader::Missing);

        headers.insert(header::RANGE, HeaderValue::from_static("bytes=0-3"));
        assert_eq!(
            extract_range_header(&headers),
            RangeHeader::Single("bytes=0-3")
        );

        headers.append(header::RANGE, HeaderValue::from_static("bytes=4-7"));
        assert_eq!(extract_range_header(&headers), RangeHeader::Duplicate);

        headers.insert(header::RANGE, HeaderValue::from_bytes(&[0xff]).unwrap());
        assert_eq!(extract_range_header(&headers), RangeHeader::InvalidEncoding);
    }

    #[test]
    fn is_streamable_media_mime_and_media_cors_exposure() {
        for allowed in [
            "video/mp4",
            "VIDEO/MP4; codecs=\"avc1.42E01E\"",
            "video/webm",
            "video/ogg; codecs=theora",
            "audio/mpeg",
            "audio/mp4; codecs=\"mp4a.40.2\"",
            "audio/ogg",
            "audio/wav",
            "AUDIO/WEBM",
        ] {
            assert!(is_streamable_media_mime(allowed), "{allowed}");
        }
        for rejected in [
            "",
            "application/pdf",
            "image/png",
            "video/quicktime",
            "application/mp4",
            "audio/",
            "audio/mpeg/extra",
        ] {
            assert!(!is_streamable_media_mime(rejected), "{rejected}");
        }

        let cors = cors_headers(
            "https://portal.test",
            "POST, OPTIONS",
            Some(MEDIA_EXPOSE_HEADERS),
        );
        let expose = cors[header::ACCESS_CONTROL_EXPOSE_HEADERS]
            .to_str()
            .unwrap();
        assert!(expose.contains("Accept-Ranges"));
        assert!(expose.contains("Content-Range"));
        assert!(expose.contains("Content-Disposition"));
        assert!(expose.contains("X-Avatar-Version"));
    }
}
