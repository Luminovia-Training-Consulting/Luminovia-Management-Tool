use super::dispatch::Worker;
use axum::{
    http::{HeaderValue, header},
    response::Response,
};
use http_body_util::{BodyExt, Limited};
use hyper::{Request, body::Incoming};
use serde_json::{Value, json};

fn response(status: u16, body: Value) -> Response {
    super::lti_http::json(status, body)
}

fn invalid_client() -> Response {
    response(400, json!({"error":"invalid_client_metadata"}))
}

pub(super) fn valid_base(base: &str, issuer: &str, origin: &str) -> bool {
    let (Ok(base), Ok(issuer)) = (reqwest::Url::parse(base), reqwest::Url::parse(issuer)) else {
        return false;
    };
    base.scheme() == "https"
        && issuer.scheme() == "https"
        && base.query().is_none()
        && base.fragment().is_none()
        && issuer.query().is_none()
        && base.origin() == issuer.origin()
        && base.origin().ascii_serialization() == origin
        && base
            .path()
            .starts_with(&format!("{}/", issuer.path().trim_end_matches('/')))
}

pub(super) async fn handle(
    worker: &Worker,
    base: &str,
    issuer: &str,
    origin: &str,
    request: Request<Incoming>,
) -> Response {
    if !valid_base(base, issuer, origin) {
        return response(503, json!({"error":"temporarily_unavailable"}));
    }
    let path = request.uri().path();
    if path == "/functions/v1/learning-lti/registration/configuration" && request.method() == "GET"
    {
        let body = match serde_json::to_vec(
            &json!({"kind":"discovery","input":{"issuer":issuer,"base":base}}),
        ) {
            Ok(body) => body,
            Err(_) => return response(503, json!({"error":"temporarily_unavailable"})),
        };
        return match worker.call("project_lti_protocol", &body).await {
            Ok(result) => result
                .get("value")
                .cloned()
                .map(|value| response(200, value))
                .unwrap_or_else(|| response(503, json!({"error":"temporarily_unavailable"}))),
            Err(_) => response(503, json!({"error":"temporarily_unavailable"})),
        };
    }
    if path != "/functions/v1/learning-lti/registration" || request.method() != "POST" {
        return response(404, json!({"error":"not_found"}));
    }
    let token = super::lti_http::token(request.headers()).map(str::to_owned);
    let Some(token) = token else {
        let mut response = response(401, json!({"error":"invalid_token"}));
        response
            .headers_mut()
            .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
        return response;
    };
    let content_type = request
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .map(str::trim)
        .unwrap_or_default();
    if !content_type.eq_ignore_ascii_case("application/json") {
        return invalid_client();
    }
    let bytes = match Limited::new(request.into_body(), 16_385).collect().await {
        Ok(body) => body.to_bytes(),
        Err(_) => return response(413, json!({"error":"invalid_client_metadata"})),
    };
    if bytes.len() > 16_384 {
        return response(413, json!({"error":"invalid_client_metadata"}));
    }
    let metadata: Value = match serde_json::from_slice::<Value>(&bytes) {
        Ok(value) if value.is_object() => value,
        _ => return invalid_client(),
    };
    let projection = json!({"kind":"registration","input":metadata});
    let projected = match serde_json::to_vec(&projection) {
        Ok(body) => body,
        Err(_) => return invalid_client(),
    };
    let tool = match worker.call("project_lti_protocol", &projected).await {
        Ok(value) => match value.get("value") {
            Some(value) if value.is_object() => value.clone(),
            _ => return invalid_client(),
        },
        Err(code) if code.starts_with("22") || code == "23514" => return invalid_client(),
        Err(_) => return response(503, json!({"error":"temporarily_unavailable"})),
    };
    let completion = json!({"p_token":token,"p_input":tool,"p_response":true});
    let completion = match serde_json::to_vec(&completion) {
        Ok(body) => body,
        Err(_) => return invalid_client(),
    };
    match worker
        .call("lti_complete_dynamic_registration", &completion)
        .await
    {
        Ok(result) if result.is_object() => {
            let reply = &result["response"];
            let configuration = &reply["https://purl.imsglobal.org/spec/lti-tool-configuration"];
            let scopes = result["scopes"]
                .as_array()
                .and_then(|v| v.iter().map(Value::as_str).collect::<Option<Vec<_>>>());
            if !reply["client_id"].is_string()
                || reply["client_id"] != result["client_id"]
                || !configuration["deployment_id"].is_string()
                || configuration["deployment_id"] != result["id"]
                || configuration["target_link_uri"] != tool["target"]
                || !scopes.is_some_and(|s| reply["scope"] == s.join(" "))
            {
                return response(503, json!({"error":"temporarily_unavailable"}));
            }
            response(201, reply.clone())
        }
        _ => invalid_client(),
    }
}
