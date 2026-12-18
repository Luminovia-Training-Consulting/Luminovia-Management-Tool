//! Stream fixed rollback artifacts directly to private files while hashing them.
use crate::maintenance::host_files::{no_symlink_path, private_dir, space};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, OpenOptions},
    os::unix::fs::OpenOptionsExt,
    path::Path,
    process::Stdio,
    time::Duration,
};
use tokio::{
    fs::File,
    io::{AsyncReadExt, AsyncWriteExt},
    process::{Child, Command},
    time::timeout,
};

const ERROR: &str = "automatic_update_backup_artifact_failed";
const TIMEOUT_SECONDS: u64 = 1800;
const BUFFER_BYTES: usize = 64 * 1024;

fn valid_container_id(db: &str) -> bool {
    db.len() == 64
        && db
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn create_output(path: &Path) -> Result<std::fs::File, &'static str> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(path)
        .map_err(|_| ERROR)
}

async fn capture_child(
    path: &Path,
    executable: &str,
    arguments: &[&str],
    seconds: u64,
) -> Result<Value, &'static str> {
    let mut output = File::from_std(
        tokio::task::spawn_blocking({
            let path = path.to_path_buf();
            move || create_output(&path)
        })
        .await
        .map_err(|_| ERROR)??,
    );
    let mut command = Command::new(executable);
    command
        .args(arguments)
        .env_clear()
        .envs([
            ("PATH", "/usr/bin:/bin"),
            ("HOME", "/root"),
            ("LC_ALL", "C"),
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(_) => {
            drop(output.into_std().await);
            let _ = tokio::fs::remove_file(path).await;
            return Err(ERROR);
        }
    };
    let result = stream_and_wait(&mut child, &mut output, path, seconds).await;
    if result.is_err() {
        let _ = child.kill().await;
        let _ = child.wait().await;
        drop(output.into_std().await);
        let _ = tokio::fs::remove_file(path).await;
    }
    result
}

async fn stream_and_wait(
    child: &mut Child,
    output: &mut File,
    path: &Path,
    seconds: u64,
) -> Result<Value, &'static str> {
    let mut stdout = child.stdout.take().ok_or(ERROR)?;
    let result = timeout(Duration::from_secs(seconds), async {
        let mut hash = Sha256::new();
        let mut bytes = 0u64;
        let mut buffer = vec![0u8; BUFFER_BYTES];
        loop {
            let count = stdout.read(&mut buffer).await.map_err(|_| ERROR)?;
            if count == 0 {
                break;
            }
            let next = bytes.checked_add(count as u64).ok_or(ERROR)?;
            let parent = path.parent().ok_or(ERROR)?.to_path_buf();
            tokio::task::spawn_blocking(move || space(&parent, count as u64))
                .await
                .map_err(|_| ERROR)??;
            output
                .write_all(&buffer[..count])
                .await
                .map_err(|_| ERROR)?;
            hash.update(&buffer[..count]);
            bytes = next;
        }
        let status = child.wait().await.map_err(|_| ERROR)?;
        if !status.success() || bytes == 0 {
            return Err(ERROR);
        }
        output.flush().await.map_err(|_| ERROR)?;
        output.sync_all().await.map_err(|_| ERROR)?;
        Ok(json!({"sha256": format!("{:x}", hash.finalize()), "size": bytes}))
    })
    .await
    .unwrap_or(Err(ERROR));
    result
}

fn docker_arguments(db: &str, role_dump: bool) -> Vec<String> {
    let mut args = vec![
        "--host=unix:///var/run/docker.sock".into(),
        "exec".into(),
        db.into(),
    ];
    if role_dump {
        args.extend(
            [
                "pg_dumpall",
                "-U",
                "postgres",
                "--roles-only",
                "--no-role-passwords",
            ]
            .into_iter()
            .map(str::to_owned),
        );
    } else {
        args.extend(
            [
                "pg_dump",
                "-U",
                "postgres",
                "-d",
                "postgres",
                "--format=custom",
                "--no-password",
            ]
            .into_iter()
            .map(str::to_owned),
        );
    }
    args
}

