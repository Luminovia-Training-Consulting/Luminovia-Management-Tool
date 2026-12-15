use http_body_util::BodyExt;
use hyper::body::Incoming;
use luminovia_backend::invoice_repository::BrandUpload;
use std::collections::BTreeMap;

const LOGO_LIMIT: usize = 256 * 1024;
const ICON_LIMIT: usize = 1_000_000;

pub(super) async fn parse(
    body: Incoming,
    content_type: &str,
    logo: bool,
) -> Result<BrandUpload, (u16, &'static str)> {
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
        return BrandUpload::logo(bytes.to_vec()).map_err(|_| (415, "invalid_logo"));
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
        http_body_util::Limited::new(body, LOGO_LIMIT + 2 * ICON_LIMIT + 16_384).into_data_stream(),
        boundary,
    );
    let caps = [
        ("icon_192", LOGO_LIMIT),
        ("icon_512", ICON_LIMIT),
        ("maskable_512", ICON_LIMIT),
    ];
    let mut results = BTreeMap::new();
    while let Some(mut field) = multipart
        .next_field()
        .await
        .map_err(|_| (400, "invalid_request"))?
    {
        let name = field.name().ok_or((400, "invalid_request"))?.to_owned();
        let (_, limit) = caps
            .iter()
            .find(|(n, _)| *n == name)
            .ok_or((400, "invalid_request"))?;
        if field.file_name().is_none() || results.contains_key(&name) {
            return Err((400, "invalid_request"));
        }
        if field.content_type().map(|v| v.to_string()).as_deref() != Some("image/png") {
            return Err((415, "unsupported_type"));
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = field.chunk().await.map_err(|_| (400, "invalid_request"))? {
            if chunk.len() > limit.saturating_sub(bytes.len()) {
                return Err((413, "file_size"));
            }
            bytes.extend_from_slice(&chunk);
        }
        results.insert(name, bytes);
    }
    let mut take = |key: &str| results.remove(key).ok_or((400, "invalid_request"));
    BrandUpload::icons(take("icon_192")?, take("icon_512")?, take("maskable_512")?)
        .map_err(|_| (415, "invalid_icon"))
}
