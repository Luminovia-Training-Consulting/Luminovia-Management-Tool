//! Protects fixed QA ports across checkouts using kernel file locks.
//!
//! Ported from `scripts/runtime-test-lock.mjs`.

use luminovia_backend::sysutil;
use std::collections::{BTreeMap, HashSet};
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::net::{Ipv4Addr, TcpListener};
use std::path::{Path, PathBuf};

pub const DEFAULT_TEST_PORTS: [u16; 5] = [5273, 55321, 55322, 55324, 4273];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestLockError(pub String);

impl fmt::Display for TestLockError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for TestLockError {}

/// Probes fixed loopback QA ports without touching running listeners.
pub fn assert_test_ports_available(ports: &[u16]) -> Result<(), TestLockError> {
    for &port in ports {
        if port == 0 {
            return Err(TestLockError(
                "A valid fixed local test port is required.".to_owned(),
            ));
        }
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).map_err(|_| {
            TestLockError(format!(
                "Test port {port} is already in use or unavailable. Another checkout or process remains untouched; wait for it to finish."
            ))
        })?;
        drop(listener);
    }
    Ok(())
}

fn parse_port_declaration(line: &str) -> Option<(&str, &str, &str)> {
    let stripped_cr = line.strip_suffix('\r').unwrap_or(line);
    let eq_idx = stripped_cr.find('=')?;
    let key = stripped_cr[..eq_idx].trim_end();
    if !matches!(key, "port" | "shadow_port" | "inspector_port") {
        return None;
    }
    let after_eq = stripped_cr[eq_idx + 1..].trim_start();
    let digit_len = after_eq.bytes().take_while(u8::is_ascii_digit).count();
    if digit_len == 0 {
        return None;
    }
    let port_str = &after_eq[..digit_len];
    let suffix = &after_eq[digit_len..];
    let suffix_trimmed = suffix.trim_start_matches([' ', '\t']);
    if !suffix_trimmed.is_empty() && !suffix_trimmed.starts_with('#') {
        return None;
    }
    Some((key, port_str, suffix))
}

/// Reassigns active Supabase port declarations in a disposable snapshot to free ephemeral loopback ports.
pub fn allocate_test_service_ports(config: &str) -> Result<String, TestLockError> {
    let mut unique_ports = Vec::new();
    let mut seen = HashSet::new();
    for line in config.split('\n') {
        if let Some((_, port_str, _)) = parse_port_declaration(line)
            && seen.insert(port_str.to_owned())
        {
            unique_ports.push(port_str.to_owned());
        }
    }
    if unique_ports.is_empty() {
        return Err(TestLockError(
            "No Supabase test ports were declared.".to_owned(),
        ));
    }

    let mut held = Vec::with_capacity(unique_ports.len());
    let mut replacements = BTreeMap::new();
    for port_str in unique_ports {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .map_err(|e| TestLockError(format!("Failed to allocate ephemeral test port: {e}")))?;
        let allocated = listener
            .local_addr()
            .map_err(|e| TestLockError(format!("Failed to read ephemeral test port: {e}")))?
            .port();
        replacements.insert(port_str, allocated);
        held.push(listener);
    }
    drop(held);

    let mut lines = Vec::new();
    for line in config.split('\n') {
        let cr = if line.ends_with('\r') { "\r" } else { "" };
        if let Some((key, port_str, suffix)) = parse_port_declaration(line)
            && let Some(allocated) = replacements.get(port_str)
        {
            lines.push(format!("{key} = {allocated}{suffix}{cr}"));
        } else {
            lines.push(line.to_owned());
        }
    }
    Ok(lines.join("\n"))
}

/// Returns the shared lock directory independent of each run's artifact/TMPDIR path.
pub fn shared_test_lock_directory() -> PathBuf {
    #[cfg(unix)]
    {
        let uid = rustix::process::getuid().as_raw();
        PathBuf::from(format!("/tmp/luminovia-portal-qa-{uid}"))
    }
    #[cfg(not(unix))]
    {
        std::env::temp_dir().join("luminovia-portal-qa")
    }
}

/// Kernel-held exclusive QA lock guard; releases automatically on drop without unlinking the inode.
#[derive(Debug)]
pub struct TestLockGuard {
    _file: File,
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) -> Result<(), TestLockError> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode))
        .map_err(|e| TestLockError(format!("Failed to secure QA lock permissions: {e}")))
}

#[cfg(not(unix))]
fn set_mode(_path: &Path, _mode: u32) -> Result<(), TestLockError> {
    Ok(())
}

