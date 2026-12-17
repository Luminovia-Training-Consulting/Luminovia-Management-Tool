//! Pure-Rust POSIX ustar/PAX `.tar.gz` verification and safe extraction.
//!
//! Direct port of the archive verification, path boundary, size cap, and
//! atomic staging/swap helpers from `deploy/hostinger/updates/updater.py`.

#[path = "../common/release_paths.rs"]
mod release_paths;

use flate2::read::GzDecoder;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader, Read, Write};
use std::path::{Path, PathBuf};

#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt, symlink};

/// Maximum compressed `.tar.gz` archive size (64 MiB).
#[allow(dead_code)]
pub(super) const MAX_ARCHIVE: u64 = 64 * 1024 * 1024;
/// Maximum sum of unpacked file sizes across an archive (512 MiB).
#[allow(dead_code)]
pub(super) const MAX_UNPACKED: u64 = 512 * 1024 * 1024;
/// Maximum individual unpacked file size (64 MiB).
#[allow(dead_code)]
pub(super) const MAX_FILE: u64 = 64 * 1024 * 1024;
/// Maximum release path length measured in UTF-16 code units.
#[allow(dead_code)]
pub(super) const MAX_RELEASE_PATH: usize = release_paths::MAX_PATH;

const TAR_BLOCK_SIZE: usize = 512;
const MAX_PAX_RECORD_BYTES: u64 = 64 * 1024;
const MAX_ARCHIVE_MEMBERS: usize = 16_384;
const MAX_DECOMPRESSED_STREAM: u64 =
    MAX_UNPACKED + (MAX_ARCHIVE_MEMBERS as u64) * 2 * (TAR_BLOCK_SIZE as u64) + 1024 * 1024;
const IO_CHUNK_SIZE: usize = 64 * 1024;

/// Stable operator-facing error with a non-sensitive reason code and diagnostic detail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct TarballError {
    pub(super) code: &'static str,
    pub(super) detail: String,
}

impl TarballError {
    /// Construct a new `TarballError`.
    pub(super) fn new(code: &'static str, detail: impl Into<String>) -> Self {
        Self {
            code,
            detail: detail.into(),
        }
    }

    /// Return the stable reason code.
    #[allow(dead_code)]
    pub(super) fn code(&self) -> &'static str {
        self.code
    }
}

impl fmt::Display for TarballError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.detail)
    }
}

impl std::error::Error for TarballError {}

/// Expected size and lowercase SHA-256 hex digest for one manifest-listed archive member.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ExpectedEntry {
    pub(super) size: u64,
    pub(super) sha256: String,
}

/// Manifest file expectation map keyed by normalized POSIX release path.
pub(super) type ExpectedFiles = BTreeMap<String, ExpectedEntry>;

/// Summary of a verified and extracted `.tar.gz` release archive.
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct VerifiedArchive {
    pub(super) archive_sha256: String,
    pub(super) archive_size: u64,
    pub(super) total_unpacked: u64,
    pub(super) extracted_files: BTreeSet<String>,
}

/// Validate a 64-character lowercase hexadecimal SHA-256 digest string.
pub(super) fn is_valid_sha256_hex(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}

/// Check whether a file path is within the allowed release tree and UTF-16 boundary.
pub(super) fn is_allowed_release_path(path: &str) -> bool {
    release_paths::allowed::<false>(path)
}

/// Check whether an archive directory entry is a valid non-traversing prefix of an expected file.
pub(super) fn is_allowed_directory_path(path: &str, expected_files: &ExpectedFiles) -> bool {
    if path.is_empty()
        || path.len() > MAX_RELEASE_PATH * 3
        || path.encode_utf16().count() > MAX_RELEASE_PATH
        || path.starts_with('/')
        || path.bytes().any(|b| matches!(b, b'\\' | 0))
    {
        return false;
    }
    if path.split('/').any(|part| {
        matches!(
            part,
            "" | "." | ".." | "private" | ".local" | ".git" | "node_modules"
        ) || part.starts_with(".env")
    }) {
        return false;
    }
    let prefix = format!("{path}/");
    expected_files.keys().any(|item| item.starts_with(&prefix))
}

/// Compute lowercase hexadecimal SHA-256 digest of an in-memory byte slice.
#[allow(dead_code)]
pub(super) fn sha256_bytes(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn open_regular_file_readonly(path: &Path) -> Result<File, TarballError> {
    let meta = fs::symlink_metadata(path)
        .map_err(|e| TarballError::new("archive_unreadable", format!("stat failed: {e}")))?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(TarballError::new(
            "unsafe_archive_source",
            "source path is not a plain regular file",
        ));
    }

    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);

    let file = options
        .open(path)
        .map_err(|e| TarballError::new("archive_unreadable", format!("open failed: {e}")))?;
    let opened = file
        .metadata()
        .map_err(|e| TarballError::new("archive_unreadable", format!("fstat failed: {e}")))?;
    if !opened.is_file() {
        return Err(TarballError::new(
            "unsafe_archive_source",
            "opened handle is not a regular file",
        ));
    }
    #[cfg(unix)]
    if opened.dev() != meta.dev() || opened.ino() != meta.ino() {
        return Err(TarballError::new(
            "unsafe_archive_source",
            "source file changed during open",
        ));
    }
    Ok(file)
}

/// Stream a regular file and return its `(sha256_hex, size_bytes)` without loading it into memory.
pub(super) fn sha256_file(path: &Path, max_bytes: u64) -> Result<(String, u64), TarballError> {
    let mut file = open_regular_file_readonly(path)?;
    let mut hasher = Sha256::new();
    let mut total: u64 = 0;
    let mut buf = vec![0u8; IO_CHUNK_SIZE];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| TarballError::new("archive_unreadable", format!("read failed: {e}")))?;
        if n == 0 {
            break;
        }
        total = total.checked_add(n as u64).ok_or_else(|| {
            TarballError::new("archive_hash_or_size_mismatch", "file size overflow")
        })?;
        if total > max_bytes {
            return Err(TarballError::new(
                "archive_hash_or_size_mismatch",
                format!("file exceeds maximum allowed size of {max_bytes} bytes"),
            ));
        }
        hasher.update(&buf[..n]);
    }
    Ok((format!("{:x}", hasher.finalize()), total))
}

/// Verify a regular file's size bound and lowercase SHA-256 hex digest.
pub(super) fn verify_file_sha256(
    path: &Path,
    expected_hex: &str,
    max_bytes: u64,
) -> Result<u64, TarballError> {
    if !is_valid_sha256_hex(expected_hex) {
        return Err(TarballError::new(
            "invalid_release_identity",
            "expected archive sha256 must be 64 lowercase hex characters",
        ));
    }
    let (actual, size) = sha256_file(path, max_bytes)?;
    if actual != expected_hex {
        return Err(TarballError::new(
            "archive_hash_or_size_mismatch",
            "archive sha256 mismatch",
        ));
    }
    Ok(size)
}

fn validate_expected_files(expected_files: &ExpectedFiles) -> Result<(), TarballError> {
    if expected_files.is_empty() || expected_files.len() > MAX_ARCHIVE_MEMBERS {
        return Err(TarballError::new(
            "invalid_release_file_list",
            "expected file list is empty or exceeds limit",
        ));
    }
    let mut total: u64 = 0;
    for (path, entry) in expected_files {
        if !is_allowed_release_path(path) {
            return Err(TarballError::new(
                "unsafe_release_path",
                format!("disallowed expected release path: {path}"),
            ));
        }
        if entry.size > MAX_FILE {
            return Err(TarballError::new(
                "invalid_release_file_size_or_duplicate",
                format!("expected file size exceeds MAX_FILE: {path}"),
            ));
        }
        if !is_valid_sha256_hex(&entry.sha256) {
            return Err(TarballError::new(
                "invalid_release_file_hash",
                format!("invalid expected file sha256: {path}"),
            ));
        }
        total = total.checked_add(entry.size).ok_or_else(|| {
            TarballError::new("invalid_release_total_size", "unpacked size overflow")
        })?;
        if total > MAX_UNPACKED {
            return Err(TarballError::new(
                "invalid_release_total_size",
                "expected total unpacked size exceeds MAX_UNPACKED",
            ));
        }
    }
    Ok(())
}

struct CompressedHashingReader<R> {
    inner: R,
    hasher: Sha256,
    bytes_read: u64,
    limit: u64,
}

impl<R> CompressedHashingReader<R> {
    fn new(inner: R, limit: u64) -> Self {
        Self {
            inner,
            hasher: Sha256::new(),
            bytes_read: 0,
            limit,
        }
    }

    fn finish_hex(self) -> (String, u64) {
        (format!("{:x}", self.hasher.finalize()), self.bytes_read)
    }
}

