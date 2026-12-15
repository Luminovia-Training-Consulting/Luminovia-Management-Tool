//! Pure projections for the authenticated launch socket. Invalid input is
//! distinct from a valid empty selection, which cancels resource selection.
use serde_json::{Value, json};
mod authorization;
mod grant;
mod registration;
mod selection;

fn bounded(value: &Value, max: usize) -> Option<&str> {
    let text = value.as_str()?;
    (!text.is_empty()
        && text.encode_utf16().count() <= max
        && !text.bytes().any(|b| b < 32 || b == 127))
    .then_some(text)
}
fn https(value: &Value) -> Option<reqwest::Url> {
    let text = bounded(value, 1500)?;
    if text
        .chars()
        .any(|c| c.is_whitespace() || matches!(c, '\\' | '\u{feff}'))
    {
        return None;
    }
    let url = reqwest::Url::parse(text).ok()?;
    (url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none_or(str::is_empty))
    .then_some(url)
}
/// Accept only public form metadata. The signed client assertion is verified
/// by the gateway and never belongs in this projection.
fn service_grant(input: &Value) -> Option<Value> {
    if input.as_object()?.len() != 4 {
        return None;
    }
    if input["grant"] != "client_credentials" {
        return Some(json!({"error": "unsupported_grant_type"}));
    }
    if input["assertion_type"] != "urn:ietf:params:oauth:client-assertion-type:jwt-bearer" {
        return Some(json!({"error": "invalid_request"}));
    }
    let grades = input["grades"].as_bool()?;
    let raw = input["scope"].as_str()?;
    let requested =
        raw.trim_matches(|c: char| c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}'));
    let mut scopes = Vec::new();
    for scope in requested.split(' ').filter(|s| !s.is_empty()) {
        if !super::allowed(scope, true, grades) {
            return Some(json!({"error": "invalid_scope"}));
        }
        if !scopes.contains(&scope) {
            scopes.push(scope);
        }
    }
    if scopes.is_empty() {
        return Some(json!({"error": "invalid_scope"}));
    }
    Some(json!({"scopes": scopes}))
}

pub fn project_protocol(body: &[u8]) -> Value {
    let Ok(payload) = serde_json::from_slice::<Value>(body) else {
        return Value::Null;
    };
    let Some(input) = payload.get("input") else {
        return Value::Null;
    };
    project_protocol_value(payload["kind"].as_str().unwrap_or_default(), input)
        .map_or(Value::Null, |value| json!({"value":value}))
}

/// Direct typed projection for the native HTTP adapter; the byte wrapper above
/// remains the compatibility boundary for existing worker IPC callers.
pub fn project_protocol_value(kind: &str, input: &Value) -> Option<Value> {
    match kind {
        "service_grant" => service_grant(input),
        "deep_link_response" => selection::response(input),
        "selection" => selection::project(input),
        "registration" => registration::project(input),
        "discovery" => registration::discovery(input),
        "authorization" => authorization::project(input),
        "grant" => grant::project(input),
        _ => None,
    }
}
