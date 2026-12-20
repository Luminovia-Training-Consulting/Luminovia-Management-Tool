//! Migration digest validation and disposable workspace staging for local startup.
//!
//! Ported from `scripts/migration-history.mjs` and its Rust planner integration
//! (`startup_digest.rs` and `local_workspace.rs`).

use super::{RuntimeError, RuntimeErrorKind};
use flate2::read::GzDecoder;
use luminovia_backend::hex::sha256_hex;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::future::Future;
use std::io::{self, Read, Write};
use std::path::Path;

const ARCHIVE_REL: &str = "supabase/migration-history.gz";
const HEADER: &str = "luminovia-migrations-v1\nversion\tfilename\tsize\tsha256\n";
const CHECKOUT_PAYLOAD_SHA256: &str =
    "d4d4ad2f3864f30503f37fcf3b2bb615d13424711d578f2344da18103c4fdea3";
const CHECKOUT_PREFIX_COUNT: usize = 784;
const CHECKOUT_PREFIX_LAST: &str = "20261213161000";
const CHECKOUT_MAX_GZIP: usize = 4 << 20;
const CHECKOUT_MAX_PAYLOAD: usize = 10 << 20;
const MAX_MANIFEST: usize = 2 << 20;
const MAX_SQL: usize = 32 << 20;
const MAX_FILES: usize = 4096;
const MAX_INPUT_BYTES: usize = 1024 * 1024;
const MAX_TEMPLATE_BYTES: usize = 8 * MAX_INPUT_BYTES;
const MAX_TEMPLATES: usize = 128;

fn err_input(msg: impl Into<String>) -> RuntimeError {
    RuntimeError::new(RuntimeErrorKind::InvalidInput, msg)
}

fn err_io(e: impl std::fmt::Display) -> RuntimeError {
    RuntimeError::new(RuntimeErrorKind::Io, e.to_string())
}

/// Checks `PORTAL_RUST_STORAGE_ONLY` (`"0"` or `"1"`).
pub fn storage_only_mode() -> Result<bool, RuntimeError> {
    let mode = std::env::var("PORTAL_RUST_STORAGE_ONLY").unwrap_or_else(|_| "0".to_owned());
    match mode.as_str() {
        "0" => Ok(false),
        "1" => Ok(true),
        _ => Err(RuntimeError::new(
            RuntimeErrorKind::Config,
            "Invalid PORTAL_RUST_STORAGE_ONLY value.",
        )),
    }
}

/// Refuses SQL replay when `PORTAL_RUST_STORAGE_ONLY=1`.
pub fn require_replay_mode() -> Result<(), RuntimeError> {
    if storage_only_mode()? {
        return Err(RuntimeError::new(
            RuntimeErrorKind::Config,
            "Storage-only mode forbids SQL replay. Use a separate isolated rehearsal.",
        ));
    }
    Ok(())
}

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

fn migration_version(name: &str) -> Result<&str, RuntimeError> {
    let bad = || {
        RuntimeError::new(
            RuntimeErrorKind::InvalidInput,
            format!("Unexpected migration file: {name}"),
        )
    };
    let stem = name.strip_suffix(".sql").ok_or_else(bad)?;
    let (version, label) = stem.split_once('_').ok_or_else(bad)?;
    if !valid_version(version)
        || label.is_empty()
        || name.len() > 255
        || !label
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    {
        return Err(bad());
    }
    Ok(version)
}

fn js_whitespace(character: char) -> bool {
    matches!(
        character,
        '\u{0009}'..='\u{000d}'
            | ' '
            | '\u{00a0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200a}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202f}'
            | '\u{205f}'
            | '\u{3000}'
            | '\u{feff}'
    )
}

fn has_sql(mut source: &str) -> bool {
    let mut visible = String::new();
    while let Some((before, comment)) = source.split_once("/*") {
        let Some((_, rest)) = comment.split_once("*/") else {
            break;
        };
        visible.push_str(before);
        source = rest;
    }
    visible.push_str(source);
    visible.split('\n').any(|line| {
        let text = line.split_once("--").map_or(line, |(text, _)| text);
        !text.trim_matches(js_whitespace).is_empty()
    })
}

