//! Read a single updater snapshot under the same advisory lock as the writer.
//! Drop the lock before running any HTTPS probes.
use super::{PREFIX, Result, commit};
use serde_json::{Value, json};
use std::{
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Read},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
};
const MAX_STATE: u64 = 4 * 1024 * 1024;
const PRIVATE: &str = "installation_evidence_not_private";
const ABSENT: &str = "installation_not_initialized";
const INVALID: &str = "installation_state_invalid";

fn evidence_error(err: std::io::Error) -> &'static str {
    if err.kind() == ErrorKind::NotFound {
        ABSENT
    } else {
        PRIVATE
    }
}

fn private_file(path: &Path) -> Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .map_err(evidence_error)?;
    let m = file.metadata().map_err(|_| PRIVATE)?;
    if !m.is_file() || m.uid() != 0 || m.mode() & 0o077 != 0 || m.nlink() != 1 {
        return Err(PRIVATE);
    }
    Ok(file)
}

pub(super) fn snapshot(root: &Path) -> Result<(Value, Result<Value>)> {
    let private = root.join("private");
    let control = private.join("updates");
    for path in [&private, &control] {
        let m = fs::symlink_metadata(path).map_err(evidence_error)?;
        if !m.is_dir() || m.uid() != 0 || m.mode() & 0o077 != 0 {
            return Err(PRIVATE);
        }
    }
    let lock = private_file(&control.join("updater.lock"))?;
    match lock.try_lock_shared() {
        Ok(()) => {}
        Err(fs::TryLockError::WouldBlock) => return Err("installation_update_running"),
        Err(_) => return Err(PRIVATE),
    }
    let mut raw = zeroize::Zeroizing::new(Vec::new());
    private_file(&control.join("state.json"))?
        .take(MAX_STATE + 1)
        .read_to_end(&mut raw)
        .map_err(|_| INVALID)?;
    if raw.len() as u64 > MAX_STATE {
        return Err(INVALID);
    }
    let state: Value = serde_json::from_slice(&raw).map_err(|_| INVALID)?;
    if !state.is_object() {
        return Err(INVALID);
    }
    let result = verify(&root.join("www"), &state);
    Ok((state, result))
}

fn verify(www: &Path, state: &Value) -> Result<Value> {
    if state["manualRecoveryRequired"] == true {
        return Err("installation_recovery_required");
    }
    if !matches!(fs::symlink_metadata(www.join("maintenance.enabled")),Err(e) if e.kind()==ErrorKind::NotFound)
    {
        return Err("installation_maintenance_active");
    }
    if state["currentCommit"].is_null() {
        return Err(ABSENT);
    }
    let current = commit(state["currentCommit"].as_str()).ok_or(INVALID)?;
    let mismatch = "installation_release_mismatch";
    let target = fs::read_link(www.join("current")).map_err(|_| mismatch)?;
    // Path equality normalizes redundant separators. Compare the literal link.
    if target.as_os_str() != std::ffi::OsStr::new(&format!("releases/{current}")) {
        return Err(mismatch);
    }
    let releases = www.join("releases");
    let release = releases.join(current);
    let missing = "installation_release_missing";
    for path in [www, &releases, &release] {
        if !fs::symlink_metadata(path).map_err(|_| missing)?.is_dir() {
            return Err(missing);
        }
    }
    let index = fs::symlink_metadata(release.join("index.html")).map_err(|_| missing)?;
    if !index.is_file() || index.len() == 0 {
        return Err(missing);
    }
    Ok(json!({"status":"installed","version":format!("{PREFIX}{current}"),"commit":current}))
}
