use std::{
    collections::HashSet,
    fmt,
    io::{self, Cursor, Read, Seek},
};
use zip::{CompressionMethod, ZipArchive};

pub(super) const MAX_ENTRIES: usize = 4_096;
pub(super) const MAX_ENTRY_BYTES: u64 = 32 * 1024 * 1024;
pub(super) const MAX_TOTAL_BYTES: u64 = 128 * 1024 * 1024;
pub(super) const MAX_COMPRESSION_RATIO: u64 = 100;
pub(super) const RATIO_CHECK_MIN_BYTES: u64 = 1_024;

const S_IFMT: u32 = 0o170_000;
const S_IFREG: u32 = 0o100_000;
const S_IFDIR: u32 = 0o040_000;
const S_IFLNK: u32 = 0o120_000;
const READ_CHUNK_BYTES: usize = 16 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct ZipLimits {
    pub(super) max_entries: usize,
    pub(super) max_entry_bytes: u64,
    pub(super) max_total_bytes: u64,
    pub(super) max_compression_ratio: u64,
    pub(super) ratio_check_min_bytes: u64,
}

impl Default for ZipLimits {
    fn default() -> Self {
        Self {
            max_entries: MAX_ENTRIES,
            max_entry_bytes: MAX_ENTRY_BYTES,
            max_total_bytes: MAX_TOTAL_BYTES,
            max_compression_ratio: MAX_COMPRESSION_RATIO,
            ratio_check_min_bytes: RATIO_CHECK_MIN_BYTES,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ZipGuardError {
    TooManyEntries,
    EntryBytesExceeded,
    TotalBytesExceeded,
    RatioExceeded,
    Symlink,
    UnsupportedFileType,
    EncryptedEntry,
    PathTraversal,
    DuplicateEntry,
    OverlappingEntries,
    Malformed(String),
}

impl fmt::Display for ZipGuardError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooManyEntries => f.write_str("archive exceeds entry count limit"),
            Self::EntryBytesExceeded => {
                f.write_str("archive entry exceeds uncompressed size limit")
            }
            Self::TotalBytesExceeded => {
                f.write_str("archive exceeds total uncompressed size limit")
            }
            Self::RatioExceeded => f.write_str("archive entry exceeds compression ratio limit"),
            Self::Symlink => f.write_str("archive contains a symbolic link entry"),
            Self::UnsupportedFileType => f.write_str("archive contains an unsupported file type"),
            Self::EncryptedEntry => f.write_str("archive contains an encrypted entry"),
            Self::PathTraversal => f.write_str("archive contains an unsafe entry path"),
            Self::DuplicateEntry => f.write_str("archive contains duplicate normalized entries"),
            Self::OverlappingEntries => f.write_str("archive contains overlapping entries"),
            Self::Malformed(msg) => write!(f, "malformed archive: {msg}"),
        }
    }
}

impl std::error::Error for ZipGuardError {}

fn check_archive_metadata<R: Read + Seek>(
    zip: &mut ZipArchive<R>,
    limits: &ZipLimits,
) -> Result<(), ZipGuardError> {
    if zip.len() > limits.max_entries {
        return Err(ZipGuardError::TooManyEntries);
    }
    if zip.has_duplicate_names() {
        return Err(ZipGuardError::DuplicateEntry);
    }
    if zip
        .has_overlapping_entries()
        .map_err(|err| ZipGuardError::Malformed(err.to_string()))?
    {
        return Err(ZipGuardError::OverlappingEntries);
    }
    Ok(())
}

fn check_entry_mode(
    is_symlink: bool,
    unix_mode: Option<u32>,
    external_attributes: u32,
) -> Result<(), ZipGuardError> {
    // Check raw upper 16 bits unconditionally so crafted DOS-system headers
    // carrying S_IFLNK mode bits cannot slip past ZipFile::is_symlink().
    let attr_file_type = (external_attributes >> 16) & S_IFMT;
    if is_symlink || attr_file_type == S_IFLNK {
        return Err(ZipGuardError::Symlink);
    }
    if let Some(mode) = unix_mode {
        let file_type = mode & S_IFMT;
        if file_type != 0 && file_type != S_IFREG && file_type != S_IFDIR {
            return Err(ZipGuardError::UnsupportedFileType);
        }
    }
    Ok(())
}

