use regex::Regex;
use serde_json::Value;

fn mime_type(mime: &str, wanted: &str) -> bool {
    mime.split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .eq_ignore_ascii_case(wanted)
}

pub fn frontend(mime: &str, body: &[u8]) -> Option<String> {
    if !mime_type(mime, "text/html") || body.len() > 64 * 1024 {
        return None;
    }
    let html = std::str::from_utf8(body).ok()?;
    if !Regex::new(r#"(?i)<div\s+id=["']root["'][^>]*>"#)
        .ok()?
        .is_match(html)
        || !Regex::new(r"(?i)<title>\s*Luminovia Portal\s*</title>")
            .ok()?
            .is_match(html)
    {
        return None;
    }
    let scripts = Regex::new(r"(?i)<script\b[^>]*>").ok()?;
    let module = Regex::new(r#"(?i)\stype\s*=\s*["']module["']"#).ok()?;
    let src =
        Regex::new(r#"(?i:\ssrc)\s*=\s*["'](/assets/[A-Za-z0-9_-][A-Za-z0-9_.-]{0,150}\.js)["']"#)
            .ok()?;
    scripts
        .find_iter(html)
        .map(|m| m.as_str())
        .filter(|tag| module.is_match(tag))
        .find_map(|tag| src.captures(tag).map(|c| c[1].to_owned()))
}
pub fn jwks(mime: &str, body: &[u8]) -> bool {
    if !mime_type(mime, "application/json") && !mime_type(mime, "application/jwk-set+json")
        || body.len() > 64 * 1024
    {
        return false;
    }
    let Ok(value) = serde_json::from_slice::<Value>(body) else {
        return false;
    };
    let Some(keys) = value.get("keys").and_then(Value::as_array) else {
        return false;
    };
    !keys.is_empty()
        && keys.iter().all(|key| {
            let Some(obj) = key.as_object() else {
                return false;
            };
            if ["d", "k", "p", "q", "dp", "dq", "qi", "oth"]
                .iter()
                .any(|k| obj.contains_key(*k))
            {
                return false;
            }
            let text = |k: &str| {
                obj.get(k)
                    .and_then(Value::as_str)
                    .is_some_and(|s| !s.is_empty())
            };
            match obj.get("kty").and_then(Value::as_str) {
                Some("EC") => text("x") && text("y"),
                Some("RSA") => text("n") && text("e"),
                Some("OKP") => text("x"),
                _ => false,
            }
        })
}

pub fn javascript(mime: &str) -> bool {
    let m = mime
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    matches!(
        m.as_str(),
        "application/javascript" | "text/javascript" | "application/ecmascript" | "text/ecmascript"
    )
}
