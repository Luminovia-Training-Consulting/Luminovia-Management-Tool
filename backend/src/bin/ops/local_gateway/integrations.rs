//! Native local handlers for `/functions/v1/company-integration*` and `/functions/v1/learning-lti/*`.

use super::{GatewayState, json_response, single_header};
use axum::{
    body::Body,
    http::{HeaderMap, HeaderValue, Request, Response, StatusCode, header},
};
use http_body_util::{BodyExt, Limited};
use hyper::body::Incoming;
use luminovia_backend::invoice_repository::{integration_worker, launch_worker};
use serde_json::{Value, json};
use std::sync::Arc;

const COMPANY_MAX_BODY: usize = 512;
const COMPANY_BASE: &str = "/functions/v1/company-integration";

pub async fn handle_company(
    state: Arc<GatewayState>,
    request: Request<Incoming>,
) -> Response<Body> {
    let method = request.method().as_str().to_owned();
    let path = request.uri().path().to_owned();
    if !matches!(
        path.strip_prefix(COMPANY_BASE),
        Some("" | "/participation" | "/enrolments")
    ) {
        return json_response(
            StatusCode::NOT_FOUND,
            &json!({"error": "not_found"}),
            HeaderMap::new(),
        );
    }

    let headers = request.headers();
    let origin = headers.contains_key(header::ORIGIN);
    let authorization = single_header(headers, header::AUTHORIZATION.as_str())
        .unwrap_or_default()
        .to_owned();
    let content_type = single_header(headers, header::CONTENT_TYPE.as_str())
        .unwrap_or_default()
        .to_owned();
    let search = request
        .uri()
        .query()
        .map_or_else(String::new, |q| format!("?{q}"));

    let body = if method == "POST" {
        match Limited::new(request.into_body(), COMPANY_MAX_BODY)
            .collect()
            .await
        {
            Ok(c) => String::from_utf8(c.to_bytes().to_vec()).ok(),
            Err(_) => None,
        }
    } else {
        None
    };

    let envelope = integration_worker::http::Envelope {
        method,
        path,
        origin,
        authorization,
        search,
        content_type,
        body,
    };

    let prepared = match integration_worker::http::prepare(envelope) {
        Ok(p) => p,
        Err(reply) => return company_reply(reply),
    };
    let (rpc, args) = match prepared.command() {
        integration_worker::http::PreparedCommand::Courses { limit, after } => (
            "integration_course_index",
            json!({
                "p_id": prepared.credential_id(),
                "p_secret_hash": prepared.credential_hash(),
                "p_limit": limit,
                "p_after": after,
            }),
        ),
        integration_worker::http::PreparedCommand::Enrol {
            course,
            participant,
        } => (
            "integration_course_operation",
            json!({
                "p_id": prepared.credential_id(),
                "p_secret_hash": prepared.credential_hash(),
                "p_action": "enrol",
                "p_course_id": course,
                "p_participant_id": participant,
            }),
        ),
        integration_worker::http::PreparedCommand::Report { course } => (
            "integration_course_operation",
            json!({
                "p_id": prepared.credential_id(),
                "p_secret_hash": prepared.credential_hash(),
                "p_action": "report",
                "p_course_id": course,
                "p_participant_id": Value::Null,
            }),
        ),
    };
    let Ok(val) = state.service_rpc_ok(rpc, &args).await else {
        return json_response(
            StatusCode::SERVICE_UNAVAILABLE,
            &json!({"error": "integration_unavailable"}),
            HeaderMap::new(),
        );
    };
    company_reply(prepared.map_rpc_result(val))
}