fn validate_entry_path(raw_name: &[u8], name: &str, is_dir: bool) -> Result<String, ZipGuardError> {
    if raw_name.is_empty()
        || name.is_empty()
        || raw_name.contains(&0)
        || raw_name.contains(&b'\\')
        || name.contains('\0')
        || name.contains('\\')
        || name.chars().any(char::is_control)
        || name.starts_with('/')
    {
        return Err(ZipGuardError::PathTraversal);
    }
    let bytes = name.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(ZipGuardError::PathTraversal);
    }
    let trimmed = if is_dir {
        name.strip_suffix('/').unwrap_or(name)
    } else {
        name
    };
    if trimmed.is_empty()
        || trimmed
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return Err(ZipGuardError::PathTraversal);
    }
    Ok(trimmed.to_ascii_lowercase())
}

fn check_ratio_step(
    actual: u64,
    compressed_size: u64,
    is_stored: bool,
    limits: &ZipLimits,
) -> Result<(), ZipGuardError> {
    if actual > 0 && compressed_size == 0 {
        return Err(ZipGuardError::RatioExceeded);
    }
    if is_stored && actual > compressed_size {
        return Err(ZipGuardError::RatioExceeded);
    }
    if actual > limits.ratio_check_min_bytes
        && actual > compressed_size.saturating_mul(limits.max_compression_ratio)
    {
        return Err(ZipGuardError::RatioExceeded);
    }
    Ok(())
}

fn read_entry_bounded<R: Read>(
    reader: R,
    compressed_size: u64,
    archive_len: u64,
    is_stored: bool,
    total_so_far: &mut u64,
    limits: &ZipLimits,
    mut out: Option<&mut Vec<u8>>,
) -> Result<(), ZipGuardError> {
    if compressed_size > archive_len {
        return Err(ZipGuardError::Malformed(
            "compressed entry exceeds archive length".to_owned(),
        ));
    }
    let remaining = limits.max_total_bytes.saturating_sub(*total_so_far);
    let entry_cap = limits.max_entry_bytes.min(remaining);
    let mut limited = reader.take(entry_cap.saturating_add(1));
    let mut actual = 0u64;
    let mut buf = [0u8; READ_CHUNK_BYTES];
    loop {
        let n = match limited.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(ZipGuardError::Malformed(err.to_string())),
        };
        actual = actual.saturating_add(n as u64);
        if actual > limits.max_entry_bytes {
            return Err(ZipGuardError::EntryBytesExceeded);
        }
        if total_so_far.saturating_add(actual) > limits.max_total_bytes {
            return Err(ZipGuardError::TotalBytesExceeded);
        }
        check_ratio_step(actual, compressed_size, is_stored, limits)?;
        if let Some(target) = out.as_deref_mut() {
            target.extend_from_slice(&buf[..n]);
        }
    }
    if is_stored && actual != compressed_size {
        return Err(ZipGuardError::Malformed(
            "stored entry length mismatch".to_owned(),
        ));
    }
    *total_so_far = total_so_far.saturating_add(actual);
    Ok(())
}

pub(super) type ArchiveEntries = Vec<(String, Vec<u8>)>;

