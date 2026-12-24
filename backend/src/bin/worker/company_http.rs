use super::dispatch::Worker;
use super::http_common::{self, owned_header as single_header};
use http_body_util::{BodyExt, Full, Limited};
use hyper::body::Bytes;
use hyper::{
    HeaderMap, Request, Response, StatusCode,
    body::Incoming,
    header::{ALLOW, HeaderValue, RETRY_AFTER},
    server::conn::http1,
    service::service_fn,
};
use hyper_util::rt::TokioIo;
use luminovia_backend::invoice_repository::integration_worker::http::Envelope;
use luminovia_backend::problem::ApiError;
use serde_json::Value;
use std::{io, sync::Arc};
use tokio::net::UnixStream;

const MAX_BODY: usize = 512;
const BASE: &str = "/functions/v1/company-integration";

pub(super) async fn serve(stream: UnixStream, worker: Arc<Worker>) {
    let service = service_fn(move |request| {
        let worker = worker.clone();
        async move { Ok::<_, io::Error>(handle(request, worker).await) }
    });
    let mut connection = http1::Builder::new();
    connection.keep_alive(false);
    let _ = connection
        .serve_connection(TokioIo::new(stream), service)
        .await;
}

async fn handle(request: Request<Incoming>, worker: Arc<Worker>) -> Response<Full<Bytes>> {
    let method = request.method().as_str().to_owned();
    let path = request.uri().path().to_owned();
    if request.uri().authority().is_some()
        || request.uri().scheme().is_some()
        || !matches!(
            path.strip_prefix(BASE),
            Some("" | "/participation" | "/enrolments")
        )
    {
        return unavailable(StatusCode::NOT_FOUND, "not_found");
    }
    let headers = request.headers();
    let origin = headers.contains_key("origin");
    let authorization = single_header(headers, "authorization").unwrap_or_default();
    let content_type = single_header(headers, "content-type").unwrap_or_default();
    let search = request
        .uri()
        .query()
        .map_or_else(String::new, |value| format!("?{value}"));
    let request_body = request.into_body();
    let body = if method == "POST" {
        match Limited::new(request_body, MAX_BODY).collect().await {
            Ok(collected) => String::from_utf8(collected.to_bytes().to_vec()).ok(),
            Err(_) => None,
        }
    } else {
        None
    };
    let request = Envelope {
        method,
        path,
        origin,
        authorization,
        search,
        content_type,
        body,
    };
    let Ok(data) = worker.company(request).await else {
        return unavailable(StatusCode::SERVICE_UNAVAILABLE, "integration_unavailable");
    };
    response(data)
}

fn response(data: Value) -> Response<Full<Bytes>> {
    let status = data["status"]
        .as_u64()
        .and_then(|v| u16::try_from(v).ok())
        .and_then(|n| StatusCode::from_u16(n).ok());
    let Some(status) =
        status.filter(|s| s.is_client_error() || s.is_server_error() || *s == StatusCode::OK)
    else {
        return unavailable(StatusCode::SERVICE_UNAVAILABLE, "integration_unavailable");
    };
    if !data["body"].is_object() {
        return unavailable(StatusCode::SERVICE_UNAVAILABLE, "integration_unavailable");
    }
    let mut headers = HeaderMap::new();
    if status == StatusCode::METHOD_NOT_ALLOWED {
        match data["allow"].as_str() {
            Some("POST") => headers.insert(ALLOW, HeaderValue::from_static("POST")),
            Some("GET") => headers.insert(ALLOW, HeaderValue::from_static("GET")),
            _ => return unavailable(StatusCode::SERVICE_UNAVAILABLE, "integration_unavailable"),
        };
    }
    if status == StatusCode::TOO_MANY_REQUESTS && data["retry_after"] == "60" {
        headers.insert(RETRY_AFTER, HeaderValue::from_static("60"));
    }
    if (status.is_client_error() || status.is_server_error())
        && data["body"].as_object().is_some_and(|obj| obj.len() == 1)
        && let Some(slug) = data["body"].get("error").and_then(Value::as_str)
    {
        return http_common::problem_full_response(&ApiError::from_slug(status, slug), headers);
    }
    http_common::json_response(status, &data["body"], headers)
}

