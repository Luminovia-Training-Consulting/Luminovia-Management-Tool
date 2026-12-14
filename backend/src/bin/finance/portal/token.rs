use axum::{
    body::Body,
    http::{HeaderValue, StatusCode, header},
    response::Response,
};
use luminovia_backend::invoice_repository::InvoiceRepository;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub(super) fn credential(value: &HeaderValue) -> Option<(String, String)> {
    let value = value.to_str().ok()?;
    let token = value.strip_prefix("Bearer lvp_")?;
    let (id, secret) = token.split_once('_')?;
    if !uuid(id)
        || secret.len() != 64
        || !secret
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return None;
    }
    let digest = format!("{:x}", Sha256::digest(secret.as_bytes()));
    Some((id.to_owned(), digest))
}

pub(super) async fn execute(
    repository: InvoiceRepository,
    tenant: String,
    credential: (String, String),
    operation: String,
    body: Vec<u8>,
) -> Response {
    if !matches!(
        operation.as_str(),
        "token_planning_targets" | "token_planning_plan"
    ) {
        return error(StatusCode::BAD_REQUEST, "invalid_request");
    }
    // Keep the validated input's original JSON bytes, including decimal
    // literals, as the database token bridge receives the complete object.
    let input = match std::str::from_utf8(&body) {
        Ok(input) => input,
        Err(_) => return error(StatusCode::BAD_REQUEST, "invalid_request"),
    };
    let envelope = format!(
        "{{\"p_id\":\"{}\",\"p_secret_hash\":\"{}\",\"p_operation\":\"{}\",\"p_input\":{}}}",
        credential.0, credential.1, operation, input
    );
    let Ok(bytes) = repository
        .use_account_api_token(&tenant, envelope.as_bytes())
        .await
    else {
        return error(StatusCode::SERVICE_UNAVAILABLE, "service_unavailable");
    };
    let Ok(payload) = serde_json::from_slice::<Value>(&bytes) else {
        return error(StatusCode::BAD_GATEWAY, "upstream_unavailable");
    };
    let Some(object) = payload.as_object() else {
        return error(StatusCode::BAD_GATEWAY, "upstream_unavailable");
    };
    if let Some(code) = object.get("error") {
        let Some(code) = code
            .as_str()
            .filter(|code| super::response::valid_code(code))
        else {
            return error(StatusCode::BAD_GATEWAY, "upstream_unavailable");
        };
        let status = error_status(code);
        let mut response = json_response(status, json!({"code":code}));
        if status == StatusCode::TOO_MANY_REQUESTS {
            response
                .headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
        }
        return response;
    }
    json_response(StatusCode::OK, payload)
}

pub(super) fn uuid(value: &str) -> bool {
    value.len() == 36
        && [8, 13, 18, 23]
            .into_iter()
            .all(|index| value.as_bytes()[index] == b'-')
        && value.bytes().enumerate().all(|(index, byte)| {
            [8, 13, 18, 23].contains(&index)
                || byte.is_ascii_digit()
                || (b'a'..=b'f').contains(&byte)
        })
}

fn error_status(code: &str) -> StatusCode {
    if code.len() == 5
        && code.starts_with("PT")
        && code[2..].bytes().all(|byte| byte.is_ascii_digit())
    {
        if let Ok(status) = code[2..].parse::<u16>() {
            if (400..=599).contains(&status) {
                return StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
            }
        }
    }
    match code {
        "42501" => StatusCode::FORBIDDEN,
        "P0002" => StatusCode::NOT_FOUND,
        "40001" | "23505" => StatusCode::CONFLICT,
        _ if code.starts_with("22") || code.starts_with("23") => StatusCode::BAD_REQUEST,
        _ => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

fn error(status: StatusCode, code: &'static str) -> Response {
    json_response(status, json!({"error":code}))
}

fn json_response(status: StatusCode, value: Value) -> Response {
    let mut response = Response::new(Body::from(value.to_string()));
    *response.status_mut() = status;
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json; charset=utf-8"),
    );
    response
}
