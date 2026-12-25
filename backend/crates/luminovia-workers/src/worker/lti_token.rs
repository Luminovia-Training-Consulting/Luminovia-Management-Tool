//! Native LTI Advantage client-credentials token endpoint.
use super::{dispatch::Worker, uuid};
use axum::response::Response;
use http_body_util::BodyExt;
use hyper::{Request, body::Incoming, header::CONTENT_TYPE};
use luminovia_db::invoice_repository::launch_worker;
use serde_json::{Value, json};
use std::str;

const MAX_BODY: usize = 12_288;
const NRPS_SCOPE: &str =
    "https://purl.imsglobal.org/spec/lti-nrps/scope/contextmembership.readonly";
use luminovia_domain::lti_ags::AGS_SCOPES;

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
        FormRead::TooLarge => return super::lti_http::problem(413, "invalid_request"),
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
    let Some(plan) = launch_worker::project_protocol_value(
        "service_grant",
        &json!({"grant":grant,"assertion_type":assertion_type,"scope":raw_scope,"grades":true}),
    ) else {
        return invalid_request();
    };
    if let Some(error) = plan.get("error").and_then(Value::as_str) {
        if matches!(
            error,
            "unsupported_grant_type" | "invalid_request" | "invalid_scope"
        ) {
            return super::lti_http::problem(400, error);
        }
        return super::lti_http::problem(503, "service_unavailable");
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
        return super::lti_http::problem(503, "service_unavailable");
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
    let verified = worker
        .registration(launch_worker::Registration::Verify {
            p_assertion: assertion.to_owned(),
            p_audience: audience,
        })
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
    let scope = scopes.join(" ");
    let token = worker
        .issue(launch_worker::Issue {
            p_deployment: deployment.to_owned(),
            p_version: version as i32,
            p_assertion_id: assertion_id.to_owned(),
            p_assertion_expiry: expiry.to_owned(),
            p_scopes: scopes,
            p_token_response: true,
        })
        .await;
    let Ok(token) = token else {
        return invalid_client();
    };
    let Some(access_token) = token.get("access_token").and_then(Value::as_str) else {
        return invalid_client();
    };
    let Some(token_type) = token.get("token_type").and_then(Value::as_str) else {
        return super::lti_http::problem(503, "service_unavailable");
    };
    let Some(expires_in) = token.get("expires_in").and_then(Value::as_u64) else {
        return super::lti_http::problem(503, "service_unavailable");
    };

    if token_type != "Bearer"
        || !hex_token(access_token)
        || !(1..=300).contains(&expires_in)
        || token.get("scope").and_then(Value::as_str) != Some(scope.as_str())
    {
        return super::lti_http::problem(503, "service_unavailable");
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
    super::lti_http::problem(400, "invalid_request")
}

fn invalid_client() -> Response {
    super::lti_http::problem(400, "invalid_client")
}

fn reply(status: u16, body: Value) -> Response {
    super::lti_http::json(status, body)
}

#[cfg(test)]
mod tests {
    use super::{bounded, hex_token, once};

    #[test]
    fn required_form_fields_must_appear_exactly_once() {
        let fields = vec![("grant_type".into(), "client_credentials".into())];
        assert_eq!(once(&fields, "grant_type"), Some("client_credentials"));
        let duplicate = vec![
            ("grant_type".into(), "client_credentials".into()),
            ("grant_type".into(), "other".into()),
        ];
        assert_eq!(once(&duplicate, "grant_type"), None);
        assert_eq!(once(&fields, "scope"), None);
    }

    #[test]
    fn opaque_bearer_token_is_canonical_lowercase_hex() {
        assert!(hex_token(&"ab".repeat(32)));
        assert!(!hex_token(&"AB".repeat(32)));
        assert!(!hex_token(&"g0".repeat(32)));
        assert!(!hex_token(&"a".repeat(63)));
        assert!(bounded("assertion-id", 255));
        assert!(!bounded("bad\nvalue", 255));
    }
}
