//! Offline source staging only. No database access or migration ledger writes.
//! Callers supply a trusted parent directory and authenticate the archive pin
//! separately. Loose forward files come from the reviewed checkout.
//!
//! Build with Rust 1.100.1 and `cargo build --release --locked --offline`
//! after caching the locked crates. The resulting binary works offline.
//! In a disposable, private staging area with no concurrent writers:
//!
//! ```text
//! migration-history zip supabase/migrations .local
//! migration-history pack supabase/migrations history.gz
//! migration-history verify history.gz TRUSTED_SHA256 [reviewed-forward-directory]
//! migration-history materialize history.gz TRUSTED_SHA256 stage/supabase/migrations [reviewed-forward-directory]
//! migration-history checkout REVIEWED_ROOT [NEW_DIRECTORY]
//! migration-history maintenance-inventory REVIEWED_ROOT [NEW_DIRECTORY]
//! ```
//!
//! The archive digest covers a single gzip member containing a TSV manifest,
//! a blank line and the concatenated original SQL bytes. The separately
//! reported fingerprint covers the complete resolved version/hash sequence.
//! The checkout command accepts a reviewed loose tree or the pinned d9d0bed6
//! payload plus newer loose files. It also reports the path-sensitive digest
//! used by the PostgreSQL recovery witness. Neither format authenticates the
//! loose files or checks Git tracking, which belong to the release caller.
//! The new directory must be outside the checkout's supabase tree.
//! Compare it against the release inventory before consuming the staged tree.
//! Discard the staging area on failure. Never point it at a live install.
use flate2::{Compression, bufread::GzDecoder, write::GzEncoder};
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

const HEADER: &str = "luminovia-migrations-v1\nversion\tfilename\tsize\tsha256\n";
const MAX_SQL: usize = 32 << 20;
const MAX_MANIFEST: usize = 2 << 20;
const MAX_ARCHIVE: usize = 36 << 20;
const MAX_FILES: usize = 4096;

// The native reader pins the uncompressed payload so repacking
// with different gzip metadata preserves the reviewed release identity.
const CHECKOUT_PAYLOAD_SHA256: &str =
    "d4d4ad2f3864f30503f37fcf3b2bb615d13424711d578f2344da18103c4fdea3";
pub const CHECKOUT_PREFIX_COUNT: usize = 784;
const CHECKOUT_PREFIX_LAST: &str = "20261213161000";
const CHECKOUT_MAX_GZIP: usize = 4 << 20;
const CHECKOUT_MAX_PAYLOAD: usize = 10 << 20;

mod portable;
pub mod sources;

pub fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

pub fn sha256(bytes: &[u8]) -> String {
    hex_lower(&Sha256::digest(bytes))
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid migration history")
}

// Only the first eight digits are a
// calendar date. Released migrations also use non-clock ordering suffixes.
fn valid_version(version: &str) -> bool {
    if version.len() != 14 || !version.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let (Ok(year), Ok(month), Ok(day)) = (
        version[..4].parse::<u16>(),
        version[4..6].parse::<u8>(),
        version[6..8].parse::<u8>(),
    ) else {
        return false;
    };
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let days = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        _ => return false,
    };
    year != 0 && (1..=days).contains(&day)
}

fn bounded(reader: impl Read, limit: usize) -> io::Result<Vec<u8>> {
    let mut bytes = vec![];
    reader.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(io::Error::other("migration size limit exceeded"));
    }
    Ok(bytes)
}

fn regular(path: &Path, limit: usize) -> io::Result<Vec<u8>> {
    if !path.symlink_metadata()?.is_file() {
        return Err(invalid());
    }
    // Validate the opened handle as well. A swapped final symlink must not
    // redirect the read, and a substituted FIFO must not block the verifier.
    #[cfg(unix)]
    let file = {
        use rustix::fs::{Mode, OFlags, open};
        File::from(open(
            path,
            OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK,
            Mode::empty(),
        )?)
    };
    #[cfg(not(unix))]
    let file = File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err(invalid());
    }
    bounded(file, limit)
}

