//! RFC 9457 Problem Details (`application/problem+json`) and unified `ApiError` built on `thiserror` v2.

use axum::{
    Json,
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Media type for RFC 9457 Problem Details JSON payloads.
pub const PROBLEM_JSON: &str = "application/problem+json";

/// RFC 9457 Problem Details body with backward-compatible Luminovia extension members.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
pub struct ProblemDetails {
    /// URI reference identifying the problem type (`urn:luminovia:problem:<slug>`).
    #[serde(rename = "type")]
    pub problem_type: String,
    /// Short, human-readable summary of the HTTP problem type.
    pub title: String,
    /// HTTP status code generated for this occurrence.
    pub status: u16,
    /// Safe, occurrence-specific explanation (masked on 5xx if not a fixed slug).
    pub detail: String,
    /// URI reference identifying this specific request occurrence when a request ID is present.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-bindings", ts(optional))]
    pub instance: Option<String>,

    // RFC 9457 section 3.2 extension members preserving existing SDK/frontend/RPC contracts.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-bindings", ts(optional))]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-bindings", ts(optional))]
    pub code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-bindings", ts(optional))]
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-bindings", ts(optional))]
    pub details: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-bindings", ts(optional))]
    pub hint: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-bindings", ts(type = "number", optional))]
    pub request_id: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-bindings", ts(optional))]
    pub document_id: Option<String>,
}

/// Unified HTTP error type rendered as RFC 9457 `application/problem+json`.
#[derive(Clone, Debug, Error)]
pub enum ApiError {
    /// Edge, transport, or gateway error keyed by a fixed error slug.
    #[error("{title} ({status}): {slug}")]
    Code {
        status: StatusCode,
        slug: String,
        title: &'static str,
        request_id: Option<u64>,
        headers: HeaderMap,
        document_id: Option<String>,
    },
    /// Domain or PostgREST RPC failure preserving SQLSTATE / `PTxxx` codes and metadata.
    #[error("{title} ({status}): [{code}] {message}")]
    Rpc {
        status: StatusCode,
        code: String,
        message: String,
        title: &'static str,
        details: Option<String>,
        hint: Option<String>,
        request_id: Option<u64>,
        headers: HeaderMap,
    },
}

fn canonical_title(status: StatusCode) -> &'static str {
    status.canonical_reason().unwrap_or("Error")
}

