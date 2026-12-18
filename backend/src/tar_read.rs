//! Hardened POSIX ustar and PAX extended header reading primitives.

use std::fmt;
use std::io::{self, Read};

/// Standard POSIX tar 512-byte header and padding block size.
pub const TAR_BLOCK_SIZE: usize = 512;

/// Parsed PAX extended header attribute overrides for the next tar member.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct PaxOverrides {
    pub path: Option<String>,
    pub linkpath: Option<String>,
    pub size: Option<u64>,
    pub uid: Option<u64>,
    pub gid: Option<u64>,
    pub mtime: Option<u64>,
}

/// Structured error returned by tar/PAX header and stream readers.
#[derive(Debug)]
pub enum TarReadError {
    ReadIo(io::Error),
    SkipIo(io::Error),
    UnexpectedEof(&'static str),
    InvalidHeader(&'static str),
    InvalidPax(&'static str),
    UnsafeMemberType(&'static str),
    UnsafePath(&'static str),
}

impl fmt::Display for TarReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ReadIo(err) => write!(f, "tar read failed: {err}"),
            Self::SkipIo(err) => write!(f, "tar skip failed: {err}"),
            Self::UnexpectedEof(msg)
            | Self::InvalidHeader(msg)
            | Self::InvalidPax(msg)
            | Self::UnsafeMemberType(msg)
            | Self::UnsafePath(msg) => f.write_str(msg),
        }
    }
}

impl std::error::Error for TarReadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::ReadIo(err) | Self::SkipIo(err) => Some(err),
            _ => None,
        }
    }
}

/// Fill `buf` completely, returning `Ok(false)` only on a clean EOF at byte 0.
pub fn read_exact_or_eof(reader: &mut impl Read, buf: &mut [u8]) -> Result<bool, TarReadError> {
    let mut offset = 0;
    while offset < buf.len() {
        let n = reader
            .read(&mut buf[offset..])
            .map_err(TarReadError::ReadIo)?;
        if n == 0 {
            if offset == 0 {
                return Ok(false);
            }
            return Err(TarReadError::UnexpectedEof(
                "unexpected EOF inside tar block",
            ));
        }
        offset += n;
    }
    Ok(true)
}

/// Discard exactly `count` bytes from `reader`, failing on early EOF.
pub fn skip_exact(reader: &mut impl Read, count: u64) -> Result<(), TarReadError> {
    if count == 0 {
        return Ok(());
    }
    let copied = io::copy(&mut reader.by_ref().take(count), &mut io::sink())
        .map_err(TarReadError::SkipIo)?;
    if copied != count {
        return Err(TarReadError::UnexpectedEof(
            "unexpected EOF inside tar padding or header payload",
        ));
    }
    Ok(())
}

/// Parse a NUL-terminated ASCII octal header field, rejecting non-octal bytes.
pub fn parse_octal_field(field: &[u8], allow_empty: bool) -> Result<u64, TarReadError> {
    let before_nul = field.split(|&b| b == 0).next().unwrap_or(field);
    let trimmed = std::str::from_utf8(before_nul)
        .map_err(|_| TarReadError::InvalidHeader("non-UTF-8 octal header field"))?
        .trim();
    if trimmed.is_empty() {
        return if allow_empty {
            Ok(0)
        } else {
            Err(TarReadError::InvalidHeader(
                "missing required octal header field",
            ))
        };
    }
    if !trimmed.bytes().all(|b| matches!(b, b'0'..=b'7')) {
        return Err(TarReadError::InvalidHeader(
            "invalid octal digit in tar header",
        ));
    }
    u64::from_str_radix(trimmed, 8)
        .map_err(|_| TarReadError::InvalidHeader("octal header overflow"))
}

/// Parse a NUL-terminated UTF-8 string slice from a fixed tar header field.
pub fn parse_c_str(field: &[u8]) -> Result<&str, TarReadError> {
    let slice = field.split(|&b| b == 0).next().unwrap_or(field);
    std::str::from_utf8(slice)
        .map_err(|_| TarReadError::InvalidHeader("non-UTF-8 string in tar header"))
}

/// Verify the unsigned byte checksum stored in a 512-byte POSIX tar header block.
pub fn verify_header_checksum(block: &[u8; TAR_BLOCK_SIZE]) -> Result<(), TarReadError> {
    let stored = parse_octal_field(&block[148..156], false)?;
    let mut sum_block = *block;
    sum_block[148..156].fill(b' ');
    let computed: u64 = sum_block.iter().map(|&b| u64::from(b)).sum();
    if stored != computed {
        return Err(TarReadError::InvalidHeader("tar header checksum mismatch"));
    }
    Ok(())
}

fn parse_strict_u64(value: &str) -> Result<u64, TarReadError> {
    if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
        return Err(TarReadError::InvalidPax(
            "invalid unsigned decimal integer in PAX record",
        ));
    }
    value
        .parse::<u64>()
        .map_err(|_| TarReadError::InvalidPax("PAX integer overflow"))
}

