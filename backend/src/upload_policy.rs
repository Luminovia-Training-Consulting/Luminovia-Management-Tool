//! Dependency-free upload format policy. Detection is performed by a trusted
//! caller and its result is kept distinct from client supplied MIME metadata.

/// Maximum accepted source size, matching the current file edge function.
pub const MAX_FILE_SIZE: usize = 100 * 1024 * 1024;

/// A MIME result produced by an independent trusted byte detector.
#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Detection {
    /// The detector recognized this MIME from bytes.
    Matched(&'static str),
    /// The detector successfully examined bytes but found no signature.
    NoMatch,
    /// Detection could not be completed.
    Error,
}

/// Optional archive-specific validation mode.
#[derive(Clone, Copy, Eq, PartialEq)]
pub enum ArchiveFormat {
    Scorm,
    H5p,
}

/// Stable policy failures, intentionally without input details.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PolicyError {
    FileSize,
    UnsupportedType,
}

/// Validate bytes, filename extension, declared MIME and an independent
/// detector result. The client MIME is only compared with the detected MIME;
/// it is never used as evidence of file content.
pub fn validate_file(
    bytes: &[u8],
    name: &str,
    declared: &str,
    detection: Detection,
    archive_format: Option<ArchiveFormat>,
) -> Result<&'static str, PolicyError> {
    if bytes.is_empty() || bytes.len() > MAX_FILE_SIZE {
        return Err(PolicyError::FileSize);
    }
    let extension = name.rsplit('.').next().unwrap_or("");
    if let Some(format) = archive_format {
        let expected = match format {
            ArchiveFormat::Scorm => "zip",
            ArchiveFormat::H5p => "h5p",
        };
        let declared_ok = matches!(
            declared,
            "" | "application/zip" | "application/x-zip-compressed" | "application/octet-stream"
        ) || (format == ArchiveFormat::H5p && declared == "application/x-h5p");
        if !extension.eq_ignore_ascii_case(expected)
            || !declared_ok
            || bytes.get(..4) != Some(&[0x50, 0x4b, 0x03, 0x04])
        {
            return Err(PolicyError::UnsupportedType);
        }
        return Ok("application/zip");
    }

    let actual = match detection {
        Detection::Matched(mime) => mime,
        Detection::NoMatch | Detection::Error if extension.eq_ignore_ascii_case("txt") => {
            validate_text(bytes)?;
            "text/plain"
        }
        Detection::NoMatch | Detection::Error => return Err(PolicyError::UnsupportedType),
    };
    if !extension_matches(actual, extension) || (!declared.is_empty() && declared != actual) {
        return Err(PolicyError::UnsupportedType);
    }
    if ["docx", "xlsx", "pptx"]
        .iter()
        .any(|office| extension.eq_ignore_ascii_case(office))
        && contains_macro_project(bytes)
    {
        return Err(PolicyError::UnsupportedType);
    }
    Ok(actual)
}

fn extension_matches(mime: &str, extension: &str) -> bool {
    match mime {
        "application/pdf" => extension.eq_ignore_ascii_case("pdf"),
        "image/png" => extension.eq_ignore_ascii_case("png"),
        "image/jpeg" => {
            extension.eq_ignore_ascii_case("jpg") || extension.eq_ignore_ascii_case("jpeg")
        }
        "image/webp" => extension.eq_ignore_ascii_case("webp"),
        "text/plain" => extension.eq_ignore_ascii_case("txt"),
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document" => {
            extension.eq_ignore_ascii_case("docx")
        }
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" => {
            extension.eq_ignore_ascii_case("xlsx")
        }
        "application/vnd.openxmlformats-officedocument.presentationml.presentation" => {
            extension.eq_ignore_ascii_case("pptx")
        }
        _ => false,
    }
}

fn validate_text(bytes: &[u8]) -> Result<(), PolicyError> {
    let text = core::str::from_utf8(bytes).map_err(|_| PolicyError::UnsupportedType)?;
    if text
        .chars()
        .any(|ch| matches!(ch as u32, 0x00..=0x08 | 0x0b..=0x0c | 0x0e..=0x1f))
    {
        return Err(PolicyError::UnsupportedType);
    }
    Ok(())
}

