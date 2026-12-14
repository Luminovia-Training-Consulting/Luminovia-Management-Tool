use axum::http::{HeaderMap, HeaderName, HeaderValue};
use std::{io, path::Path, str::FromStr};

pub(super) fn headers(portal: &str) -> io::Result<HeaderMap> {
    let policy = format!(
        "default-src 'none'; script-src 'self'; connect-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; media-src 'self'; font-src 'self'; worker-src 'self'; frame-src 'self' about:; frame-ancestors 'self' {portal}; base-uri 'none'; form-action 'none'; object-src 'none'"
    );
    let mut headers = HeaderMap::new();
    for (name, value) in [
        ("Content-Security-Policy", policy.as_str()),
        ("X-Content-Type-Options", "nosniff"),
        ("Referrer-Policy", "no-referrer"),
        ("Cache-Control", "no-store"),
        (
            "Permissions-Policy",
            "camera=(), microphone=(), geolocation=(), payment=(), usb=()",
        ),
    ] {
        let name = HeaderName::from_str(name).map_err(io::Error::other)?;
        let value = HeaderValue::from_str(value).map_err(io::Error::other)?;
        headers.insert(name, value);
    }
    Ok(headers)
}

pub(super) fn mime(path: &Path) -> Option<&'static str> {
    match path.extension()?.to_str()? {
        "html" => Some("text/html; charset=utf-8"),
        "js" | "mjs" => Some("text/javascript; charset=utf-8"),
        "json" => Some("application/json"),
        "css" => Some("text/css"),
        "png" => Some("image/png"),
        "svg" => Some("image/svg+xml"),
        "jpeg" | "jpg" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "webp" => Some("image/webp"),
        "eot" => Some("font/eot"),
        "woff" => Some("font/woff"),
        "woff2" => Some("font/woff2"),
        "ttf" => Some("font/ttf"),
        "mp3" => Some("audio/mpeg"),
        "ogg" => Some("audio/ogg"),
        "wav" => Some("audio/wav"),
        _ => None,
    }
}