/// Validates every entry in a ZIP archive against entry-count, symlink, path,
/// duplicate, overlap, uncompressed-size, and compression-ratio bounds using
/// actual decompressed byte counts. Returns `(name, bytes)` for entries where
/// `keep(name)` returns `true` and drains all other entries for verification.
pub(super) fn extract_archive_entries(
    archive_bytes: &[u8],
    limits: &ZipLimits,
    keep: impl Fn(&str) -> bool,
) -> Result<(ArchiveEntries, u64), ZipGuardError> {
    let archive_len = archive_bytes.len() as u64;
    let mut zip = ZipArchive::new(Cursor::new(archive_bytes))
        .map_err(|err| ZipGuardError::Malformed(err.to_string()))?;
    check_archive_metadata(&mut zip, limits)?;

    let mut seen = HashSet::with_capacity(zip.len());
    let mut extracted = Vec::new();
    let mut total_bytes = 0u64;

    for idx in 0..zip.len() {
        let mut entry = zip
            .by_index(idx)
            .map_err(|err| ZipGuardError::Malformed(err.to_string()))?;
        if entry.encrypted() {
            return Err(ZipGuardError::EncryptedEntry);
        }
        let is_dir = entry.is_dir();
        check_entry_mode(
            entry.is_symlink(),
            entry.unix_mode(),
            entry.external_attributes(),
        )?;
        let name = {
            let raw_name = entry.name_raw();
            let decoded = entry
                .name()
                .map_err(|err| ZipGuardError::Malformed(err.to_string()))?;
            let normalized = validate_entry_path(raw_name, decoded.as_ref(), is_dir)?;
            if !seen.insert(normalized) {
                return Err(ZipGuardError::DuplicateEntry);
            }
            decoded.into_owned()
        };
        let compressed_size = entry.compressed_size();
        let declared_size = entry.size();
        let is_stored = entry.compression() == CompressionMethod::Stored;
        if is_dir {
            if declared_size > 0 {
                return Err(ZipGuardError::Malformed(
                    "directory entry has non-zero size".to_owned(),
                ));
            }
            read_entry_bounded(
                &mut entry,
                compressed_size,
                archive_len,
                is_stored,
                &mut total_bytes,
                limits,
                None,
            )?;
            continue;
        }
        if declared_size > limits.max_entry_bytes {
            return Err(ZipGuardError::EntryBytesExceeded);
        }
        if declared_size > limits.max_total_bytes.saturating_sub(total_bytes) {
            return Err(ZipGuardError::TotalBytesExceeded);
        }
        let mut data = if keep(&name) {
            let hint = compressed_size
                .min(declared_size)
                .min(limits.max_entry_bytes)
                .min(64 * 1024) as usize;
            Some(Vec::with_capacity(hint))
        } else {
            None
        };
        read_entry_bounded(
            &mut entry,
            compressed_size,
            archive_len,
            is_stored,
            &mut total_bytes,
            limits,
            data.as_mut(),
        )?;
        if let Some(bytes) = data {
            extracted.push((name, bytes));
        }
    }

    Ok((extracted, total_bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::{ZipWriter, write::SimpleFileOptions};

    fn build_zip(entries: &[(&str, &[u8], CompressionMethod)]) -> Vec<u8> {
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut zw = ZipWriter::new(&mut cursor);
            for &(name, data, method) in entries {
                let opts = SimpleFileOptions::default().compression_method(method);
                zw.start_file(name, opts).unwrap();
                zw.write_all(data).unwrap();
            }
            zw.finish().unwrap();
        }
        cursor.into_inner()
    }

    #[test]
    fn rejects_entry_count_bomb() {
        let archive = build_zip(&[
            ("a/1.txt", b"1", CompressionMethod::Stored),
            ("a/2.txt", b"2", CompressionMethod::Stored),
            ("a/3.txt", b"3", CompressionMethod::Stored),
            ("a/4.txt", b"4", CompressionMethod::Stored),
            ("a/5.txt", b"5", CompressionMethod::Stored),
        ]);
        let limits = ZipLimits {
            max_entries: 4,
            ..ZipLimits::default()
        };
        let err = extract_archive_entries(&archive, &limits, |_| true).unwrap_err();
        assert_eq!(err, ZipGuardError::TooManyEntries);
    }

    #[test]
    fn rejects_per_entry_and_total_uncompressed_byte_caps() {
        let single_payload = vec![b'x'; 2_048];
        let single = build_zip(&[(
            "H5P.TrueFalse-1.8/data.txt",
            &single_payload,
            CompressionMethod::Stored,
        )]);
        let entry_limits = ZipLimits {
            max_entry_bytes: 1_024,
            max_total_bytes: 8_192,
            ..ZipLimits::default()
        };
        assert_eq!(
            extract_archive_entries(&single, &entry_limits, |_| true).unwrap_err(),
            ZipGuardError::EntryBytesExceeded
        );

        let chunk = vec![b'y'; 1_000];
        let multi = build_zip(&[
            ("a/1.txt", &chunk, CompressionMethod::Stored),
            ("a/2.txt", &chunk, CompressionMethod::Stored),
            ("a/3.txt", &chunk, CompressionMethod::Stored),
        ]);
        let total_limits = ZipLimits {
            max_entry_bytes: 1_500,
            max_total_bytes: 2_500,
            ..ZipLimits::default()
        };
        assert_eq!(
            extract_archive_entries(&multi, &total_limits, |_| true).unwrap_err(),
            ZipGuardError::TotalBytesExceeded
        );
    }

    #[test]
    fn rejects_compression_ratio_bomb_including_skipped_entries() {
        let bomb = vec![0u8; 200_000];
        let archive = build_zip(&[("content/bomb.bin", &bomb, CompressionMethod::Deflated)]);
        let err = extract_archive_entries(&archive, &ZipLimits::default(), |_| false).unwrap_err();
        assert_eq!(err, ZipGuardError::RatioExceeded);
    }

    #[test]
    fn enforces_actual_stream_size_without_trusting_headers() {
        let stream = vec![b'z'; 4_096];
        let mut total = 0u64;
        let err = read_entry_bounded(
            Cursor::new(&stream),
            10,
            1024,
            false,
            &mut total,
            &ZipLimits::default(),
            None,
        )
        .unwrap_err();
        assert_eq!(err, ZipGuardError::RatioExceeded);

        let mut total_zero = 0u64;
        let err_zero = read_entry_bounded(
            Cursor::new(b"abc".as_slice()),
            0,
            16,
            false,
            &mut total_zero,
            &ZipLimits::default(),
            None,
        )
        .unwrap_err();
        assert_eq!(err_zero, ZipGuardError::RatioExceeded);

        let mut total_cap = 0u64;
        let limits = ZipLimits {
            max_entry_bytes: 100,
            max_total_bytes: 500,
            max_compression_ratio: 100,
            ..ZipLimits::default()
        };
        let err_cap = read_entry_bounded(
            Cursor::new(vec![b'a'; 150]),
            150,
            200,
            true,
            &mut total_cap,
            &limits,
            None,
        )
        .unwrap_err();
        assert_eq!(err_cap, ZipGuardError::EntryBytesExceeded);
    }

    #[test]
    fn rejects_unix_and_dos_spoofed_symlinks_and_special_modes() {
        let mut unix_cursor = Cursor::new(Vec::new());
        {
            let mut zw = ZipWriter::new(&mut unix_cursor);
            zw.add_symlink(
                "H5P.TrueFalse-1.8/link",
                "/etc/passwd",
                SimpleFileOptions::default(),
            )
            .unwrap();
            zw.finish().unwrap();
        }
        assert_eq!(
            extract_archive_entries(&unix_cursor.into_inner(), &ZipLimits::default(), |_| true)
                .unwrap_err(),
            ZipGuardError::Symlink
        );

        let mut dos_cursor = Cursor::new(Vec::new());
        {
            let mut zw = ZipWriter::new(&mut dos_cursor);
            let opts = SimpleFileOptions::default()
                .system(zip::System::Dos)
                .external_attributes(0o120_777u32 << 16);
            zw.start_file("H5P.TrueFalse-1.8/spoof", opts).unwrap();
            zw.write_all(b"/etc/passwd").unwrap();
            zw.finish().unwrap();
        }
        assert_eq!(
            extract_archive_entries(&dos_cursor.into_inner(), &ZipLimits::default(), |_| true)
                .unwrap_err(),
            ZipGuardError::Symlink
        );

        for special in [0o010_644u32, 0o020_600, 0o060_600, 0o140_755] {
            assert_eq!(
                check_entry_mode(false, Some(special), special << 16),
                Err(ZipGuardError::UnsupportedFileType)
            );
        }
        assert_eq!(
            check_entry_mode(false, Some(0o100_644), 0o100_644 << 16),
            Ok(())
        );
        assert_eq!(
            check_entry_mode(false, Some(0o040_755), 0o040_755 << 16),
            Ok(())
        );
    }

    #[test]
    fn rejects_traversal_absolute_backslash_null_and_drive_letter_paths() {
        for bad in [
            "",
            "../evil.txt",
            "H5P.TrueFalse-1.8/../evil.js",
            "/etc/passwd",
            "H5P.TrueFalse-1.8\\evil.js",
            "C:/Windows/win.ini",
            "c:relative.txt",
            "H5P.TrueFalse-1.8/./a.js",
            "H5P.TrueFalse-1.8//a.js",
            "H5P.TrueFalse-1.8/a\0b.js",
            "H5P.TrueFalse-1.8/a\nb.js",
        ] {
            assert_eq!(
                validate_entry_path(bad.as_bytes(), bad, false),
                Err(ZipGuardError::PathTraversal),
                "expected rejection for {bad:?}"
            );
        }
        let archive = build_zip(&[("a\\b.js", b"x", CompressionMethod::Stored)]);
        assert_eq!(
            extract_archive_entries(&archive, &ZipLimits::default(), |_| true).unwrap_err(),
            ZipGuardError::PathTraversal
        );
    }

    #[test]
    fn rejects_duplicate_normalized_entries_and_file_dir_collisions() {
        let dup_case = build_zip(&[
            ("H5P.TrueFalse-1.8/a.js", b"1", CompressionMethod::Stored),
            ("H5P.TrueFalse-1.8/A.js", b"2", CompressionMethod::Stored),
        ]);
        assert_eq!(
            extract_archive_entries(&dup_case, &ZipLimits::default(), |_| true).unwrap_err(),
            ZipGuardError::DuplicateEntry
        );

        let mut collision = Cursor::new(Vec::new());
        {
            let mut zw = ZipWriter::new(&mut collision);
            let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
            zw.add_directory("H5P.TrueFalse-1.8/sub/", opts).unwrap();
            zw.start_file("H5P.TrueFalse-1.8/sub", opts).unwrap();
            zw.write_all(b"x").unwrap();
            zw.finish().unwrap();
        }
        assert_eq!(
            extract_archive_entries(&collision.into_inner(), &ZipLimits::default(), |_| true)
                .unwrap_err(),
            ZipGuardError::DuplicateEntry
        );
    }

    #[test]
    fn extracts_valid_entries_and_validates_skipped_entries() {
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut zw = ZipWriter::new(&mut cursor);
            let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            zw.add_directory("H5P.TrueFalse-1.8/", opts).unwrap();
            zw.start_file("h5p.json", opts).unwrap();
            zw.write_all(br#"{"title":"Sample"}"#).unwrap();
            zw.start_file("H5P.TrueFalse-1.8/library.json", opts)
                .unwrap();
            zw.write_all(br#"{"machineName":"H5P.TrueFalse"}"#).unwrap();
            zw.finish().unwrap();
        }
        let (entries, total) =
            extract_archive_entries(&cursor.into_inner(), &ZipLimits::default(), |name| {
                name.starts_with("H5P.TrueFalse-1.8/")
            })
            .unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].0, "H5P.TrueFalse-1.8/library.json");
        assert_eq!(entries[0].1, br#"{"machineName":"H5P.TrueFalse"}"#);
        assert_eq!(
            total,
            (br#"{"title":"Sample"}"#.len() + br#"{"machineName":"H5P.TrueFalse"}"#.len()) as u64
        );
    }
}
