//! Shared process execution, digest, and planner-resolution helpers for isolated recovery.
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::{ChildStdout, Command},
    sync::oneshot,
    task::JoinHandle,
    time::timeout,
};

pub(crate) const ORIGINAL_DATABASE_IMAGE: &str = "supabase/postgres:17.6.1.136@sha256:f371b5f3f2ac0a05703f33d6e6134515fb2498cab708fb948a0aeb7481467c00";
pub(crate) const CANDIDATE_DATABASE_IMAGE: &str = "supabase/postgres:17.12.0.000@sha256:8630950b489ecc70563300180287a98c192a4a48f5ae00b4febdaeea1abe85de";
pub(crate) const DATABASE_IMAGE: &str = ORIGINAL_DATABASE_IMAGE;

pub(crate) const MAX_METADATA_STDOUT_BYTES: usize = 4 * 1024 * 1024;
pub(crate) const MAX_PRIVATE_STDERR_BYTES: usize = 1024 * 1024;
const DEFAULT_COMMAND_TIMEOUT: Duration = Duration::from_secs(300);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct FileDigest {
    pub(crate) sha256: String,
    pub(crate) bytes: u64,
}

/// Return the reviewed PostgreSQL major.minor version string for an immutable image pin.
pub(crate) fn reviewed_database_image_version(image: &str) -> Option<&'static str> {
    match image {
        ORIGINAL_DATABASE_IMAGE => Some("17.6"),
        CANDIDATE_DATABASE_IMAGE => Some("17.12"),
        _ => None,
    }
}

pub(crate) fn is_reviewed_database_image(image: &str) -> bool {
    reviewed_database_image_version(image).is_some()
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub(crate) fn is_lower_hex(value: &str, len: usize) -> bool {
    value.len() == len
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Generate a random RFC 4122 version 4 UUID string in canonical lowercase form.
pub(crate) fn random_uuid_v4() -> String {
    let mut bytes: [u8; 16] = rand::random();
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(36);
    for (idx, &byte) in bytes.iter().enumerate() {
        if matches!(idx, 4 | 6 | 8 | 10) {
            out.push('-');
        }
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

pub(crate) fn random_base64url(num_bytes: usize) -> String {
    let mut bytes = vec![0u8; num_bytes];
    for chunk in bytes.chunks_mut(16) {
        let random_block: [u8; 16] = rand::random();
        chunk.copy_from_slice(&random_block[..chunk.len()]);
    }
    URL_SAFE_NO_PAD.encode(&bytes)
}

#[cfg(unix)]
pub(crate) fn create_private_dir(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    fs::DirBuilder::new().mode(0o700).create(path)
}

#[cfg(not(unix))]
pub(crate) fn create_private_dir(path: &Path) -> io::Result<()> {
    fs::create_dir(path)
}

#[cfg(unix)]
pub(crate) fn create_private_dir_all(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)
}

#[cfg(not(unix))]
pub(crate) fn create_private_dir_all(path: &Path) -> io::Result<()> {
    fs::create_dir_all(path)
}

#[cfg(unix)]
pub(crate) fn open_private_file_exclusive(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
}

#[cfg(not(unix))]
pub(crate) fn open_private_file_exclusive(path: &Path) -> io::Result<File> {
    OpenOptions::new().write(true).create_new(true).open(path)
}

pub(crate) fn write_private_file_exclusive(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = open_private_file_exclusive(path)?;
    file.write_all(bytes)?;
    file.flush()?;
    file.sync_all()
}

#[cfg(unix)]
pub(crate) fn write_private_file_overwrite(path: &Path, bytes: &[u8]) -> io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)?;
    file.write_all(bytes)?;
    file.flush()?;
    file.sync_all()
}

#[cfg(not(unix))]
pub(crate) fn write_private_file_overwrite(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Ok(meta) = fs::symlink_metadata(path)
        && meta.file_type().is_symlink()
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "refusing to overwrite symlink",
        ));
    }
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(path)?;
    file.write_all(bytes)?;
    file.flush()?;
    file.sync_all()
}