impl<R: Read> Read for CompressedHashingReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        if n > 0 {
            self.bytes_read = self.bytes_read.checked_add(n as u64).ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidData, "archive size overflow")
            })?;
            if self.bytes_read > self.limit {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "archive exceeds MAX_ARCHIVE",
                ));
            }
            self.hasher.update(&buf[..n]);
        }
        Ok(n)
    }
}

struct BoundedStream<R> {
    inner: R,
    bytes_read: u64,
    limit: u64,
}

impl<R> BoundedStream<R> {
    fn new(inner: R, limit: u64) -> Self {
        Self {
            inner,
            bytes_read: 0,
            limit,
        }
    }

    fn into_inner(self) -> R {
        self.inner
    }
}

impl<R: Read> Read for BoundedStream<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.bytes_read >= self.limit {
            let mut probe = [0u8; 1];
            let extra = self.inner.read(&mut probe)?;
            if extra > 0 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "decompressed tar stream exceeds limit",
                ));
            }
            return Ok(0);
        }
        let max_chunk = (self.limit - self.bytes_read).min(buf.len() as u64) as usize;
        let n = self.inner.read(&mut buf[..max_chunk])?;
        self.bytes_read += n as u64;
        Ok(n)
    }
}

#[derive(Default)]
struct PaxOverrides {
    path: Option<String>,
    size: Option<u64>,
}

fn read_exact_or_eof(reader: &mut impl Read, buf: &mut [u8]) -> Result<bool, TarballError> {
    let mut offset = 0;
    while offset < buf.len() {
        let n = reader.read(&mut buf[offset..]).map_err(|e| {
            TarballError::new("invalid_tar_stream", format!("tar read failed: {e}"))
        })?;
        if n == 0 {
            if offset == 0 {
                return Ok(false);
            }
            return Err(TarballError::new(
                "truncated_archive_member",
                "unexpected EOF inside tar block",
            ));
        }
        offset += n;
    }
    Ok(true)
}

fn skip_exact(reader: &mut impl Read, count: u64) -> Result<(), TarballError> {
    if count == 0 {
        return Ok(());
    }
    let mut remaining = count;
    let mut buf = [0u8; TAR_BLOCK_SIZE];
    while remaining > 0 {
        let want = remaining.min(buf.len() as u64) as usize;
        let n = reader.read(&mut buf[..want]).map_err(|e| {
            TarballError::new("invalid_tar_stream", format!("tar skip failed: {e}"))
        })?;
        if n == 0 {
            return Err(TarballError::new(
                "truncated_archive_member",
                "unexpected EOF inside tar padding or header payload",
            ));
        }
        remaining -= n as u64;
    }
    Ok(())
}

fn parse_octal_field(field: &[u8], allow_empty: bool) -> Result<u64, TarballError> {
    let before_nul = field.split(|&b| b == 0).next().unwrap_or(field);
    let trimmed = std::str::from_utf8(before_nul)
        .map_err(|_| TarballError::new("invalid_tar_header", "non-UTF-8 octal header field"))?
        .trim();
    if trimmed.is_empty() {
        return if allow_empty {
            Ok(0)
        } else {
            Err(TarballError::new(
                "invalid_tar_header",
                "missing required octal header field",
            ))
        };
    }
    if !trimmed.bytes().all(|b| matches!(b, b'0'..=b'7')) {
        return Err(TarballError::new(
            "invalid_tar_header",
            "invalid octal digit in tar header",
        ));
    }
    u64::from_str_radix(trimmed, 8)
        .map_err(|_| TarballError::new("invalid_tar_header", "octal header overflow"))
}

fn parse_c_str(field: &[u8]) -> Result<&str, TarballError> {
    let slice = field.split(|&b| b == 0).next().unwrap_or(field);
    std::str::from_utf8(slice)
        .map_err(|_| TarballError::new("invalid_tar_header", "non-UTF-8 string in tar header"))
}

fn parse_strict_u64(value: &str) -> Result<u64, TarballError> {
    if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
        return Err(TarballError::new(
            "invalid_pax_header",
            "invalid unsigned decimal integer in PAX record",
        ));
    }
    value
        .parse::<u64>()
        .map_err(|_| TarballError::new("invalid_pax_header", "PAX integer overflow"))
}

fn parse_pax_records(bytes: &[u8], global: bool) -> Result<PaxOverrides, TarballError> {
    let mut out = PaxOverrides::default();
    let mut pos = 0;
    while pos < bytes.len() {
        let rest = &bytes[pos..];
        let sp = rest.iter().position(|&b| b == b' ').ok_or_else(|| {
            TarballError::new("invalid_pax_header", "missing space in PAX record")
        })?;
        let len_str = std::str::from_utf8(&rest[..sp])
            .map_err(|_| TarballError::new("invalid_pax_header", "non-UTF-8 PAX length"))?;
        if len_str.is_empty()
            || len_str.starts_with('0')
            || !len_str.bytes().all(|b| b.is_ascii_digit())
        {
            return Err(TarballError::new(
                "invalid_pax_header",
                "invalid PAX record length",
            ));
        }
        let record_len: usize = len_str
            .parse()
            .map_err(|_| TarballError::new("invalid_pax_header", "PAX record length overflow"))?;
        if record_len <= sp + 2 || pos + record_len > bytes.len() {
            return Err(TarballError::new(
                "invalid_pax_header",
                "PAX record length out of bounds",
            ));
        }
        let body = &bytes[pos + sp + 1..pos + record_len];
        let body = body.strip_suffix(b"\n").ok_or_else(|| {
            TarballError::new("invalid_pax_header", "PAX record missing trailing newline")
        })?;
        let text = std::str::from_utf8(body)
            .map_err(|_| TarballError::new("invalid_pax_header", "non-UTF-8 PAX record body"))?;
        let (key, value) = text.split_once('=').ok_or_else(|| {
            TarballError::new("invalid_pax_header", "PAX record missing '=' separator")
        })?;
        if key.is_empty() || key.contains('\0') {
            return Err(TarballError::new("invalid_pax_header", "invalid PAX key"));
        }
        if key.starts_with("GNU.sparse.") {
            return Err(TarballError::new(
                "unsafe_archive_member_type",
                "sparse tar extensions are rejected",
            ));
        }
        match key {
            "linkpath" => {
                return Err(TarballError::new(
                    "unsafe_archive_member_type",
                    "PAX linkpath entries are rejected",
                ));
            }
            "path" => {
                if global {
                    return Err(TarballError::new(
                        "invalid_pax_header",
                        "PAX global header may not override path",
                    ));
                }
                if value.contains('\0') {
                    return Err(TarballError::new(
                        "unsafe_release_path",
                        "PAX path contains NUL byte",
                    ));
                }
                out.path = Some(value.to_string());
            }
            "size" => {
                if global {
                    return Err(TarballError::new(
                        "invalid_pax_header",
                        "PAX global header may not override size",
                    ));
                }
                let parsed = parse_strict_u64(value)?;
                if parsed > MAX_FILE {
                    return Err(TarballError::new(
                        "archive_member_size_mismatch",
                        "PAX file size exceeds MAX_FILE",
                    ));
                }
                out.size = Some(parsed);
            }
            _ => {}
        }
        pos += record_len;
    }
    Ok(out)
}

struct ParsedMember {
    name: String,
    is_dir: bool,
    size: u64,
}

fn verify_header_checksum(block: &[u8; TAR_BLOCK_SIZE]) -> Result<(), TarballError> {
    let stored = parse_octal_field(&block[148..156], false)?;
    let mut sum_block = *block;
    sum_block[148..156].fill(b' ');
    let computed: u64 = sum_block.iter().map(|&b| u64::from(b)).sum();
    if stored != computed {
        return Err(TarballError::new(
            "invalid_tar_header",
            "tar header checksum mismatch",
        ));
    }
    Ok(())
}

fn verify_ustar_magic(block: &[u8; TAR_BLOCK_SIZE]) -> Result<(), TarballError> {
    if &block[257..263] != b"ustar\0" || &block[263..265] != b"00" {
        return Err(TarballError::new(
            "invalid_tar_header",
            "tar entry is not a valid POSIX ustar header",
        ));
    }
    Ok(())
}

fn drain_trailing_zero_blocks(reader: &mut impl Read) -> Result<(), TarballError> {
    let mut block = [0u8; TAR_BLOCK_SIZE];
    while read_exact_or_eof(reader, &mut block)? {
        if !block.iter().all(|&b| b == 0) {
            return Err(TarballError::new(
                "invalid_tar_stream",
                "unexpected non-zero data after tar end-of-archive marker",
            ));
        }
    }
    Ok(())
}

