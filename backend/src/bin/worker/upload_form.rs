use http_body_util::BodyExt;
use hyper::body::Incoming;
use multer::Multipart;
use serde_json::{Value, json};
use std::collections::BTreeSet;

pub(super) struct Form {
    pub bytes: Vec<u8>,
    pub name: String,
    pub mime: String,
    pub fields: Value,
}

pub(super) async fn parse(
    body: Incoming,
    content_type: &str,
    limit: usize,
) -> Result<Form, (u16, &'static str)> {
    let boundary = multer::parse_boundary(content_type).map_err(|_| (400, "invalid_request"))?;
    let stream = http_body_util::Limited::new(body, limit + 16384).into_data_stream();
    let mut multipart = Multipart::new(stream, boundary);
    let mut bytes = None;
    let mut name = None;
    let mut mime = None;
    let mut fields = Vec::<(String, Option<String>)>::new();
    let mut seen = BTreeSet::new();
    let mut total = 0usize;
    while let Some(mut field) = multipart
        .next_field()
        .await
        .map_err(|_| (400, "invalid_request"))?
    {
        let field_name = field.name().ok_or((400, "invalid_request"))?.to_owned();
        if field_name.is_empty() || field_name.len() > 128 || !seen.insert(field_name.clone()) {
            return Err((400, "invalid_request"));
        }
        if field_name == "file" {
            let file_name = field.file_name().ok_or((400, "invalid_request"))?;
            let safe = safe_name(file_name);
            if safe.is_empty() {
                return Err((400, "invalid_request"));
            }
            let declared = field
                .content_type()
                .map(|v| v.to_string())
                .unwrap_or_default();
            let mut data = Vec::new();
            while let Some(chunk) = field.chunk().await.map_err(|_| (400, "invalid_request"))? {
                total = total.checked_add(chunk.len()).ok_or((413, "file_size"))?;
                if total > limit.saturating_add(16384) {
                    return Err((413, "file_size"));
                }
                data.extend_from_slice(&chunk);
            }
            bytes = Some(data);
            name = Some(safe);
            mime = Some(declared);
        } else {
            let mut data = Vec::new();
            while let Some(chunk) = field.chunk().await.map_err(|_| (400, "invalid_request"))? {
                total = total.checked_add(chunk.len()).ok_or((413, "file_size"))?;
                if total > limit.saturating_add(16384) || data.len() + chunk.len() > 8192 {
                    return Err((413, "file_size"));
                }
                data.extend_from_slice(&chunk);
            }
            let value = String::from_utf8(data).map_err(|_| (400, "invalid_request"))?;
            fields.push((field_name, Some(value)));
        }
    }
    let bytes = bytes.ok_or((400, "invalid_request"))?;
    fields.push(("file".into(), None));
    Ok(Form {
        bytes,
        name: name.ok_or((400, "invalid_request"))?,
        mime: mime.unwrap_or_default(),
        fields: json!(fields),
    })
}

fn safe_name(input: &str) -> String {
    let base = input.rsplit(['/', '\\']).next().unwrap_or("");
    let filtered: String = base.chars().filter(|c| !c.is_control()).collect();
    let base = filtered.trim();
    if base.chars().count() <= 200 {
        return base.to_owned();
    }
    let suffix = base
        .rfind('.')
        .filter(|&i| {
            base.len() - i - 1 >= 1
                && base.len() - i - 1 <= 8
                && base[i + 1..].bytes().all(|b| b.is_ascii_alphanumeric())
        })
        .map(|i| &base[i..])
        .unwrap_or("");
    let mut out: String = base.chars().take(200 - suffix.chars().count()).collect();
    out.push_str(suffix);
    out
}
