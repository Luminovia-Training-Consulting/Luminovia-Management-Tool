use axum::{
    body::HttpBody,
    extract::Request,
    http::{HeaderMap, StatusCode},
};
use http_body_util::{BodyExt, Limited};
use serde_json::Value;

const INPUT_LIMIT: usize = 1024 * 1024;
const QUERY_LIMIT: usize = 16 * 1024;

pub(super) async fn arguments(
    request: Request,
) -> Result<(Vec<u8>, Value), (StatusCode, &'static str)> {
    let method = request.method().clone();
    let uri = request.uri().clone();
    let headers = request.headers().clone();
    let mut body = "{}".to_owned();
    if method == axum::http::Method::GET {
        let query = uri
            .query()
            .filter(|query| !query.is_empty())
            .unwrap_or_default();
        if query.encode_utf16().count() + 1 > QUERY_LIMIT {
            return Err((StatusCode::URI_TOO_LONG, "request_uri_too_large"));
        }
        let parameters: Vec<_> = form_urlencoded::parse(query.as_bytes()).collect();
        if parameters.len() > 1 || parameters.first().is_some_and(|(key, _)| key != "input") {
            return Err((StatusCode::BAD_REQUEST, "invalid_request"));
        }
        if let Some((_, value)) = parameters.first() {
            body = value.to_string();
        }
    } else {
        if uri.query().is_some_and(|query| !query.is_empty()) {
            return Err((StatusCode::BAD_REQUEST, "invalid_request"));
        }
        if !request.body().is_end_stream() {
            let content_type = single_header(&headers, "content-type")
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.split(';').next())
                .map(str::trim)
                .unwrap_or_default();
            if !content_type.eq_ignore_ascii_case("application/json") {
                return Err((StatusCode::UNSUPPORTED_MEDIA_TYPE, "unsupported_media_type"));
            }
            let bytes = Limited::new(request.into_body(), INPUT_LIMIT)
                .collect()
                .await
                .map_err(|_| (StatusCode::PAYLOAD_TOO_LARGE, "request_too_large"))?
                .to_bytes();
            body = String::from_utf8(bytes.to_vec())
                .map_err(|_| (StatusCode::BAD_REQUEST, "invalid_request"))?;
        }
    }
    let parsed: Value =
        serde_json::from_str(&body).map_err(|_| (StatusCode::BAD_REQUEST, "invalid_request"))?;
    if !parsed.is_object() {
        return Err((StatusCode::BAD_REQUEST, "invalid_request"));
    }
    Ok((body.into_bytes(), parsed))
}

fn single_header<'a>(
    headers: &'a HeaderMap,
    name: &'static str,
) -> Option<&'a axum::http::HeaderValue> {
    let mut values = headers.get_all(name).iter();
    let value = values.next()?;
    values.next().is_none().then_some(value)
}