fn next_tar_member(reader: &mut impl Read) -> Result<Option<ParsedMember>, TarballError> {
    let mut pending_pax: Option<PaxOverrides> = None;
    loop {
        let mut block = [0u8; TAR_BLOCK_SIZE];
        if !read_exact_or_eof(reader, &mut block)? {
            if pending_pax.is_some() {
                return Err(TarballError::new(
                    "invalid_pax_header",
                    "orphan PAX extended header at end of archive",
                ));
            }
            return Ok(None);
        }
        if block.iter().all(|&b| b == 0) {
            if pending_pax.is_some() {
                return Err(TarballError::new(
                    "invalid_pax_header",
                    "orphan PAX extended header before end-of-archive block",
                ));
            }
            drain_trailing_zero_blocks(reader)?;
            return Ok(None);
        }

        verify_header_checksum(&block)?;
        verify_ustar_magic(&block)?;

        let typeflag = block[156];
        let mode = parse_octal_field(&block[100..108], true)? as u32;
        let header_size = parse_octal_field(&block[124..136], true)?;
        let linkname = parse_c_str(&block[157..257])?;
        let devmajor = parse_octal_field(&block[329..337], true)?;
        let devminor = parse_octal_field(&block[337..345], true)?;

        if !linkname.is_empty() {
            return Err(TarballError::new(
                "unsafe_archive_member_type",
                "non-empty linkname in tar header is rejected",
            ));
        }
        if devmajor != 0 || devminor != 0 {
            return Err(TarballError::new(
                "unsafe_archive_member_type",
                "non-zero device major/minor in tar header is rejected",
            ));
        }

        match typeflag {
            b'x' => {
                if pending_pax.is_some() {
                    return Err(TarballError::new(
                        "invalid_pax_header",
                        "consecutive PAX extended headers are rejected",
                    ));
                }
                if header_size > MAX_PAX_RECORD_BYTES {
                    return Err(TarballError::new(
                        "invalid_pax_header",
                        "PAX extended header exceeds maximum size",
                    ));
                }
                let mut buf = vec![0u8; header_size as usize];
                if !read_exact_or_eof(reader, &mut buf)? {
                    return Err(TarballError::new(
                        "truncated_archive_member",
                        "truncated PAX extended header",
                    ));
                }
                let pad = (TAR_BLOCK_SIZE as u64 - (header_size % TAR_BLOCK_SIZE as u64))
                    % TAR_BLOCK_SIZE as u64;
                skip_exact(reader, pad)?;
                pending_pax = Some(parse_pax_records(&buf, false)?);
                continue;
            }
            b'g' => {
                if pending_pax.is_some() {
                    return Err(TarballError::new(
                        "invalid_pax_header",
                        "PAX global header cannot follow per-file PAX header",
                    ));
                }
                if header_size > MAX_PAX_RECORD_BYTES {
                    return Err(TarballError::new(
                        "invalid_pax_header",
                        "PAX global header exceeds maximum size",
                    ));
                }
                let mut buf = vec![0u8; header_size as usize];
                if !read_exact_or_eof(reader, &mut buf)? {
                    return Err(TarballError::new(
                        "truncated_archive_member",
                        "truncated PAX global header",
                    ));
                }
                let pad = (TAR_BLOCK_SIZE as u64 - (header_size % TAR_BLOCK_SIZE as u64))
                    % TAR_BLOCK_SIZE as u64;
                skip_exact(reader, pad)?;
                let _ = parse_pax_records(&buf, true)?;
                continue;
            }
            b'1' => {
                return Err(TarballError::new(
                    "unsafe_archive_member_type",
                    "hardlink entries are rejected",
                ));
            }
            b'2' => {
                return Err(TarballError::new(
                    "unsafe_archive_member_type",
                    "symlink entries are rejected",
                ));
            }
            b'3' | b'4' => {
                return Err(TarballError::new(
                    "unsafe_archive_member_type",
                    "device entries are rejected",
                ));
            }
            b'6' => {
                return Err(TarballError::new(
                    "unsafe_archive_member_type",
                    "FIFO entries are rejected",
                ));
            }
            b'0' | 0 | b'5' => {}
            other => {
                return Err(TarballError::new(
                    "unsafe_archive_member_type",
                    format!("unsupported tar entry typeflag: {other:#x}"),
                ));
            }
        }

        if mode & 0o6000 != 0 {
            return Err(TarballError::new(
                "unsafe_archive_member_mode",
                "setuid/setgid mode bits are rejected",
            ));
        }

        let is_dir = typeflag == b'5';
        let fmt_bits = mode & 0o170000;
        if fmt_bits != 0 {
            let expected_fmt = if is_dir { 0o040000 } else { 0o100000 };
            if fmt_bits != expected_fmt {
                return Err(TarballError::new(
                    "unsafe_archive_member_mode",
                    "file type bits in tar mode conflict with entry type",
                ));
            }
        }

        let pax = pending_pax.take().unwrap_or_default();
        let raw_name = if let Some(path) = pax.path {
            path
        } else {
            let short = parse_c_str(&block[0..100])?;
            let prefix = parse_c_str(&block[345..500])?;
            if prefix.is_empty() {
                short.to_string()
            } else {
                format!("{prefix}/{short}")
            }
        };

        let size = pax.size.unwrap_or(header_size);
        if is_dir && size != 0 {
            return Err(TarballError::new(
                "invalid_tar_header",
                "directory tar entry must have zero size",
            ));
        }
        if size > MAX_FILE {
            return Err(TarballError::new(
                "archive_member_size_mismatch",
                format!("archive member exceeds MAX_FILE: {raw_name}"),
            ));
        }

        let name = if is_dir {
            raw_name.trim_end_matches('/').to_string()
        } else {
            raw_name
        };

        return Ok(Some(ParsedMember { name, is_dir, size }));
    }
}

/// Ensure `path` exists as a private (`0o700` on Unix), non-symlink directory.
pub(super) fn ensure_private_directory(path: &Path) -> Result<(), TarballError> {
    if path.as_os_str().is_empty() {
        return Err(TarballError::new(
            "unsafe_private_directory",
            "empty directory path",
        ));
    }
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.is_dir() {
                return Err(TarballError::new(
                    "unsafe_private_directory",
                    "target is a symlink or not a directory",
                ));
            }
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            #[cfg(unix)]
            {
                let mut builder = fs::DirBuilder::new();
                builder.recursive(true).mode(0o700);
                builder.create(path).map_err(|e| {
                    TarballError::new(
                        "unsafe_private_directory",
                        format!("could not create private directory: {e}"),
                    )
                })?;
            }
            #[cfg(not(unix))]
            {
                fs::create_dir_all(path).map_err(|e| {
                    TarballError::new(
                        "unsafe_private_directory",
                        format!("could not create private directory: {e}"),
                    )
                })?;
            }
        }
        Err(err) => {
            return Err(TarballError::new(
                "unsafe_private_directory",
                format!("stat failed: {err}"),
            ));
        }
    }

    let meta = fs::symlink_metadata(path)
        .map_err(|e| TarballError::new("unsafe_private_directory", format!("stat failed: {e}")))?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err(TarballError::new(
            "unsafe_private_directory",
            "target is a symlink or not a directory",
        ));
    }
    #[cfg(unix)]
    {
        if meta.uid() != rustix::process::geteuid().as_raw() {
            return Err(TarballError::new(
                "unsafe_private_directory",
                "private directory owner mismatch",
            ));
        }
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).map_err(|e| {
            TarballError::new(
                "unsafe_private_directory",
                format!("could not set 0700 permissions: {e}"),
            )
        })?;
    }
    Ok(())
}

/// Resolve `relative_path` under `root`, rejecting traversal or any symlink component inside `root`.
pub(super) fn ensure_no_symlink_inside(
    root: &Path,
    relative_path: &str,
) -> Result<PathBuf, TarballError> {
    if relative_path.is_empty()
        || relative_path.starts_with('/')
        || relative_path.bytes().any(|b| matches!(b, b'\\' | 0))
    {
        return Err(TarballError::new(
            "unsafe_release_path",
            "invalid relative path",
        ));
    }
    let root_meta = fs::symlink_metadata(root)
        .map_err(|e| TarballError::new("unsafe_private_directory", format!("stat failed: {e}")))?;
    if root_meta.file_type().is_symlink() || !root_meta.is_dir() {
        return Err(TarballError::new(
            "unsafe_private_directory",
            "root is a symlink or not a directory",
        ));
    }

    let parts: Vec<&str> = relative_path.split('/').collect();
    let mut current = root.to_path_buf();
    for (idx, part) in parts.iter().enumerate() {
        if matches!(*part, "" | "." | "..") {
            return Err(TarballError::new(
                "unsafe_release_path",
                "path traversal component rejected",
            ));
        }
        current.push(part);
        let is_last = idx + 1 == parts.len();
        match fs::symlink_metadata(&current) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    return Err(TarballError::new(
                        "unsafe_existing_source_path",
                        "symlink encountered inside target tree",
                    ));
                }
                if !is_last && !meta.is_dir() {
                    return Err(TarballError::new(
                        "unsafe_existing_source_path",
                        "non-directory parent encountered inside target tree",
                    ));
                }
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => {
                return Err(TarballError::new(
                    "unsafe_existing_source_path",
                    format!("stat failed: {err}"),
                ));
            }
        }
    }
    Ok(current)
}

