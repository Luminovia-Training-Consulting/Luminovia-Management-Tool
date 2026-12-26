//! Pure RFC 9110 §14.1.2 single byte-range parsing and streamable media MIME checks.

/// Validated inclusive HTTP byte range (`start..=end`) over a representation of `total` bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ByteRange {
    pub start: u64,
    pub end: u64,
    pub total: u64,
}

impl ByteRange {
    /// Returns the number of bytes covered by this inclusive byte range.
    pub fn len(&self) -> u64 {
        if self.end < self.start || self.total == 0 {
            0
        } else {
            (self.end - self.start).saturating_add(1)
        }
    }

    /// Returns whether this byte range covers zero bytes.
    pub fn is_empty(&self) -> bool {
        self.end < self.start || self.total == 0
    }

    /// Formats the RFC 9110 `Content-Range` response header value.
    pub fn content_range_header(&self) -> String {
        format!("bytes {}-{}/{}", self.start, self.end, self.total)
    }
}

/// Error returned when parsing or resolving an HTTP `Range` header.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RangeError {
    #[error("invalid HTTP Range header syntax")]
    InvalidSyntax,
    #[error("requested byte range is not satisfiable for total length {total}")]
    Unsatisfiable { total: u64 },
}

/// Parses a single strict `bytes=` range header against a resource of `total` bytes.
///
/// Supports `bytes=start-end`, `bytes=start-`, and `bytes=-suffix`. Rejects
/// non-`bytes=` units, multi-range headers, empty `bytes=-`, leading `+` or
/// whitespace tricks, `start > end`, `total == 0`, and `start >= total`.
/// Clamps `end` to `total - 1` when the requested end exceeds the resource length.
pub fn parse_single_byte_range(header: &str, total: u64) -> Result<ByteRange, RangeError> {
    let spec = header
        .strip_prefix("bytes=")
        .ok_or(RangeError::InvalidSyntax)?;
    parse_byte_range_spec(spec, total)
}

/// Parses a single RFC 9110 §14.1.2 `Range` header value against `total` bytes,
/// trimming optional surrounding HTTP whitespace (`SP` / `HTAB`) and matching
/// the `bytes` range unit case-insensitively.
pub fn parse_single_byte_range_rfc9110(header: &str, total: u64) -> Result<ByteRange, RangeError> {
    let trimmed = header.trim_matches([' ', '\t']);
    let Some((unit, spec)) = trimmed.split_once('=') else {
        return Err(RangeError::InvalidSyntax);
    };
    if !unit.eq_ignore_ascii_case("bytes") {
        return Err(RangeError::InvalidSyntax);
    }
    parse_byte_range_spec(spec, total)
}

fn parse_byte_range_spec(spec: &str, total: u64) -> Result<ByteRange, RangeError> {
    if spec.contains(',') {
        return Err(RangeError::InvalidSyntax);
    }

    let (start_str, end_str) = spec.split_once('-').ok_or(RangeError::InvalidSyntax)?;
    if end_str.contains('-') {
        return Err(RangeError::InvalidSyntax);
    }

    let (start, end) = match (start_str.is_empty(), end_str.is_empty()) {
        (true, true) => return Err(RangeError::InvalidSyntax),
        (true, false) => {
            let suffix = parse_range_uint(end_str)?;
            if suffix == 0 || total == 0 {
                return Err(RangeError::Unsatisfiable { total });
            }
            let start = total.saturating_sub(suffix);
            (start, total - 1)
        }
        (false, true) => {
            let start = parse_range_uint(start_str)?;
            if total == 0 || start >= total {
                return Err(RangeError::Unsatisfiable { total });
            }
            (start, total - 1)
        }
        (false, false) => {
            let start = parse_range_uint(start_str)?;
            let raw_end = parse_range_uint(end_str)?;
            if start > raw_end {
                return Err(RangeError::InvalidSyntax);
            }
            if total == 0 || start >= total {
                return Err(RangeError::Unsatisfiable { total });
            }
            (start, raw_end.min(total - 1))
        }
    };

    Ok(ByteRange { start, end, total })
}

/// Returns whether a MIME type (ignoring `; parameters`, case-insensitively)
/// identifies streamable audio or video media suitable for byte-range delivery.
pub fn is_streamable_media_mime(mime: &str) -> bool {
    let base = mime.split(';').next().unwrap_or("").trim();
    if base.eq_ignore_ascii_case("video/mp4")
        || base.eq_ignore_ascii_case("video/webm")
        || base.eq_ignore_ascii_case("video/ogg")
    {
        return true;
    }

    let Some((kind, subtype)) = base.split_once('/') else {
        return false;
    };
    kind.eq_ignore_ascii_case("audio")
        && !subtype.is_empty()
        && !subtype.contains('/')
        && !subtype
            .bytes()
            .any(|b| b.is_ascii_whitespace() || b.is_ascii_control())
}