fn is_safe_slug(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 80
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn problem_type_uri(slug: &str) -> String {
    let mut normalized = String::with_capacity(slug.len());
    for b in slug.bytes() {
        let lower = b.to_ascii_lowercase();
        if lower.is_ascii_alphanumeric() || lower == b'-' {
            normalized.push(char::from(lower));
        } else if lower == b'_' || lower == b' ' {
            normalized.push('-');
        }
    }
    if normalized.is_empty() {
        "urn:luminovia:problem:error".to_owned()
    } else {
        format!("urn:luminovia:problem:{normalized}")
    }
}

fn mask_detail(status: StatusCode, candidate: &str, fallback: &str) -> String {
    if status.is_server_error() && !is_safe_slug(candidate) {
        fallback.to_owned()
    } else {
        candidate.to_owned()
    }
}

impl ApiError {
    /// Construct a slug-keyed RFC 9457 error populating `error`, `code`, and `message` extensions.
    pub fn from_slug(status: StatusCode, slug: impl Into<String>) -> Self {
        let raw = slug.into();
        let safe = mask_detail(status, &raw, "internal_error");
        Self::Code {
            status,
            slug: safe,
            title: canonical_title(status),
            request_id: None,
            headers: HeaderMap::new(),
            document_id: None,
        }
    }

    /// Construct a domain/RPC RFC 9457 error preserving SQLSTATE or `PTxxx` `code`.
    pub fn rpc(status: StatusCode, code: impl Into<String>, message: impl Into<String>) -> Self {
        let code = code.into();
        let raw_message = message.into();
        let safe_message = mask_detail(status, &raw_message, "internal_error");
        Self::Rpc {
            status,
            code,
            message: safe_message,
            title: canonical_title(status),
            details: None,
            hint: None,
            request_id: None,
            headers: HeaderMap::new(),
        }
    }

    /// Attach optional PostgREST `details` text (masked on 5xx if not a fixed slug).
    pub fn with_details(mut self, details: impl Into<String>) -> Self {
        if let Self::Rpc {
            status,
            details: slot,
            ..
        } = &mut self
        {
            let raw = details.into();
            if !status.is_server_error() || is_safe_slug(&raw) {
                *slot = Some(raw);
            }
        }
        self
    }

    /// Attach optional PostgREST `hint` text.
    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        if let Self::Rpc { hint: slot, .. } = &mut self {
            *slot = Some(hint.into());
        }
        self
    }

    /// Attach the single request sequence ID for `instance`, `request_id`, and `x-request-id`.
    pub fn with_request_id(mut self, id: u64) -> Self {
        match &mut self {
            Self::Code { request_id, .. } | Self::Rpc { request_id, .. } => {
                *request_id = Some(id);
            }
        }
        self
    }

    /// Attach one extra HTTP response header (such as `Retry-After`, `Allow`, or CORS headers).
    pub fn with_header(mut self, name: HeaderName, value: HeaderValue) -> Self {
        match &mut self {
            Self::Code { headers, .. } | Self::Rpc { headers, .. } => {
                headers.insert(name, value);
            }
        }
        self
    }

    /// Merge extra HTTP response headers onto the rendered response.
    pub fn with_headers(mut self, extra: HeaderMap) -> Self {
        let target = match &mut self {
            Self::Code { headers, .. } | Self::Rpc { headers, .. } => headers,
        };
        for (name, value) in extra {
            if let Some(name) = name {
                target.insert(name, value);
            }
        }
        self
    }

    /// Attach optional `document_id` (used by upload scan rejection responses).
    pub fn with_document_id(mut self, id: Option<&str>) -> Self {
        if let Self::Code { document_id, .. } = &mut self {
            *document_id = id.map(str::to_owned);
        }
        self
    }

    /// Return the HTTP status code associated with this error.
    pub fn status_code(&self) -> StatusCode {
        match self {
            Self::Code { status, .. } | Self::Rpc { status, .. } => *status,
        }
    }

    /// Convert this error into its serializable RFC 9457 [`ProblemDetails`] representation.
    pub fn problem_details(&self) -> ProblemDetails {
        match self {
            Self::Code {
                status,
                slug,
                title,
                request_id,
                document_id,
                ..
            } => ProblemDetails {
                problem_type: problem_type_uri(slug),
                title: (*title).to_owned(),
                status: status.as_u16(),
                detail: slug.clone(),
                instance: request_id.map(|id| format!("urn:luminovia:request:{id}")),
                error: Some(slug.clone()),
                code: Some(slug.clone()),
                message: Some(slug.clone()),
                details: None,
                hint: None,
                request_id: *request_id,
                document_id: document_id.clone(),
            },
            Self::Rpc {
                status,
                code,
                message,
                title,
                details,
                hint,
                request_id,
                ..
            } => ProblemDetails {
                problem_type: problem_type_uri(code),
                title: (*title).to_owned(),
                status: status.as_u16(),
                detail: message.clone(),
                instance: request_id.map(|id| format!("urn:luminovia:request:{id}")),
                error: Some(if message.is_empty() {
                    code.clone()
                } else {
                    message.clone()
                }),
                code: Some(code.clone()),
                message: Some(message.clone()),
                details: details.clone(),
                hint: hint.clone(),
                request_id: *request_id,
                document_id: None,
            },
        }
    }

    fn into_parts(self) -> (StatusCode, HeaderMap, Option<u64>, ProblemDetails) {
        let problem = self.problem_details();
        match self {
            Self::Code {
                status,
                headers,
                request_id,
                ..
            }
            | Self::Rpc {
                status,
                headers,
                request_id,
                ..
            } => (status, headers, request_id, problem),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, extra_headers, req_id, problem) = self.into_parts();
        let mut response = (status, Json(problem)).into_response();
        let headers = response.headers_mut();
        for (name, value) in &extra_headers {
            headers.insert(name.clone(), value.clone());
        }
        headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(PROBLEM_JSON));
        if let Some(id) = req_id {
            headers
                .entry("x-request-id")
                .or_insert_with(|| HeaderValue::from(id));
        }
        response
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_rfc9457_slug_problem_with_request_id() {
        let err = ApiError::from_slug(StatusCode::TOO_MANY_REQUESTS, "rate_limited")
            .with_request_id(42)
            .with_header(header::RETRY_AFTER, HeaderValue::from_static("60"));
        let res = err.into_response();
        assert_eq!(res.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(
            res.headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok()),
            Some(PROBLEM_JSON)
        );
        assert_eq!(
            res.headers()
                .get("x-request-id")
                .and_then(|v| v.to_str().ok()),
            Some("42")
        );
        assert_eq!(
            res.headers()
                .get(header::RETRY_AFTER)
                .and_then(|v| v.to_str().ok()),
            Some("60")
        );
    }

    #[test]
    fn masks_non_slug_5xx_details_while_preserving_safe_slugs() {
        let leaked = ApiError::from_slug(
            StatusCode::INTERNAL_SERVER_ERROR,
            "SQL password=secret at /srv/db",
        );
        assert_eq!(leaked.problem_details().detail, "internal_error");

        let safe = ApiError::from_slug(StatusCode::SERVICE_UNAVAILABLE, "portal_unavailable");
        assert_eq!(safe.problem_details().detail, "portal_unavailable");
    }
}