fn ensure_safe_parent_dirs(
    destination: &Path,
    relative_file_path: &str,
) -> Result<PathBuf, TarballError> {
    let target = ensure_no_symlink_inside(destination, relative_file_path)?;
    let Some(parent_rel) = relative_file_path.rsplit_once('/').map(|(p, _)| p) else {
        return Ok(target);
    };
    let mut current = destination.to_path_buf();
    for part in parent_rel.split('/') {
        current.push(part);
        match fs::symlink_metadata(&current) {
            Ok(meta) => {
                if meta.file_type().is_symlink() || !meta.is_dir() {
                    return Err(TarballError::new(
                        "unsafe_private_directory",
                        "destination parent is a symlink or non-directory",
                    ));
                }
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                #[cfg(unix)]
                {
                    let mut builder = fs::DirBuilder::new();
                    builder.mode(0o700);
                    builder.create(&current).map_err(|e| {
                        TarballError::new("unsafe_private_directory", format!("mkdir failed: {e}"))
                    })?;
                }
                #[cfg(not(unix))]
                {
                    fs::create_dir(&current).map_err(|e| {
                        TarballError::new("unsafe_private_directory", format!("mkdir failed: {e}"))
                    })?;
                }
            }
            Err(err) => {
                return Err(TarballError::new(
                    "unsafe_private_directory",
                    format!("stat failed: {err}"),
                ));
            }
        }
    }
    Ok(target)
}

fn open_exclusive_extracted_file(target: &Path) -> Result<File, TarballError> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    options
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    options.open(target).map_err(|e| {
        TarballError::new(
            "unsafe_or_unlisted_archive_member",
            format!("exclusive create failed for {}: {e}", target.display()),
        )
    })
}

fn extract_member_to_file(
    reader: &mut impl Read,
    target: &Path,
    expected: &ExpectedEntry,
) -> Result<(), TarballError> {
    let mut output = open_exclusive_extracted_file(target)?;
    let outcome = (|| -> Result<(), TarballError> {
        let mut hasher = Sha256::new();
        let mut remaining = expected.size;
        let mut buf = vec![0u8; IO_CHUNK_SIZE];

        while remaining > 0 {
            let want = remaining.min(buf.len() as u64) as usize;
            let n = reader.read(&mut buf[..want]).map_err(|e| {
                TarballError::new("invalid_tar_stream", format!("member read failed: {e}"))
            })?;
            if n == 0 {
                return Err(TarballError::new(
                    "truncated_archive_member",
                    "unexpected EOF while reading archive member",
                ));
            }
            output.write_all(&buf[..n]).map_err(|e| {
                TarballError::new("extraction_io_error", format!("write failed: {e}"))
            })?;
            hasher.update(&buf[..n]);
            remaining -= n as u64;
        }

        output
            .flush()
            .map_err(|e| TarballError::new("extraction_io_error", format!("flush failed: {e}")))?;

        let actual_sha256 = format!("{:x}", hasher.finalize());
        if actual_sha256 != expected.sha256 {
            return Err(TarballError::new(
                "archive_member_hash_mismatch",
                format!("sha256 mismatch for {}", target.display()),
            ));
        }

        #[cfg(unix)]
        output
            .set_permissions(fs::Permissions::from_mode(0o644))
            .map_err(|e| {
                TarballError::new("extraction_io_error", format!("chmod 0644 failed: {e}"))
            })?;

        Ok(())
    })();

    if outcome.is_err() {
        drop(output);
        let _ = fs::remove_file(target);
    }
    outcome
}

/// Verify and unpack a `.tar.gz` stream from `reader` into `destination`.
///
/// Enforces:
/// - `MAX_ARCHIVE` compressed byte limit and exact compressed SHA-256 digest
/// - `MAX_FILE` per-entry and `MAX_UNPACKED` total payload bounds
/// - POSIX ustar/PAX parsing rejecting symlinks, hardlinks, devices, FIFOs, setuid/setgid, and path traversal
/// - UTF-16 `MAX_RELEASE_PATH = 250` boundary and manifest-exact file set without duplicates or omissions
pub(super) fn unpack_verified_reader<R: Read>(
    reader: R,
    expected_archive_sha256: &str,
    expected_files: &ExpectedFiles,
    destination: &Path,
) -> Result<VerifiedArchive, TarballError> {
    if !is_valid_sha256_hex(expected_archive_sha256) {
        return Err(TarballError::new(
            "invalid_release_identity",
            "expected archive sha256 must be 64 lowercase hex characters",
        ));
    }
    validate_expected_files(expected_files)?;
    ensure_private_directory(destination)?;

    let compressed = CompressedHashingReader::new(reader, MAX_ARCHIVE);
    let gz = GzDecoder::new(BufReader::new(compressed));
    let mut tar_stream = BoundedStream::new(gz, MAX_DECOMPRESSED_STREAM);

    let mut seen = BTreeSet::new();
    let mut total_unpacked: u64 = 0;
    let mut member_count: usize = 0;

    while let Some(member) = next_tar_member(&mut tar_stream)? {
        member_count += 1;
        if member_count > MAX_ARCHIVE_MEMBERS {
            return Err(TarballError::new(
                "invalid_release_file_list",
                "archive member count exceeds limit",
            ));
        }

        if member.is_dir {
            if !is_allowed_directory_path(&member.name, expected_files) {
                return Err(TarballError::new(
                    "unexpected_archive_directory",
                    format!("unexpected archive directory: {}", member.name),
                ));
            }
            continue;
        }

        if !is_allowed_release_path(&member.name) {
            return Err(TarballError::new(
                "unsafe_or_unlisted_archive_member",
                format!("disallowed archive member path: {}", member.name),
            ));
        }
        let Some(expected) = expected_files.get(&member.name) else {
            return Err(TarballError::new(
                "unsafe_or_unlisted_archive_member",
                format!("unlisted archive member: {}", member.name),
            ));
        };
        if seen.contains(&member.name) {
            return Err(TarballError::new(
                "unsafe_or_unlisted_archive_member",
                format!("duplicate archive member: {}", member.name),
            ));
        }
        if member.size != expected.size {
            return Err(TarballError::new(
                "archive_member_size_mismatch",
                format!("member size mismatch for {}", member.name),
            ));
        }

        total_unpacked = total_unpacked.checked_add(member.size).ok_or_else(|| {
            TarballError::new("invalid_release_total_size", "unpacked total overflow")
        })?;
        if total_unpacked > MAX_UNPACKED {
            return Err(TarballError::new(
                "invalid_release_total_size",
                "total unpacked bytes exceed MAX_UNPACKED",
            ));
        }

        let target = ensure_safe_parent_dirs(destination, &member.name)?;
        extract_member_to_file(&mut tar_stream, &target, expected)?;

        let pad =
            (TAR_BLOCK_SIZE as u64 - (member.size % TAR_BLOCK_SIZE as u64)) % TAR_BLOCK_SIZE as u64;
        skip_exact(&mut tar_stream, pad)?;

        seen.insert(member.name);
    }

    if seen.len() != expected_files.len() {
        return Err(TarballError::new(
            "missing_archive_member",
            "archive is missing one or more manifest-listed files",
        ));
    }

    let mut drain = [0u8; TAR_BLOCK_SIZE];
    loop {
        let n = tar_stream.read(&mut drain).map_err(|e| {
            TarballError::new("invalid_tar_stream", format!("gzip drain failed: {e}"))
        })?;
        if n == 0 {
            break;
        }
        if drain[..n].iter().any(|&b| b != 0) {
            return Err(TarballError::new(
                "invalid_tar_stream",
                "unexpected non-zero trailing data in gzip stream",
            ));
        }
    }

    let mut buf_reader = tar_stream.into_inner().into_inner();
    let mut trailing = [0u8; 1];
    let trailing_read = buf_reader.read(&mut trailing).map_err(|e| {
        TarballError::new("archive_unreadable", format!("trailing check failed: {e}"))
    })?;
    if trailing_read != 0 {
        return Err(TarballError::new(
            "archive_hash_or_size_mismatch",
            "unexpected trailing bytes after gzip stream",
        ));
    }

    let (actual_archive_sha256, archive_size) = buf_reader.into_inner().finish_hex();
    if actual_archive_sha256 != expected_archive_sha256 {
        return Err(TarballError::new(
            "archive_hash_or_size_mismatch",
            "archive sha256 mismatch",
        ));
    }

    Ok(VerifiedArchive {
        archive_sha256: actual_archive_sha256,
        archive_size,
        total_unpacked,
        extracted_files: seen,
    })
}

