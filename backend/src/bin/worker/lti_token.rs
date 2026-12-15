//! Native LTI Advantage client-credentials token endpoint.
use super::{dispatch::Worker, lti_http::uuid};
use axum::response::Response;
use http_body_util::BodyExt;
use hyper::{Request, body::Incoming, header::CONTENT_TYPE};
use serde_json::{Value, json};
use std::str;

const MAX_BODY: usize = 12_288;
const NRPS_SCOPE: &str =
    "https://purl.imsglobal.org/spec/lti-nrps/scope/contextmembership.readonly";
use luminovia_backend::lti_ags::AGS_SCOPES;

enum FormRead {
    Body(Vec<u8>),
    TooLarge,
    Invalid,
}

/// Handle only the public Advantage `/token` route. Tool assertions are
/// verified by the launch worker against the current registered public key.
pub(super) async fn handle(worker: &Worker, base: &str, request: Request<Incoming>) -> Response {
    let content_type = {
        let mut values = request.headers().get_all(CONTENT_TYPE).iter();
        let Some(value) = values.next() else {
            return invalid_request();
        };
        if values.next().is_some() {
            return invalid_request();
        }
        let Ok(value) = value.to_str() else {
            return invalid_request();
        };
        value
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase()
    };
    if content_type != "application/x-www-form-urlencoded" {
        return invalid_request();
    }
    let bytes = match read_body(request.into_body()).await {
        FormRead::Body(bytes) => bytes,
        FormRead::TooLarge => return reply(413, json!({"error":"invalid_request"})),
        FormRead::Invalid => return invalid_request(),
    };
    if str::from_utf8(&bytes).is_err() {
        return invalid_request();
    }
    let fields = form_urlencoded::parse(&bytes)
        .into_owned()
        .collect::<Vec<_>>();
    let Some(grant) = once(&fields, "grant_type") else {
        return invalid_request();
    };
    let Some(assertion_type) = once(&fields, "client_assertion_type") else {
        return invalid_request();
    };
    let Some(assertion) = once(&fields, "client_assertion") else {
        return invalid_request();
    };
    let Some(raw_scope) = once(&fields, "scope") else {
        return invalid_request();
    };

    // The form, assertion and request headers do not enter this projection.
    let plan_request = json!({
        "kind":"service_grant",
        "input":{
            "grant":grant,
            "assertion_type":assertion_type,
            "scope":raw_scope,
            "grades":true
        }
    });
    let plan = match call(worker, "project_lti_protocol", &plan_request).await {
        Ok(value) => value,
        Err(()) => return reply(503, json!({"error":"service_unavailable"})),
    };
    let Some(plan) = plan.get("value") else {
        return invalid_request();
    };
    if let Some(error) = plan.get("error").and_then(Value::as_str) {
        if matches!(
            error,
            "unsupported_grant_type" | "invalid_request" | "invalid_scope"
        ) {
            return reply(400, json!({"error":error}));
        }
        return reply(503, json!({"error":"service_unavailable"}));
    }
    let Some(scopes) = plan.get("scopes").and_then(Value::as_array) else {
        return invalid_request();
    };
    if !(1..=5).contains(&scopes.len())
        || scopes.iter().any(|scope| {
            !scope
                .as_str()
                .is_some_and(|scope| scope == NRPS_SCOPE || AGS_SCOPES.contains(&scope))
        })
    {
        return reply(503, json!({"error":"service_unavailable"}));
    }
    let scopes = scopes
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect::<Vec<_>>();
    if !bounded(assertion, 8192) {
        return invalid_client();
    }
    let audience = format!("{base}/token");
    let verified = call(
        worker,
        "lti_service_registration",
        &json!({"p_assertion":assertion,"p_audience":audience}),
    )
    .await;
    let Ok(verified) = verified else {
        return invalid_client();
    };
    let (Some(registration), Some(claims), Some(expiry)) = (
        verified.get("registration").and_then(Value::as_object),
        verified.get("claims").and_then(Value::as_object),
        verified.get("expiresAt").and_then(Value::as_str),
    ) else {
        return invalid_client();
    };
    let (Some(deployment), Some(version), Some(issuer), Some(subject), Some(assertion_id)) = (
        registration.get("id").and_then(Value::as_str),
        registration.get("version").and_then(Value::as_i64),
        claims.get("iss").and_then(Value::as_str),
        claims.get("sub").and_then(Value::as_str),
        claims.get("jti").and_then(Value::as_str),
    ) else {
        return invalid_client();
    };
    if !uuid(deployment)
        || !(0..=i32::MAX as i64).contains(&version)
        || issuer != subject
        || !bounded(assertion_id, 255)
        || expiry.is_empty()
    {
        return invalid_client();
    }
    let token = call(
        worker,
        "lti_issue_service_token",
        &json!({
            "p_deployment":deployment,
            "p_version":version,
            "p_assertion_id":assertion_id,
            "p_assertion_expiry":expiry,
            "p_scopes":scopes,
            "p_token_response":true
        }),
    )
    .await;
    let Ok(token) = token else {
        return invalid_client();
    };
    let Some(access_token) = token.get("access_token").and_then(Value::as_str) else {
        return invalid_client();
    };
    let Some(token_type) = token.get("token_type").and_then(Value::as_str) else {
        return reply(503, json!({"error":"service_unavailable"}));
    };
    let Some(expires_in) = token.get("expires_in").and_then(Value::as_u64) else {
        return reply(503, json!({"error":"service_unavailable"}));
    };
    let scope = scopes.join(" ");
    if token_type != "Bearer"
        || !hex_token(access_token)
        || !(1..=300).contains(&expires_in)
        || token.get("scope").and_then(Value::as_str) != Some(scope.as_str())
    {
        return reply(503, json!({"error":"service_unavailable"}));
    }
    reply(
        200,
        json!({
            "access_token":access_token,
            "token_type":token_type,
            "expires_in":expires_in,
            "scope":scope
        }),
    )
}

async fn call(worker: &Worker, name: &str, body: &Value) -> Result<Value, ()> {
    let bytes = serde_json::to_vec(body).map_err(|_| ())?;
    worker.call(name, &bytes).await.map_err(|_| ())
}

async fn read_body(mut body: Incoming) -> FormRead {
    let mut bytes = Vec::new();
    while let Some(frame) = body.frame().await {
        let Ok(frame) = frame else {
            return FormRead::Invalid;
        };
        if let Some(data) = frame.data_ref() {
            if bytes.len().saturating_add(data.len()) > MAX_BODY {
                return FormRead::TooLarge;
            }
            bytes.extend_from_slice(data);
        }
    }
    FormRead::Body(bytes)
}

fn once<'a>(fields: &'a [(String, String)], name: &str) -> Option<&'a str> {
    let mut values = fields
        .iter()
        .filter(|(key, _)| key == name)
        .map(|(_, value)| value.as_str());
    let value = values.next()?;
    values.next().is_none().then_some(value)
}

fn bounded(value: &str, limit: usize) -> bool {
    !value.is_empty()
        && value.encode_utf16().count() <= limit
        && !value.bytes().any(|byte| byte < 32 || byte == 127)
}

fn hex_token(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn invalid_request() -> Response {
    reply(400, json!({"error":"invalid_request"}))
}

fn invalid_client() -> Response {
    reply(400, json!({"error":"invalid_client"}))
}

fn reply(status: u16, body: Value) -> Response {
    super::lti_http::json(status, body)
}
