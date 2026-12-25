use axum::body::Body;
use http_body_util::BodyExt;
use multer::Multipart;
use std::collections::BTreeSet;
use unicode_normalization::UnicodeNormalization;

pub(super) struct Form {
    pub bytes: Vec<u8>,
    pub name: String,
    pub mime: String,
    pub fields: Vec<(String, Option<String>)>,
}

pub(super) async fn parse(
    body: Body,
    content_type: &str,
    limit: usize,
) -> Result<Form, (u16, &'static str)> {
    let boundary = multer::parse_boundary(content_type).map_err(|_| (400, "invalid_request"))?;
    let stream = http_body_util::Limited::new(body, limit.saturating_add(16384)).into_data_stream();
    let mut multipart = Multipart::new(stream, boundary);
    let mut bytes = None;
    let mut name = None;
    let mut mime = None;
    let mut fields = Vec::<(String, Option<String>)>::new();
    let mut seen = BTreeSet::new();
    let mut metadata_size = 0usize;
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
                if chunk.len() > limit.saturating_sub(data.len()) {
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
                metadata_size = metadata_size
                    .checked_add(chunk.len())
                    .ok_or((413, "file_size"))?;
                if metadata_size > 16384 || chunk.len() > 8192usize.saturating_sub(data.len()) {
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
        fields,
    })
}

/// Match the browser's UTF-16 limit without splitting a Unicode scalar.
/// Keep an allowed extension intact so the scanner and download agree.
pub(super) fn safe_name(input: &str) -> String {
    let mut name: String = input
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .chars()
        .filter(|c| {
            !c.is_control() && !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .nfc()
        .collect();
    let trimmed = name.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    if trimmed.len() != name.len() {
        name = trimmed.to_owned();
    }
    if name.encode_utf16().take(201).count() <= 200 {
        return name;
    }
    let suffix = name
        .rsplit_once('.')
        .filter(|(_, ext)| {
            (1..=8).contains(&ext.len()) && ext.bytes().all(|b| b.is_ascii_alphanumeric())
        })
        .map(|(_, ext)| format!(".{ext}"))
        .unwrap_or_default();
    let mut remaining = 200 - suffix.len();
    let end = name
        .char_indices()
        .find_map(|(i, c)| {
            if c.len_utf16() > remaining {
                return Some(i);
            }
            remaining -= c.len_utf16();
            None
        })
        .unwrap_or(name.len());
    name.truncate(end);
    name.push_str(&suffix);
    name
}

#[cfg(test)]
mod tests {
    use super::*;
    const TYPE: &str = "multipart/form-data; boundary=example";
    fn request(extra: &str) -> Body {
        Body::from(format!(
            "--example\r\nContent-Disposition: form-data; name=\"file\"; filename=\"notes.pdf\"\r\nContent-Type: application/pdf\r\n\r\n%PDF-\r\n{extra}--example--\r\n"
        ))
    }

    #[tokio::test]
    async fn multipart_enforces_file_size_separately_from_field_overhead() {
        let form = parse(request(""), TYPE, 5).await.unwrap();
        assert_eq!(form.bytes, b"%PDF-");
        assert_eq!(form.mime, "application/pdf");
        assert_eq!(form.name, "notes.pdf");
        assert_eq!(
            parse(request(""), TYPE, 4).await.err(),
            Some((413, "file_size"))
        );
        let extra = "--example\r\nContent-Disposition: form-data; name=\"file\"; filename=\"other.pdf\"\r\n\r\nfile\r\n";
        assert_eq!(
            parse(request(extra), TYPE, 5).await.err(),
            Some((400, "invalid_request"))
        );
    }

    #[test]
    fn upload_and_download_share_normalized_bounded_names() {
        use super::super::file_download_standard::download_disposition;
        let input = "../dir\\ Cafe\u{301}\r\n (1).pdf ";
        assert_eq!(safe_name(input), "Café (1).pdf");
        assert_eq!(
            download_disposition(input),
            "attachment; filename*=UTF-8''Caf%C3%A9%20%281%29.pdf"
        );
        let name = safe_name(&format!("{}a.pdf", "🎓".repeat(120)));
        assert_eq!(name.encode_utf16().count(), 200);
        assert!(name.ends_with(".pdf"));
        assert_eq!(safe_name(&name), name);
    }

    #[test]
    fn filename_limit_counts_utf16_units_and_keeps_safe_short_extensions() {
        // Supplementary characters consume two UTF-16 units, as in the
        // legacy filename policy; a short extension survives truncation.
        let name = safe_name(&format!("{}x.tar.gz", "🎓".repeat(101)));
        // A 197-unit stem fits 98 whole emoji. Never emit a replacement character.
        assert_eq!(name, format!("{}.gz", "🎓".repeat(98)));
        assert_eq!(name.encode_utf16().count(), 199);

        let no_extension = safe_name(&format!("{}!", "é".repeat(201)));
        assert_eq!(no_extension.encode_utf16().count(), 200);
        assert!(!no_extension.ends_with("!"));
        assert_eq!(safe_name("\u{feff} lesson.txt \u{feff}"), "lesson.txt");
    }
}
