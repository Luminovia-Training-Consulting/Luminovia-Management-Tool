//! Independent byte-based upload type detection.
use luminovia_backend::upload_policy::Detection;
use std::io::Cursor;

const DOCX: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";
const XLSX: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";
const PPTX: &str = "application/vnd.openxmlformats-officedocument.presentationml.presentation";

pub(super) fn detection(bytes: &[u8]) -> Detection {
    if bytes.is_empty() || bytes.len() > luminovia_backend::upload_policy::MAX_FILE_SIZE {
        return Detection::Error;
    }
    let mime = if bytes.starts_with(b"%PDF-") {
        Some("application/pdf")
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    };
    if let Some(mime) = mime {
        return Detection::Matched(mime);
    }
    if bytes.starts_with(b"PK\x03\x04") {
        return match office_mime(bytes) {
            Ok(Some(mime)) => Detection::Matched(mime),
            Ok(None) => Detection::NoMatch,
            Err(()) => Detection::Error,
        };
    }
    Detection::NoMatch
}

fn office_mime(bytes: &[u8]) -> Result<Option<&'static str>, ()> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| ())?;
    if zip.len() > 4096
        || zip.has_duplicate_names()
        || zip.has_overlapping_entries().map_err(|_| ())?
    {
        return Err(());
    }
    // Refuse ambiguous Office parts even when distinct raw ZIP names
    // are decoded to the same component by the archive reader.
    let mut names = std::collections::HashSet::with_capacity(zip.len());
    let mut content_types = false;
    let mut doc = false;
    let mut sheet = false;
    let mut deck = false;
    for i in 0..zip.len() {
        let file = zip.by_index_raw(i).map_err(|_| ())?;
        let decoded = file.name().map_err(|_| ())?;
        let name = decoded.as_ref();
        if file.encrypted()
            || file.is_symlink()
            || file.size() > 32 * 1024 * 1024
            || !safe_path(name)
            || !names.insert(name.to_owned())
        {
            return Err(());
        }
        if name.eq_ignore_ascii_case("vbaproject.bin")
            || name.to_ascii_lowercase().contains("/vbaproject.bin")
        {
            return Ok(None);
        }
        match name {
            "[Content_Types].xml" => content_types = true,
            "word/document.xml" => doc = true,
            "xl/workbook.xml" => sheet = true,
            "ppt/presentation.xml" => deck = true,
            _ => {}
        }
    }
    if !content_types {
        return Ok(None);
    }
    Ok(match (doc, sheet, deck) {
        (true, false, false) => Some(DOCX),
        (false, true, false) => Some(XLSX),
        (false, false, true) => Some(PPTX),
        _ => None,
    })
}

fn safe_path(path: &str) -> bool {
    let path = path.strip_suffix('/').unwrap_or(path);
    !path.contains(['\\', '\0']) && path.split('/').all(|p| !matches!(p, "" | ".." | "."))
}
