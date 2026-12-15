use http_body_util::BodyExt;
use hyper::body::Incoming;
use serde_json::{Value, json};
use std::collections::BTreeMap;

const RECEIPT: &str = "Luminovia file format validation v1";
const LOGO_LIMIT: usize = 256 * 1024;
const ICON_LIMIT: usize = 1_000_000;

pub(super) async fn parse(
    body: Incoming,
    content_type: &str,
    logo: bool,
) -> Result<Value, (u16, &'static str)> {
    if logo {
        if content_type
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .eq_ignore_ascii_case("image/png")
            == false
        {
            return Err((415, "unsupported_type"));
        }
        let bytes = http_body_util::Limited::new(body, LOGO_LIMIT)
            .collect()
            .await
            .map_err(|_| (413, "file_size"))?
            .to_bytes();
        if bytes.len() > LOGO_LIMIT {
            return Err((413, "file_size"));
        }
        let verdict = luminovia_backend::invoice_repository::file_worker::validate_avatar_bytes(
            &bytes,
            LOGO_LIMIT + 1,
        );
        if verdict.is_null() {
            return Err((415, "invalid_logo"));
        }
        return Ok(json!({"p_png_hex": hex(&bytes), "p_scanner": RECEIPT}));
    }
    if !content_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .eq_ignore_ascii_case("multipart/form-data")
    {
        return Err((415, "unsupported_type"));
    }
    let boundary = multer::parse_boundary(content_type).map_err(|_| (400, "invalid_request"))?;
    let mut multipart = multer::Multipart::new(
        http_body_util::Limited::new(body, 262_144 + 2 * ICON_LIMIT + 16_384).into_data_stream(),
        boundary,
    );
    let caps = [
        ("icon_192", 262_144usize, 192usize),
        ("icon_512", ICON_LIMIT, 512),
        ("maskable_512", ICON_LIMIT, 512),
    ];
    let mut results = BTreeMap::<String, String>::new();
    let mut total = 0usize;
    while let Some(mut field) = multipart
        .next_field()
        .await
        .map_err(|_| (400, "invalid_request"))?
    {
        let name = field.name().ok_or((400, "invalid_request"))?.to_owned();
        let (_, limit, edge) = caps
            .iter()
            .find(|(n, _, _)| *n == name)
            .ok_or((400, "invalid_request"))?;
        if field.file_name().is_none() || results.contains_key(&name) {
            return Err((400, "invalid_request"));
        }
        if field.content_type().map(|v| v.to_string()).as_deref() != Some("image/png") {
            return Err((415, "unsupported_type"));
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = field.chunk().await.map_err(|_| (400, "invalid_request"))? {
            total = total.checked_add(chunk.len()).ok_or((413, "file_size"))?;
            if total > 2_262_144 + 16_384 || bytes.len() + chunk.len() > *limit {
                return Err((413, "file_size"));
            }
            bytes.extend_from_slice(&chunk);
        }
        let dimensions = luminovia_backend::invoice_repository::file_worker::validate_avatar_bytes(
            &bytes,
            limit + 1,
        );
        if dimensions.is_null() || dimensions["width"] != *edge || dimensions["height"] != *edge {
            return Err((415, "invalid_icon"));
        }
        results.insert(name, base64(&bytes));
    }
    if results.len() != 3 {
        return Err((400, "invalid_request"));
    }
    Ok(json!({
        "p_icon_192_base64": results["icon_192"],
        "p_icon_512_base64": results["icon_512"],
        "p_maskable_512_base64": results["maskable_512"],
        "p_scanners": [RECEIPT, RECEIPT, RECEIPT]
    }))
}

fn hex(bytes: &[u8]) -> String {
    const H: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push(H[(b >> 4) as usize] as char);
        s.push(H[(b & 15) as usize] as char);
    }
    s
}
fn base64(bytes: &[u8]) -> String {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    STANDARD.encode(bytes)
}