fn unavailable(status: StatusCode, error: &str) -> Response<Full<Bytes>> {
    http_common::problem_full_response(&ApiError::from_slug(status, error), HeaderMap::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    use hyper::header::{CACHE_CONTROL, CONTENT_TYPE, X_CONTENT_TYPE_OPTIONS};
    use luminovia_backend::problem::PROBLEM_JSON;
    use serde_json::json;

    async fn body(reply: Response<Full<Bytes>>) -> (StatusCode, Value, hyper::HeaderMap) {
        let (parts, body) = reply.into_parts();
        let bytes = body.collect().await.unwrap().to_bytes();
        (
            parts.status,
            serde_json::from_slice(&bytes).unwrap(),
            parts.headers,
        )
    }

    fn expected_problem(status: StatusCode, slug: &str) -> Value {
        json!({
            "type": format!("urn:luminovia:problem:{}", slug.replace('_', "-")),
            "title": status.canonical_reason().unwrap(),
            "status": status.as_u16(),
            "detail": slug,
            "error": slug,
            "code": slug,
            "message": slug,
        })
    }

    #[tokio::test]
    async fn public_responses_are_problem_json_uncacheable_and_nosniff() {
        for (status, error) in [
            (StatusCode::UNAUTHORIZED, "invalid_credential"),
            (StatusCode::TOO_MANY_REQUESTS, "rate_limited"),
            (StatusCode::SERVICE_UNAVAILABLE, "integration_unavailable"),
        ] {
            let (actual, value, headers) = body(unavailable(status, error)).await;
            assert_eq!(actual, status);
            assert_eq!(value, expected_problem(status, error));
            assert_eq!(headers[CACHE_CONTROL], "no-store");
            assert_eq!(headers[X_CONTENT_TYPE_OPTIONS], "nosniff");
            assert_eq!(headers[CONTENT_TYPE], PROBLEM_JSON);
        }
    }

    #[tokio::test]
    async fn response_projects_retry_and_allow_headers_only_from_valid_values() {
        let (status, value, headers) =
            body(response(json!({"status":200,"body":{"status":"enrolled"}}))).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value, json!({"status":"enrolled"}));
        assert_eq!(headers[CONTENT_TYPE], "application/json; charset=utf-8");

        let (status, value, headers) = body(response(
            json!({"status":429,"retry_after":"60","body":{"error":"rate_limited"}}),
        ))
        .await;
        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(
            value,
            expected_problem(StatusCode::TOO_MANY_REQUESTS, "rate_limited")
        );
        assert_eq!(headers[CONTENT_TYPE], PROBLEM_JSON);
        assert_eq!(headers[RETRY_AFTER], "60");

        for allow in ["GET", "POST"] {
            let (status, value, headers) = body(response(
                json!({"status":405,"allow":allow,"body":{"error":"method_not_allowed"}}),
            ))
            .await;
            assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
            assert_eq!(
                value,
                expected_problem(StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed")
            );
            assert_eq!(headers[CONTENT_TYPE], PROBLEM_JSON);
            assert_eq!(headers[ALLOW], allow);
        }
        for invalid in [
            json!({"status":405,"allow":"DELETE","body":{"error":"x"}}),
            json!({"status":201,"body":{"ok":true}}),
            json!({"status":503,"body":null}),
        ] {
            let (status, value, headers) = body(response(invalid)).await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
            assert_eq!(
                value,
                expected_problem(StatusCode::SERVICE_UNAVAILABLE, "integration_unavailable")
            );
            assert_eq!(headers[CONTENT_TYPE], PROBLEM_JSON);
        }
    }
}