#[derive(Debug, Clone)]
pub(crate) struct CommandOptions {
    pub(crate) input: Option<Vec<u8>>,
    pub(crate) environment: Option<BTreeMap<String, String>>,
    pub(crate) error_file: Option<PathBuf>,
    pub(crate) timeout: Duration,
    pub(crate) max_stdout_bytes: usize,
}

impl Default for CommandOptions {
    fn default() -> Self {
        Self {
            input: None,
            environment: None,
            error_file: None,
            timeout: DEFAULT_COMMAND_TIMEOUT,
            max_stdout_bytes: MAX_METADATA_STDOUT_BYTES,
        }
    }
}

impl CommandOptions {
    pub(crate) fn with_empty_env() -> Self {
        Self {
            environment: Some(BTreeMap::new()),
            ..Self::default()
        }
    }
}

pub(crate) struct StartedCommand {
    pub(crate) stdout: Option<ChildStdout>,
    completed: JoinHandle<Result<usize, String>>,
    kill_tx: Option<oneshot::Sender<()>>,
}

impl StartedCommand {
    pub(crate) fn take_stdout(&mut self) -> Option<ChildStdout> {
        self.stdout.take()
    }

    pub(crate) fn kill(&mut self) {
        if let Some(tx) = self.kill_tx.take() {
            let _ = tx.send(());
        }
    }

    pub(crate) async fn wait(self) -> Result<usize, String> {
        let Self {
            stdout,
            completed,
            kill_tx,
        } = self;
        drop(stdout);
        let result = completed
            .await
            .map_err(|_| "Backup/restore command failed; private output withheld.".to_string())?;
        drop(kill_tx);
        result
    }
}

/// Start a child process with separate piped streams and bounded stderr capture.
pub(crate) fn start_command(
    program: &Path,
    args: &[&str],
    options: CommandOptions,
) -> Result<StartedCommand, String> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    if let Some(env_map) = options.environment {
        cmd.env_clear();
        cmd.envs(env_map);
    }

    let mut child = cmd
        .spawn()
        .map_err(|_| "Backup/restore command could not start.".to_string())?;

    let stdout = child.stdout.take();
    let mut stderr = child.stderr.take();

    if let Some(mut writer) = child.stdin.take() {
        let input = options.input;
        tokio::spawn(async move {
            if let Some(bytes) = input {
                let _ = writer.write_all(&bytes).await;
            }
            let _ = writer.shutdown().await;
        });
    }

    let (kill_tx, mut kill_rx) = oneshot::channel::<()>();
    let error_file = options.error_file;
    let cmd_timeout = options.timeout;

    let completed = tokio::spawn(async move {
        let stderr_task = tokio::spawn(async move {
            let mut stderr_bytes = 0usize;
            let mut private_errors = Vec::new();
            if let Some(ref mut err_reader) = stderr {
                let mut buf = [0u8; 8192];
                loop {
                    match err_reader.read(&mut buf).await {
                        Ok(0) => break,
                        Ok(n) => {
                            stderr_bytes = stderr_bytes.saturating_add(n);
                            if error_file.is_some()
                                && private_errors.len() < MAX_PRIVATE_STDERR_BYTES
                            {
                                let remaining = MAX_PRIVATE_STDERR_BYTES - private_errors.len();
                                private_errors.extend_from_slice(&buf[..n.min(remaining)]);
                            }
                        }
                        Err(_) => break,
                    }
                }
            }
            (stderr_bytes, private_errors, error_file)
        });

        let wait_fut = async {
            tokio::select! {
                status = child.wait() => status.map_err(|_| "Backup/restore command could not start.".to_string()),
                Ok(()) = &mut kill_rx => {
                    let _ = child.kill().await;
                    let _ = child.wait().await;
                    Err("Backup/restore command failed; private output withheld.".to_string())
                }
            }
        };

        let status = match timeout(cmd_timeout, wait_fut).await {
            Ok(res) => res,
            Err(_) => {
                let _ = child.kill().await;
                let _ = child.wait().await;
                Err("Backup/restore command failed; private output withheld.".to_string())
            }
        };

        let (stderr_bytes, private_errors, error_file) =
            stderr_task.await.unwrap_or((0, Vec::new(), None));
        match status {
            Ok(exit) if exit.success() => Ok(stderr_bytes),
            Ok(_) | Err(_) => {
                if let Some(path) = error_file {
                    let _ = write_private_file_overwrite(&path, &private_errors);
                }
                Err("Backup/restore command failed; private output withheld.".to_string())
            }
        }
    });

    Ok(StartedCommand {
        stdout,
        completed,
        kill_tx: Some(kill_tx),
    })
}