fn read_regular_bounded(path: &Path, limit: usize) -> Result<Vec<u8>, RuntimeError> {
    let meta = fs::symlink_metadata(path)
        .map_err(|e| err_io(format!("Cannot read {}: {e}", path.display())))?;
    if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > limit as u64 {
        return Err(err_input("Invalid migration or configuration source"));
    }
    #[cfg(unix)]
    let file = {
        use std::os::unix::fs::OpenOptionsExt;
        fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path)
            .map_err(err_io)?
    };
    #[cfg(not(unix))]
    let file = fs::File::open(path).map_err(err_io)?;

    let opened = file.metadata().map_err(err_io)?;
    if !opened.is_file() || opened.len() > limit as u64 {
        return Err(err_input("Invalid migration or configuration source"));
    }
    let mut bytes = Vec::new();
    file.take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(err_io)?;
    if bytes.len() > limit {
        return Err(err_input("Migration size limit exceeded"));
    }
    Ok(bytes)
}

fn decode_checkout_prefix(
    archive_path: &Path,
) -> Result<(BTreeMap<String, Vec<u8>>, usize), RuntimeError> {
    let invalid = || {
        RuntimeError::new(
            RuntimeErrorKind::InvalidInput,
            "Could not verify migration sources before startup.",
        )
    };
    let compressed = read_regular_bounded(archive_path, CHECKOUT_MAX_GZIP)?;
    let mut gzip = GzDecoder::new(compressed.as_slice());
    let mut raw = Vec::new();
    (&mut gzip)
        .take(CHECKOUT_MAX_PAYLOAD as u64 + 1)
        .read_to_end(&mut raw)
        .map_err(|_| invalid())?;
    if raw.len() > CHECKOUT_MAX_PAYLOAD || !gzip.into_inner().is_empty() {
        return Err(invalid());
    }
    if sha256_hex(&raw) != CHECKOUT_PAYLOAD_SHA256 {
        return Err(RuntimeError::new(
            RuntimeErrorKind::Verification,
            "unrecognized checkout migration payload",
        ));
    }
    let end = raw
        .windows(2)
        .position(|w| w == b"\n\n")
        .ok_or_else(invalid)?;
    if end + 1 > MAX_MANIFEST {
        return Err(invalid());
    }
    let rows = std::str::from_utf8(&raw[..=end])
        .ok()
        .and_then(|s| s.strip_prefix(HEADER))
        .ok_or_else(invalid)?;

    let mut payload = &raw[end + 2..];
    let mut sources = BTreeMap::new();
    let mut total_size = 0usize;
    let mut last_ver = String::new();

    for row in rows.split_terminator('\n') {
        let mut fields = row.split('\t');
        let [Some(version), Some(name), Some(length), Some(hash), None] =
            std::array::from_fn(|_| fields.next())
        else {
            return Err(invalid());
        };
        let size: usize = length.parse().map_err(|_| invalid())?;
        let (sql, rest) = payload.split_at_checked(size).ok_or_else(invalid)?;
        let parsed_ver = migration_version(name)?;
        if parsed_ver != version
            || parsed_ver <= last_ver.as_str()
            || size.to_string() != length
            || sha256_hex(sql) != hash
            || sql.iter().all(u8::is_ascii_whitespace)
            || sql.contains(&0)
            || std::str::from_utf8(sql).is_err()
        {
            return Err(invalid());
        }
        let err = |msg: &'static str| RuntimeError::new(RuntimeErrorKind::InvalidInput, msg);
        if total_size
            .checked_add(sql.len())
            .is_none_or(|n| n > MAX_SQL)
        {
            return Err(err("Migration size limit exceeded"));
        }
        total_size += sql.len();
        last_ver = parsed_ver.to_owned();
        sources.insert(name.to_owned(), sql.to_vec());
        payload = rest;
    }

    if !payload.is_empty()
        || sources.len() != CHECKOUT_PREFIX_COUNT
        || last_ver != CHECKOUT_PREFIX_LAST
    {
        return Err(invalid());
    }
    Ok((sources, total_size))
}

