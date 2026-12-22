use super::super::host_files as files;
use jiff::Timestamp;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs::{self, OpenOptions},
    io::Read,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Component, Path, PathBuf},
};

const FORMAT: &str = "luminovia-automatic-update-backup-v1";
use super::super::checkpoint::released_checkpoint;
const ARTIFACTS: [&str; 3] = ["database.dump", "roles.sql", "storage.tar"];
const RUNTIME_BEFORE: &str = "runtime-before";
const RUNTIME_MAP: &str = "runtime-original-map.json";

use files::private_dir;

fn private_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|info| {
        info.is_file()
            && !info.file_type().is_symlink()
            && info.uid() == rustix::process::geteuid().as_raw()
            && info.mode() & 0o077 == 0
            && info.nlink() == 1
    })
}

fn valid_name(name: &str) -> bool {
    let b = name.as_bytes();
    b.len() == 38
        && b[..8].iter().all(u8::is_ascii_digit)
        && b[8] == b'T'
        && b[9..15].iter().all(u8::is_ascii_digit)
        && b[15] == b'Z'
        && b[16] == b'-'
        && b[29] == b'-'
        && b[17..29]
            .iter()
            .chain(&b[30..])
            .all(|v| v.is_ascii_hexdigit() && !v.is_ascii_uppercase())
}

fn valid_hash(value: &Value) -> Option<&str> {
    value.as_str().filter(|s| {
        s.len() == 64
            && s.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}

fn artifact_digest(path: &Path) -> Option<(String, u64)> {
    if !private_file(path) {
        return None;
    }
    let before = fs::symlink_metadata(path).ok()?;
    let mut options = OpenOptions::new();
    options
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    let mut file = options.open(path).ok()?;
    let opened = file.metadata().ok()?;
    if !opened.is_file()
        || opened.uid() != rustix::process::geteuid().as_raw()
        || opened.mode() & 0o077 != 0
        || opened.nlink() != 1
        || opened.dev() != before.dev()
        || opened.ino() != before.ino()
    {
        return None;
    }
    let mut hash = Sha256::new();
    let mut total = 0u64;
    let mut buffer = [0u8; 1024 * 1024];
    loop {
        let size = file.read(&mut buffer).ok()?;
        if size == 0 {
            break;
        }
        total = total.checked_add(size as u64)?;
        hash.update(&buffer[..size]);
    }
    let after = file.metadata().ok()?;
    if total != opened.len()
        || opened.size() != after.size()
        || opened.mtime() != after.mtime()
        || opened.mtime_nsec() != after.mtime_nsec()
        || opened.ctime() != after.ctime()
        || opened.ctime_nsec() != after.ctime_nsec()
        || after.nlink() != 1
    {
        return None;
    }
    Some((
        luminovia_backend::hex::encode_lower(&hash.finalize()),
        total,
    ))
}

fn plain_runtime(path: &Path, root: &Path, files_expected: &BTreeSet<PathBuf>) -> bool {
    if !private_dir(path) || path.parent() != Some(root) {
        return false;
    }
    let mut actual = BTreeSet::new();
    let mut pending = vec![path.to_owned()];
    while let Some(dir) = pending.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            return false;
        };
        for entry in entries {
            let Ok(entry) = entry else { return false };
            let Ok(kind) = entry.file_type() else {
                return false;
            };
            let child = entry.path();
            if kind.is_symlink() {
                return false;
            }
            if kind.is_dir() {
                let Ok(meta) = entry.metadata() else {
                    return false;
                };
                if meta.uid() != rustix::process::geteuid().as_raw() || meta.mode() & 0o022 != 0 {
                    return false;
                }
                pending.push(child);
            } else if kind.is_file() {
                let relative = match child.strip_prefix(root) {
                    Ok(path) => path.to_owned(),
                    Err(_) => return false,
                };
                if !files_expected.contains(&relative)
                    || !entry.metadata().is_ok_and(|m| {
                        m.uid() == rustix::process::geteuid().as_raw()
                            && m.nlink() == 1
                            && m.mode() & 0o022 == 0
                    })
                {
                    return false;
                }
                actual.insert(relative);
            } else {
                return false;
            }
        }
    }
    actual == *files_expected
}

