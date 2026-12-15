use serde_json::Value;

/// Produce the attachment metadata accepted by the course-document storage
/// grant. The MIME allowlist prevents active content and unsafe parameters.
pub(super) fn headers(facts: &Value) -> Option<(String, String)> {
    let mime = facts
        .get("mime_type")
        .and_then(Value::as_str)
        .unwrap_or("application/octet-stream");
    if mime.chars().any(char::is_control) {
        return None;
    }
    let mime = safe_mime(mime).unwrap_or_else(|| "application/octet-stream".into());
    let raw_name = facts
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("course-resource");
    let mut filename = String::new();
    for unit in raw_name.encode_utf16().take(120) {
        let c = char::from_u32(u32::from(unit)).unwrap_or('_');
        filename.push(
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '_'
            },
        );
    }
    if filename.is_empty() || filename == "." || filename == ".." {
        return None;
    }
    Some((mime, filename))
}

fn safe_mime(value: &str) -> Option<String> {
    let mut parts = value.split(';');
    let media = parts.next()?.trim().to_ascii_lowercase();
    let allowed = matches!(
        media.as_str(),
        "application/octet-stream"
            | "application/pdf"
            | "application/zip"
            | "application/rtf"
            | "application/msword"
            | "application/vnd.ms-excel"
            | "application/vnd.ms-powerpoint"
            | "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
            | "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
            | "application/vnd.openxmlformats-officedocument.presentationml.presentation"
            | "application/vnd.oasis.opendocument.text"
            | "application/vnd.oasis.opendocument.spreadsheet"
            | "application/vnd.oasis.opendocument.presentation"
            | "image/jpeg"
            | "image/png"
            | "image/gif"
            | "image/webp"
            | "audio/mpeg"
            | "audio/ogg"
            | "audio/wav"
            | "video/mp4"
            | "video/webm"
            | "text/csv"
            | "text/plain"
    );
    if !allowed {
        return None;
    }
    let mut result = media;
    for parameter in parts {
        let (key, value) = parameter.trim().split_once('=')?;
        if !key.trim().eq_ignore_ascii_case("charset")
            || !value.trim().trim_matches('"').eq_ignore_ascii_case("utf-8")
            || !result.starts_with("text/")
        {
            return None;
        }
        if result.contains(';') {
            return None;
        }
        result.push_str("; charset=utf-8");
    }
    Some(result)
}