pub(super) async fn capture(
    root: &Path,
    destination: &Path,
    db: &str,
) -> Result<Value, &'static str> {
    // Keep argument and filesystem validation ahead of any child process.
    if !valid_container_id(db) {
        return Err("invalid_database_container_identity");
    }
    if !root.is_absolute()
        || !no_symlink_path(root)
        || !private_dir(destination)
        || !no_symlink_path(destination)
    {
        return Err("unsafe_update_backup_directory");
    }
    let storage = root.join("data/storage");
    if !no_symlink_path(&storage) || !storage.is_dir() {
        return Err("unsafe_update_backup_storage");
    }
    let storage = storage.to_str().ok_or("unsafe_update_backup_storage")?;
    let storage_arg = format!("--directory={storage}");

    let database = destination.join("database.dump");
    let roles = destination.join("roles.sql");
    let storage_tar = destination.join("storage.tar");
    let database_args = docker_arguments(db, false);
    let database_args: Vec<_> = database_args.iter().map(String::as_str).collect();
    let roles_args = docker_arguments(db, true);
    let roles_args: Vec<_> = roles_args.iter().map(String::as_str).collect();
    let tar_args = ["--create", "--file=-", storage_arg.as_str(), "."];

    let mut created = Vec::new();
    let result = async {
        let database_metadata = capture_child(
            &database,
            "/usr/bin/docker",
            &database_args,
            TIMEOUT_SECONDS,
        )
        .await?;
        created.push(database.clone());
        let roles_metadata =
            capture_child(&roles, "/usr/bin/docker", &roles_args, TIMEOUT_SECONDS).await?;
        created.push(roles.clone());
        let storage_metadata =
            capture_child(&storage_tar, "/usr/bin/tar", &tar_args, TIMEOUT_SECONDS).await?;
        created.push(storage_tar.clone());
        Ok(json!({
            "database.dump": database_metadata,
            "roles.sql": roles_metadata,
            "storage.tar": storage_metadata,
        }))
    }
    .await;
    if result.is_err() {
        for path in created {
            let _ = fs::remove_file(path);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_only_pinned_docker_container_ids() {
        assert!(valid_container_id(&"a".repeat(64)));
        assert!(!valid_container_id("luminovia-supabase-db-1"));
        assert!(!valid_container_id(&"A".repeat(64)));
        assert!(!valid_container_id(&"a".repeat(63)));
    }

    #[test]
    fn database_dump_commands_match_the_legacy_artifact_contract() {
        let id = "a".repeat(64);
        assert_eq!(
            docker_arguments(&id, false),
            vec![
                "--host=unix:///var/run/docker.sock",
                "exec",
                id.as_str(),
                "pg_dump",
                "-U",
                "postgres",
                "-d",
                "postgres",
                "--format=custom",
                "--no-password",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect::<Vec<_>>()
        );
        let roles = docker_arguments(&"b".repeat(64), true);
        assert_eq!(
            roles.last().map(String::as_str),
            Some("--no-role-passwords")
        );
        assert!(!roles.iter().any(|arg| arg.contains("password=")));
    }

    #[tokio::test]
    async fn streams_and_hashes_bounded_chunks_without_stdout_buffering() {
        let directory = tempfile::tempdir().unwrap();
        let output = directory.path().join("dump");
        let artifact = capture_child(&output, "/usr/bin/printf", &["fixture-data"], 10)
            .await
            .unwrap();
        assert_eq!(artifact["size"], 12);
        assert_eq!(
            artifact["sha256"],
            format!("{:x}", Sha256::digest(b"fixture-data"))
        );
        assert_eq!(fs::read(output).unwrap(), b"fixture-data");
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(directory.path().join("dump"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
    }

    #[tokio::test]
    async fn empty_or_failed_children_leave_no_artifact() {
        let directory = tempfile::tempdir().unwrap();
        for (name, executable, arguments) in [
            ("empty", "/usr/bin/true", &[][..]),
            ("failed", "/usr/bin/false", &[][..]),
        ] {
            let output = directory.path().join(name);
            assert!(
                capture_child(&output, executable, arguments, 10)
                    .await
                    .is_err()
            );
            assert!(!output.exists());
        }
    }

    #[tokio::test]
    async fn refuses_to_replace_an_existing_artifact() {
        let directory = tempfile::tempdir().unwrap();
        let output = directory.path().join("dump");
        fs::write(&output, b"keep me").unwrap();
        assert!(
            capture_child(&output, "/usr/bin/printf", &["replacement"], 10)
                .await
                .is_err()
        );
        assert_eq!(fs::read(output).unwrap(), b"keep me");
    }

    #[tokio::test]
    async fn timeout_removes_partial_output() {
        let directory = tempfile::tempdir().unwrap();
        let output = directory.path().join("slow");
        assert!(
            capture_child(&output, "/usr/bin/sleep", &["2"], 1)
                .await
                .is_err()
        );
        assert!(!output.exists());
    }
}