fn load_loose_into(
    dir: &Path,
    sources: &mut BTreeMap<String, Vec<u8>>,
    total_size: &mut usize,
) -> Result<(), RuntimeError> {
    let meta =
        fs::symlink_metadata(dir).map_err(|_| err_input("Invalid migration source directory"))?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err(err_input("Invalid migration source directory"));
    }
    let mut entries = fs::read_dir(dir)
        .map_err(err_io)?
        .take(MAX_FILES + 1)
        .collect::<io::Result<Vec<_>>>()
        .map_err(err_io)?;
    if entries.len() > MAX_FILES - sources.len() {
        return Err(err_input("Too many migration files"));
    }
    entries.sort_by_key(|f| f.file_name());
    let mut prev_ver = sources
        .keys()
        .next_back()
        .map(|n| n[..14].to_owned())
        .unwrap_or_default();

    for entry in entries {
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| err_input("Non-UTF-8 migration filename"))?;
        let ver = migration_version(&name)?;
        if !prev_ver.is_empty() && ver <= prev_ver.as_str() {
            return Err(err_input(
                "duplicate version or migration overlaps earlier history",
            ));
        }
        let data = read_regular_bounded(&entry.path(), MAX_SQL - *total_size)?;
        if data.iter().all(u8::is_ascii_whitespace) {
            return Err(err_input(format!(
                "Migration {name} is empty. Complete it before starting."
            )));
        }
        if data.contains(&0) || std::str::from_utf8(&data).is_err() {
            return Err(err_input(format!("Invalid migration contents in {name}")));
        }
        *total_size += data.len();
        prev_ver = ver.to_owned();
        sources.insert(name, data);
    }
    Ok(())
}

fn load_startup_sources(root: &Path) -> Result<BTreeMap<String, Vec<u8>>, RuntimeError> {
    let base = root.join("supabase");
    let root_ok =
        fs::symlink_metadata(root).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink());
    let base_ok =
        fs::symlink_metadata(&base).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink());
    if !root_ok || !base_ok {
        return Err(err_input("Invalid migration source directory"));
    }
    let archive = base.join("migration-history.gz");
    let loose = base.join("migrations");
    let has_archive = match fs::symlink_metadata(&archive) {
        Ok(_) => true,
        Err(e) if e.kind() == io::ErrorKind::NotFound => false,
        Err(e) => return Err(err_io(e)),
    };
    let (mut sources, mut total_size) = if has_archive {
        decode_checkout_prefix(&archive)?
    } else {
        (BTreeMap::new(), 0)
    };
    let has_loose = match fs::symlink_metadata(&loose) {
        Ok(_) => true,
        Err(e) if e.kind() == io::ErrorKind::NotFound && has_archive => false,
        Err(e) => {
            return Err(err_input(format!(
                "Invalid migration source directory: {e}"
            )));
        }
    };
    if has_loose {
        load_loose_into(&loose, &mut sources, &mut total_size)?;
    }
    Ok(sources)
}

/// Computes the startup migration digest matching `scripts/revamp/migration-history` (`startup-digest`),
/// rejecting unfinished (blank or comment-only) migration files.
pub fn migration_digest(root: &Path) -> Result<String, RuntimeError> {
    let sources = load_startup_sources(root)?;
    let mut hasher = Sha256::new();
    for (name, bytes) in sources {
        let text = std::str::from_utf8(&bytes)
            .map_err(|_| err_input(format!("Migration {name} is not valid UTF-8.")))?;
        if !has_sql(text) {
            return Err(err_input(format!(
                "Migration {name} is empty. Complete it before starting."
            )));
        }
        hasher.update(name.as_bytes());
        hasher.update(&bytes);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn write_staged_file_with_mode(path: &Path, bytes: &[u8], mode: u32) -> Result<(), RuntimeError> {
    let mut options = fs::OpenOptions::new();
    options.create_new(true).write(true);
    // Non-Unix targets inherit access controls from the staging directory.
    #[cfg(not(unix))]
    let _ = mode;
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(mode);
    }
    let mut file = options.open(path).map_err(err_io)?;
    file.write_all(bytes)
        .and_then(|_| file.sync_all())
        .map_err(err_io)
}

fn write_staged_file(path: &Path, bytes: &[u8]) -> Result<(), RuntimeError> {
    write_staged_file_with_mode(path, bytes, 0o600)
}

fn create_private_dir(path: &Path) -> Result<(), RuntimeError> {
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path).map_err(err_io)
}

