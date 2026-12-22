use jiff::{SignedDuration, Timestamp};
use rustix::fs::statvfs;
use serde_json::Value;
const BACKUP_FRESHNESS: SignedDuration = SignedDuration::from_secs(1200);
use serde::Serialize;
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
    path::{Component, Path, PathBuf},
};

const MIN_FREE: u64 = 2 * 1024 * 1024 * 1024;
const MAX_METADATA: u64 = 16 * 1024 * 1024;

pub(super) fn private_dir(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|info| {
        info.is_dir()
            && !info.file_type().is_symlink()
            && info.uid() == rustix::process::geteuid().as_raw()
            && info.mode() & 0o777 == 0o700
    })
}

pub(super) fn no_symlink_path(path: &Path) -> bool {
    if !path.is_absolute() {
        return false;
    }
    let mut current = PathBuf::new();
    for component in path.components() {
        if matches!(component, Component::ParentDir) {
            return false;
        }
        current.push(component.as_os_str());
        let Ok(info) = fs::symlink_metadata(&current) else {
            return false;
        };
        if info.file_type().is_symlink() {
            return false;
        }
    }
    true
}

fn private_file_info(path: &Path) -> Result<fs::Metadata, &'static str> {
    if !no_symlink_path(path) {
        return Err("unsafe_private_recovery_metadata");
    }
    let info = fs::symlink_metadata(path).map_err(|_| "unsafe_private_recovery_metadata")?;
    if !info.is_file()
        || info.file_type().is_symlink()
        || info.uid() != rustix::process::geteuid().as_raw()
        || info.mode() & 0o077 != 0
        || info.nlink() != 1
    {
        return Err("unsafe_private_recovery_metadata");
    }
    Ok(info)
}

pub(super) fn gate(root: &Path) -> Result<(), &'static str> {
    if !root.is_absolute() || !no_symlink_path(root) || !root.is_dir() {
        return Err("unsafe_recovery_directory");
    }
    let marker = root.join("www/maintenance.enabled");
    if !no_symlink_path(&marker)
        || !fs::symlink_metadata(&marker)
            .is_ok_and(|info| info.is_file() && !info.file_type().is_symlink())
    {
        return Err("recovery_requires_closed_public_api");
    }
    Ok(())
}

pub(super) fn backup(root: &Path, backup: &Path, fresh: bool) -> Result<(), &'static str> {
    if !no_symlink_path(backup) {
        return Err("unsafe_private_recovery_backup");
    }
    if backup.parent() != Some(root.join("private/update-backups").as_path()) {
        return Err("unexpected_recovery_backup_path");
    }
    let info = fs::symlink_metadata(backup).map_err(|_| "unsafe_private_recovery_backup")?;
    if !info.is_dir()
        || info.file_type().is_symlink()
        || info.uid() != rustix::process::geteuid().as_raw()
        || info.mode() & 0o077 != 0
    {
        return Err("unsafe_private_recovery_backup");
    }
    let manifest = backup.join("manifest.json");
    if private_file_info(&manifest)?.len() > 1024 * 1024 {
        return Err("recovery_requires_fresh_complete_backup");
    }
    let bytes = read(&manifest)?;
    let value: serde_json::Value =
        serde_json::from_slice(&bytes).map_err(|_| "recovery_requires_fresh_complete_backup")?;
    if value.get("status").and_then(serde_json::Value::as_str) != Some("complete") {
        return Err("recovery_requires_fresh_complete_backup");
    }
    if fresh {
        manifest_time(&value)?;
    }
    Ok(())
}

fn manifest_time(value: &Value) -> Result<Timestamp, &'static str> {
    let created = value
        .get("createdAt")
        .and_then(Value::as_str)
        .ok_or("recovery_requires_fresh_complete_backup")?
        .parse::<Timestamp>()
        .map_err(|_| "recovery_requires_fresh_complete_backup")?;
    let now = Timestamp::now();
    if created > now || created.duration_until(now) >= BACKUP_FRESHNESS {
        return Err("recovery_requires_fresh_complete_backup");
    }
    Ok(created)
}