// A dangling symlink or an inaccessible entry must not look like the absent
// optional archive or forward directory. The caller checks its actual type.
fn present(path: &Path) -> io::Result<bool> {
    match path.symlink_metadata() {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

fn decompress(bytes: &[u8], limit: usize) -> io::Result<Vec<u8>> {
    let mut gzip = GzDecoder::new(bytes);
    let raw = bounded(&mut gzip, limit)?;
    if !gzip.into_inner().is_empty() {
        return Err(invalid());
    }
    Ok(raw)
}

#[derive(Default)]
pub struct History {
    sources: Vec<(String, Vec<u8>)>,
    size: usize,
    checkout_supabase: Option<PathBuf>,
}

/// Parse the same ordered version in archive files and release manifests.
pub fn migration_version(name: &str) -> io::Result<&str> {
    let unexpected = || io::Error::new(io::ErrorKind::InvalidData, "Unexpected migration file");
    let stem = name.strip_suffix(".sql").ok_or_else(unexpected)?;
    let (version, label) = stem.split_once('_').ok_or_else(unexpected)?;
    if !valid_version(version)
        || label.is_empty()
        || name.len() > 255
        || !label
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    {
        return Err(unexpected());
    }
    Ok(version)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Checkout {
    Release,
    RequirePrefix,
    Startup,
    Documentation,
}

impl History {
    fn append(&mut self, name: String, data: Vec<u8>) -> io::Result<()> {
        let version = migration_version(&name)?;
        if self
            .sources
            .last()
            .is_some_and(|(prev, _)| &prev[..14] >= version)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "duplicate version or migration overlaps earlier history",
            ));
        }
        if data.iter().all(u8::is_ascii_whitespace) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("Migration {name} is empty. Complete it before starting."),
            ));
        }
        if self.sources.len() >= MAX_FILES
            || data.contains(&0)
            || std::str::from_utf8(&data).is_err()
            || data.len() > MAX_SQL - self.size
        {
            return Err(invalid());
        }
        self.size += data.len();
        self.sources.push((name, data));
        Ok(())
    }

    fn extend(&mut self, dir: &Path) -> io::Result<()> {
        self.read_directory(dir, false)
    }

    fn read_directory(&mut self, dir: &Path, sql_only: bool) -> io::Result<()> {
        if !dir.symlink_metadata()?.is_dir() {
            return Err(invalid());
        }
        let mut files = fs::read_dir(dir)?
            .take(MAX_FILES + 1)
            .collect::<io::Result<Vec<_>>>()?;
        if files.len() > MAX_FILES - self.sources.len() {
            return Err(invalid());
        }
        files.sort_by_key(|f| f.file_name());
        for entry in files {
            let name = entry.file_name().into_string().map_err(|_| invalid())?;
            if sql_only && !name.ends_with(".sql") {
                continue;
            }
            self.append(name, regular(&entry.path(), MAX_SQL - self.size)?)?;
        }
        Ok(())
    }

    pub fn from_directory(dir: &Path) -> io::Result<Self> {
        let mut history = Self::default();
        history.extend(dir)?;
        if history.sources.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Empty migration history",
            ));
        }
        Ok(history)
    }

    /// Resolve an authenticated checkout without writing into its source tree.
    /// Reject a malformed archive even when loose SQL is also available.
    pub fn from_checkout(root: &Path) -> io::Result<Self> {
        Self::load_checkout(root, Checkout::Release)
    }

    /// The caller already selected the compact layout. Never treat a missing
    /// archive as a loose-only checkout if it disappeared during preparation.
    pub fn from_compact_checkout(root: &Path) -> io::Result<Self> {
        Self::load_checkout(root, Checkout::RequirePrefix)
    }

    /// Local development can start with an empty migrations directory.
    pub fn startup_sources(root: &Path) -> io::Result<Self> {
        Self::load_checkout(root, Checkout::Startup)
    }

    fn load_checkout(root: &Path, mode: Checkout) -> io::Result<Self> {
        let base = root.join("supabase");
        if !root.symlink_metadata()?.is_dir() || !base.symlink_metadata()?.is_dir() {
            return Err(invalid());
        }
        let loose = base.join("migrations");
        let archive = base.join("migration-history.gz");
        let mut history = if mode == Checkout::RequirePrefix || present(&archive)? {
            let mut prefix = Self::checkout_prefix(&archive)?;
            if present(&loose)? {
                prefix.extend(&loose)?;
            }
            prefix
        } else if mode == Checkout::Release {
            Self::from_directory(&loose)?
        } else {
            let mut history = Self::default();
            history.read_directory(&loose, mode == Checkout::Documentation)?;
            history
        };
        history.checkout_supabase = Some(base.canonicalize()?);
        Ok(history)
    }

    /// Load only the pinned historical sources, excluding later loose migrations.
    pub fn checkout_prefix(archive: &Path) -> io::Result<Self> {
        Self::checkout_prefix_bytes(&regular(archive, CHECKOUT_MAX_GZIP)?)
    }

    pub fn checkout_prefix_bytes(archive: &[u8]) -> io::Result<Self> {
        if archive.len() > CHECKOUT_MAX_GZIP {
            return Err(invalid());
        }
        let raw = decompress(archive, CHECKOUT_MAX_PAYLOAD)?;
        if sha256(&raw) != CHECKOUT_PAYLOAD_SHA256 {
            return Err(io::Error::other("unrecognized checkout migration payload"));
        }
        let history = Self::from_payload(&raw)?;
        if history.count() != CHECKOUT_PREFIX_COUNT
            || history.sources.last().map(|(name, _)| &name[..14]) != Some(CHECKOUT_PREFIX_LAST)
        {
            return Err(invalid());
        }
        Ok(history)
    }

    /// Expose the checked-out snapshot without reopening paths during replay.
    /// Both archive and directory loaders enforce UTF-8 and ordered filenames
    /// in append() before admitting a source.
    pub fn academy_sources(&self) -> impl Iterator<Item = (&str, &str)> {
        self.sources.iter().filter_map(|(filename, bytes)| {
            Some((filename.as_str(), std::str::from_utf8(bytes).ok()?))
        })
    }

    /// The Academy monitor hashes version:source-digest rows separated by LF,
    /// without a trailing newline. Its receipt never contains the source text.
    pub fn academy_inventory(&self) -> serde_json::Value {
        let mut digest = Sha256::new();
        let mut last_version = None;
        for (filename, bytes) in &self.sources {
            let version = &filename[..14];
            if last_version.is_some() {
                digest.update(b"\n");
            }
            digest.update(version.as_bytes());
            digest.update(b":");
            digest.update(sha256(bytes));
            last_version = Some(version);
        }
        serde_json::json!({
            "count": self.count(),
            "last_version": last_version,
            "sha256": hex_lower(&digest.finalize())
        })
    }

    /// Standalone documentation inputs may contain non-SQL siblings. Compact
    /// releases always apply full validation to the authenticated forward tail.
    pub fn documentation_inventory(dir: &Path) -> io::Result<serde_json::Value> {
        let root = dir
            .parent()
            .and_then(Path::parent)
            .filter(|root| dir == root.join("supabase/migrations"));
        let history = if let Some(base) = root {
            Self::load_checkout(base, Checkout::Documentation)?
        } else {
            let mut history = Self::default();
            history.read_directory(dir, true)?;
            history
        };
        Ok(serde_json::json!({
            "count": history.count(),
            "latestVersion": history.sources.last().map(|(name, _)| &name[..14]),
            "fingerprint": history.fingerprint(),
        }))
    }

    /// Ordered version/hash fingerprint shared by documentation and release tooling.
    pub fn fingerprint(&self) -> String {
        let rows = self
            .sources
            .iter()
            .map(|(name, data)| {
                format!(
                    r#"{{"version":"{}","sha256":"{}"}}"#,
                    &name[..14],
                    sha256(data)
                )
            })
            .collect::<Vec<_>>();
        sha256(format!("[{}]", rows.join(",")).as_bytes())
    }

    /// Reproduce JSON.stringify's exact key order for PostgreSQL witnesses.
    /// append() restricts filenames to JSON-safe ASCII. Paths always use '/'.
    fn write_inventory(&self, mut write: impl FnMut(&str)) {
        write("[");
        for (i, (name, data)) in self.sources.iter().enumerate() {
            if i != 0 {
                write(",");
            }
            write(&format!(
                r#"{{"path":"supabase/migrations/{name}","sha256":"{}"}}"#,
                sha256(data)
            ));
        }
        write("]");
    }

    pub fn migration_inventory_sha256(&self) -> String {
        let mut digest = Sha256::new();
        self.write_inventory(|chunk| digest.update(chunk.as_bytes()));
        hex_lower(&digest.finalize())
    }

    /// Hash the exact inventory bytes sent to the maintenance caller.
    /// Each source is hashed once, from the same snapshot used for staging.
    pub fn maintenance_inventory(&self) -> String {
        let mut json = String::from(r#"{"migrationInventory":"#);
        let start = json.len();
        self.write_inventory(|chunk| json.push_str(chunk));
        let hash = sha256(&json.as_bytes()[start..]);
        json.push_str(r#","migrationInventorySha256":""#);
        json.push_str(&hash);
        json.push_str(r#""}"#);
        json
    }

    pub fn count(&self) -> usize {
        self.sources.len()
    }

    pub fn pack(&self) -> io::Result<Vec<u8>> {
        let mut manifest = String::from(HEADER);
        for (name, data) in &self.sources {
            let _ = writeln!(
                manifest,
                "{}\t{name}\t{}\t{}",
                &name[..14],
                data.len(),
                sha256(data)
            );
        }
        if self.sources.is_empty() || manifest.len() > MAX_MANIFEST {
            return Err(invalid());
        }
        let mut gzip = GzEncoder::new(Vec::new(), Compression::best());
        gzip.write_all(manifest.as_bytes())?;
        gzip.write_all(b"\n")?;
        for (_, data) in &self.sources {
            gzip.write_all(data)?;
        }
        gzip.finish()
    }

    fn unpack(bytes: &[u8]) -> io::Result<Self> {
        Self::from_payload(&decompress(bytes, MAX_SQL + MAX_MANIFEST + 1)?)
    }

    fn from_payload(raw: &[u8]) -> io::Result<Self> {
        let end = raw
            .windows(2)
            .position(|w| w == b"\n\n")
            .ok_or_else(invalid)?;
        if end + 1 > MAX_MANIFEST {
            return Err(invalid());
        }
        let rows = std::str::from_utf8(&raw[..=end])
            .map_err(|_| invalid())?
            .strip_prefix(HEADER)
            .ok_or_else(invalid)?;
        let mut payload = &raw[end + 2..];
        let mut history = Self::default();
        for row in rows.split_terminator('\n') {
            let mut fields = row.split('\t');
            let [Some(version), Some(name), Some(length), Some(hash), None] =
                std::array::from_fn(|_| fields.next())
            else {
                return Err(invalid());
            };
            let size: usize = length.parse().map_err(|_| invalid())?;
            let (sql, rest) = payload.split_at_checked(size).ok_or_else(invalid)?;
            if name.get(..14) != Some(version) || size.to_string() != length || sha256(sql) != hash
            {
                return Err(invalid());
            }
            history.append(name.to_owned(), sql.to_vec())?;
            payload = rest;
        }
        if history.sources.is_empty() || !payload.is_empty() {
            return Err(invalid());
        }
        Ok(history)
    }

    /// Verify the immutable prefix before adding strictly newer loose migrations.
    pub fn resolve(archive: &Path, expected: &str, forward: Option<&Path>) -> io::Result<Self> {
        let bytes = regular(archive, MAX_ARCHIVE)?;
        if sha256(&bytes) != expected {
            return Err(io::Error::other("archive SHA-256 mismatch"));
        }
        let mut history = Self::unpack(&bytes)?;
        if let Some(dir) = forward {
            history.extend(dir)?;
        }
        Ok(history)
    }

    /// Create a fresh private staging directory. Never merge with an existing tree.
    pub fn materialize(&self, dest: &Path) -> io::Result<()> {
        if self.sources.is_empty() {
            return Err(invalid());
        }
        if let Some(source) = &self.checkout_supabase {
            // The final component must be new. Resolve its existing parent
            // before creating anything so aliases cannot point back into SQL.
            let parent = dest
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or_else(|| Path::new("."))
                .canonicalize()?;
            if parent.starts_with(source)
                || (cfg!(windows)
                    && parent
                        .ancestors()
                        .any(|p| p.as_os_str().eq_ignore_ascii_case(source.as_os_str())))
            {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "checkout destination must be outside the source supabase tree",
                ));
            }
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            fs::DirBuilder::new().mode(0o700).create(dest)?;
        }
        #[cfg(not(unix))]
        fs::create_dir(dest)?;
        for (name, data) in &self.sources {
            if let Err(e) = write_staged(&dest.join(name), data) {
                let _ = fs::remove_dir_all(dest);
                return Err(e);
            }
        }
        Ok(())
    }
}