fn rewrite_api_port(bytes: &[u8], api_port: u16) -> Result<Vec<u8>, RuntimeError> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| err_input("Local supabase/config.toml is not valid UTF-8."))?;
    let mut in_api = false;
    let mut replaced = false;
    let mut out = String::with_capacity(text.len() + 16);
    for segment in text.split_inclusive('\n') {
        let (line, nl) = match segment.strip_suffix('\n') {
            Some(l) => (l, "\n"),
            None => (segment, ""),
        };
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            in_api = trimmed == "[api]";
            out.push_str(segment);
            continue;
        }
        if in_api
            && !replaced
            && let Some(rest) = trimmed.strip_prefix("port")
            && rest.trim_start().starts_with('=')
        {
            out.push_str(&format!("port = {api_port}{nl}"));
            replaced = true;
            continue;
        }
        out.push_str(segment);
    }
    if !replaced {
        return Err(err_input(
            "Could not locate [api] port in staged supabase/config.toml.",
        ));
    }
    Ok(out.into_bytes())
}

fn stage_workspace(
    root: &Path,
    destination: &Path,
    api_port: Option<u16>,
) -> Result<(), RuntimeError> {
    let source = root.join("supabase");
    let sources = load_startup_sources(root)?;
    if sources.is_empty() {
        return Err(err_input("Invalid migration history"));
    }
    let mut config = read_regular_bounded(&source.join("config.toml"), MAX_INPUT_BYTES)?;
    if let Some(port) = api_port {
        config = rewrite_api_port(&config, port)?;
    }

    let has_archive = source.join("migration-history.gz").exists();
    let templates_dir = source.join("templates");
    let mut templates: Vec<(OsString, Vec<u8>)> = Vec::new();
    match fs::symlink_metadata(&templates_dir) {
        Ok(t_meta) => {
            if t_meta.file_type().is_symlink() || !t_meta.is_dir() {
                return Err(err_input("Expected a local templates directory"));
            }
            let mut t_bytes = 0usize;
            for entry in fs::read_dir(&templates_dir).map_err(err_io)? {
                if templates.len() >= MAX_TEMPLATES {
                    return Err(err_input("Too many local Supabase templates"));
                }
                let entry = entry.map_err(err_io)?;
                let body = read_regular_bounded(&entry.path(), MAX_INPUT_BYTES)?;
                t_bytes += body.len();
                if t_bytes > MAX_TEMPLATE_BYTES {
                    return Err(err_input("Local Supabase templates are too large"));
                }
                templates.push((entry.file_name(), body));
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound && !has_archive => {}
        Err(_) => return Err(err_input("Expected a local templates directory")),
    }

    create_private_dir(destination)?;
    let staged = (|| -> Result<(), RuntimeError> {
        write_staged_file(&destination.join("config.toml"), &config)?;
        let target_templates = destination.join("templates");
        create_private_dir(&target_templates)?;
        for (name, body) in templates {
            // GoTrue fetches staged email templates through Kong's non-root container user.
            write_staged_file_with_mode(&target_templates.join(name), &body, 0o644)?;
        }
        let target_migrations = destination.join("migrations");
        create_private_dir(&target_migrations)?;
        for (name, body) in sources {
            write_staged_file(&target_migrations.join(name), &body)?;
        }
        Ok(())
    })();
    if staged.is_err() {
        let _ = fs::remove_dir_all(destination);
    }
    staged
}

/// Executes `operation` in `root` for loose checkouts, or in a staged private workspace
/// under `runtime_dir` when `supabase/migration-history.gz` is present (cleaning up on drop).
pub async fn with_migration_workspace<F, Fut, T>(
    root: &Path,
    runtime_dir: &Path,
    operation: F,
) -> Result<T, RuntimeError>
where
    F: FnOnce(&Path) -> Fut,
    Fut: Future<Output = Result<T, RuntimeError>>,
{
    with_migration_workspace_api_port(root, runtime_dir, None, operation).await
}

/// Same as [`with_migration_workspace`], optionally rewriting `[api] port` strictly
/// inside the disposable staged `supabase/config.toml` so Kong can bind behind the
/// local gateway.
pub async fn with_migration_workspace_api_port<F, Fut, T>(
    root: &Path,
    runtime_dir: &Path,
    api_port: Option<u16>,
    operation: F,
) -> Result<T, RuntimeError>
where
    F: FnOnce(&Path) -> Fut,
    Fut: Future<Output = Result<T, RuntimeError>>,
{
    require_replay_mode()?;
    let archive = root.join(ARCHIVE_REL);
    let has_archive = match fs::symlink_metadata(&archive) {
        Ok(_) => true,
        Err(e) if e.kind() == io::ErrorKind::NotFound => false,
        Err(e) => return Err(RuntimeError::new(RuntimeErrorKind::Io, e.to_string())),
    };
    if !has_archive && api_port.is_none() {
        let mut sources = BTreeMap::new();
        let mut total_size = 0usize;
        load_loose_into(
            &root.join("supabase/migrations"),
            &mut sources,
            &mut total_size,
        )?;
        return operation(root).await;
    }

    let temp = tempfile::Builder::new()
        .prefix("migration-cli-")
        .tempdir_in(runtime_dir)
        .map_err(|e| {
            RuntimeError::new(
                RuntimeErrorKind::Io,
                format!("Failed to create migration workspace: {e}"),
            )
        })?;
    stage_workspace(root, &temp.path().join("supabase"), api_port)?;
    operation(temp.path()).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unfinished_migrations_are_rejected_and_changes_alter_digest() {
        let dir = tempfile::tempdir().unwrap();
        let migrations = dir.path().join("supabase/migrations");
        fs::create_dir_all(&migrations).unwrap();
        let file = migrations.join("20261115000000_test.sql");
        fs::write(&file, "-- unfinished migration\n/* still no SQL */").unwrap();
        let err = migration_digest(dir.path()).unwrap_err();
        assert!(err.message.contains("is empty"), "{}", err.message);

        fs::write(&file, "begin; select 1; commit;").unwrap();
        let before = migration_digest(dir.path()).unwrap();
        assert_eq!(before.len(), 64);
        fs::write(&file, "begin; select 2; commit;").unwrap();
        let after = migration_digest(dir.path()).unwrap();
        assert_ne!(before, after);
    }

    #[test]
    fn hashes_sorted_filenames_and_comment_variants_matching_startup_digest() {
        let dir = tempfile::tempdir().unwrap();
        let migrations = dir.path().join("supabase/migrations");
        fs::create_dir_all(&migrations).unwrap();
        assert_eq!(
            migration_digest(dir.path()).unwrap(),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        fs::write(
            migrations.join("20261115000001_second.sql"),
            "-- Kör\nselect 2;",
        )
        .unwrap();
        fs::write(
            migrations.join("20261115000000_test.sql"),
            "begin; select 1; commit;",
        )
        .unwrap();
        assert_eq!(
            migration_digest(dir.path()).unwrap(),
            "8798d62001a1b6962661c4fd87d18884a491e17a0aa0459874dbf84108b41c68"
        );
        for blank in [
            "-- unfinished\n/* still no SQL */",
            " \n\t",
            "\u{feff}/* comment */",
        ] {
            fs::write(migrations.join("20261115000000_test.sql"), blank).unwrap();
            assert!(migration_digest(dir.path()).is_err());
        }
        assert!(has_sql("select '/* no SQL here */';\n"));
        assert!(has_sql("/* unterminated"));
    }

    #[test]
    fn real_checkout_archive_digest_and_staging_succeed() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        if !repo.join(ARCHIVE_REL).is_file() {
            return;
        }
        let digest = migration_digest(repo).unwrap();
        assert_eq!(digest.len(), 64);

        let runtime = tempfile::tempdir().unwrap();
        let stage_dir = runtime.path().join("staged");
        stage_workspace(repo, &stage_dir, None).unwrap();
        assert!(stage_dir.join("config.toml").is_file());
        assert!(stage_dir.join("templates/invite.html").is_file());
        assert!(
            stage_dir
                .join("migrations/20261213161000_archive_prefix.sql")
                .exists()
                || fs::read_dir(stage_dir.join("migrations")).unwrap().count()
                    >= CHECKOUT_PREFIX_COUNT
        );
    }
}
