//! Response adapter for file downloads on the shared document HTTP service.
pub(super) use super::document_http::Service;

use axum::{
    body::Body,
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

pub(super) async fn handle(service: &Service, token: &str, actor: &str, input: &Value) -> Response {
    match super::file_download_flow::handle(service, token, actor, input).await {
        Ok((bytes, mime, filename_or_version)) => {
            if input["action"] == "job_source_available" && bytes.is_empty() {
                return (StatusCode::NO_CONTENT, Body::empty()).into_response();
            }
            let avatar = input["action"] == "avatar";
            let disposition = if avatar {
                "inline; filename=\"avatar.png\"".to_owned()
            } else {
                filename_or_version.clone()
            };
            let (Ok(mime), Ok(disposition)) = (
                HeaderValue::from_str(&mime),
                HeaderValue::from_str(&disposition),
            ) else {
                return error(StatusCode::SERVICE_UNAVAILABLE, "service_unavailable");
            };
            let mut response = Response::new(Body::from(bytes));
            *response.status_mut() = StatusCode::OK;
            let headers = response.headers_mut();
            headers.insert(header::CONTENT_TYPE, mime);
            headers.insert(header::CONTENT_DISPOSITION, disposition);
            headers.insert(
                header::HeaderName::from_static("content-security-policy"),
                HeaderValue::from_static("default-src 'none'; sandbox"),
            );
            if avatar {
                if !valid_uuid(&filename_or_version) {
                    return error(StatusCode::SERVICE_UNAVAILABLE, "service_unavailable");
                }
                let Ok(version) = HeaderValue::from_str(&filename_or_version) else {
                    return error(StatusCode::SERVICE_UNAVAILABLE, "service_unavailable");
                };
                headers.insert(header::HeaderName::from_static("x-avatar-version"), version);
            }
            response
        }
        Err((status, message)) => error(
            StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
            message,
        ),
    }
}

fn valid_uuid(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(index, byte)| match index {
            8 | 13 | 18 | 23 => byte == b'-',
            _ => byte.is_ascii_hexdigit(),
        })
}

fn error(status: StatusCode, message: &str) -> Response {
    (status, axum::Json(json!({"error":message}))).into_response()
}