fn parse_range_uint(raw: &str) -> Result<u64, RangeError> {
    if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return Err(RangeError::InvalidSyntax);
    }
    raw.parse::<u64>().map_err(|_| RangeError::InvalidSyntax)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_closed_open_and_suffix_byte_ranges() {
        let closed = parse_single_byte_range("bytes=0-99", 500);
        assert_eq!(
            closed,
            Ok(ByteRange {
                start: 0,
                end: 99,
                total: 500,
            })
        );
        if let Ok(range) = closed {
            assert_eq!(range.len(), 100);
            assert!(!range.is_empty());
            assert_eq!(range.content_range_header(), "bytes 0-99/500");
        }

        assert_eq!(
            parse_single_byte_range("bytes=450-9999", 500),
            Ok(ByteRange {
                start: 450,
                end: 499,
                total: 500,
            })
        );
        assert_eq!(
            parse_single_byte_range("bytes=100-", 500),
            Ok(ByteRange {
                start: 100,
                end: 499,
                total: 500,
            })
        );
        assert_eq!(
            parse_single_byte_range("bytes=-120", 500),
            Ok(ByteRange {
                start: 380,
                end: 499,
                total: 500,
            })
        );
        assert_eq!(
            parse_single_byte_range("bytes=-999", 500),
            Ok(ByteRange {
                start: 0,
                end: 499,
                total: 500,
            })
        );
        assert_eq!(
            parse_single_byte_range("bytes=42-42", 100).map(|r| r.len()),
            Ok(1)
        );
    }

    #[test]
    fn rejects_invalid_syntax_and_unsatisfiable_ranges() {
        for invalid in [
            "",
            "items=0-5",
            "BYTES=0-5",
            " bytes=0-5",
            "bytes= 0-5",
            "bytes=0- 5",
            "bytes=0-5 ",
            "bytes=+0-5",
            "bytes=0-+5",
            "bytes=-",
            "bytes=0-1,2-3",
            "bytes=0-1-2",
            "bytes=5-2",
            "bytes=0",
            "bytes=abc-def",
            "bytes=0-999999999999999999999999999",
        ] {
            assert_eq!(
                parse_single_byte_range(invalid, 100),
                Err(RangeError::InvalidSyntax),
                "expected InvalidSyntax for {invalid:?}"
            );
        }

        assert_eq!(
            parse_single_byte_range("bytes=0-0", 0),
            Err(RangeError::Unsatisfiable { total: 0 })
        );
        assert_eq!(
            parse_single_byte_range("bytes=0-", 0),
            Err(RangeError::Unsatisfiable { total: 0 })
        );
        assert_eq!(
            parse_single_byte_range("bytes=-10", 0),
            Err(RangeError::Unsatisfiable { total: 0 })
        );
        assert_eq!(
            parse_single_byte_range("bytes=-0", 100),
            Err(RangeError::Unsatisfiable { total: 100 })
        );
        assert_eq!(
            parse_single_byte_range("bytes=100-120", 100),
            Err(RangeError::Unsatisfiable { total: 100 })
        );
        assert_eq!(
            parse_single_byte_range("bytes=100-", 100),
            Err(RangeError::Unsatisfiable { total: 100 })
        );
        assert_eq!(
            parse_single_byte_range("items=0-5", 0),
            Err(RangeError::InvalidSyntax)
        );
    }

    #[test]
    fn parses_rfc9110_whitespace_and_case_insensitive_unit() {
        assert_eq!(
            parse_single_byte_range_rfc9110(" BYTES=5-999\t", 10),
            Ok(ByteRange {
                start: 5,
                end: 9,
                total: 10,
            })
        );
        assert_eq!(
            parse_single_byte_range_rfc9110("bytes= 0-5", 10),
            Err(RangeError::InvalidSyntax)
        );
        assert_eq!(
            parse_single_byte_range_rfc9110("items=0-5", 10),
            Err(RangeError::InvalidSyntax)
        );
    }

    #[test]
    fn byte_range_empty_and_len_edge_cases() {
        let inverted = ByteRange {
            start: 10,
            end: 5,
            total: 100,
        };
        assert!(inverted.is_empty());
        assert_eq!(inverted.len(), 0);

        let zero_total = ByteRange {
            start: 0,
            end: 0,
            total: 0,
        };
        assert!(zero_total.is_empty());
        assert_eq!(zero_total.len(), 0);
    }

    #[test]
    fn classifies_streamable_media_mimes() {
        for allowed in [
            "video/mp4",
            "VIDEO/MP4; codecs=\"avc1.42E01E\"",
            "video/webm",
            "video/webm;codecs=vp9,opus",
            "video/ogg",
            "audio/mpeg",
            "Audio/MP4; codecs=mp4a.40.2",
            "audio/ogg",
            "audio/webm",
            "audio/wav",
        ] {
            assert!(
                is_streamable_media_mime(allowed),
                "expected {allowed:?} to be streamable"
            );
        }

        for denied in [
            "",
            "video/quicktime",
            "video/x-msvideo",
            "audio/",
            "audio/a/b",
            "audio/bad subtype",
            "application/octet-stream",
            "application/pdf",
            "text/html",
            "image/png",
        ] {
            assert!(
                !is_streamable_media_mime(denied),
                "expected {denied:?} not to be streamable"
            );
        }
    }
}