pub(super) fn read(path: &Path) -> Result<Vec<u8>, &'static str> {
    let before = private_file_info(path)?;
    if before.len() > MAX_METADATA {
        return Err("unsafe_private_recovery_metadata");
    }
    let mut options = OpenOptions::new();
    options
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    let mut file = options
        .open(path)
        .map_err(|_| "unsafe_private_recovery_metadata")?;
    let opened = file
        .metadata()
        .map_err(|_| "unsafe_private_recovery_metadata")?;
    if !opened.is_file()
        || opened.uid() != rustix::process::geteuid().as_raw()
        || opened.mode() & 0o077 != 0
        || opened.nlink() != 1
        || opened.dev() != before.dev()
        || opened.ino() != before.ino()
    {
        return Err("unsafe_private_recovery_metadata");
    }
    let mut bytes = Vec::new();
    (&mut file)
        .take(MAX_METADATA + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "unsafe_private_recovery_metadata")?;
    let after = file
        .metadata()
        .map_err(|_| "unsafe_private_recovery_metadata")?;
    if bytes.len() as u64 > MAX_METADATA
        || opened.size() != after.size()
        || opened.mtime() != after.mtime()
        || opened.mtime_nsec() != after.mtime_nsec()
        || opened.ctime() != after.ctime()
        || opened.ctime_nsec() != after.ctime_nsec()
        || after.nlink() != 1
    {
        return Err("unsafe_private_recovery_metadata");
    }
    Ok(bytes)
}

pub(super) fn create(dir: &Path) -> Result<(), &'static str> {
    if !dir.is_absolute() || !no_symlink_path(dir.parent().ok_or("unsafe_recovery_directory")?) {
        return Err("unsafe_recovery_directory");
    }
    let mut builder = fs::DirBuilder::new();
    builder.mode(0o700);
    builder
        .create(dir)
        .map_err(|_| "unsafe_recovery_directory")?;
    let opened = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY)
        .open(dir)
        .map_err(|_| "unsafe_recovery_directory")?;
    let info = opened.metadata().map_err(|_| "unsafe_recovery_directory")?;
    if info.uid() != rustix::process::geteuid().as_raw() || info.mode() & 0o077 != 0 {
        return Err("unsafe_recovery_directory");
    }
    opened
        .set_permissions(fs::Permissions::from_mode(0o700))
        .map_err(|_| "unsafe_recovery_directory")?;
    opened.sync_all().map_err(|_| "unsafe_recovery_directory")?;
    File::open(dir.parent().ok_or("unsafe_recovery_directory")?)
        .and_then(|directory| directory.sync_all())
        .map_err(|_| "unsafe_recovery_directory")?;
    Ok(())
}

pub(super) fn save(path: &Path, value: &impl Serialize) -> Result<(), &'static str> {
    let parent = path.parent().ok_or("unsafe_private_recovery_metadata")?;
    if !private_dir(parent) || !no_symlink_path(parent) {
        return Err("unsafe_private_recovery_metadata");
    }
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .ok_or("unsafe_private_recovery_metadata")?;
    match fs::symlink_metadata(path) {
        Ok(info)
            if info.is_file()
                && info.uid() == rustix::process::geteuid().as_raw()
                && info.mode() & 0o077 == 0
                && info.nlink() == 1 => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        _ => return Err("unsafe_private_recovery_metadata"),
    }
    let suffix =
        luminovia_backend::hex::random_hex(16).map_err(|_| "unsafe_private_recovery_metadata")?;
    let temporary = parent.join(format!(".{name}.{suffix}"));
    let mut options = OpenOptions::new();
    options
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    let mut file = options
        .open(&temporary)
        .map_err(|_| "unsafe_private_recovery_metadata")?;
    let result = (|| {
        let metadata = file
            .metadata()
            .map_err(|_| "unsafe_private_recovery_metadata")?;
        if !metadata.is_file()
            || metadata.uid() != rustix::process::geteuid().as_raw()
            || metadata.mode() & 0o077 != 0
            || metadata.nlink() != 1
        {
            return Err("unsafe_private_recovery_metadata");
        }
        file.set_permissions(fs::Permissions::from_mode(0o600))
            .map_err(|_| "could not save private recovery metadata")?;
        let mut bytes = serde_json::to_vec_pretty(value)
            .map_err(|_| "could not save private recovery metadata")?;
        if bytes.len() as u64 >= MAX_METADATA {
            return Err("private recovery metadata exceeded its bound");
        }
        bytes.push(b'\n');
        file.write_all(&bytes)
            .map_err(|_| "could not save private recovery metadata")?;
        file.flush()
            .map_err(|_| "could not save private recovery metadata")?;
        file.sync_all()
            .map_err(|_| "could not save private recovery metadata")?;
        fs::rename(&temporary, path).map_err(|_| "could not save private recovery metadata")?;
        File::open(parent)
            .and_then(|directory| directory.sync_all())
            .map_err(|_| "could not save private recovery metadata")?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(temporary);
    }
    result
}

