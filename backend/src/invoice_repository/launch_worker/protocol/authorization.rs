use super::bounded;
use serde_json::{Value, json};
fn valid_hint(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}

/// Project the browser's OIDC authorization values onto the exact protocol
/// fields consumed by the one-time launch worker.
pub(super) fn project(input: &Value) -> Option<Value> {
    let body = input.as_object()?;
    if body.get("scope")?.as_str()? != "openid"
        || body.get("response_type")?.as_str()? != "id_token"
        || body.get("response_mode")?.as_str()? != "form_post"
        || body.get("prompt")?.as_str()? != "none"
    {
        return None;
    }

    let client_id = bounded(body.get("client_id")?, 255)?;
    let redirect_uri = bounded(body.get("redirect_uri")?, 1500)?;
    let login_hint = bounded(body.get("login_hint")?, 64)?;
    let lti_message_hint = bounded(body.get("lti_message_hint")?, 64)?;
    let nonce = bounded(body.get("nonce")?, 255)?;
    let state = bounded(body.get("state")?, 2048)?;
    if !valid_hint(login_hint)
        || !valid_hint(lti_message_hint)
        || !redirect_uri.starts_with("https://")
        || super::https(&input["redirect_uri"]).is_none()
    {
        return None;
    }

    Some(
        json!({"client_id":client_id,"redirect_uri":redirect_uri,"login_hint":login_hint,
        "lti_message_hint":lti_message_hint,"nonce":nonce,"state":state}),
    )
}