fn runtime_receipt(backup: &Path) -> bool {
    let runtime = backup.join(RUNTIME_BEFORE);
    let receipt_path = backup.join(RUNTIME_MAP);
    let runtime_present = fs::symlink_metadata(&runtime).is_ok();
    let receipt_present = fs::symlink_metadata(&receipt_path).is_ok();
    if !runtime_present && !receipt_present {
        return true;
    }
    if !runtime_present || !receipt_present || !private_file(&receipt_path) {
        return false;
    }
    let Ok(bytes) = files::read(&receipt_path) else {
        return false;
    };
    let Ok(value) = serde_json::from_slice::<Value>(&bytes) else {
        return false;
    };
    if value.get("format").and_then(Value::as_str) != Some("luminovia-runtime-recovery-v1")
        || value
            .get("capturedAt")
            .and_then(Value::as_str)
            .and_then(|v| v.parse::<Timestamp>().ok())
            .is_none()
        || value
            .get("sourceRoot")
            .and_then(Value::as_str)
            .is_none_or(|v| !Path::new(v).is_absolute())
    {
        return false;
    }
    let Some(map) = value.get("files").and_then(Value::as_object) else {
        return false;
    };
    let mut expected = BTreeSet::new();
    for (name, existed) in map {
        let path = Path::new(name);
        if !matches!(existed, Value::Bool(_))
            || path.is_absolute()
            || path.components().any(|c| {
                matches!(
                    c,
                    Component::ParentDir | Component::RootDir | Component::Prefix(_)
                )
            })
            || path.components().next().is_none()
        {
            return false;
        }
        if existed.as_bool() == Some(true) {
            expected.insert(Path::new(RUNTIME_BEFORE).join(path));
        }
    }
    plain_runtime(&runtime, backup, &expected)
}

fn checkpoint_safe(backup: &Path) -> bool {
    match fs::symlink_metadata(backup.join("rollback-state")) {
        Err(err) => err.kind() == std::io::ErrorKind::NotFound,
        Ok(_) => released_checkpoint(backup).is_ok(),
    }
}

fn recognized_backup(path: &Path, name: &str) -> bool {
    if !valid_name(name) || !private_dir(path) {
        return false;
    }
    let Ok(entries) = fs::read_dir(path) else {
        return false;
    };
    let mut names = BTreeSet::new();
    for entry in entries {
        let Ok(entry) = entry else { return false };
        let Ok(name) = entry.file_name().into_string() else {
            return false;
        };
        names.insert(name);
    }
    let required: BTreeSet<String> = ["manifest.json", "database.dump", "roles.sql", "storage.tar"]
        .into_iter()
        .map(str::to_owned)
        .collect();
    if !required.is_subset(&names)
        || names.iter().any(|name| {
            !required.contains(name)
                && name != RUNTIME_BEFORE
                && name != RUNTIME_MAP
                && name != "rollback-state"
        })
    {
        return false;
    }
    for name in ARTIFACTS.into_iter().chain(["manifest.json"]) {
        if !private_file(&path.join(name)) {
            return false;
        }
    }
    let Ok(manifest_bytes) = files::read(&path.join("manifest.json")) else {
        return false;
    };
    let Ok(manifest) = serde_json::from_slice::<Value>(&manifest_bytes) else {
        return false;
    };
    if manifest.get("format").and_then(Value::as_str) != Some(FORMAT)
        || manifest.get("status").and_then(Value::as_str) != Some("complete")
        || manifest
            .get("commit")
            .and_then(Value::as_str)
            .is_none_or(|v| {
                v.len() != 40
                    || !v.starts_with(&name[17..29])
                    || !v
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            })
        || manifest
            .get("createdAt")
            .and_then(Value::as_str)
            .and_then(|v| v.parse::<Timestamp>().ok())
            .is_none()
        || manifest.get("quiescence").and_then(Value::as_str)
            != Some("backend writer services stopped")
        || manifest.get("offSite") != Some(&Value::Bool(false))
        || manifest.get("configurationSecretsIncluded") != Some(&Value::Bool(false))
    {
        return false;
    }
    let Some(artifacts) = manifest.get("artifacts").and_then(Value::as_object) else {
        return false;
    };
    if artifacts.len() != ARTIFACTS.len()
        || ARTIFACTS.iter().any(|name| !artifacts.contains_key(*name))
    {
        return false;
    }
    for name in ARTIFACTS {
        let Some(expected) = artifacts.get(name) else {
            return false;
        };
        let (Some(hash), Some(size)) = (
            valid_hash(expected.get("sha256").unwrap_or(&Value::Null)),
            expected.get("size").and_then(Value::as_u64),
        ) else {
            return false;
        };
        if artifact_digest(&path.join(name)) != Some((hash.to_owned(), size)) {
            return false;
        }
    }
    let has_runtime = names.contains(RUNTIME_BEFORE);
    let has_receipt = names.contains(RUNTIME_MAP);
    if has_runtime != has_receipt {
        return false;
    }
    if has_runtime && (!names.contains("rollback-state") || !runtime_receipt(path)) {
        return false;
    }
    checkpoint_safe(path)
}