/// Run a command, collect bounded stdout UTF-8 text (trimmed), and preserve exit errors.
pub(crate) async fn collect_command(
    program: &Path,
    args: &[&str],
    options: CommandOptions,
) -> Result<String, String> {
    let limit = options.max_stdout_bytes;
    let mut started = start_command(program, args, options)?;
    let mut stdout = started
        .take_stdout()
        .ok_or_else(|| "Backup/restore command could not start.".to_string())?;

    let mut chunks = Vec::new();
    let mut buf = [0u8; 16384];
    loop {
        let n = stdout
            .read(&mut buf)
            .await
            .map_err(|_| "Backup/restore command failed; private output withheld.".to_string())?;
        if n == 0 {
            break;
        }
        if chunks.len().saturating_add(n) > limit {
            started.kill();
            let _ = started.wait().await;
            return Err("Backup/restore metadata exceeded its safe bound.".to_string());
        }
        chunks.extend_from_slice(&buf[..n]);
    }

    started.wait().await?;
    let text = String::from_utf8(chunks)
        .map_err(|_| "Backup/restore command failed; private output withheld.".to_string())?;
    Ok(text.trim().to_owned())
}

/// Stream a file into SHA-256 without loading the full artifact into memory.
pub(crate) fn file_digest_sync(path: &Path) -> Result<FileDigest, String> {
    let mut file =
        File::open(path).map_err(|err| format!("Failed to open {}: {err}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut bytes = 0u64;
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let n = file
            .read(&mut buffer)
            .map_err(|err| format!("Failed to read {}: {err}", path.display()))?;
        if n == 0 {
            break;
        }
        hasher.update(&buffer[..n]);
        bytes = bytes
            .checked_add(n as u64)
            .ok_or_else(|| "File size overflow".to_string())?;
    }
    Ok(FileDigest {
        sha256: format!("{:x}", hasher.finalize()),
        bytes,
    })
}

pub(crate) async fn file_digest(path: &Path) -> Result<FileDigest, String> {
    let path = path.to_path_buf();
    tokio::task::spawn_blocking(move || file_digest_sync(&path))
        .await
        .map_err(|_| "File digest task failed".to_string())?
}

/// Verify the installed migration-history planner binary permissions on Unix.
#[cfg(unix)]
pub(crate) fn verify_installed_planner_binary(binary: &Path) -> Result<(), String> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let stat = fs::symlink_metadata(binary)
        .map_err(|_| "unsafe_installed_recovery_planner".to_string())?;
    let mode = stat.permissions().mode();
    if !stat.is_file() || stat.uid() != 0 || (mode & 0o022) != 0 || (mode & 0o100) == 0 {
        return Err("unsafe_installed_recovery_planner".to_string());
    }
    Ok(())
}

#[cfg(not(unix))]
pub(crate) fn verify_installed_planner_binary(binary: &Path) -> Result<(), String> {
    let stat = fs::symlink_metadata(binary)
        .map_err(|_| "unsafe_installed_recovery_planner".to_string())?;
    if !stat.is_file() {
        return Err("unsafe_installed_recovery_planner".to_string());
    }
    Ok(())
}