/// Pre-verify `archive_path` SHA-256 and `MAX_ARCHIVE` bound, then safely extract into `destination`.
#[allow(dead_code)]
pub(super) fn unpack_verified(
    archive_path: &Path,
    expected_archive_sha256: &str,
    expected_files: &ExpectedFiles,
    destination: &Path,
) -> Result<VerifiedArchive, TarballError> {
    verify_file_sha256(archive_path, expected_archive_sha256, MAX_ARCHIVE)?;
    let file = open_regular_file_readonly(archive_path)?;
    unpack_verified_reader(file, expected_archive_sha256, expected_files, destination)
}

fn sync_dir(dir: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        File::open(dir)?.sync_all()?;
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
    }
    Ok(())
}

fn validate_plain_target_parent_and_file(path: &Path) -> Result<(&Path, &str), TarballError> {
    let parent = path.parent().ok_or_else(|| {
        TarballError::new("unsafe_staging_path", "target path has no parent directory")
    })?;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| !n.is_empty() && !n.contains('\0') && !n.contains('\\') && !n.contains('/'))
        .ok_or_else(|| TarballError::new("unsafe_staging_path", "invalid target file name"))?;

    let parent_meta = fs::symlink_metadata(parent).map_err(|e| {
        TarballError::new(
            "unsafe_staging_path",
            format!("parent directory unavailable: {e}"),
        )
    })?;
    if parent_meta.file_type().is_symlink() || !parent_meta.is_dir() {
        return Err(TarballError::new(
            "unsafe_staging_path",
            "target parent is a symlink or not a directory",
        ));
    }

    match fs::symlink_metadata(path) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.is_file() {
                return Err(TarballError::new(
                    "unsafe_staging_path",
                    "existing target is a symlink or not a plain file",
                ));
            }
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        Err(err) => {
            return Err(TarballError::new(
                "unsafe_staging_path",
                format!("stat failed on target: {err}"),
            ));
        }
    }

    Ok((parent, name))
}

fn make_temp_sibling(parent: &Path, name: &str) -> PathBuf {
    parent.join(format!(".{name}.{:032x}.tmp", rand::random::<u128>()))
}

fn create_temp_file(temporary: &Path) -> Result<File, TarballError> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    options
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    options.open(temporary).map_err(|e| {
        TarballError::new(
            "atomic_stage_failed",
            format!("could not create temporary file: {e}"),
        )
    })
}

/// Atomically write `contents` to `path` via an exclusive sibling temporary file and `rename`.
#[allow(dead_code)]
pub(super) fn atomic_write_file(
    path: &Path,
    contents: &[u8],
    mode: u32,
) -> Result<(), TarballError> {
    if mode & 0o6000 != 0 {
        return Err(TarballError::new(
            "unsafe_archive_member_mode",
            "setuid/setgid bits are rejected",
        ));
    }
    if contents.len() as u64 > MAX_FILE {
        return Err(TarballError::new(
            "invalid_release_file_size_or_duplicate",
            "file payload exceeds MAX_FILE",
        ));
    }
    let (parent, name) = validate_plain_target_parent_and_file(path)?;
    let temporary = make_temp_sibling(parent, name);

    let outcome = (|| -> Result<(), TarballError> {
        let mut file = create_temp_file(&temporary)?;
        file.write_all(contents)
            .map_err(|e| TarballError::new("atomic_stage_failed", format!("write failed: {e}")))?;
        file.flush()
            .map_err(|e| TarballError::new("atomic_stage_failed", format!("flush failed: {e}")))?;
        file.sync_all()
            .map_err(|e| TarballError::new("atomic_stage_failed", format!("sync failed: {e}")))?;
        #[cfg(unix)]
        file.set_permissions(fs::Permissions::from_mode(mode & 0o777))
            .map_err(|e| TarballError::new("atomic_stage_failed", format!("chmod failed: {e}")))?;
        drop(file);
        fs::rename(&temporary, path)
            .map_err(|e| TarballError::new("atomic_stage_failed", format!("rename failed: {e}")))?;
        sync_dir(parent).map_err(|e| {
            TarballError::new("atomic_stage_failed", format!("dir sync failed: {e}"))
        })?;
        Ok(())
    })();

    if outcome.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    outcome
}

/// Atomically replace `target` with the contents of regular file `source` via a sibling temporary file.
#[allow(dead_code)]
pub(super) fn atomic_replace_file(
    source: &Path,
    target: &Path,
    mode: u32,
) -> Result<(), TarballError> {
    if mode & 0o6000 != 0 {
        return Err(TarballError::new(
            "unsafe_archive_member_mode",
            "setuid/setgid bits are rejected",
        ));
    }
    let mut src = open_regular_file_readonly(source)?;
    let (parent, name) = validate_plain_target_parent_and_file(target)?;
    let temporary = make_temp_sibling(parent, name);

    let outcome = (|| -> Result<(), TarballError> {
        let mut dst = create_temp_file(&temporary)?;
        let mut total: u64 = 0;
        let mut buf = vec![0u8; IO_CHUNK_SIZE];
        loop {
            let n = src.read(&mut buf).map_err(|e| {
                TarballError::new("atomic_stage_failed", format!("source read failed: {e}"))
            })?;
            if n == 0 {
                break;
            }
            total = total.checked_add(n as u64).ok_or_else(|| {
                TarballError::new("invalid_release_file_size_or_duplicate", "size overflow")
            })?;
            if total > MAX_FILE {
                return Err(TarballError::new(
                    "invalid_release_file_size_or_duplicate",
                    "source file exceeds MAX_FILE",
                ));
            }
            dst.write_all(&buf[..n]).map_err(|e| {
                TarballError::new("atomic_stage_failed", format!("temp write failed: {e}"))
            })?;
        }
        dst.flush()
            .map_err(|e| TarballError::new("atomic_stage_failed", format!("flush failed: {e}")))?;
        dst.sync_all()
            .map_err(|e| TarballError::new("atomic_stage_failed", format!("sync failed: {e}")))?;
        #[cfg(unix)]
        dst.set_permissions(fs::Permissions::from_mode(mode & 0o777))
            .map_err(|e| TarballError::new("atomic_stage_failed", format!("chmod failed: {e}")))?;
        drop(dst);
        fs::rename(&temporary, target)
            .map_err(|e| TarballError::new("atomic_stage_failed", format!("rename failed: {e}")))?;
        sync_dir(parent).map_err(|e| {
            TarballError::new("atomic_stage_failed", format!("dir sync failed: {e}"))
        })?;
        Ok(())
    })();

    if outcome.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    outcome
}

/// Validate that a `www/current` release symlink target points safely inside `releases/`.
#[allow(dead_code)]
pub(super) fn validate_release_symlink_target(target: &str) -> Result<(), TarballError> {
    if target.is_empty()
        || target.starts_with('/')
        || target.bytes().any(|b| matches!(b, b'\\' | 0))
        || target.len() > MAX_RELEASE_PATH * 3
        || target.encode_utf16().count() > MAX_RELEASE_PATH
        || !target.starts_with("releases/")
    {
        return Err(TarballError::new(
            "unsafe_previous_release_target",
            "release symlink target must be a relative path under releases/",
        ));
    }
    if target
        .split('/')
        .any(|part| matches!(part, "" | "." | ".."))
    {
        return Err(TarballError::new(
            "unsafe_previous_release_target",
            "release symlink target contains traversal or empty segments",
        ));
    }
    Ok(())
}