pub(super) fn prune(parent: &Path) -> Result<(), &'static str> {
    if !parent.is_absolute() || !private_dir(parent) {
        return Err("unsafe_update_backup_directory");
    }
    let mut complete = Vec::new();
    let entries = fs::read_dir(parent).map_err(|_| "unsafe_update_backup_directory")?;
    for entry in entries {
        let entry = entry.map_err(|_| "unsafe_update_backup_directory")?;
        let name = entry.file_name().into_string().unwrap_or_default();
        if valid_name(&name) && private_dir(&entry.path()) {
            complete.push((name, entry.path()));
        }
    }
    if complete.len() < 2 {
        return Ok(());
    }
    complete.sort_by(|left, right| right.0.cmp(&left.0));
    let mut kept = false;
    for (name, path) in complete {
        let Ok(before) = path.symlink_metadata() else {
            continue;
        };
        if !recognized_backup(&path, &name) {
            continue;
        }
        if !kept {
            kept = true;
            continue;
        }
        if !private_dir(&path)
            || !checkpoint_safe(&path)
            || !path.symlink_metadata().is_ok_and(|after| {
                before.dev() == after.dev()
                    && before.ino() == after.ino()
                    && before.ctime() == after.ctime()
                    && before.ctime_nsec() == after.ctime_nsec()
            })
        {
            continue;
        }
        fs::remove_dir_all(path).map_err(|_| "update_backup_retention_failed")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};

    fn fixture(parent: &Path, name: &str) -> PathBuf {
        let path = parent.join(name);
        fs::create_dir(&path).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        let mut artifacts = serde_json::Map::new();
        for name in ARTIFACTS {
            let content = format!("fixture {name}").into_bytes();
            fs::write(path.join(name), &content).unwrap();
            fs::set_permissions(path.join(name), fs::Permissions::from_mode(0o600)).unwrap();
            artifacts.insert(name.to_owned(), serde_json::json!({"size":content.len(),"sha256":luminovia_backend::hex::encode_lower(&Sha256::digest(&content))}));
        }
        let manifest = serde_json::json!({
            "format":FORMAT,"status":"complete","commit":"a".repeat(40),
            "createdAt":Timestamp::now().to_string(),"quiescence":"backend writer services stopped",
            "offSite":false,"configurationSecretsIncluded":false,"artifacts":artifacts
        });
        fs::write(
            path.join("manifest.json"),
            serde_json::to_vec(&manifest).unwrap(),
        )
        .unwrap();
        fs::set_permissions(
            path.join("manifest.json"),
            fs::Permissions::from_mode(0o600),
        )
        .unwrap();
        path
    }

    fn backup_name(second: u32, suffix: &str) -> String {
        format!("20261116T1200{second:02}Z-{}-{suffix}", "a".repeat(12))
    }

    #[test]
    fn keeps_newest_complete_and_removes_only_older_valid_backup() {
        let temp = tempfile::tempdir().unwrap();
        let parent = temp.path().join("update-backups");
        fs::create_dir(&parent).unwrap();
        fs::set_permissions(&parent, fs::Permissions::from_mode(0o700)).unwrap();
        let older = fixture(&parent, &backup_name(1, "11111111"));
        let newest = fixture(&parent, &backup_name(2, "22222222"));
        prune(&parent).unwrap();
        assert!(!older.exists());
        assert!(newest.exists());
    }

    #[test]
    fn unknown_symlink_and_incomplete_backup_are_never_removed() {
        let temp = tempfile::tempdir().unwrap();
        let parent = temp.path().join("update-backups");
        fs::create_dir(&parent).unwrap();
        fs::set_permissions(&parent, fs::Permissions::from_mode(0o700)).unwrap();
        let older = fixture(&parent, &backup_name(1, "11111111"));
        let incomplete = fixture(&parent, &backup_name(2, "22222222"));
        fs::remove_file(incomplete.join("storage.tar")).unwrap();
        let unknown = parent.join("keep-me");
        fs::create_dir(&unknown).unwrap();
        let link = parent.join(backup_name(3, "33333333"));
        symlink(&older, &link).unwrap();
        prune(&parent).unwrap();
        assert!(older.exists());
        assert!(incomplete.exists());
        assert!(unknown.exists());
        assert!(link.exists());
    }
}