/// Parse PAX extended (`typeflag = 'x'` or `'g'`) records with strict length and value validation.
pub fn parse_pax_records(bytes: &[u8], global: bool) -> Result<PaxOverrides, TarReadError> {
    let mut out = PaxOverrides::default();
    let mut pos = 0;
    while pos < bytes.len() {
        let rest = &bytes[pos..];
        let sp = rest
            .iter()
            .position(|&b| b == b' ')
            .ok_or(TarReadError::InvalidPax("missing space in PAX record"))?;
        let len_str = std::str::from_utf8(&rest[..sp])
            .map_err(|_| TarReadError::InvalidPax("non-UTF-8 PAX length"))?;
        if len_str.is_empty()
            || len_str.starts_with('0')
            || !len_str.bytes().all(|b| b.is_ascii_digit())
        {
            return Err(TarReadError::InvalidPax("invalid PAX record length"));
        }
        let record_len: usize = len_str
            .parse()
            .map_err(|_| TarReadError::InvalidPax("PAX record length overflow"))?;
        if record_len <= sp + 2 || pos.checked_add(record_len).is_none_or(|e| e > bytes.len()) {
            return Err(TarReadError::InvalidPax("PAX record length out of bounds"));
        }
        let body = &bytes[pos + sp + 1..pos + record_len];
        let body = body.strip_suffix(b"\n").ok_or(TarReadError::InvalidPax(
            "PAX record missing trailing newline",
        ))?;
        let text = std::str::from_utf8(body)
            .map_err(|_| TarReadError::InvalidPax("non-UTF-8 PAX record body"))?;
        let (key, value) = text
            .split_once('=')
            .ok_or(TarReadError::InvalidPax("PAX record missing '=' separator"))?;
        if key.is_empty() || key.contains('\0') {
            return Err(TarReadError::InvalidPax("invalid PAX key"));
        }
        if key.starts_with("GNU.sparse.") {
            return Err(TarReadError::UnsafeMemberType(
                "sparse tar extensions are rejected",
            ));
        }
        match key {
            "linkpath" => out.linkpath = Some(value.to_string()),
            "path" => {
                if global {
                    return Err(TarReadError::InvalidPax(
                        "PAX global header may not override path",
                    ));
                }
                if value.contains('\0') {
                    return Err(TarReadError::UnsafePath("PAX path contains NUL byte"));
                }
                out.path = Some(value.to_string());
            }
            "size" => {
                if global {
                    return Err(TarReadError::InvalidPax(
                        "PAX global header may not override size",
                    ));
                }
                out.size = Some(parse_strict_u64(value)?);
            }
            "uid" => out.uid = Some(parse_strict_u64(value)?),
            "gid" => out.gid = Some(parse_strict_u64(value)?),
            "mtime" => {
                let secs = match value.split_once('.') {
                    Some((secs, frac)) => {
                        if frac.is_empty() || !frac.bytes().all(|b| b.is_ascii_digit()) {
                            return Err(TarReadError::InvalidPax(
                                "invalid fractional mtime in PAX record",
                            ));
                        }
                        secs
                    }
                    None => value,
                };
                out.mtime = Some(parse_strict_u64(secs)?);
            }
            _ => {}
        }
        pos += record_len;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn parse_pax_records_rejects_malformed_length_and_invalid_mtime() {
        assert!(parse_pax_records(b"1 \n", false).is_err());
        assert!(parse_pax_records(b"13 mtime=abc\n", false).is_err());
        assert!(parse_pax_records(b"17 mtime=123.abc\n", false).is_err());
        let ok = parse_pax_records(b"18 mtime=1700.500\n", false).unwrap();
        assert_eq!(ok.mtime, Some(1700));
    }

    #[test]
    fn parse_pax_records_rejects_malformed_and_overflowing_lengths() {
        assert!(matches!(
            parse_pax_records(b"1 \n", false),
            Err(TarReadError::InvalidPax(_))
        ));
        let overflow = format!("6 a=b\n{} a=b\n", usize::MAX);
        assert!(matches!(
            parse_pax_records(overflow.as_bytes(), false),
            Err(TarReadError::InvalidPax(_))
        ));
    }

    #[test]
    fn octal_checksum_and_stream_helpers_validate_boundaries() {
        assert_eq!(parse_octal_field(b"000644\0 ", true).unwrap(), 0o644);
        assert_eq!(parse_octal_field(b"\0\0\0", true).unwrap(), 0);
        assert!(matches!(
            parse_octal_field(b"\0\0\0", false),
            Err(TarReadError::InvalidHeader(_))
        ));
        assert!(matches!(
            parse_octal_field(b"008\0", true),
            Err(TarReadError::InvalidHeader(_))
        ));

        let mut block = [0u8; TAR_BLOCK_SIZE];
        block[..4].copy_from_slice(b"file");
        block[148..156].fill(b' ');
        let sum: u32 = block.iter().map(|&b| u32::from(b)).sum();
        block[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
        verify_header_checksum(&block).unwrap();
        block[0] = b'g';
        assert!(matches!(
            verify_header_checksum(&block),
            Err(TarReadError::InvalidHeader(_))
        ));

        let mut cursor = Cursor::new(b"abcd".to_vec());
        let mut two = [0u8; 2];
        assert!(read_exact_or_eof(&mut cursor, &mut two).unwrap());
        assert_eq!(&two, b"ab");
        skip_exact(&mut cursor, 2).unwrap();
        assert!(!read_exact_or_eof(&mut cursor, &mut two).unwrap());

        let mut short = Cursor::new(b"a".to_vec());
        assert!(matches!(
            read_exact_or_eof(&mut short, &mut two),
            Err(TarReadError::UnexpectedEof(_))
        ));
        let mut short_skip = Cursor::new(b"a".to_vec());
        assert!(matches!(
            skip_exact(&mut short_skip, 2),
            Err(TarReadError::UnexpectedEof(_))
        ));
    }
}
