use jiff::{SignedDuration, Timestamp};
use rustix::fs::statvfs;
use serde_json::Value;
use std::{
    fs,
    io::Read,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Component, Path, PathBuf},
};

const MAX_DATA_BYTES: u64 = 1024 * 1024 * 1024;
const REQUIRED_FREE_BASE: u64 = 2 * 1024 * 1024 * 1024;
const BACKUP_FRESHNESS: SignedDuration = SignedDuration::from_secs(20 * 60);

fn unsafe_path() -> &'static str {
    "unsafe_postgres_source_directory"
}

fn kind(path: &Path) -> Result<fs::FileType, &'static str> {
    if !path.is_absolute() {
        return Err(unsafe_path());
    }
    let mut component = PathBuf::new();
    for part in path.components() {
        if matches!(part, Component::ParentDir) {
            return Err(unsafe_path());
        }
        component.push(part.as_os_str());
        if fs::symlink_metadata(&component)
            .map_err(|_| unsafe_path())?
            .is_symlink()
        {
            return Err(unsafe_path());
        }
    }
    Ok(fs::symlink_metadata(path)
        .map_err(|_| unsafe_path())?
        .file_type())
}

/// Reject symlinked path components and special entries in a cluster tree.
pub(super) fn plain(path: &Path) -> Result<(), &'static str> {
    if !kind(path)?.is_dir() {
        return Err(unsafe_path());
    }
    tree_bytes(path, false).map(drop)
}

fn manifest_time(backup: &Path) -> Result<Timestamp, &'static str> {
    let manifest = backup.join("manifest.json");
    let invalid = "postgres_preflight_requires_fresh_update_backup";
    if !kind(&manifest).map_err(|_| invalid)?.is_file() {
        return Err(invalid);
    }
    let mut options = fs::OpenOptions::new();
    options
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    let mut file = options
        .open(&manifest)
        .map_err(|_| "postgres_preflight_requires_fresh_update_backup")?;
    let before = file
        .metadata()
        .map_err(|_| "postgres_preflight_requires_fresh_update_backup")?;
    if !before.is_file() || before.len() > 1024 * 1024 {
        return Err("postgres_preflight_requires_fresh_update_backup");
    }
    let mut bytes = Vec::new();
    (&mut file)
        .take(1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "postgres_preflight_requires_fresh_update_backup")?;
    let after = file
        .metadata()
        .map_err(|_| "postgres_preflight_requires_fresh_update_backup")?;
    if bytes.len() > 1024 * 1024
        || before.dev() != after.dev()
        || before.ino() != after.ino()
        || before.size() != after.size()
        || before.mtime() != after.mtime()
        || before.mtime_nsec() != after.mtime_nsec()
        || before.ctime() != after.ctime()
        || before.ctime_nsec() != after.ctime_nsec()
    {
        return Err("postgres_preflight_requires_fresh_update_backup");
    }
    let value: Value = serde_json::from_slice(&bytes)
        .map_err(|_| "postgres_preflight_requires_fresh_update_backup")?;
    if value.get("status").and_then(Value::as_str) != Some("complete") {
        return Err("postgres_preflight_requires_fresh_update_backup");
    }
    let created = value
        .get("createdAt")
        .and_then(Value::as_str)
        .ok_or("postgres_preflight_requires_fresh_update_backup")?
        .parse::<Timestamp>()
        .map_err(|_| "postgres_preflight_requires_fresh_update_backup")?;
    let now = Timestamp::now();
    if created > now || created.duration_until(now) >= BACKUP_FRESHNESS {
        return Err("postgres_preflight_requires_fresh_update_backup");
    }
    Ok(created)
}

fn tree_bytes(root: &Path, count_bytes: bool) -> Result<u64, &'static str> {
    let mut total = 0u64;
    let mut pending = vec![root.to_owned()];
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(directory)
            .map_err(|_| "postgres_external_tablespace_or_special_file_requires_review")?
        {
            let entry = entry
                .map_err(|_| "postgres_external_tablespace_or_special_file_requires_review")?;
            let kind = entry
                .file_type()
                .map_err(|_| "postgres_external_tablespace_or_special_file_requires_review")?;
            if kind.is_dir() {
                pending.push(entry.path());
            } else if !kind.is_file() {
                return Err("postgres_external_tablespace_or_special_file_requires_review");
            } else if count_bytes {
                let len = entry
                    .metadata()
                    .map_err(|_| "postgres_external_tablespace_or_special_file_requires_review")?
                    .len();
                total = total
                    .checked_add(len)
                    .ok_or("postgres_preflight_development_size_limit")?;
                if total > MAX_DATA_BYTES {
                    return Err("postgres_preflight_development_size_limit");
                }
            }
        }
    }
    Ok(total)
}