pub fn write_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    write_created(File::create_new(path)?, path, bytes)
}

/// Create a new private file in the disposable workspace.
pub fn write_staged(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut options = File::options();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    write_created(options.open(path)?, path, bytes)
}

fn write_created(mut file: File, path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Err(e) = file.write_all(bytes).and_then(|_| file.sync_all()) {
        drop(file);
        let _ = fs::remove_file(path);
        return Err(e);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;
    const FIRST: &str = "20261201000000_first.sql";
    const SECOND: &str = "20261202000000_second.sql";

    #[test]
    fn documentation_filters_only_loose_non_sql_inputs() -> io::Result<()> {
        let dir = tempdir()?;
        let path = dir.path();
        let body = "select 'über';\r\n";
        fs::write(path.join(FIRST), body)?;
        let expected = History::from_directory(path)?.fingerprint();
        fs::write(path.join("README.md"), "notes")?;
        assert!(History::from_directory(path).is_err());
        let inventory = History::documentation_inventory(path)?;
        assert_eq!(inventory["count"], 1);
        assert_eq!(inventory["latestVersion"], "20261201000000");
        assert_eq!(inventory["fingerprint"], expected);
        fs::write(path.join("20261201000000_duplicate.sql"), body)?;
        assert!(History::documentation_inventory(path).is_err());
        Ok(())
    }

    fn compress(raw: &[u8]) -> Vec<u8> {
        let mut gz = GzEncoder::new(Vec::new(), Compression::fast());
        gz.write_all(raw).unwrap();
        gz.finish().unwrap()
    }

    fn row(name: &str) -> String {
        format!("{}\t{name}\t1\t{}\n", &name[..14], sha256(b"x"))
    }

    #[test]
    fn validates_calendar_dates_but_preserves_non_clock_suffixes() {
        for version in [
            "20261208112761",
            "20000229999999",
            "20240229000000",
            "20260430000000",
        ] {
            assert!(valid_version(version), "{version}");
        }
        for version in [
            "00000101000000",
            "19000229000000",
            "20260229000000",
            "20260431000000",
            "20260001000000",
            "20261301000000",
            "20260100000000",
            "20261232000000",
            "2026120811276",
            "2026120811276x",
            "202é208112761",
        ] {
            assert!(!valid_version(version), "{version}");
        }
    }

    #[test]
    fn impossible_dates_are_rejected_in_both_loose_and_archived_sources() -> io::Result<()> {
        let name = "20260229000000_bad_date.sql";
        let root = tempdir()?;
        fs::write(root.path().join(name), b"x")?;
        assert!(History::from_directory(root.path()).is_err());
        let gz = compress(format!("{HEADER}{}\nx", row(name)).as_bytes());
        assert!(History::unpack(&gz).is_err());
        Ok(())
    }

    #[test]
    fn rejects_invalid_updater_sources() {
        for data in [b"".as_slice(), b"  ", b"sql\0", &[0xff]] {
            assert!(
                History::default()
                    .append(FIRST.to_owned(), data.to_vec())
                    .is_err()
            );
        }
    }

    #[test]
    fn rejects_forged_manifests_even_with_valid_gzip() {
        let first = row(FIRST);
        let second = row(SECOND);
        for (rows, data) in [
            (row("20261201000000_../../escape.sql"), "x"),
            (row("20261201000000_bad\\name.sql"), "x"),
            (format!("{first}{first}"), "xx"),
            (format!("{second}{first}"), "xx"),
            (first.replacen("1201", "1202", 1), "x"),
            (first.replace("\t1\t", "\t18446744073709551615\t"), "x"),
            (first.clone(), "y"),
            (first.clone(), "xx"),
            (first, ""),
            (String::new(), ""),
        ] {
            let gz = compress(format!("{HEADER}{rows}\n{data}").as_bytes());
            assert!(History::unpack(&gz).is_err(), "{rows}");
        }
    }

    #[test]
    fn rejects_truncated_corrupt_appended_and_oversized_data() {
        let gz = compress(format!("{HEADER}{}\nx", row(FIRST)).as_bytes());
        assert_eq!(History::unpack(&gz).unwrap().count(), 1);
        assert!(History::unpack(&gz[..gz.len() - 1]).is_err());
        assert!(History::unpack(&[gz.clone(), gz.clone()].concat()).is_err());
        let mut corrupt = gz;
        let crc = corrupt.len() - 8;
        corrupt[crc] ^= 1;
        assert!(History::unpack(&corrupt).is_err());
        let compressed = compress(&[0; 4096]);
        assert!(bounded(GzDecoder::new(&compressed[..]), 4095).is_err());
    }

    #[test]
    fn archived_prefix_survives_without_original_directory() -> io::Result<()> {
        let root = tempdir()?;
        let source = root.path().join("source");
        fs::create_dir(&source)?;
        let sql = "select 'über';\r\n".as_bytes();
        fs::write(source.join(FIRST), sql)?;
        let bytes = History::from_directory(&source)?.pack()?;
        fs::remove_dir_all(&source)?;
        let archive = root.path().join("history.gz");
        write_new(&archive, &bytes)?;
        assert!(write_new(&archive, b"").is_err());
        assert!(History::resolve(&archive, &"0".repeat(64), None).is_err());
        let pin = sha256(&bytes);
        let forward = root.path().join("forward");
        fs::create_dir(&forward)?;
        fs::write(forward.join(SECOND), b"select 2;")?;
        let combined = History::resolve(&archive, &pin, Some(&forward))?;
        let dest = root.path().join("new");
        combined.materialize(&dest)?;
        assert!(combined.materialize(&dest).is_err());
        assert_eq!(fs::read(dest.join(FIRST))?, sql);
        assert_eq!(fs::read(dest.join(SECOND))?, b"select 2;");
        for bad in [FIRST, "20251101000000_old.sql", "extra.txt"] {
            fs::write(forward.join(bad), b"select 3;")?;
            assert!(History::resolve(&archive, &pin, Some(&forward)).is_err());
            fs::remove_file(forward.join(bad))?;
        }
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlinks() -> io::Result<()> {
        use std::os::unix::fs::symlink;
        let root = tempdir()?;
        let source = root.path().join("source");
        fs::create_dir(&source)?;
        fs::write(source.join(FIRST), b"select 1;")?;
        let history = History::from_directory(&source)?;
        symlink(source.join(FIRST), source.join(SECOND))?;
        assert!(History::from_directory(&source).is_err());
        let alias = root.path().join("alias");
        symlink(&source, &alias)?;
        assert!(history.materialize(&alias).is_err());
        assert!(History::from_directory(&alias).is_err());
        Ok(())
    }

    #[test]
    fn checkout_matches_path_bound_recovery_proofs_across_storage_formats() -> io::Result<()> {
        // Independent JSON.stringify(path, sha256) inventories from d9d0bed6
        // and 09372d97. Later forward files must not change these snapshots.
        let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let original = History::from_checkout(&repository)?;
        let mut prefix = History::default();
        for (name, data) in original.sources.iter().take(CHECKOUT_PREFIX_COUNT) {
            prefix.append(name.clone(), data.clone())?;
        }
        let root = tempdir()?;
        let base = root.path().join("supabase");
        fs::create_dir(&base)?;
        let archive = base.join("migration-history.gz");
        let loose = base.join("migrations");
        let packed = prefix.pack()?;
        let payload = decompress(&packed, CHECKOUT_MAX_PAYLOAD)?;
        assert_eq!(sha256(&payload), CHECKOUT_PAYLOAD_SHA256);
        // A different encoder produces an equivalent checkout payload, but
        // legacy verification still authenticates the exact compressed file.
        let recompressed = compress(&payload);
        assert_ne!(sha256(&packed), sha256(&recompressed));
        write_new(&archive, &recompressed)?;
        assert!(History::resolve(&archive, &sha256(&packed), None).is_err());
        let restored = History::from_checkout(root.path())?;
        assert_eq!(restored.count(), 784);
        assert!(restored.materialize(&loose).is_err());
        assert!(!loose.exists());
        assert_eq!(
            restored.migration_inventory_sha256(),
            "0fb36a6501960888456504782d5cae634b06ce7127e0a1099ab7e91bbe2c3f3b"
        );
        // The two forward migrations have since retired from the checkout.
        // Verify the exact historical inventory against the independently
        // reviewed paths and hashes without shipping executable SQL again.
        let mut inventory = restored.sources.iter().map(|(name,data)| {
            serde_json::json!({"path":format!("supabase/migrations/{name}"),"sha256":sha256(data)})
        }).collect::<Vec<_>>();
        fs::create_dir(&loose)?;
        let mut expected = restored;
        for revision in ["e3d94c5a", "0ce87acd"] {
            let additions = fs::read_to_string(repository.join(format!(
                "scripts/revamp/migration-history/manifests/main-{revision}-migration-additions.tsv"
            )))?;
            let mut rows = additions.lines().skip(1);
            let row = rows.next().expect("reviewed forward migration");
            assert!(rows.next().is_none());
            let columns: Vec<_> = row.split('\t').collect();
            assert_eq!(columns.len(), 4);
            let name = columns[1].strip_prefix("supabase/migrations/").unwrap();
            assert_eq!(name.split_once('_').unwrap().0, columns[0]);
            inventory.push(serde_json::json!({"path":columns[1],"sha256":columns[3]}));
            // Exercise the real loose-file loader with distinct inert bytes.
            let data = format!("-- fixture {}\n", columns[0]).into_bytes();
            expected.append(name.to_owned(), data.clone())?;
            write_new(&loose.join(name), &data)?;
        }
        assert_eq!(inventory.len(), 786);
        assert_eq!(
            sha256(&serde_json::to_vec(&inventory)?),
            "601896e9cbe9f39d6643c8edc9d623ce74ae11269daf68d784a0038b6966fd4a"
        );
        let combined = History::from_checkout(root.path())?;
        assert_eq!(combined.count(), 786);
        assert_eq!(combined.sources, expected.sources);
        assert_eq!(
            combined.migration_inventory_sha256(),
            expected.migration_inventory_sha256()
        );
        let overlap = loose.join("20261213161000_overlap.sql");
        write_new(&overlap, b"select 1;")?;
        assert!(History::from_checkout(root.path()).is_err());
        Ok(())
    }

    #[test]
    fn academy_inventory_matches_the_monitor_wire_format() -> io::Result<()> {
        let mut history = History::default();
        history.append(FIRST.into(), "-- Grüße\r\n".as_bytes().to_vec())?;
        history.append(SECOND.into(), b"-- second\n".to_vec())?;
        assert_eq!(
            history.academy_sources().collect::<Vec<_>>(),
            [(FIRST, "-- Grüße\r\n"), (SECOND, "-- second\n")]
        );
        assert_eq!(
            history.academy_inventory(),
            serde_json::json!({
                "count": 2,
                "last_version": "20261202000000",
                "sha256": "b09f5487b6f4ee21c5392d401e891984be584404e614514b4a360e76e0f0dcaf"
            })
        );
        Ok(())
    }

    #[test]
    fn maintenance_inventory_binds_staged_bytes_and_sorted_paths() -> io::Result<()> {
        let root = tempdir()?;
        let source = root.path().join("supabase/migrations");
        fs::create_dir_all(&source)?;
        let first = "-- Grüße\r\n".as_bytes();
        let second = b"-- second\n";
        write_new(&source.join(SECOND), second)?;
        write_new(&source.join(FIRST), first)?;
        let history = History::from_checkout(root.path())?;
        fs::write(source.join(FIRST), b"-- changed after loading")?;
        let staged = root.path().join("staged");
        history.materialize(&staged)?;
        let rows = serde_json::json!([
            {"path": format!("supabase/migrations/{FIRST}"), "sha256": sha256(first)},
            {"path": format!("supabase/migrations/{SECOND}"), "sha256": sha256(second)}
        ]);
        let expected = serde_json::json!({
            "migrationInventorySha256": sha256(&serde_json::to_vec(&rows)?),
            "migrationInventory": rows
        });
        assert_eq!(history.maintenance_inventory(), expected.to_string());
        assert_eq!(
            history.migration_inventory_sha256(),
            expected["migrationInventorySha256"]
        );
        assert_eq!(
            History::from_directory(&staged)?.maintenance_inventory(),
            history.maintenance_inventory()
        );
        Ok(())
    }

    #[test]
    fn checkout_cannot_materialize_under_its_own_supabase_tree() -> io::Result<()> {
        let root = tempdir()?;
        let base = root.path().join("supabase");
        let loose = base.join("migrations");
        fs::create_dir_all(&loose)?;
        write_new(&loose.join(FIRST), b"select 1;")?;
        let history = History::from_checkout(root.path())?;
        for dest in [loose.join("nested"), loose.join("../sibling")] {
            assert!(history.materialize(&dest).is_err());
            assert!(!dest.exists());
        }
        #[cfg(windows)]
        {
            let alias = root.path().join("SUPABASE").join("stage");
            assert!(history.materialize(&alias).is_err());
            assert!(!alias.exists());
        }
        #[cfg(unix)]
        {
            let alias = root.path().join("alias");
            std::os::unix::fs::symlink(&loose, &alias)?;
            assert!(history.materialize(&alias.join("nested")).is_err());
            assert!(!loose.join("nested").exists());
        }
        assert_eq!(History::from_checkout(root.path())?.count(), 1);
        let outside = root.path().join("supabase-stage");
        history.materialize(&outside)?;
        assert_eq!(fs::read(outside.join(FIRST))?, b"select 1;");
        Ok(())
    }

    #[test]
    fn checkout_does_not_fall_back_to_loose_files_on_an_invalid_archive() -> io::Result<()> {
        let root = tempdir()?;
        let base = root.path().join("supabase");
        let loose = base.join("migrations");
        let archive = base.join("migration-history.gz");
        fs::create_dir_all(&loose)?;
        write_new(&loose.join(FIRST), b"select 1;")?;
        let initial = History::from_checkout(root.path())?;
        fs::rename(loose.join(FIRST), loose.join("20261201000000_renamed.sql"))?;
        let renamed = History::from_checkout(root.path())?;
        assert_eq!(initial.fingerprint(), renamed.fingerprint());
        assert_ne!(
            initial.migration_inventory_sha256(),
            renamed.migration_inventory_sha256()
        );
        for bytes in [initial.pack()?, b"not gzip".to_vec()] {
            fs::write(&archive, bytes)?;
            assert!(History::from_checkout(root.path()).is_err());
        }
        fs::remove_file(&archive)?;
        fs::create_dir(&archive)?;
        assert!(History::from_checkout(root.path()).is_err());
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn checkout_rejects_dangling_archives_and_linked_directories() -> io::Result<()> {
        use std::os::unix::fs::symlink;
        let root = tempdir()?;
        let base = root.path().join("supabase");
        let loose = base.join("migrations");
        fs::create_dir_all(&loose)?;
        write_new(&loose.join(FIRST), b"select 1;")?;
        let archive = base.join("migration-history.gz");
        symlink(base.join("absent"), &archive)?;
        assert!(History::from_checkout(root.path()).is_err());
        fs::remove_file(archive)?;
        let alternate = root.path().join("alternate");
        fs::create_dir(&alternate)?;
        symlink(&base, alternate.join("supabase"))?;
        assert!(History::from_checkout(&alternate).is_err());
        Ok(())
    }

    #[test]
    fn repository_round_trip_reproduces_every_filename_and_byte() -> io::Result<()> {
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let history = History::from_checkout(&source)?;
        let bundle = history.pack()?;
        assert_eq!(history.pack()?, bundle);
        let root = tempdir()?;
        let dest = root.path().join("migrations");
        History::unpack(&bundle)?.materialize(&dest)?;
        let restored = History::from_directory(&dest)?;
        assert_eq!(history.count(), restored.count());
        for ((name, sql), (actual, bytes)) in history.sources.iter().zip(restored.sources.iter()) {
            assert_eq!(name, actual);
            assert!(sql == bytes, "mismatched SQL for {name}");
        }
        Ok(())
    }
}
