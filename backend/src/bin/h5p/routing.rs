use axum::http::{HeaderMap, Method, StatusCode, Uri};
use percent_encoding::percent_decode_str;

/// Resolve a per-launch wildcard H5P host and an origin-form static path.
/// The returned route is decoded once; callers must match it against the
/// packaged asset inventory rather than joining it to an unchecked path.
pub(super) fn route(
    method: &Method,
    uri: &Uri,
    headers: &HeaderMap,
    suffix: &str,
) -> Result<String, StatusCode> {
    if method != Method::GET {
        return Err(StatusCode::NOT_FOUND);
    }
    let host = headers
        .get(axum::http::header::HOST)
        .and_then(|value| value.to_str().ok())
        .ok_or(StatusCode::NOT_FOUND)?;
    if uri.scheme().is_some() || uri.authority().is_some() {
        return Err(StatusCode::NOT_FOUND);
    }
    let Some(label) = host
        .strip_suffix(suffix)
        .and_then(|prefix| prefix.strip_suffix('.'))
    else {
        return Err(StatusCode::NOT_FOUND);
    };
    if !valid_uuid(label)
        || headers
            .get_all(axum::http::header::HOST)
            .iter()
            .nth(1)
            .is_some()
    {
        return Err(StatusCode::NOT_FOUND);
    }

    let path = uri.path();
    let Some(encoded) = path.strip_prefix("/h5p/") else {
        return Err(StatusCode::NOT_FOUND);
    };
    let bytes = encoded.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len()
                || !bytes[i + 1].is_ascii_hexdigit()
                || !bytes[i + 2].is_ascii_hexdigit()
            {
                return Err(StatusCode::BAD_REQUEST);
            }
            i += 3;
        } else {
            i += 1;
        }
    }
    let decoded = percent_decode_str(encoded)
        .decode_utf8()
        .map_err(|_| StatusCode::BAD_REQUEST)?;
    if decoded.starts_with('/') || decoded.contains('\\') || decoded.contains('\0') {
        return Err(StatusCode::BAD_REQUEST);
    }
    if decoded.split('/').any(|part| part == "." || part == "..") {
        return Err(StatusCode::BAD_REQUEST);
    }
    let decoded = if decoded.is_empty() {
        "index.html".to_owned()
    } else {
        decoded.into_owned()
    };
    Ok(decoded)
}

fn valid_uuid(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 36
        && [8, 13, 18, 23].into_iter().all(|i| bytes[i] == b'-')
        && bytes.iter().enumerate().all(|(i, b)| {
            [8, 13, 18, 23].contains(&i) || b.is_ascii_hexdigit() && !b.is_ascii_uppercase()
        })
}
