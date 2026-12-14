use serde_json::{Value, json};

const TOOL: &str = "https://purl.imsglobal.org/spec/lti-tool-configuration";

fn js_whitespace(c: char) -> bool {
    matches!(c,
        '\u{0009}'..='\u{000d}' | '\u{0020}' | '\u{00a0}' | '\u{1680}' |
        '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' |
        '\u{205f}' | '\u{3000}' | '\u{feff}')
}
fn object(value: &Value) -> bool {
    value.as_object().is_some()
}
fn contains(array: &Value, wanted: &str) -> bool {
    array
        .as_array()
        .is_some_and(|items| items.iter().any(|v| v.as_str() == Some(wanted)))
}
fn host(url: &reqwest::Url) -> Option<String> {
    let mut value = url.host_str()?.to_owned();
    if let Some(port) = url.port() {
        value.push(':');
        value.push_str(&port.to_string());
    }
    Some(value)
}

/// Extracts only the reviewed tool configuration fields from registration metadata.
pub(super) fn project(input: &Value) -> Option<Value> {
    if !object(input) {
        return None;
    }
    let extension = input.get(TOOL)?;
    if !object(extension)
        || super::bounded(input.get("client_name")?, 140).is_none()
        || input.get("application_type")?.as_str() != Some("web")
        || input.get("token_endpoint_auth_method")?.as_str() != Some("private_key_jwt")
        || !contains(input.get("response_types")?, "id_token")
        || !contains(input.get("grant_types")?, "implicit")
        || !contains(input.get("grant_types")?, "client_credentials")
    {
        return None;
    }
    let redirects = input.get("redirect_uris")?.as_array()?;
    if !(1..=10).contains(&redirects.len()) {
        return None;
    }
    let scopes_source = match input.get("scope") {
        None | Some(Value::Null) => "",
        Some(v) => super::bounded(v, 2048)?,
    };
    let login_value = input.get("initiate_login_uri")?;
    let jwks_value = input.get("jwks_uri")?;
    let target_value = extension.get("target_link_uri")?;
    super::https(login_value)?;
    super::https(&redirects[0])?;
    super::https(jwks_value)?;
    let target = super::https(target_value)?;
    if extension.get("domain")?.as_str() != host(&target).as_deref() {
        return None;
    }

    let mut picker_url = None;
    if let Some(messages) = extension.get("messages").filter(|v| !v.is_null()) {
        let messages = messages.as_array()?;
        if messages.len() > 15 || messages.iter().any(|v| !object(v)) {
            return None;
        }
        if let Some(message) = messages
            .iter()
            .find(|m| m.get("type").and_then(Value::as_str) == Some("LtiDeepLinkingRequest"))
        {
            let picker = message
                .get("target_link_uri")
                .filter(|v| !v.is_null())
                .unwrap_or(target_value);
            super::https(picker)?;
            picker_url = Some(picker);
        }
    }
    let title = super::bounded(input.get("client_name")?, 140)?;
    let login_raw = login_value.as_str()?;
    let redirect_raw = redirects[0].as_str()?;
    let jwks_raw = jwks_value.as_str()?;
    let target_raw = target_value.as_str()?;
    let mut seen = std::collections::HashSet::new();
    let scopes: Vec<_> = scopes_source
        .split(js_whitespace)
        .filter(|s| !s.is_empty() && seen.insert(*s))
        .collect();
    let picker = picker_url.and_then(Value::as_str);
    Some(json!({
        "title":title,
        "login":login_raw,
        "redirect":redirect_raw,
        "target":target_raw,
        "jwks":jwks_raw,
        "picker":picker,
        "scopes":scopes,
    }))
}
