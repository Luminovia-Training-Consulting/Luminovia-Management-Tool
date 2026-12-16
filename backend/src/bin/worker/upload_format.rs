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

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn office_zip(part: &str, extra: Option<(&str, &[u8])>) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut out);
            let options = zip::write::SimpleFileOptions::default();
            for (name, data) in [
                ("[Content_Types].xml", b"fictional".as_slice()),
                (part, b"lesson".as_slice()),
            ] {
                zip.start_file(name, options).unwrap();
                zip.write_all(data).unwrap();
            }
            if let Some((name, data)) = extra {
                zip.start_file(name, options).unwrap();
                zip.write_all(data).unwrap();
            }
            zip.finish().unwrap();
        }
        out.into_inner()
    }

    #[test]
    fn detects_signatures_from_bytes_and_rejects_empty_or_oversized_input() {
        assert_eq!(
            detection(b"%PDF-1.7"),
            Detection::Matched("application/pdf")
        );
        assert_eq!(
            detection(b"\x89PNG\r\n\x1a\n"),
            Detection::Matched("image/png")
        );
        assert_eq!(
            detection(&[0xff, 0xd8, 0xff]),
            Detection::Matched("image/jpeg")
        );
        assert_eq!(detection(b"RIFF1234WEBP"), Detection::Matched("image/webp"));
        assert_eq!(detection(b""), Detection::Error);
        assert_eq!(
            detection(&vec![
                0;
                luminovia_backend::upload_policy::MAX_FILE_SIZE + 1
            ]),
            Detection::Error
        );
        assert_eq!(detection(b"arbitrary"), Detection::NoMatch);
    }

    #[test]
    fn safe_path_rejects_traversal_and_separator_aliases() {
        assert!(safe_path("word/document.xml"));
        assert!(!safe_path("../word.xml"));
        assert!(!safe_path("word//document.xml"));
        assert!(!safe_path("word\\document.xml"));
        assert!(!safe_path("word/./document.xml"));
    }

    #[test]
    fn real_office_archives_are_detected_and_vba_parts_are_blocked_by_policy() {
        use luminovia_backend::upload_policy::validate_file;
        for (ext, part, mime) in [
            ("docx", "word/document.xml", DOCX),
            ("xlsx", "xl/workbook.xml", XLSX),
            ("pptx", "ppt/presentation.xml", PPTX),
        ] {
            let good = office_zip(part, None);
            assert_eq!(detection(&good), Detection::Matched(mime));
            assert_eq!(
                validate_file(
                    &good,
                    &format!("fictional.{ext}"),
                    mime,
                    detection(&good),
                    None
                ),
                Ok(mime)
            );
            let macro_zip = office_zip(part, Some(("attachments/VbApRoJeCt.BiN", b"fictional")));
            assert_eq!(detection(&macro_zip), Detection::NoMatch);
            assert_eq!(
                validate_file(
                    &macro_zip,
                    &format!("fictional.{ext}"),
                    mime,
                    detection(&macro_zip),
                    None
                ),
                Err(luminovia_backend::upload_policy::PolicyError::UnsupportedType)
            );
        }
        let doc = office_zip("word/document.xml", None);
        assert_eq!(
            validate_file(&doc, "fictional.xlsx", DOCX, detection(&doc), None),
            Err(luminovia_backend::upload_policy::PolicyError::UnsupportedType)
        );
    }
}