pub(super) fn space(path: &Path, bytes: u64) -> Result<(), &'static str> {
    if !no_symlink_path(path) || !path.is_dir() {
        return Err("unsafe_recovery_directory");
    }
    let required = MIN_FREE
        .checked_add(bytes)
        .ok_or("insufficient_space_for_atomic_runtime_recovery")?;
    let stats = statvfs(path).map_err(|_| "insufficient_space_for_atomic_runtime_recovery")?;
    let free = stats.f_bavail.saturating_mul(stats.f_frsize);
    if free < required {
        return Err("insufficient_space_for_atomic_runtime_recovery");
    }
    Ok(())
}

pub(super) fn root_request<T: serde::de::DeserializeOwned>(
    invalid: &'static str,
) -> Result<T, &'static str> {
    if !rustix::process::geteuid().is_root() {
        return Err(invalid);
    }
    let mut input = Vec::new();
    if std::io::stdin()
        .lock()
        .take(16385)
        .read_to_end(&mut input)
        .map_err(|_| invalid)?
        > 16384
    {
        return Err(invalid);
    }
    serde_json::from_slice(&input).map_err(|_| invalid)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};

    #[test]
    fn gate_requires_a_plain_root_and_maintenance_marker() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("portal");
        fs::create_dir_all(root.join("www")).unwrap();
        assert_eq!(gate(&root), Err("recovery_requires_closed_public_api"));
        fs::write(root.join("www/maintenance.enabled"), b"enabled").unwrap();
        assert_eq!(gate(&root), Ok(()));
        let marker = root.join("www/maintenance.enabled");
        fs::remove_file(&marker).unwrap();
        symlink("missing", &marker).unwrap();
        assert_eq!(gate(&root), Err("recovery_requires_closed_public_api"));
    }

    #[test]
    fn create_is_exclusive_and_save_is_private_atomic_json() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("private");
        create(&dir).unwrap();
        assert_eq!(
            fs::metadata(&dir).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert!(create(&dir).is_err());
        let path = dir.join("manifest.json");
        let value = serde_json::json!({"status":"incomplete", "generation":3});
        save(&path, &value).unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&read(&path).unwrap()).unwrap(),
            value
        );
        assert_eq!(
            fs::metadata(path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    #[test]
    fn space_rejects_overflow_and_private_reader_rejects_links() {
        let temp = tempfile::tempdir().unwrap();
        assert_eq!(
            space(temp.path(), u64::MAX),
            Err("insufficient_space_for_atomic_runtime_recovery")
        );
        let target = temp.path().join("target");
        fs::write(&target, b"private").unwrap();
        let link = temp.path().join("link");
        symlink(&target, &link).unwrap();
        assert_eq!(read(&link), Err("unsafe_private_recovery_metadata"));
    }

    #[test]
    fn backup_timestamp_must_be_recent_and_not_in_future() {
        for created in [
            Timestamp::now() - SignedDuration::from_secs(1201),
            Timestamp::now() + SignedDuration::from_secs(60),
        ] {
            assert!(manifest_time(&serde_json::json!({"createdAt":created.to_string()})).is_err());
        }
    }
}
