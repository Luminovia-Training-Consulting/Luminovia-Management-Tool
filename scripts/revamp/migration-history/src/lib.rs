//! Offline source staging only. No database access or migration ledger writes.
//! Callers supply a trusted parent directory and authenticate the archive pin
//! separately. Loose forward files come from the reviewed checkout.
//!
//! Build with Rust 1.100.1 and `cargo build --release --locked --offline`
//! after caching the locked crates. The resulting binary works offline.
//! In a disposable, private staging area with no concurrent writers:
//!
//! ```text
//! migration-history pack supabase/migrations history.gz
//! migration-history verify history.gz TRUSTED_SHA256 [reviewed-forward-directory]
//! migration-history materialize history.gz TRUSTED_SHA256 stage/supabase/migrations [reviewed-forward-directory]
//! ```
//!
//! The archive digest covers a single gzip member containing a TSV manifest,
//! a blank line and the concatenated original SQL bytes. The separately
//! reported fingerprint covers the complete resolved version/hash sequence.
//! Compare it against the release inventory before consuming the staged tree.
//! Discard the staging area on failure. Never point it at a live install.
use flate2::{Compression, bufread::GzDecoder, write::GzEncoder};
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::Path;

const HEADER: &str = "luminovia-migrations-v1\nversion\tfilename\tsize\tsha256\n";
const MAX_SQL: usize = 32 << 20;
const MAX_MANIFEST: usize = 2 << 20;
const MAX_ARCHIVE: usize = 36 << 20;
const MAX_FILES: usize = 4096;

pub fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid migration history")
}

// Match check-migration-sources.mjs. Only the first eight digits are a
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
    bounded(File::open(path)?, limit)
}

#[derive(Default)]
pub struct History {
    sources: Vec<(String, Vec<u8>)>,
    size: usize,
}

impl History {
    fn append(&mut self, name: String, data: Vec<u8>) -> io::Result<()> {
        let stem = name.strip_suffix(".sql").ok_or_else(invalid)?;
        let (version, label) = stem.split_once('_').ok_or_else(invalid)?;
        if !valid_version(version)
            || label.is_empty()
            || name.len() > 255
            || !label
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            || self
                .sources
                .last()
                .is_some_and(|(prev, _)| &prev[..14] >= version)
            || self.sources.len() >= MAX_FILES
            || data.iter().all(u8::is_ascii_whitespace)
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
            self.append(name, regular(&entry.path(), MAX_SQL - self.size)?)?;
        }
        Ok(())
    }

    pub fn from_directory(dir: &Path) -> io::Result<Self> {
        let mut history = Self::default();
        history.extend(dir)?;
        if history.sources.is_empty() {
            return Err(invalid());
        }
        Ok(history)
    }

    /// Same ordered version/hash fingerprint as scripts/migration-source-inventory.mjs.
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

    pub fn count(&self) -> usize {
        self.sources.len()
    }

    pub fn pack(&self) -> io::Result<Vec<u8>> {
        let mut manifest = String::from(HEADER);
        for (name, data) in &self.sources {
            writeln!(
                manifest,
                "{}\t{name}\t{}\t{}",
                &name[..14],
                data.len(),
                sha256(data)
            )
            .unwrap();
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
        let mut gzip = GzDecoder::new(bytes);
        let raw = bounded(&mut gzip, MAX_SQL + MAX_MANIFEST + 1)?;
        if !gzip.into_inner().is_empty() {
            return Err(invalid());
        }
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
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            fs::DirBuilder::new().mode(0o700).create(dest)?;
        }
        #[cfg(not(unix))]
        fs::create_dir(dest)?;
        for (name, data) in &self.sources {
            if let Err(e) = write_new(&dest.join(name), data) {
                let _ = fs::remove_dir_all(dest);
                return Err(e);
            }
        }
        Ok(())
    }
}

pub fn write_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = File::create_new(path)?;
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
    fn repository_round_trip_reproduces_every_filename_and_byte() -> io::Result<()> {
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../supabase/migrations");
        let history = History::from_directory(&source)?;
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