fn contains_macro_project(bytes: &[u8]) -> bool {
    bytes.windows(b"vbaproject.bin".len()).any(|window| {
        window
            .iter()
            .zip(b"vbaproject.bin")
            .all(|(&actual, &expected)| actual.to_ascii_lowercase() == expected)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOCX: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";

    #[test]
    fn size_and_extension_mime_matrix_are_enforced() {
        assert_eq!(
            validate_file(
                b"x",
                "a.PDF",
                "application/pdf",
                Detection::Matched("application/pdf"),
                None
            ),
            Ok("application/pdf")
        );
        assert_eq!(
            validate_file(b"", "a.txt", "", Detection::NoMatch, None),
            Err(PolicyError::FileSize)
        );
        assert_eq!(
            validate_file(
                b"x",
                "a.pdf",
                "image/png",
                Detection::Matched("application/pdf"),
                None
            ),
            Err(PolicyError::UnsupportedType)
        );
        assert_eq!(
            validate_file(b"x", "a.pdf", "", Detection::Matched("image/png"), None),
            Err(PolicyError::UnsupportedType)
        );
        assert_eq!(
            validate_file(b"x", "a.pdf", "application/pdf", Detection::Error, None),
            Err(PolicyError::UnsupportedType)
        );
    }

    #[test]
    fn text_fallback_requires_strict_utf8_and_rejects_controls() {
        assert_eq!(
            validate_file(
                "lesson\n✓".as_bytes(),
                "lesson.txt",
                "text/plain",
                Detection::NoMatch,
                None
            ),
            Ok("text/plain")
        );
        assert_eq!(
            validate_file(&[0xff], "lesson.txt", "", Detection::NoMatch, None),
            Err(PolicyError::UnsupportedType)
        );
        assert_eq!(
            validate_file(b"bad\x01text", "lesson.txt", "", Detection::NoMatch, None),
            Err(PolicyError::UnsupportedType)
        );
        assert_eq!(
            validate_file(b"x", "lesson.txt", "", Detection::Error, None),
            Ok("text/plain")
        );
        assert_eq!(
            validate_file(&[0xff], "lesson.txt", "", Detection::Error, None),
            Err(PolicyError::UnsupportedType)
        );
    }

    #[test]
    fn archives_require_allowed_extension_mime_and_zip_local_signature() {
        let bytes = [0x50, 0x4b, 0x03, 0x04, 0];
        assert_eq!(
            validate_file(
                &bytes,
                "course.zip",
                "application/octet-stream",
                Detection::Error,
                Some(ArchiveFormat::Scorm)
            ),
            Ok("application/zip")
        );
        assert_eq!(
            validate_file(
                &bytes,
                "course.h5p",
                "application/x-h5p",
                Detection::NoMatch,
                Some(ArchiveFormat::H5p)
            ),
            Ok("application/zip")
        );
        assert_eq!(
            validate_file(
                &bytes,
                "course.zip",
                "image/png",
                Detection::NoMatch,
                Some(ArchiveFormat::Scorm)
            ),
            Err(PolicyError::UnsupportedType)
        );
        assert_eq!(
            validate_file(
                b"PKxx",
                "course.zip",
                "",
                Detection::NoMatch,
                Some(ArchiveFormat::Scorm)
            ),
            Err(PolicyError::UnsupportedType)
        );
        assert_eq!(
            validate_file(
                &bytes,
                "course.h5p",
                "",
                Detection::NoMatch,
                Some(ArchiveFormat::Scorm)
            ),
            Err(PolicyError::UnsupportedType)
        );
    }

    #[test]
    fn office_macro_marker_is_ascii_case_insensitive() {
        assert_eq!(
            validate_file(
                b"PK fictional VBAPROJECT.BIN",
                "lesson.docx",
                DOCX,
                Detection::Matched(DOCX),
                None
            ),
            Err(PolicyError::UnsupportedType)
        );
        assert_eq!(
            validate_file(
                b"PK fictional vbaProject.bi",
                "lesson.docx",
                DOCX,
                Detection::Matched(DOCX),
                None
            ),
            Ok(DOCX)
        );
        assert_eq!(
            validate_file(
                b"fictional",
                "lesson.docx",
                DOCX,
                Detection::Matched(DOCX),
                None
            ),
            Ok(DOCX)
        );
    }

    #[test]
    fn extension_matching_is_ascii_case_insensitive() {
        assert_eq!(
            validate_file(b"x", "lesson.TxT", "text/plain", Detection::NoMatch, None),
            Ok("text/plain")
        );
        assert_eq!(
            validate_file(
                &[0x50, 0x4b, 0x03, 0x04],
                "course.ZIP",
                "",
                Detection::NoMatch,
                Some(ArchiveFormat::Scorm)
            ),
            Ok("application/zip")
        );
    }
}
