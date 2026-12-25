//! Existing pre-update export. All paths derive from the installed root and a
//! locally generated identifier. Publish the manifest only after rechecking the fence.
mod retention {
    use super::super::host_files as files;
    use jiff::Timestamp;
    use serde_json::Value;
    use sha2::{Digest, Sha256};
    use std::{
        collections::BTreeSet,
        fs::{self, OpenOptions},
        io::{self, Read},
        os::unix::fs::{MetadataExt, OpenOptionsExt},
        path::{Component, Path, PathBuf},
    };

    const FORMAT: &str = "luminovia-automatic-update-backup-v1";
    const HASH_CHUNK_BYTES: usize = 64 * 1024;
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
        let mut buffer = vec![0u8; HASH_CHUNK_BYTES];
        loop {
            let size = match file.read(&mut buffer) {
                Ok(size) => size,
                Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => return None,
            };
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
        Some((luminovia_domain::hex::encode_lower(&hash.finalize()), total))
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
                    if meta.uid() != rustix::process::geteuid().as_raw() || meta.mode() & 0o022 != 0
                    {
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
        let required: BTreeSet<String> =
            ["manifest.json", "database.dump", "roles.sql", "storage.tar"]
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
                artifacts.insert(name.to_owned(), serde_json::json!({"size":content.len(),"sha256":luminovia_domain::hex::encode_lower(&Sha256::digest(&content))}));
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
}
mod stream {
    //! Stream fixed rollback artifacts directly to private files while hashing them.
    use crate::maintenance::host_files::{no_symlink_path, private_dir};
    use rustix::fs::statvfs;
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
    const MIN_FREE_BYTES: u128 = 2 * 1024 * 1024 * 1024;
    const SPACE_CHECK_INTERVAL_BYTES: u64 = 16 * 1024 * 1024;
    const SPACE_TIGHT_HEADROOM_BYTES: u128 = 64 * 1024 * 1024;

    fn available_space_headroom(path: &Path, bytes_needed: u64) -> Result<u128, &'static str> {
        if !no_symlink_path(path) || !path.is_dir() {
            return Err("unsafe_recovery_directory");
        }
        let required = MIN_FREE_BYTES
            .checked_add(u128::from(bytes_needed))
            .ok_or("insufficient_space_for_atomic_runtime_recovery")?;
        let stats = statvfs(path).map_err(|_| "insufficient_space_for_atomic_runtime_recovery")?;
        let block_size = if stats.f_frsize > 0 {
            stats.f_frsize
        } else {
            stats.f_bsize
        };
        let free = u128::from(stats.f_bavail).saturating_mul(u128::from(block_size));
        free.checked_sub(required)
            .ok_or("insufficient_space_for_atomic_runtime_recovery")
    }

    fn next_space_check_interval(headroom: u128) -> u64 {
        if headroom >= SPACE_TIGHT_HEADROOM_BYTES {
            SPACE_CHECK_INTERVAL_BYTES
        } else {
            u64::try_from(headroom / 4)
                .unwrap_or(SPACE_CHECK_INTERVAL_BYTES)
                .clamp(BUFFER_BYTES as u64, SPACE_CHECK_INTERVAL_BYTES)
        }
    }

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
        let parent = path.parent().ok_or(ERROR)?.to_path_buf();
        let mut stdout = child.stdout.take().ok_or(ERROR)?;
        timeout(Duration::from_secs(seconds), async {
            let initial_parent = parent.clone();
            let headroom =
                tokio::task::spawn_blocking(move || available_space_headroom(&initial_parent, 0))
                    .await
                    .map_err(|_| ERROR)??;
            let mut next_check_at = next_space_check_interval(headroom);
            let mut bytes_since_check = 0u64;
            let mut hash = Sha256::new();
            let mut bytes = 0u64;
            let mut buffer = vec![0u8; BUFFER_BYTES];
            loop {
                let count = stdout.read(&mut buffer).await.map_err(|_| ERROR)?;
                if count == 0 {
                    break;
                }
                let next = bytes.checked_add(count as u64).ok_or(ERROR)?;
                let needed = count as u64;
                if bytes == 0 || bytes_since_check.saturating_add(needed) >= next_check_at {
                    let check_parent = parent.clone();
                    let headroom = tokio::task::spawn_blocking(move || {
                        available_space_headroom(&check_parent, needed)
                    })
                    .await
                    .map_err(|_| ERROR)??;
                    next_check_at = next_space_check_interval(headroom);
                    bytes_since_check = 0;
                } else {
                    bytes_since_check = bytes_since_check.saturating_add(needed);
                }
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
            tokio::task::spawn_blocking(move || available_space_headroom(&parent, 0))
                .await
                .map_err(|_| ERROR)??;
            output.flush().await.map_err(|_| ERROR)?;
            output.sync_all().await.map_err(|_| ERROR)?;
            Ok(json!({"sha256": luminovia_domain::hex::encode_lower(&hash.finalize()), "size": bytes}))
        })
        .await
        .unwrap_or(Err(ERROR))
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
                [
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
                luminovia_domain::hex::encode_lower(&Sha256::digest(b"fixture-data"))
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
}
use super::{
    checkpoint::{ROOT, backup_source},
    host_files as files,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    io,
    path::{Path, PathBuf},
};

const INVALID: &str = "invalid_update_backup";
type Outcome<T> = Result<T, &'static str>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    commit: String,
    no_edge: bool,
}

fn prepare(root: &Path, commit: &str) -> Outcome<PathBuf> {
    if commit.len() != 40
        || !commit
            .bytes()
            .all(|v| v.is_ascii_hexdigit() && !v.is_ascii_uppercase())
    {
        return Err(INVALID);
    }
    let private = root.join("private");
    let storage = root.join("data/storage");
    if !files::private_dir(&private)
        || !storage.is_dir()
        || storage.canonicalize().map_err(|_| INVALID)? != storage
    {
        return Err(INVALID);
    }
    let parent = private.join("update-backups");
    if !parent.try_exists().map_err(|_| INVALID)? {
        files::create(&parent)?;
    }
    if !files::private_dir(&parent) {
        return Err(INVALID);
    }
    retention::prune(&parent)?;
    files::space(&parent, 0)?;
    let timestamp = jiff::Timestamp::now().strftime("%Y%m%dT%H%M%SZ");
    let suffix = luminovia_domain::hex::random_hex(4).map_err(|_| INVALID)?;
    let dir = parent.join(format!("{timestamp}-{}-{suffix}", &commit[..12]));
    files::create(&dir)?;
    Ok(dir)
}

fn publish(root: &Path, dir: &Path, commit: &str, artifacts: Value) -> Outcome<()> {
    let manifest = json!({
        "format":"luminovia-automatic-update-backup-v1", "status":"complete",
        "commit":commit, "createdAt":jiff::Timestamp::now().to_string(),
        "quiescence":"backend writer services stopped","offSite":false,
        "configurationSecretsIncluded":false,"artifacts":artifacts
    });
    files::save(&dir.join("manifest.json"), &manifest)?;
    files::backup(root, dir, true)
}

pub(crate) async fn execute() -> Outcome<()> {
    let request: Request = files::root_request(INVALID)?;
    let root = Path::new(ROOT);
    let initial = backup_source(root, request.no_edge).await?;
    let commit = request.commit.clone();
    let dir = tokio::task::spawn_blocking(move || prepare(Path::new(ROOT), &commit))
        .await
        .map_err(|_| INVALID)??;
    let result = async {
        let artifacts = stream::capture(root, &dir, &initial.1).await?;
        if backup_source(root, request.no_edge).await? != initial {
            return Err("update_backup_source_changed");
        }
        publish(root, &dir, &request.commit, artifacts)
    }
    .await;
    if let Err(reason) = result {
        tokio::fs::remove_dir_all(&dir)
            .await
            .map_err(|_| "update_backup_cleanup_failed")?;
        return Err(reason);
    }
    serde_json::to_writer(io::stdout().lock(), &json!({"directory":dir.file_name().and_then(|v|v.to_str()),"commit":request.commit,"status":"complete"})).map_err(|_|INVALID)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::symlink};

    #[test]
    fn only_a_complete_backup_can_enter_checkpoint_capture() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        files::create(&root.join("private")).unwrap();
        fs::create_dir_all(root.join("data/storage")).unwrap();
        let sha = "a".repeat(40);
        let dir = prepare(root, &sha).unwrap();
        assert_eq!(dir.parent().unwrap(), root.join("private/update-backups"));
        assert!(
            dir.file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .contains("-aaaaaaaaaaaa-")
        );
        assert!(files::backup(root, &dir, true).is_err());
        let artifacts = json!({"database.dump":{"size":9,"sha256":"d".repeat(64)}});
        publish(root, &dir, &sha, artifacts.clone()).unwrap();
        let saved: Value =
            serde_json::from_slice(&files::read(&dir.join("manifest.json")).unwrap()).unwrap();
        assert_eq!(saved["commit"], sha);
        assert_eq!(saved["artifacts"], artifacts);
        assert_eq!(saved["configurationSecretsIncluded"], false);
        assert_eq!(saved["offSite"], false);
        files::backup(root, &dir, true).unwrap();
    }

    #[test]
    fn no_caller_paths_or_linked_storage_and_private_directories() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let sha = "f".repeat(40);
        assert!(
            serde_json::from_value::<Request>(json!({"commit":sha,"no_edge":true,"root":"/tmp"}))
                .is_err()
        );
        files::create(&root.join("private")).unwrap();
        fs::create_dir(root.join("data")).unwrap();
        symlink(root.join("private"), root.join("data/storage")).unwrap();
        assert!(prepare(root, &sha).is_err());
        fs::remove_file(root.join("data/storage")).unwrap();
        fs::create_dir(root.join("data/storage")).unwrap();
        for bad in ["abcd", &"A".repeat(40), &".".repeat(40)] {
            assert!(prepare(root, bad).is_err());
        }
        let parent = root.join("private/update-backups");
        assert!(!parent.exists());
        symlink(root.join("private"), &parent).unwrap();
        assert!(prepare(root, &sha).is_err());
    }
}