pub(super) fn check(
    root: &Path,
    backup: &Path,
    data: &Path,
    config: &Path,
) -> Result<(), &'static str> {
    if !root.is_absolute()
        || fs::symlink_metadata(root)
            .map_err(|_| "unsafe_postgres_source_directory")?
            .file_type()
            .is_symlink()
        || !root.is_dir()
        || root
            .canonicalize()
            .map_err(|_| "unsafe_postgres_source_directory")?
            != root
    {
        return Err("unsafe_postgres_source_directory");
    }

    let maintenance = root.join("www/maintenance.enabled");
    if !kind(&maintenance)
        .map_err(|_| "postgres_preflight_requires_maintenance")?
        .is_file()
    {
        return Err("postgres_preflight_requires_maintenance");
    }

    let backup_root = root.join("private/update-backups");
    if !backup.starts_with(&backup_root) || backup == backup_root {
        return Err("postgres_preflight_requires_fresh_update_backup");
    }
    let backup_info = fs::symlink_metadata(backup)
        .map_err(|_| "postgres_preflight_requires_fresh_update_backup")?;
    let backup_canonical = backup
        .canonicalize()
        .map_err(|_| "postgres_preflight_requires_fresh_update_backup")?;
    if backup_info.file_type().is_symlink()
        || !backup_info.is_dir()
        || backup_canonical != backup
        || !backup_canonical.starts_with(&backup_root)
    {
        return Err("postgres_preflight_requires_fresh_update_backup");
    }
    let _ = manifest_time(backup)?;

    let expected_data = root.join("data/postgres");
    if !kind(data)?.is_dir()
        || data
            .canonicalize()
            .map_err(|_| "unexpected_postgres_data_directory")?
            != expected_data
    {
        return Err("unexpected_postgres_data_directory");
    }
    plain(config)?;

    let size = tree_bytes(data, true)?;
    let required = size
        .checked_mul(2)
        .and_then(|value| value.checked_add(REQUIRED_FREE_BASE))
        .ok_or("insufficient_space_for_postgres_preflight")?;
    let available = statvfs(root).map_err(|_| "insufficient_space_for_postgres_preflight")?;
    let free = available.f_bavail.saturating_mul(available.f_frsize);
    // The isolated engine fixture copies only a few bytes, independently
    // of free disk space on the machine running the suite.
    #[cfg(test)]
    let free = super::fixture::STATE.try_with(|_| u64::MAX).unwrap_or(free);
    if free < required {
        return Err("insufficient_space_for_postgres_preflight");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn plain_rejects_symlink_and_special_entries_but_accepts_regular_trees() {
        let temp = tempfile::tempdir().unwrap();
        let tree = temp.path().join("tree");
        fs::create_dir_all(tree.join("nested")).unwrap();
        fs::write(tree.join("nested/file"), b"fixture").unwrap();
        assert_eq!(plain(&tree), Ok(()));
        symlink("nested/file", tree.join("link")).unwrap();
        assert!(plain(&tree).is_err());
    }

    #[test]
    fn check_requires_maintenance_fresh_backup_data_and_space() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let maintenance = root.join("www/maintenance.enabled");
        fs::create_dir_all(maintenance.parent().unwrap()).unwrap();
        fs::write(&maintenance, b"enabled").unwrap();
        let backup = root.join("private/update-backups/latest");
        fs::create_dir_all(&backup).unwrap();
        let manifest =
            serde_json::json!({"status":"complete", "createdAt":Timestamp::now().to_string()});
        fs::write(backup.join("manifest.json"), manifest.to_string()).unwrap();
        let data = root.join("data/postgres");
        fs::create_dir_all(&data).unwrap();
        fs::write(data.join("PG_VERSION"), b"17\n").unwrap();
        let config = root.join("postgres-config");
        fs::create_dir_all(&config).unwrap();

        if statvfs(root).is_ok_and(|stats| {
            stats.f_bavail.saturating_mul(stats.f_frsize) >= REQUIRED_FREE_BASE + 6
        }) {
            assert_eq!(check(root, &backup, &data, &config), Ok(()));
        }
        fs::remove_file(&maintenance).unwrap();
        assert_eq!(
            check(root, &backup, &data, &config),
            Err("postgres_preflight_requires_maintenance")
        );
    }

    #[test]
    fn backup_timestamp_must_be_recent_and_not_in_future() {
        let temp = tempfile::tempdir().unwrap();
        let manifest = temp.path().join("manifest.json");
        for created in [
            Timestamp::now() - SignedDuration::from_secs(1201),
            Timestamp::now() + SignedDuration::from_secs(1),
        ] {
            fs::write(
                &manifest,
                serde_json::json!({"status":"complete","createdAt":created.to_string()})
                    .to_string(),
            )
            .unwrap();
            assert!(manifest_time(temp.path()).is_err());
        }
    }
}