fn company_reply(data: Value) -> Response<Body> {
    let status = data["status"]
        .as_u64()
        .and_then(|v| u16::try_from(v).ok())
        .and_then(|n| StatusCode::from_u16(n).ok())
        .filter(|s| s.is_client_error() || s.is_server_error() || *s == StatusCode::OK);
    let Some(status) = status else {
        return json_response(
            StatusCode::SERVICE_UNAVAILABLE,
            &json!({"error": "integration_unavailable"}),
            HeaderMap::new(),
        );
    };
    if !data["body"].is_object() {
        return json_response(
            StatusCode::SERVICE_UNAVAILABLE,
            &json!({"error": "integration_unavailable"}),
            HeaderMap::new(),
        );
    }
    let mut headers = HeaderMap::new();
    if status == StatusCode::METHOD_NOT_ALLOWED {
        match data["allow"].as_str() {
            Some("POST") => {
                headers.insert(header::ALLOW, HeaderValue::from_static("POST"));
            }
            Some("GET") => {
                headers.insert(header::ALLOW, HeaderValue::from_static("GET"));
            }
            _ => {
                return json_response(
                    StatusCode::SERVICE_UNAVAILABLE,
                    &json!({"error": "integration_unavailable"}),
                    HeaderMap::new(),
                );
            }
        }
    }
    if status == StatusCode::TOO_MANY_REQUESTS && data["retry_after"] == "60" {
        headers.insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
    }
    let mut resp = json_response(status, &data["body"], headers);
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    resp
}

pub async fn handle_lti(state: Arc<GatewayState>, request: Request<Incoming>) -> Response<Body> {
    let path = request.uri().path().to_owned();
    let method = request.method().as_str().to_owned();
    let headers = request.headers().clone();
    let sub = path
        .strip_prefix("/functions/v1/learning-lti/")
        .unwrap_or("");

    if method == "POST" && sub == "token" {
        let ct = single_header(&headers, header::CONTENT_TYPE.as_str())
            .unwrap_or("")
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        if ct != "application/x-www-form-urlencoded" {
            return json_response(
                StatusCode::BAD_REQUEST,
                &json!({"error": "invalid_request"}),
                HeaderMap::new(),
            );
        }
        let Ok(collected) = Limited::new(request.into_body(), 12_288).collect().await else {
            return json_response(
                StatusCode::BAD_REQUEST,
                &json!({"error": "invalid_request"}),
                HeaderMap::new(),
            );
        };
        let bytes = collected.to_bytes();
        let fields: Vec<(String, String)> = form_urlencoded::parse(&bytes).into_owned().collect();
        let once = |k: &str| {
            let mut it = fields
                .iter()
                .filter(|(fk, _)| fk == k)
                .map(|(_, fv)| fv.as_str());
            let first = it.next()?;
            it.next().is_none().then_some(first)
        };
        let (Some(grant), Some(assertion_type), Some(assertion), Some(raw_scope)) = (
            once("grant_type"),
            once("client_assertion_type"),
            once("client_assertion"),
            once("scope"),
        ) else {
            return json_response(
                StatusCode::BAD_REQUEST,
                &json!({"error": "invalid_request"}),
                HeaderMap::new(),
            );
        };
        let Some(plan) = launch_worker::project_protocol_value(
            "service_grant",
            &json!({"grant": grant, "assertion_type": assertion_type, "scope": raw_scope, "grades": true}),
        ) else {
            return json_response(
                StatusCode::BAD_REQUEST,
                &json!({"error": "invalid_request"}),
                HeaderMap::new(),
            );
        };
        if let Some(err) = plan.get("error").and_then(Value::as_str) {
            return json_response(
                StatusCode::BAD_REQUEST,
                &json!({"error": err}),
                HeaderMap::new(),
            );
        }
        let _ = (assertion, plan, &state);
        return json_response(
            StatusCode::SERVICE_UNAVAILABLE,
            &json!({"error": "lti_not_configured"}),
            HeaderMap::new(),
        );
    }

    if path == "/functions/v1/learning-lti" || path == "/functions/v1/learning-lti/jwks" {
        return json_response(
            StatusCode::SERVICE_UNAVAILABLE,
            &json!({"error": "lti_not_configured"}),
            HeaderMap::new(),
        );
    }

    json_response(
        StatusCode::NOT_FOUND,
        &json!({"error": "not_found"}),
        HeaderMap::new(),
    )
}
