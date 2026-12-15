use serde_json::Value;
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
    path::Path,
};

const MAX: u64 = 2 * 1024 * 1024;
const STATE: &str = "status.json";
use super::Result;

pub(super) fn limited(path: &Path, private: bool) -> Result<Vec<u8>> {
    load(path, private, false)?.ok_or("monitor_evidence_unavailable")
}
fn load(path: &Path, private: bool, missing: bool) -> Result<Option<Vec<u8>>> {
    let f = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
    {
        Ok(f) => f,
        Err(e) if missing && e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err("monitor_evidence_unavailable"),
    };
    let m = f.metadata().map_err(|_| "unsafe_monitor_input")?;
    let forbidden = if private { 0o077 } else { 0o022 };
    if !m.is_file() || m.uid() != 0 || m.mode() & forbidden != 0 {
        return Err("unsafe_monitor_input");
    }
    let mut bytes = Vec::new();
    f.take(MAX + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "monitor_evidence_unavailable")?;
    if bytes.len() as u64 > MAX {
        return Err("monitor_input_too_large");
    }
    Ok(Some(bytes))
}

pub(super) fn read(path: &Path, missing: bool) -> Result<Value> {
    let Some(bytes) = load(path, true, missing)? else {
        return Ok(serde_json::json!({}));
    };
    let bytes = zeroize::Zeroizing::new(bytes);
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| "monitor_state_invalid")?;
    if !value.is_object() {
        return Err("monitor_state_invalid");
    }
    Ok(value)
}

pub(super) fn write(directory: &Path, state: &Value) -> Result<()> {
    let mut tmp =
        tempfile::NamedTempFile::new_in(directory).map_err(|_| "monitor_evidence_unavailable")?;
    tmp.as_file()
        .set_permissions(fs::Permissions::from_mode(0o600))
        .map_err(|_| "monitor_evidence_unavailable")?;
    serde_json::to_writer(&mut tmp, state).map_err(|_| "monitor_state_invalid")?;
    tmp.write_all(b"\n")
        .map_err(|_| "monitor_evidence_unavailable")?;
    tmp.as_file()
        .sync_all()
        .map_err(|_| "monitor_evidence_unavailable")?;
    let target = directory.join(STATE);
    tmp.persist(&target)
        .map_err(|_| "monitor_evidence_unavailable")?;
    File::open(directory)
        .and_then(|f| f.sync_all())
        .map_err(|_| "monitor_evidence_unavailable")
}

pub(super) fn lock(path: &Path, create: bool) -> Result<Option<File>> {
    let mut opts = OpenOptions::new();
    opts.read(true)
        .write(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    if create {
        opts.create(true).mode(0o600);
    }
    let f = match opts.open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err("unsafe_monitor_lock"),
    };
    let m = f.metadata().map_err(|_| "unsafe_monitor_lock")?;
    if !m.is_file() || m.uid() != 0 || m.mode() & 0o022 != 0 || m.nlink() != 1 {
        return Err("unsafe_monitor_lock");
    }
    match f.try_lock() {
        Ok(()) => Ok(Some(f)),
        Err(fs::TryLockError::WouldBlock) => Ok(None),
        Err(_) => Err("unsafe_monitor_lock"),
    }
}

pub(super) fn prepare(directory: &Path, create: bool) -> Result<()> {
    let invalid = "unsafe_monitor_directory";
    let (caller, _) = tokio::net::UnixStream::pair().map_err(|_| invalid)?;
    if caller.peer_cred().map_err(|_| invalid)?.uid() != 0 {
        return Err(invalid);
    }
    for path in [directory.parent().ok_or(invalid)?, directory] {
        if create && path == directory {
            match fs::DirBuilder::new().mode(0o700).create(path) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(_) => return Err(invalid),
            }
        }
        let m = fs::symlink_metadata(path).map_err(|_| invalid)?;
        if !m.is_dir() || m.uid() != 0 || m.mode() & 0o077 != 0 {
            return Err(invalid);
        }
    }
    Ok(())
}