/// Atomically create or replace symlink `link_path` pointing to `target`.
#[allow(dead_code)]
pub(super) fn atomic_swap_symlink(link_path: &Path, target: &str) -> Result<(), TarballError> {
    if target.is_empty()
        || target.bytes().any(|b| b == 0)
        || target.encode_utf16().count() > MAX_RELEASE_PATH
    {
        return Err(TarballError::new(
            "unsafe_previous_release_target",
            "invalid symlink target",
        ));
    }
    let parent = link_path.parent().ok_or_else(|| {
        TarballError::new(
            "unsafe_staging_path",
            "symlink path has no parent directory",
        )
    })?;
    let name = link_path
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| !n.is_empty() && !n.contains('\0') && !n.contains('\\') && !n.contains('/'))
        .ok_or_else(|| TarballError::new("unsafe_staging_path", "invalid symlink file name"))?;

    let parent_meta = fs::symlink_metadata(parent).map_err(|e| {
        TarballError::new("unsafe_staging_path", format!("parent stat failed: {e}"))
    })?;
    if parent_meta.file_type().is_symlink() || !parent_meta.is_dir() {
        return Err(TarballError::new(
            "unsafe_staging_path",
            "symlink parent is a symlink or not a directory",
        ));
    }

    match fs::symlink_metadata(link_path) {
        Ok(meta) => {
            if !meta.file_type().is_symlink() {
                return Err(TarballError::new(
                    "static_current_must_be_release_symlink",
                    "existing target is not a symlink",
                ));
            }
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        Err(err) => {
            return Err(TarballError::new(
                "unsafe_staging_path",
                format!("symlink stat failed: {err}"),
            ));
        }
    }

    #[cfg(unix)]
    {
        let temporary = make_temp_sibling(parent, name);
        symlink(target, &temporary).map_err(|e| {
            TarballError::new("atomic_stage_failed", format!("symlink create failed: {e}"))
        })?;
        if let Err(err) = fs::rename(&temporary, link_path) {
            let _ = fs::remove_file(&temporary);
            return Err(TarballError::new(
                "atomic_stage_failed",
                format!("symlink rename failed: {err}"),
            ));
        }
        sync_dir(parent).map_err(|e| {
            TarballError::new("atomic_stage_failed", format!("dir sync failed: {e}"))
        })?;
        Ok(())
    }

    #[cfg(not(unix))]
    {
        let _ = name;
        Err(TarballError::new(
            "unsupported_platform",
            "atomic symlink swap is only supported on Unix",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::Compression;
    use flate2::write::GzEncoder;

    struct TarEntryBuilder {
        name: String,
        prefix: String,
        typeflag: u8,
        mode: u32,
        size_override: Option<u64>,
        linkname: String,
        devmajor: u64,
        devminor: u64,
        magic: [u8; 6],
        version: [u8; 2],
        pax_records: Vec<(String, String)>,
        payload: Vec<u8>,
        corrupt_checksum: bool,
    }

    impl TarEntryBuilder {
        fn file(path: &str, payload: &[u8]) -> Self {
            Self {
                name: path.to_string(),
                prefix: String::new(),
                typeflag: b'0',
                mode: 0o644,
                size_override: None,
                linkname: String::new(),
                devmajor: 0,
                devminor: 0,
                magic: *b"ustar\0",
                version: *b"00",
                pax_records: Vec::new(),
                payload: payload.to_vec(),
                corrupt_checksum: false,
            }
        }

        fn dir(path: &str) -> Self {
            Self {
                name: path.to_string(),
                prefix: String::new(),
                typeflag: b'5',
                mode: 0o755,
                size_override: None,
                linkname: String::new(),
                devmajor: 0,
                devminor: 0,
                magic: *b"ustar\0",
                version: *b"00",
                pax_records: Vec::new(),
                payload: Vec::new(),
                corrupt_checksum: false,
            }
        }
    }

    fn write_octal(buf: &mut [u8], value: u64) {
        let width = buf.len() - 1;
        let formatted = format!("{value:0width$o}");
        let bytes = formatted.as_bytes();
        let src = &bytes[bytes.len().saturating_sub(width)..];
        buf[..src.len()].copy_from_slice(src);
        buf[width] = 0;
    }

    fn format_pax_record(key: &str, value: &str) -> Vec<u8> {
        let body = format!(" {key}={value}\n");
        let mut len = body.len() + 1;
        loop {
            let digits = len.to_string().len();
            if digits + body.len() == len {
                return format!("{len}{body}").into_bytes();
            }
            len = digits + body.len();
        }
    }

    fn build_ustar_header(
        prefix: &str,
        name: &str,
        typeflag: u8,
        mode: u32,
        size: u64,
        linkname: &str,
        devmajor: u64,
        devminor: u64,
        magic: [u8; 6],
        version: [u8; 2],
        corrupt_checksum: bool,
    ) -> [u8; TAR_BLOCK_SIZE] {
        let mut block = [0u8; TAR_BLOCK_SIZE];
        let name_bytes = name.as_bytes();
        let name_len = name_bytes.len().min(100);
        block[..name_len].copy_from_slice(&name_bytes[..name_len]);

        write_octal(&mut block[100..108], u64::from(mode));
        write_octal(&mut block[108..116], 0);
        write_octal(&mut block[116..124], 0);
        write_octal(&mut block[124..136], size);
        write_octal(&mut block[136..148], 0);

        block[148..156].fill(b' ');
        block[156] = typeflag;

        let link_bytes = linkname.as_bytes();
        let link_len = link_bytes.len().min(100);
        block[157..157 + link_len].copy_from_slice(&link_bytes[..link_len]);

        block[257..263].copy_from_slice(&magic);
        block[263..265].copy_from_slice(&version);
        write_octal(&mut block[329..337], devmajor);
        write_octal(&mut block[337..345], devminor);

        let prefix_bytes = prefix.as_bytes();
        let prefix_len = prefix_bytes.len().min(155);
        block[345..345 + prefix_len].copy_from_slice(&prefix_bytes[..prefix_len]);

        let sum: u32 = block.iter().map(|&b| u32::from(b)).sum();
        let final_sum = if corrupt_checksum { sum + 1 } else { sum };
        let cksum = format!("{final_sum:06o}\0 ");
        block[148..156].copy_from_slice(cksum.as_bytes());
        block
    }

    fn pad_to_block(out: &mut Vec<u8>, size: usize) {
        let rem = size % TAR_BLOCK_SIZE;
        if rem != 0 {
            out.extend(std::iter::repeat_n(0u8, TAR_BLOCK_SIZE - rem));
        }
    }

    fn build_tar_bytes(
        global_pax: &[(String, String)],
        entries: &[TarEntryBuilder],
        trailing_non_zero: bool,
    ) -> Vec<u8> {
        let mut tar = Vec::new();
        if !global_pax.is_empty() {
            let mut pax = Vec::new();
            for (k, v) in global_pax {
                pax.extend_from_slice(&format_pax_record(k, v));
            }
            let header = build_ustar_header(
                "",
                "pax_global_header",
                b'g',
                0o644,
                pax.len() as u64,
                "",
                0,
                0,
                *b"ustar\0",
                *b"00",
                false,
            );
            tar.extend_from_slice(&header);
            tar.extend_from_slice(&pax);
            pad_to_block(&mut tar, pax.len());
        }

        for entry in entries {
            if !entry.pax_records.is_empty() {
                let mut pax = Vec::new();
                for (k, v) in &entry.pax_records {
                    pax.extend_from_slice(&format_pax_record(k, v));
                }
                let pax_header = build_ustar_header(
                    "",
                    "PaxHeader/entry",
                    b'x',
                    0o644,
                    pax.len() as u64,
                    "",
                    0,
                    0,
                    *b"ustar\0",
                    *b"00",
                    false,
                );
                tar.extend_from_slice(&pax_header);
                tar.extend_from_slice(&pax);
                pad_to_block(&mut tar, pax.len());
            }

            let size = entry.size_override.unwrap_or(entry.payload.len() as u64);
            let header = build_ustar_header(
                &entry.prefix,
                &entry.name,
                entry.typeflag,
                entry.mode,
                size,
                &entry.linkname,
                entry.devmajor,
                entry.devminor,
                entry.magic,
                entry.version,
                entry.corrupt_checksum,
            );
            tar.extend_from_slice(&header);
            tar.extend_from_slice(&entry.payload);
            pad_to_block(&mut tar, entry.payload.len());
        }

        tar.extend_from_slice(&[0u8; TAR_BLOCK_SIZE * 2]);
        if trailing_non_zero {
            let mut junk = [0u8; TAR_BLOCK_SIZE];
            junk[0] = b'X';
            tar.extend_from_slice(&junk);
        }
        tar
    }

    fn gzip_bytes(raw: &[u8]) -> Vec<u8> {
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(raw).unwrap();
        encoder.finish().unwrap()
    }

    fn expected_from_files(files: &[(&str, &[u8])]) -> ExpectedFiles {
        let mut map = BTreeMap::new();
        for (path, data) in files {
            map.insert(
                (*path).to_string(),
                ExpectedEntry {
                    size: data.len() as u64,
                    sha256: sha256_bytes(data),
                },
            );
        }
        map
    }

    #[test]
    fn unpacks_verified_ustar_and_pax_archive() {
        let index = b"<!doctype html><html></html>";
        let app = b"console.log('ok');";
        let compose = b"services: {}\n";
        let fn_index = b"Deno.serve(() => new Response('ok'));";
        let migration = b"-- verified migration\nselect 1;\n";
        let relay = b"#!/usr/bin/env python3\n";

        let long_asset = format!("site/assets/{}.js", "a".repeat(120));
        let long_asset_bytes = b"export const v = 1;";

        let expected = expected_from_files(&[
            ("site/index.html", index),
            ("site/assets/app.js", app),
            (&long_asset, long_asset_bytes),
            ("deploy/hostinger/compose.yml", compose),
            ("supabase/functions/files/index.ts", fn_index),
            ("supabase/migrations/20260101000000_init.sql", migration),
            ("scripts/mail-relay.py", relay),
        ]);

        let mut ustar_split = TarEntryBuilder::file("index.ts", fn_index);
        ustar_split.prefix = "supabase/functions/files".to_string();

        let mut pax_long = TarEntryBuilder::file("truncated_placeholder", long_asset_bytes);
        pax_long
            .pax_records
            .push(("path".to_string(), long_asset.clone()));
        pax_long
            .pax_records
            .push(("mtime".to_string(), "1734440000.123".to_string()));

        let tar = build_tar_bytes(
            &[(
                "comment".to_string(),
                "0123456789abcdef0123456789abcdef01234567".to_string(),
            )],
            &[
                TarEntryBuilder::dir("site/"),
                TarEntryBuilder::dir("site/assets/"),
                TarEntryBuilder::file("site/index.html", index),
                TarEntryBuilder::file("site/assets/app.js", app),
                pax_long,
                TarEntryBuilder::file("deploy/hostinger/compose.yml", compose),
                ustar_split,
                TarEntryBuilder::file("supabase/migrations/20260101000000_init.sql", migration),
                TarEntryBuilder::file("scripts/mail-relay.py", relay),
            ],
            false,
        );
        let tgz = gzip_bytes(&tar);
        let archive_sha = sha256_bytes(&tgz);

        let temp = tempfile::tempdir().unwrap();
        let archive_path = temp.path().join("release.tar.gz");
        fs::write(&archive_path, &tgz).unwrap();
        let dest = temp.path().join("stage");

        let verified = unpack_verified(&archive_path, &archive_sha, &expected, &dest).unwrap();
        assert_eq!(verified.archive_sha256, archive_sha);
        assert_eq!(verified.archive_size, tgz.len() as u64);
        assert_eq!(verified.extracted_files.len(), expected.len());
        assert_eq!(fs::read(dest.join("site/index.html")).unwrap(), index);
        assert_eq!(fs::read(dest.join(&long_asset)).unwrap(), long_asset_bytes);
        assert_eq!(
            fs::read(dest.join("supabase/functions/files/index.ts")).unwrap(),
            fn_index
        );

        #[cfg(unix)]
        {
            assert_eq!(
                fs::metadata(&dest).unwrap().permissions().mode() & 0o777,
                0o700
            );
            assert_eq!(
                fs::metadata(dest.join("site/index.html"))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o644
            );
        }
    }

    #[test]
    fn enforces_utf16_max_release_path_boundary() {
        for suffix in ["ä", "甲", "😀"] {
            let exact = format!(
                "site/{}{suffix}",
                "甲".repeat(MAX_RELEASE_PATH - 5 - suffix.encode_utf16().count())
            );
            assert_eq!(exact.encode_utf16().count(), MAX_RELEASE_PATH);
            assert!(is_allowed_release_path(&exact), "{exact}");

            let data = b"ok";
            let expected = expected_from_files(&[(&exact, data)]);
            let mut entry = TarEntryBuilder::file("placeholder", data);
            entry.pax_records.push(("path".to_string(), exact.clone()));
            let tgz = gzip_bytes(&build_tar_bytes(&[], &[entry], false));
            let sha = sha256_bytes(&tgz);
            let temp = tempfile::tempdir().unwrap();
            let dest = temp.path().join("stage_exact");
            assert!(unpack_verified_reader(&tgz[..], &sha, &expected, &dest).is_ok());

            let over = format!("{exact}x");
            assert_eq!(over.encode_utf16().count(), MAX_RELEASE_PATH + 1);
            assert!(!is_allowed_release_path(&over));
        }
    }

    #[test]
    fn rejects_archive_and_member_digest_or_size_mismatches() {
        let data = b"hello release";
        let expected = expected_from_files(&[("site/index.html", data)]);
        let tgz = gzip_bytes(&build_tar_bytes(
            &[],
            &[TarEntryBuilder::file("site/index.html", data)],
            false,
        ));
        let good_sha = sha256_bytes(&tgz);

        let temp = tempfile::tempdir().unwrap();
        let archive_path = temp.path().join("release.tar.gz");
        fs::write(&archive_path, &tgz).unwrap();

        let bad_sha = "0".repeat(64);
        assert_eq!(
            unpack_verified(&archive_path, &bad_sha, &expected, &temp.path().join("d1"))
                .unwrap_err()
                .code,
            "archive_hash_or_size_mismatch"
        );

        let mut wrong_member_hash = expected.clone();
        wrong_member_hash.get_mut("site/index.html").unwrap().sha256 = "a".repeat(64);
        assert_eq!(
            unpack_verified_reader(
                &tgz[..],
                &good_sha,
                &wrong_member_hash,
                &temp.path().join("d2")
            )
            .unwrap_err()
            .code,
            "archive_member_hash_mismatch"
        );

        let mut wrong_member_size = expected.clone();
        wrong_member_size.get_mut("site/index.html").unwrap().size += 1;
        assert_eq!(
            unpack_verified_reader(
                &tgz[..],
                &good_sha,
                &wrong_member_size,
                &temp.path().join("d3")
            )
            .unwrap_err()
            .code,
            "archive_member_size_mismatch"
        );

        let mut missing_member = expected.clone();
        missing_member.insert(
            "site/other.js".to_string(),
            ExpectedEntry {
                size: 2,
                sha256: sha256_bytes(b"ok"),
            },
        );
        assert_eq!(
            unpack_verified_reader(
                &tgz[..],
                &good_sha,
                &missing_member,
                &temp.path().join("d4")
            )
            .unwrap_err()
            .code,
            "missing_archive_member"
        );
    }

    #[test]
    fn rejects_symlinks_hardlinks_devices_fifos_and_setuid_setgid() {
        let data = b"ok";
        let expected = expected_from_files(&[("site/index.html", data)]);

        let cases: &[(&str, fn(&mut TarEntryBuilder))] = &[
            ("symlink", |e| {
                e.typeflag = b'2';
                e.linkname = "/etc/passwd".to_string();
                e.payload.clear();
            }),
            ("hardlink", |e| {
                e.typeflag = b'1';
                e.linkname = "site/index.html".to_string();
                e.payload.clear();
            }),
            ("char_device", |e| {
                e.typeflag = b'3';
                e.devmajor = 1;
                e.devminor = 3;
                e.payload.clear();
            }),
            ("block_device", |e| {
                e.typeflag = b'4';
                e.devmajor = 8;
                e.devminor = 0;
                e.payload.clear();
            }),
            ("fifo", |e| {
                e.typeflag = b'6';
                e.payload.clear();
            }),
            ("non_empty_linkname_on_reg", |e| {
                e.linkname = "site/other".to_string();
            }),
            ("nonzero_dev_on_reg", |e| {
                e.devmajor = 1;
            }),
            ("setuid", |e| {
                e.mode = 0o4755;
            }),
            ("setgid", |e| {
                e.mode = 0o2755;
            }),
            ("mode_iflnk", |e| {
                e.mode = 0o120777;
            }),
            ("pax_linkpath", |e| {
                e.pax_records
                    .push(("linkpath".to_string(), "/etc/shadow".to_string()));
            }),
        ];

        for (label, mutate) in cases {
            let mut bad = TarEntryBuilder::file("site/index.html", data);
            mutate(&mut bad);
            let tgz = gzip_bytes(&build_tar_bytes(&[], &[bad], false));
            let sha = sha256_bytes(&tgz);
            let temp = tempfile::tempdir().unwrap();
            let err = unpack_verified_reader(&tgz[..], &sha, &expected, &temp.path().join("dest"))
                .unwrap_err();
            assert!(
                matches!(
                    err.code,
                    "unsafe_archive_member_type" | "unsafe_archive_member_mode"
                ),
                "{label} gave unexpected error: {err}"
            );
        }
    }

    #[test]
    fn rejects_path_traversal_duplicates_unexpected_dirs_and_corrupt_headers() {
        let data = b"ok";
        let expected = expected_from_files(&[("site/index.html", data)]);

        for bad_path in [
            "../etc/passwd",
            "site/../secret.txt",
            "/site/index.html",
            "site//index.html",
            "site/./index.html",
            "site/sub\\index.html",
            "site/.env.local",
            "site/.env.example",
            "deploy/hostinger/.git/config",
            "site/private/key.pem",
            "site/node_modules/pkg/index.js",
            "scripts/evil.py",
        ] {
            let mut entry = TarEntryBuilder::file("placeholder", data);
            entry
                .pax_records
                .push(("path".to_string(), bad_path.to_string()));
            let tgz = gzip_bytes(&build_tar_bytes(&[], &[entry], false));
            let sha = sha256_bytes(&tgz);
            let temp = tempfile::tempdir().unwrap();
            assert!(
                unpack_verified_reader(&tgz[..], &sha, &expected, &temp.path().join("d")).is_err(),
                "path should have been rejected: {bad_path}"
            );
        }

        // Duplicate regular file entry
        let dup_tar = build_tar_bytes(
            &[],
            &[
                TarEntryBuilder::file("site/index.html", data),
                TarEntryBuilder::file("site/index.html", data),
            ],
            false,
        );
        let dup_tgz = gzip_bytes(&dup_tar);
        let temp = tempfile::tempdir().unwrap();
        assert_eq!(
            unpack_verified_reader(
                &dup_tgz[..],
                &sha256_bytes(&dup_tgz),
                &expected,
                &temp.path().join("dup")
            )
            .unwrap_err()
            .code,
            "unsafe_or_unlisted_archive_member"
        );

        // Unexpected directory entry
        let bad_dir_tgz = gzip_bytes(&build_tar_bytes(
            &[],
            &[
                TarEntryBuilder::dir("site/other/"),
                TarEntryBuilder::file("site/index.html", data),
            ],
            false,
        ));
        assert_eq!(
            unpack_verified_reader(
                &bad_dir_tgz[..],
                &sha256_bytes(&bad_dir_tgz),
                &expected,
                &temp.path().join("baddir")
            )
            .unwrap_err()
            .code,
            "unexpected_archive_directory"
        );

        // Bad header checksum
        let mut bad_cksum = TarEntryBuilder::file("site/index.html", data);
        bad_cksum.corrupt_checksum = true;
        let bad_cksum_tgz = gzip_bytes(&build_tar_bytes(&[], &[bad_cksum], false));
        assert_eq!(
            unpack_verified_reader(
                &bad_cksum_tgz[..],
                &sha256_bytes(&bad_cksum_tgz),
                &expected,
                &temp.path().join("cksum")
            )
            .unwrap_err()
            .code,
            "invalid_tar_header"
        );

        // Bad ustar magic
        let mut bad_magic = TarEntryBuilder::file("site/index.html", data);
        bad_magic.magic = *b"ustar ";
        let bad_magic_tgz = gzip_bytes(&build_tar_bytes(&[], &[bad_magic], false));
        assert_eq!(
            unpack_verified_reader(
                &bad_magic_tgz[..],
                &sha256_bytes(&bad_magic_tgz),
                &expected,
                &temp.path().join("magic")
            )
            .unwrap_err()
            .code,
            "invalid_tar_header"
        );

        // Trailing non-zero block after EOF marker
        let trailing_tgz = gzip_bytes(&build_tar_bytes(
            &[],
            &[TarEntryBuilder::file("site/index.html", data)],
            true,
        ));
        assert_eq!(
            unpack_verified_reader(
                &trailing_tgz[..],
                &sha256_bytes(&trailing_tgz),
                &expected,
                &temp.path().join("trailing")
            )
            .unwrap_err()
            .code,
            "invalid_tar_stream"
        );

        // PAX global header attempting to override path
        let global_bad_tgz = gzip_bytes(&build_tar_bytes(
            &[("path".to_string(), "site/index.html".to_string())],
            &[TarEntryBuilder::file("site/index.html", data)],
            false,
        ));
        assert_eq!(
            unpack_verified_reader(
                &global_bad_tgz[..],
                &sha256_bytes(&global_bad_tgz),
                &expected,
                &temp.path().join("global")
            )
            .unwrap_err()
            .code,
            "invalid_pax_header"
        );
    }

    #[test]
    fn enforces_archive_file_and_unpacked_size_caps() {
        let temp = tempfile::tempdir().unwrap();
        let small = temp.path().join("small.bin");
        fs::write(&small, b"123456").unwrap();
        assert_eq!(
            verify_file_sha256(&small, &sha256_bytes(b"123456"), 5)
                .unwrap_err()
                .code,
            "archive_hash_or_size_mismatch"
        );

        // Expected entry over MAX_FILE rejected before extraction.
        let mut over_file = BTreeMap::new();
        over_file.insert(
            "site/index.html".to_string(),
            ExpectedEntry {
                size: MAX_FILE + 1,
                sha256: "a".repeat(64),
            },
        );
        let dummy = gzip_bytes(&build_tar_bytes(&[], &[], false));
        assert_eq!(
            unpack_verified_reader(
                &dummy[..],
                &sha256_bytes(&dummy),
                &over_file,
                &temp.path().join("over_file")
            )
            .unwrap_err()
            .code,
            "invalid_release_file_size_or_duplicate"
        );

        // 9 x 64 MiB expected entries = 576 MiB > MAX_UNPACKED (512 MiB).
        let mut over_total = BTreeMap::new();
        for i in 0..9 {
            over_total.insert(
                format!("site/chunk-{i}.bin"),
                ExpectedEntry {
                    size: MAX_FILE,
                    sha256: "b".repeat(64),
                },
            );
        }
        assert_eq!(
            unpack_verified_reader(
                &dummy[..],
                &sha256_bytes(&dummy),
                &over_total,
                &temp.path().join("over_total")
            )
            .unwrap_err()
            .code,
            "invalid_release_total_size"
        );

        // Tar header claiming size > MAX_FILE is rejected during header parsing.
        let mut header_over = TarEntryBuilder::file("site/index.html", b"");
        header_over.size_override = Some(MAX_FILE + 1);
        let header_over_tgz = gzip_bytes(&build_tar_bytes(&[], &[header_over], false));
        let expected = expected_from_files(&[("site/index.html", b"ok")]);
        assert_eq!(
            unpack_verified_reader(
                &header_over_tgz[..],
                &sha256_bytes(&header_over_tgz),
                &expected,
                &temp.path().join("hdr_over")
            )
            .unwrap_err()
            .code,
            "archive_member_size_mismatch"
        );
    }

    #[test]
    fn atomic_write_and_replace_helpers_work_cleanly() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("private");
        ensure_private_directory(&dir).unwrap();

        let target = dir.join("state.json");
        atomic_write_file(&target, b"{\"step\":1}\n", 0o600).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"{\"step\":1}\n");

        atomic_write_file(&target, b"{\"step\":2}\n", 0o644).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"{\"step\":2}\n");

        let staged = dir.join("staged.txt");
        fs::write(&staged, b"new-runtime-file").unwrap();
        atomic_replace_file(&staged, &target, 0o644).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"new-runtime-file");

        assert_eq!(
            atomic_write_file(&target, b"bad", 0o4755).unwrap_err().code,
            "unsafe_archive_member_mode"
        );

        assert!(validate_release_symlink_target("releases/0123456789abcdef").is_ok());
        assert!(validate_release_symlink_target("/releases/abc").is_err());
        assert!(validate_release_symlink_target("releases/../etc").is_err());
        assert!(validate_release_symlink_target("other/abc").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn unix_atomic_symlink_swap_and_private_checks() {
        let temp = tempfile::tempdir().unwrap();
        let www = temp.path().join("www");
        ensure_private_directory(&www).unwrap();

        let current = www.join("current");
        atomic_swap_symlink(&current, "releases/commit-1").unwrap();
        assert_eq!(
            fs::read_link(&current).unwrap(),
            PathBuf::from("releases/commit-1")
        );

        atomic_swap_symlink(&current, "releases/commit-2").unwrap();
        assert_eq!(
            fs::read_link(&current).unwrap(),
            PathBuf::from("releases/commit-2")
        );

        let plain = www.join("plain.txt");
        fs::write(&plain, b"not a symlink").unwrap();
        assert_eq!(
            atomic_swap_symlink(&plain, "releases/commit-3")
                .unwrap_err()
                .code,
            "static_current_must_be_release_symlink"
        );

        let link_dir = temp.path().join("link_dir");
        symlink(&www, &link_dir).unwrap();
        assert_eq!(
            ensure_private_directory(&link_dir).unwrap_err().code,
            "unsafe_private_directory"
        );
    }

    #[cfg(not(unix))]
    #[test]
    fn non_unix_atomic_symlink_swap_reports_unsupported_cleanly() {
        let temp = tempfile::tempdir().unwrap();
        let current = temp.path().join("current");
        assert_eq!(
            atomic_swap_symlink(&current, "releases/commit-1")
                .unwrap_err()
                .code,
            "unsupported_platform"
        );
    }
}