/// Acquires an exclusive kernel lock on `directory/active.lock` without following symlinks.
pub fn acquire_test_lock(
    directory: &Path,
    checkout: &Path,
) -> Result<TestLockGuard, TestLockError> {
    fs::create_dir_all(directory)
        .map_err(|e| TestLockError(format!("Failed to create global QA lock directory: {e}")))?;
    let dir_meta = fs::symlink_metadata(directory).map_err(|_| {
        TestLockError("Refusing an unowned or symlinked global QA lock directory.".to_owned())
    })?;
    if !dir_meta.is_dir() || dir_meta.file_type().is_symlink() {
        return Err(TestLockError(
            "Refusing an unowned or symlinked global QA lock directory.".to_owned(),
        ));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if dir_meta.uid() != rustix::process::getuid().as_raw() {
            return Err(TestLockError(
                "Refusing an unowned or symlinked global QA lock directory.".to_owned(),
            ));
        }
    }
    set_mode(directory, 0o700)?;

    let lock_path = directory.join("active.lock");
    #[cfg(unix)]
    let mut file = {
        use std::os::unix::fs::OpenOptionsExt;
        OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .custom_flags(libc::O_NOFOLLOW)
            .mode(0o600)
            .open(&lock_path)
            .map_err(|_| TestLockError("Refusing an unowned global QA lock file.".to_owned()))?
    };
    #[cfg(not(unix))]
    let mut file = {
        if let Ok(meta) = fs::symlink_metadata(&lock_path)
            && meta.file_type().is_symlink()
        {
            return Err(TestLockError(
                "Refusing a symlinked global QA lock file.".to_owned(),
            ));
        }
        OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&lock_path)
            .map_err(|_| TestLockError("Refusing an unowned global QA lock file.".to_owned()))?
    };

    let file_meta = file
        .metadata()
        .map_err(|_| TestLockError("Refusing an unowned global QA lock file.".to_owned()))?;
    if !file_meta.is_file() {
        return Err(TestLockError(
            "Refusing an unowned global QA lock file.".to_owned(),
        ));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if file_meta.uid() != rustix::process::getuid().as_raw() {
            return Err(TestLockError(
                "Refusing an unowned global QA lock file.".to_owned(),
            ));
        }
    }
    set_mode(&lock_path, 0o600)?;

    file.try_lock().map_err(|err| match err {
        fs::TryLockError::WouldBlock => TestLockError(
            "An isolated Portal test is already running in another checkout. Shared test ports remain protected; wait for it to finish."
                .to_owned(),
        ),
        fs::TryLockError::Error(io_err)
            if io_err.kind() == std::io::ErrorKind::WouldBlock
                || (cfg!(windows) && io_err.raw_os_error() == Some(33)) =>
        {
            TestLockError(
                "An isolated Portal test is already running in another checkout. Shared test ports remain protected; wait for it to finish."
                    .to_owned(),
            )
        }
        fs::TryLockError::Error(io_err) => {
            TestLockError(format!("Global QA locking failed: {io_err}"))
        }
    })?;

    let resolved_checkout = fs::canonicalize(checkout).unwrap_or_else(|_| checkout.to_path_buf());
    let record = serde_json::json!({
        "pid": std::process::id(),
        "checkout": resolved_checkout.to_string_lossy(),
        "startedAt": sysutil::now_utc_iso(),
    });
    file.set_len(0)
        .map_err(|e| TestLockError(format!("Failed to update QA lock record: {e}")))?;
    file.seek(SeekFrom::Start(0))
        .map_err(|e| TestLockError(format!("Failed to seek QA lock record: {e}")))?;
    writeln!(file, "{record}")
        .map_err(|e| TestLockError(format!("Failed to write QA lock record: {e}")))?;
    file.flush()
        .map_err(|e| TestLockError(format!("Failed to flush QA lock record: {e}")))?;

    Ok(TestLockGuard { _file: file })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allocates_distinct_loopback_ports_and_preserves_comments() {
        let source = [
            "port = 54321",
            "port = 54322   # database",
            "shadow_port = 54320",
            "inspector_port = 54327",
            "# port = 54324",
            r#"site_url = "http://127.0.0.1:5273""#,
        ]
        .join("\n");
        let config = allocate_test_service_ports(&source).unwrap();
        let mut ports = Vec::new();
        for line in config.lines() {
            if let Some((_, p, _)) = parse_port_declaration(line) {
                ports.push(p.parse::<u16>().unwrap());
            }
        }
        assert_eq!(ports.len(), 4);
        assert_eq!(ports.iter().collect::<HashSet<_>>().len(), 4);
        assert_test_ports_available(&ports).unwrap();
        assert!(config.contains("# database"));
        assert!(config.contains("# port = 54324"));
        assert!(config.contains("127.0.0.1:5273"));
    }

    #[test]
    fn occupied_port_fails_and_existing_listener_survives() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let err = assert_test_ports_available(&[port]).unwrap_err();
        assert!(err.0.contains(&format!("Test port {port}")));
        assert!(listener.local_addr().is_ok());
        drop(listener);
        assert_test_ports_available(&[port]).unwrap();
    }

    #[test]
    fn lock_serialises_checkouts_and_releases_on_drop() {
        let dir = tempfile::tempdir().unwrap();
        let guard = acquire_test_lock(dir.path(), Path::new("/fictional/checkout-one")).unwrap();
        let err = acquire_test_lock(dir.path(), Path::new("/fictional/checkout-two")).unwrap_err();
        assert!(err.0.contains("another checkout"));
        drop(guard);
        let guard2 = acquire_test_lock(dir.path(), Path::new("/fictional/checkout-two")).unwrap();
        assert!(acquire_test_lock(dir.path(), Path::new("/fictional/checkout-three")).is_err());
        drop(guard2);
        let body = fs::read_to_string(dir.path().join("active.lock")).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert!(
            parsed["checkout"]
                .as_str()
                .unwrap()
                .contains("checkout-two")
        );
    }

    #[cfg(unix)]
    #[test]
    fn refuses_symlink_directory_and_lock_target() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("private-target");
        let alias = dir.path().join("alias");
        fs::write(&target, "fictional sensitive bytes").unwrap();
        symlink(dir.path(), &alias).unwrap();
        assert!(
            acquire_test_lock(&alias, dir.path())
                .unwrap_err()
                .0
                .contains("symlinked")
        );
        symlink(&target, dir.path().join("active.lock")).unwrap();
        assert!(acquire_test_lock(dir.path(), dir.path()).is_err());
        assert_eq!(
            fs::read_to_string(&target).unwrap(),
            "fictional sensitive bytes"
        );
    }
}