/// Resolve the `migration-history` helper binary path without invoking cargo at runtime.
pub(crate) fn resolve_migration_planner(
    checkout: Option<&Path>,
    installed_reader_flag: bool,
    override_bin: Option<&Path>,
) -> Result<PathBuf, String> {
    if installed_reader_flag {
        let binary = PathBuf::from("/opt/luminovia-recovery/bin/migration-history");
        verify_installed_planner_binary(&binary)?;
        return Ok(binary);
    }
    if let Some(bin) = override_bin {
        return Ok(bin.to_path_buf());
    }
    if let Some(root) = checkout {
        let exe_name = if cfg!(windows) {
            "migration-history.exe"
        } else {
            "migration-history"
        };
        let debug_bin = root
            .join("scripts/revamp/migration-history/target/debug")
            .join(exe_name);
        if debug_bin.is_file() {
            return Ok(debug_bin);
        }
        let release_bin = root
            .join("scripts/revamp/migration-history/target/release")
            .join(exe_name);
        if release_bin.is_file() {
            return Ok(release_bin);
        }
    }
    Ok(PathBuf::from("migration-history"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reviewed_images_match_pinned_versions() {
        assert_eq!(
            reviewed_database_image_version(ORIGINAL_DATABASE_IMAGE),
            Some("17.6")
        );
        assert_eq!(
            reviewed_database_image_version(CANDIDATE_DATABASE_IMAGE),
            Some("17.12")
        );
        assert_eq!(
            reviewed_database_image_version("supabase/postgres:17.6.1.136"),
            None
        );
        assert_eq!(
            reviewed_database_image_version("supabase/postgres:latest"),
            None
        );
    }

    #[test]
    fn random_uuid_v4_has_canonical_lowercase_layout() {
        let id = random_uuid_v4();
        assert_eq!(id.len(), 36);
        let bytes = id.as_bytes();
        for idx in [8, 13, 18, 23] {
            assert_eq!(bytes[idx], b'-');
        }
        assert_eq!(bytes[14], b'4');
        assert!(matches!(bytes[19], b'8' | b'9' | b'a' | b'b'));
        assert!(
            id.bytes()
                .enumerate()
                .all(|(i, b)| matches!(i, 8 | 13 | 18 | 23)
                    || b.is_ascii_digit()
                    || (b'a'..=b'f').contains(&b))
        );
    }

    #[tokio::test]
    async fn file_digest_streams_exact_sha256_and_byte_count() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sample.bin");
        let payload = b"luminovia-backup-payload-1234567890";
        fs::write(&path, payload).unwrap();
        let digest = file_digest(&path).await.unwrap();
        assert_eq!(digest.bytes, payload.len() as u64);
        assert_eq!(digest.sha256, sha256_hex(payload));
    }

    #[test]
    fn installed_planner_verification_rejects_missing_or_directory() {
        let dir = tempfile::tempdir().unwrap();
        assert!(verify_installed_planner_binary(dir.path()).is_err());
        assert!(verify_installed_planner_binary(&dir.path().join("missing")).is_err());
        let non_root_file = dir.path().join("migration-history");
        fs::write(&non_root_file, b"binary").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&non_root_file, fs::Permissions::from_mode(0o755)).unwrap();
            // Unless running tests as root, uid != 0 must fail.
            if rustix::process::geteuid().as_raw() != 0 {
                assert_eq!(
                    verify_installed_planner_binary(&non_root_file).unwrap_err(),
                    "unsafe_installed_recovery_planner"
                );
            }
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn collect_command_bounds_stdout_and_captures_private_stderr() {
        let dir = tempfile::tempdir().unwrap();
        let err_file = dir.path().join("cmd.stderr");
        let ok = collect_command(
            Path::new("/bin/sh"),
            &["-c", "printf '  hello world  \n'"],
            CommandOptions::default(),
        )
        .await
        .unwrap();
        assert_eq!(ok, "hello world");

        let failed = collect_command(
            Path::new("/bin/sh"),
            &["-c", "printf 'secret stderr' >&2; exit 2"],
            CommandOptions {
                error_file: Some(err_file.clone()),
                ..CommandOptions::default()
            },
        )
        .await;
        assert_eq!(
            failed.unwrap_err(),
            "Backup/restore command failed; private output withheld."
        );
        assert_eq!(fs::read(&err_file).unwrap(), b"secret stderr");

        let oversized = collect_command(
            Path::new("/bin/sh"),
            &["-c", "printf '0123456789'"],
            CommandOptions {
                max_stdout_bytes: 5,
                ..CommandOptions::default()
            },
        )
        .await;
        assert_eq!(
            oversized.unwrap_err(),
            "Backup/restore metadata exceeded its safe bound."
        );
    }
}
