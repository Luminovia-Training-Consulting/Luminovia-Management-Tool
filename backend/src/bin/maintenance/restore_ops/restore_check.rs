//! Isolated PostgreSQL restore drill and backup verification without touching live volumes.
use super::backup::{
    CANDIDATE_DATABASE_IMAGE, CommandOptions, DATABASE_IMAGE, FileDigest, MAX_PRIVATE_STDERR_BYTES,
    ORIGINAL_DATABASE_IMAGE, collect_command, create_private_dir, file_digest,
    is_reviewed_database_image, random_base64url, random_uuid_v4, reviewed_database_image_version,
    start_command, write_private_file_exclusive,
};
use super::witness::{ReadOnlyDatabase, ReadOnlyStream, validate_recovery_image_witness};

#[path = "restore_dao.rs"]
pub(super) mod restore_dao;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::Command,
    time::{sleep, timeout},
};

pub(crate) const RESTORE_LABEL: &str = "org.luminovia.portal.restore-validation";
pub(crate) const PROTECTED_TABLES: [&str; 11] = [
    "profiles",
    "jobs",
    "job_claims",
    "assignment_sessions",
    "personal_events",
    "documents",
    "document_versions",
    "messages",
    "contracts",
    "invoices",
    "notifications",
];

const INITIALIZE_SCRIPT: &str = r#"set -eu
mkdir -p "$PGDATA" /etc/postgresql-custom /var/run/postgresql
chown postgres:postgres "$PGDATA" /etc/postgresql-custom /var/run/postgresql
chmod 0700 "$PGDATA"
printf '%s\n' "$POSTGRES_PASSWORD" > /tmp/restore-password
chown postgres:postgres /tmp/restore-password
chmod 0600 /tmp/restore-password
if command -v gosu >/dev/null 2>&1; then drop_privileges=gosu
elif command -v su-exec >/dev/null 2>&1; then drop_privileges=su-exec
else exit 1; fi
"$drop_privileges" postgres initdb -D "$PGDATA" -U supabase_admin --locale-provider=icu --icu-locale=en-US --auth-local=trust --auth-host=scram-sha-256 --pwfile=/tmp/restore-password >/dev/null 2>&1
rm /tmp/restore-password
exec "$drop_privileges" postgres postgres -D "$PGDATA" -c config_file=/etc/postgresql/postgresql.conf -c data_directory="$PGDATA" -c hba_file="$PGDATA/pg_hba.conf" -c ident_file="$PGDATA/pg_ident.conf" -c listen_addresses= -c shared_buffers=64MB -c max_connections=20 -c log_min_messages=fatal -c log_min_error_statement=fatal -c log_statement=none
"#;

/// Allow only an explicitly reviewed recovery image or valid source-bound witness for a later image.
pub(crate) fn checked_database_image(
    image: &str,
    recovery_evidence: Option<&Value>,
) -> Result<String, String> {
    if is_reviewed_database_image(image) {
        return Ok(image.to_owned());
    }
    let Some(evidence) = recovery_evidence else {
        return Err(
            "PostgreSQL recovery accepts only explicitly reviewed immutable images.".to_string(),
        );
    };
    validate_recovery_image_witness(image, evidence)
}

pub(crate) struct IsolatedDatabase {
    pub(crate) name: String,
    pub(crate) operator: String,
    volume: String,
    ownership: String,
    created_volume: bool,
    created_container: bool,
}

impl IsolatedDatabase {
    pub(crate) async fn create(
        image: Option<&str>,
        recovery_evidence: Option<&Value>,
    ) -> Result<Self, String> {
        let image = image.unwrap_or(DATABASE_IMAGE);
        checked_database_image(image, recovery_evidence)?;

        let ownership = random_uuid_v4()?;
        let compact = ownership.replace('-', "");
        let operator = format!("portal_restore_{compact}");
        let name = format!("portal-restore-{ownership}");
        let volume = format!("portal_restore_{compact}");

        let mut db = Self {
            name,
            operator,
            volume,
            ownership,
            created_volume: false,
            created_container: false,
        };

        if let Err(err) = db.initialize(image).await {
            let _ = db.cleanup().await;
            return Err(err);
        }
        Ok(db)
    }

    async fn initialize(&mut self, image: &str) -> Result<(), String> {
        let docker = Path::new("docker");
        let label_kv = format!("{RESTORE_LABEL}={}", self.ownership);

        collect_command(
            docker,
            &["image", "inspect", image],
            CommandOptions::default(),
        )
        .await?;
        collect_command(
            docker,
            &["volume", "create", "--label", &label_kv, &self.volume],
            CommandOptions::default(),
        )
        .await?;
        self.created_volume = true;

        let mut env_map: BTreeMap<String, String> = std::env::vars().collect();
        env_map.insert("POSTGRES_PASSWORD".to_string(), random_base64url(32)?);
        let operator_env = format!("PORTAL_RESTORE_OPERATOR={}", self.operator);
        let mount_arg = format!(
            "type=volume,src={},dst=/var/lib/postgresql/restore",
            self.volume
        );

        collect_command(
            docker,
            &[
                "create",
                "--name",
                &self.name,
                "--label",
                &label_kv,
                "--network",
                "none",
                "--log-driver",
                "none",
                "--memory",
                "768m",
                "--pids-limit",
                "128",
                "--security-opt",
                "no-new-privileges:true",
                "--env",
                "POSTGRES_PASSWORD",
                "--env",
                &operator_env,
                "--env",
                "PGDATA=/var/lib/postgresql/restore",
                "--mount",
                &mount_arg,
                "--entrypoint",
                "/bin/sh",
                image,
                "-ec",
                INITIALIZE_SCRIPT,
            ],
            CommandOptions {
                environment: Some(env_map),
                ..CommandOptions::default()
            },
        )
        .await?;
        self.created_container = true;

        collect_command(docker, &["start", &self.name], CommandOptions::default()).await?;

        let mut ready = false;
        for _ in 0..90 {
            let probe = collect_command(
                docker,
                &[
                    "exec",
                    &self.name,
                    "psql",
                    "-U",
                    "supabase_admin",
                    "-d",
                    "postgres",
                    "-X",
                    "-qAt",
                    "-c",
                    "\\conninfo",
                ],
                CommandOptions {
                    timeout: Duration::from_secs(10),
                    ..CommandOptions::default()
                },
            )
            .await;
            if let Ok(value) = probe
                && !value.is_empty()
            {
                ready = true;
                break;
            }
            sleep(Duration::from_millis(500)).await;
        }
        if !ready {
            return Err("Isolated restore PostgreSQL did not become ready.".to_string());
        }

        let create_role_sql = restore_dao::create_operator_role_sql(&self.operator);
        collect_command(
            docker,
            &[
                "exec",
                &self.name,
                "psql",
                "-U",
                "supabase_admin",
                "-d",
                "postgres",
                "-X",
                "-qAt",
                "-v",
                "ON_ERROR_STOP=1",
                "-c",
                &create_role_sql,
            ],
            CommandOptions::default(),
        )
        .await?;

        let host_config_raw = collect_command(
            docker,
            &["inspect", "--format", "{{json .HostConfig}}", &self.name],
            CommandOptions::default(),
        )
        .await?;
        let host_config: Value = serde_json::from_str(&host_config_raw)
            .map_err(|_| "Isolated restore HostConfig inspection failed.".to_string())?;
        if host_config.get("NetworkMode").and_then(Value::as_str) != Some("none") {
            return Err("Isolated restore PostgreSQL network must be none.".to_string());
        }
        let has_port_bindings = host_config
            .get("PortBindings")
            .and_then(Value::as_object)
            .is_some_and(|map| !map.is_empty());
        if has_port_bindings {
            return Err("Isolated restore PostgreSQL must not bind host ports.".to_string());
        }

        Ok(())
    }

    pub(crate) async fn sql(
        &self,
        input: &str,
        error_file: Option<&Path>,
    ) -> Result<String, String> {
        collect_command(
            Path::new("docker"),
            &[
                "exec",
                "-i",
                &self.name,
                "psql",
                "-U",
                &self.operator,
                "-d",
                "postgres",
                "-X",
                "-qAt",
                "-v",
                "ON_ERROR_STOP=1",
            ],
            CommandOptions {
                input: Some(input.as_bytes().to_vec()),
                error_file: error_file.map(Path::to_path_buf),
                ..CommandOptions::default()
            },
        )
        .await
    }

    pub(crate) fn read_only(&self, input: &str) -> Result<ReadOnlyStream, String> {
        let started = start_command(
            Path::new("docker"),
            &[
                "exec",
                "-i",
                "-e",
                r"PGOPTIONS=-c default_transaction_read_only=on -c default_transaction_isolation=repeatable\ read",
                &self.name,
                "psql",
                "-U",
                &self.operator,
                "-d",
                "postgres",
                "-X",
                "-qAt",
                "-v",
                "ON_ERROR_STOP=1",
                "-1",
                "-f",
                "-",
            ],
            CommandOptions {
                input: Some(input.as_bytes().to_vec()),
                ..CommandOptions::default()
            },
        )?;
        ReadOnlyStream::from_command(started)
    }

    pub(crate) async fn evidence(
        &self,
        planner: &Path,
        repository: &Path,
        upgrading: bool,
    ) -> Result<Value, String> {
        let mode = if upgrading { "upgrade" } else { "summary" };
        let input = collect_command(
            planner,
            &["restore-query", mode],
            CommandOptions::with_empty_env(),
        )
        .await?;
        let mut stream = self.read_only(&input).map_err(|_| {
            "Isolated restore evidence or migration verification failed.".to_string()
        })?;
        let mut rows_bytes = Vec::new();
        let read_res = async {
            let reader = stream.reader_mut().ok_or_else(|| {
                "Isolated restore evidence or migration verification failed.".to_string()
            })?;
            let mut buf = [0u8; 32 * 1024];
            loop {
                let n = reader.read(&mut buf).await.map_err(|_| {
                    "Isolated restore evidence or migration verification failed.".to_string()
                })?;
                if n == 0 {
                    break;
                }
                if rows_bytes.len().saturating_add(n) > 16 * 1024 * 1024 {
                    return Err(
                        "Isolated restore evidence or migration verification failed.".to_string(),
                    );
                }
                rows_bytes.extend_from_slice(&buf[..n]);
            }
            Ok(())
        }
        .await;
        if let Err(err) = read_res {
            stream.abort().await;
            return Err(err);
        }
        stream.finish().await.map_err(|_| {
            "Isolated restore evidence or migration verification failed.".to_string()
        })?;

        let repo_str = repository
            .to_str()
            .ok_or_else(|| "Invalid repository path".to_string())?;
        let args: Vec<&str> = if upgrading {
            vec!["restore-summary", repo_str]
        } else {
            vec!["restore-summary"]
        };
        let mut opts = CommandOptions::with_empty_env();
        opts.input = Some(rows_bytes);
        opts.timeout = Duration::from_secs(300);
        let stdout = collect_command(planner, &args, opts).await.map_err(|_| {
            "Isolated restore evidence or migration verification failed.".to_string()
        })?;
        serde_json::from_str(&stdout)
            .map_err(|_| "Isolated restore evidence or migration verification failed.".to_string())
    }

    pub(crate) async fn cleanup(&mut self) -> Result<(), String> {
        let docker = Path::new("docker");
        let mut failures = Vec::new();

        if self.created_container {
            let removed = async {
                let raw = collect_command(
                    docker,
                    &["inspect", "--format", "{{json .Config.Labels}}", &self.name],
                    CommandOptions::default(),
                )
                .await?;
                let labels: Value = serde_json::from_str(&raw).map_err(|_| "label".to_string())?;
                if labels.get(RESTORE_LABEL).and_then(Value::as_str) != Some(&self.ownership) {
                    return Err("label mismatch".to_string());
                }
                collect_command(
                    docker,
                    &["rm", "--force", &self.name],
                    CommandOptions::default(),
                )
                .await?;
                Ok::<(), String>(())
            }
            .await;
            if removed.is_ok() {
                self.created_container = false;
            } else {
                failures.push("container");
            }
        }

        if self.created_volume {
            let removed = async {
                let raw = collect_command(
                    docker,
                    &[
                        "volume",
                        "inspect",
                        "--format",
                        "{{json .Labels}}",
                        &self.volume,
                    ],
                    CommandOptions::default(),
                )
                .await?;
                let labels: Value = serde_json::from_str(&raw).map_err(|_| "label".to_string())?;
                if labels.get(RESTORE_LABEL).and_then(Value::as_str) != Some(&self.ownership) {
                    return Err("label mismatch".to_string());
                }
                collect_command(
                    docker,
                    &["volume", "rm", &self.volume],
                    CommandOptions::default(),
                )
                .await?;
                Ok::<(), String>(())
            }
            .await;
            if removed.is_ok() {
                self.created_volume = false;
            } else {
                failures.push("volume");
            }
        }

        if !failures.is_empty() {
            return Err(
                "Owned restore cleanup failed; unrelated resources were not targeted.".to_string(),
            );
        }
        Ok(())
    }
}

impl ReadOnlyDatabase for IsolatedDatabase {
    async fn read_only_stream(&self, sql: &str) -> Result<ReadOnlyStream, String> {
        self.read_only(sql)
    }
}

/// Stream a backup file directly into `docker exec -i <name> <command...>`.
pub(crate) async fn stream_into_container(
    name: &str,
    command: &[&str],
    file: &Path,
    error_file: Option<&Path>,
) -> Result<(), String> {
    let mut cmd = Command::new("docker");
    cmd.args(["exec", "-i", name])
        .args(command)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let mut child = cmd
        .spawn()
        .map_err(|_| "Restore process could not start.".to_string())?;

    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| "Restore process could not start.".to_string())?;
    let mut stderr = child.stderr.take();

    let file_path = file.to_path_buf();
    let stream_task = tokio::task::spawn_blocking(move || -> Result<File, String> {
        File::open(&file_path).map_err(|_| {
            "Database restore stream failed; no running system was targeted.".to_string()
        })
    });

    let stderr_task = tokio::spawn(async move {
        let mut buf_out = Vec::new();
        if let Some(ref mut reader) = stderr {
            let mut chunk = [0u8; 8192];
            loop {
                match reader.read(&mut chunk).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        if buf_out.len() < MAX_PRIVATE_STDERR_BYTES {
                            let rem = MAX_PRIVATE_STDERR_BYTES - buf_out.len();
                            buf_out.extend_from_slice(&chunk[..n.min(rem)]);
                        }
                    }
                }
            }
        }
        buf_out
    });

    let write_res: Result<(), String> = async {
        let mut src = stream_task.await.map_err(|_| {
            "Database restore stream failed; no running system was targeted.".to_string()
        })??;
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let (returned_src, n, returned_buf) =
                tokio::task::spawn_blocking(move || -> Result<(File, usize, Vec<u8>), String> {
                    let n = src.read(&mut buf).map_err(|_| {
                        "Database restore stream failed; no running system was targeted."
                            .to_string()
                    })?;
                    Ok((src, n, buf))
                })
                .await
                .map_err(|_| {
                    "Database restore stream failed; no running system was targeted.".to_string()
                })??;
            src = returned_src;
            buf = returned_buf;
            if n == 0 {
                break;
            }
            stdin.write_all(&buf[..n]).await.map_err(|_| {
                "Database restore stream failed; no running system was targeted.".to_string()
            })?;
        }
        stdin.shutdown().await.map_err(|_| {
            "Database restore stream failed; no running system was targeted.".to_string()
        })?;
        Ok(())
    }
    .await;

    if let Err(err) = write_res {
        let _ = child.kill().await;
        let _ = child.wait().await;
        let _ = stderr_task.await;
        return Err(err);
    }

    let status = match timeout(Duration::from_secs(1800), child.wait()).await {
        Ok(Ok(s)) => s,
        _ => {
            let _ = child.kill().await;
            let _ = child.wait().await;
            let _ = stderr_task.await;
            return Err(
                "Database restore stream failed; no running system was targeted.".to_string(),
            );
        }
    };
    let private_errors = stderr_task.await.unwrap_or_default();
    if !status.success() {
        if let Some(err_path) = error_file {
            let _ = write_private_file_exclusive(err_path, &private_errors);
        }
        return Err("Database restore rejected its archive; private output withheld.".to_string());
    }
    Ok(())
}

/// Read and validate the same file descriptor without following leaf symlinks or blocking on FIFOs.
#[cfg(unix)]
pub(crate) fn read_bounded_operator_file(
    path: &Path,
    max_bytes: usize,
    require_private: bool,
) -> Result<Vec<u8>, String> {
    use std::fs::OpenOptions;
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
    let mut file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .map_err(|_| "Unsafe operator input, expected a bounded regular file.".to_string())?;
    let before = file
        .metadata()
        .map_err(|_| "Unsafe operator input, expected a bounded regular file.".to_string())?;
    if !before.is_file()
        || before.len() > max_bytes as u64
        || (require_private && (before.permissions().mode() & 0o077) != 0)
    {
        return Err("Unsafe operator input, expected a bounded regular file.".to_string());
    }
    let expected_len = usize::try_from(before.len())
        .map_err(|_| "Unsafe operator input, expected a bounded regular file.".to_string())?;
    let mut bytes = vec![0u8; expected_len];
    let mut pos = 0usize;
    while pos < expected_len {
        let n = file
            .read(&mut bytes[pos..])
            .map_err(|_| "Operator input changed while reading.".to_string())?;
        if n == 0 {
            return Err("Operator input changed while reading.".to_string());
        }
        pos += n;
    }
    let after = file
        .metadata()
        .map_err(|_| "Operator input changed while reading.".to_string())?;
    if after.len() != before.len()
        || after.mtime() != before.mtime()
        || after.mtime_nsec() != before.mtime_nsec()
        || after.ctime() != before.ctime()
        || after.ctime_nsec() != before.ctime_nsec()
    {
        return Err("Operator input changed while reading.".to_string());
    }
    Ok(bytes)
}

#[cfg(not(unix))]
pub(crate) fn read_bounded_operator_file(
    path: &Path,
    max_bytes: usize,
    _require_private: bool,
) -> Result<Vec<u8>, String> {
    let lstat = fs::symlink_metadata(path)
        .map_err(|_| "Unsafe operator input, expected a bounded regular file.".to_string())?;
    if lstat.file_type().is_symlink() || !lstat.is_file() || lstat.len() > max_bytes as u64 {
        return Err("Unsafe operator input, expected a bounded regular file.".to_string());
    }
    let mut file = File::open(path)
        .map_err(|_| "Unsafe operator input, expected a bounded regular file.".to_string())?;
    let before = file
        .metadata()
        .map_err(|_| "Unsafe operator input, expected a bounded regular file.".to_string())?;
    if !before.is_file() || before.len() > max_bytes as u64 {
        return Err("Unsafe operator input, expected a bounded regular file.".to_string());
    }
    let expected_len = usize::try_from(before.len())
        .map_err(|_| "Unsafe operator input, expected a bounded regular file.".to_string())?;
    let mut bytes = vec![0u8; expected_len];
    file.read_exact(&mut bytes)
        .map_err(|_| "Operator input changed while reading.".to_string())?;
    let after = file
        .metadata()
        .map_err(|_| "Operator input changed while reading.".to_string())?;
    if after.len() != before.len() || after.modified().ok() != before.modified().ok() {
        return Err("Operator input changed while reading.".to_string());
    }
    Ok(bytes)
}

async fn verify_storage(
    planner: &Path,
    directory: &Path,
    destination: Option<&Path>,
) -> Result<Value, String> {
    let tar_path = directory.join("storage.tar");
    let obj_path = directory.join("objects.jsonl");
    let tar_str = tar_path.to_string_lossy().into_owned();
    let obj_str = obj_path.to_string_lossy().into_owned();
    let dest_str = destination.map(|d| d.to_string_lossy().into_owned());
    let mut args = vec!["verify-storage", &tar_str, &obj_str];
    if let Some(ref d) = dest_str {
        args.push(d);
    }
    let out = collect_command(planner, &args, CommandOptions::with_empty_env()).await?;
    serde_json::from_str(&out)
        .map_err(|_| "Storage verification returned invalid JSON.".to_string())
}

#[cfg(unix)]
fn check_dir_mode_private(meta: &fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    (meta.permissions().mode() & 0o077) == 0
}

#[cfg(not(unix))]
fn check_dir_mode_private(_meta: &fs::Metadata) -> bool {
    true
}

#[cfg(unix)]
fn check_free_space(path: &Path, required_bytes: u64) -> Result<(), String> {
    let stats = rustix::fs::statvfs(path).map_err(|_| {
        "Insufficient local disk for an isolated Storage restore check.".to_string()
    })?;
    let free = stats.f_bavail.saturating_mul(stats.f_frsize);
    if free < required_bytes {
        return Err("Insufficient local disk for an isolated Storage restore check.".to_string());
    }
    Ok(())
}

#[cfg(not(unix))]
fn check_free_space(_path: &Path, _required_bytes: u64) -> Result<(), String> {
    Ok(())
}

/// Verify backup directory layout, permissions, manifest schema, artifact digests, and storage index.
pub(crate) async fn inspect_backup(
    directory: &Path,
    backup_root: &Path,
    planner: &Path,
) -> Result<(PathBuf, Value), String> {
    let actual = fs::canonicalize(directory).map_err(|_| {
        "Restore accepts only a direct child of the ignored backup directory.".to_string()
    })?;
    let expected_root = fs::canonicalize(backup_root).map_err(|_| {
        "Restore accepts only a direct child of the ignored backup directory.".to_string()
    })?;
    if actual.parent() != Some(expected_root.as_path()) {
        return Err(
            "Restore accepts only a direct child of the ignored backup directory.".to_string(),
        );
    }
    let dir_state = fs::symlink_metadata(&actual)
        .map_err(|_| "Backup directory permissions are unsafe.".to_string())?;
    if !dir_state.is_dir()
        || dir_state.file_type().is_symlink()
        || !check_dir_mode_private(&dir_state)
    {
        return Err("Backup directory permissions are unsafe.".to_string());
    }

    let manifest_bytes =
        read_bounded_operator_file(&actual.join("manifest.json"), 4 * 1024 * 1024, true)?;
    let manifest: Value = serde_json::from_slice(&manifest_bytes)
        .map_err(|_| "Unsupported or incomplete backup.".to_string())?;

    let valid_header = manifest.is_object()
        && manifest.get("format").and_then(Value::as_str)
            == Some("luminovia-development-backup-v1")
        && manifest.get("status").and_then(Value::as_str) == Some("complete")
        && manifest
            .get("source")
            .and_then(|s| s.get("image"))
            .and_then(Value::as_str)
            .is_some_and(is_reviewed_database_image)
        && manifest.get("summary").is_some_and(Value::is_object)
        && manifest
            .get("objects")
            .and_then(|o| o.get("files"))
            .and_then(Value::as_u64)
            .is_some_and(|n| n < (1u64 << 53))
        && manifest
            .get("objects")
            .and_then(|o| o.get("bytes"))
            .and_then(Value::as_u64)
            .is_some_and(|n| n < (1u64 << 53));
    if !valid_header {
        return Err("Unsupported or incomplete backup.".to_string());
    }

    let Some(artifacts) = manifest.get("artifacts").and_then(Value::as_object) else {
        return Err("Unsupported or incomplete backup.".to_string());
    };
    let artifact_names = ["database.dump", "objects.jsonl", "roles.sql", "storage.tar"];
    let actual_keys: Vec<&str> = artifacts.keys().map(String::as_str).collect();
    if actual_keys != artifact_names {
        return Err("Unsupported or incomplete backup artifacts.".to_string());
    }

    for name in artifact_names {
        let Some(expected_obj) = artifacts.get(name).and_then(Value::as_object) else {
            return Err("Unsupported or incomplete backup artifact record.".to_string());
        };
        let Some(expected_sha) = expected_obj.get("sha256").and_then(Value::as_str) else {
            return Err("Unsupported or incomplete backup artifact record.".to_string());
        };
        let Some(expected_bytes) = expected_obj.get("bytes").and_then(Value::as_u64) else {
            return Err("Unsupported or incomplete backup artifact record.".to_string());
        };
        if !luminovia_backend::hex::is_lower_hex(expected_sha, 64)
            || expected_bytes > (1u64 << 53) - 1
        {
            return Err("Unsupported or incomplete backup artifact record.".to_string());
        }
        let file_path = actual.join(name);
        let file_state = fs::symlink_metadata(&file_path)
            .map_err(|_| "Backup artifact permissions are unsafe.".to_string())?;
        if !file_state.is_file()
            || file_state.file_type().is_symlink()
            || !check_dir_mode_private(&file_state)
        {
            return Err("Backup artifact permissions are unsafe.".to_string());
        }
        let actual_digest = file_digest(&file_path).await?;
        let expected_digest = FileDigest {
            sha256: expected_sha.to_string(),
            bytes: expected_bytes,
        };
        if actual_digest != expected_digest {
            return Err("Backup checksum mismatch.".to_string());
        }
    }

    let verified_objects = verify_storage(planner, &actual, None).await?;
    let manifest_objects = manifest
        .get("objects")
        .ok_or_else(|| "Unsupported or incomplete backup.".to_string())?;
    if &verified_objects != manifest_objects {
        return Err("Storage inventory mismatch.".to_string());
    }

    Ok((actual, manifest))
}

pub(crate) fn strip_bootstrap_supabase_admin_role(roles: &str) -> String {
    let mut removed = false;
    let mut out = String::with_capacity(roles.len());
    for chunk in roles.split_inclusive('\n') {
        let stripped = chunk.trim_end_matches(['\r', '\n']);
        if !removed && stripped == restore_dao::BOOTSTRAP_SUPABASE_ADMIN_ROLE_DDL {
            removed = true;
            continue;
        }
        out.push_str(chunk);
    }
    out
}

pub(crate) fn normalize_roles(source: &str, exclude: Option<&str>) -> Vec<String> {
    let mut lines: Vec<String> = source
        .split('\n')
        .map(|line| line.trim().to_string())
        .filter(|line| {
            if line.is_empty() || line.starts_with("--") || line.starts_with('\\') {
                return false;
            }
            if let Some(op) = exclude
                && restore_dao::is_role_ddl_for(line, op)
            {
                return false;
            }
            true
        })
        .collect();
    lines.sort();
    lines
}

/// Restore a verified development backup into isolation and compare database, role, and Storage inventories.
pub(crate) async fn restore_check(
    directory: &Path,
    backup_root: &Path,
    planner: &Path,
    repository: &Path,
    candidate_image: Option<&str>,
) -> Result<Value, String> {
    if let Some(cand) = candidate_image
        && cand != CANDIDATE_DATABASE_IMAGE
    {
        return Err("Unreviewed PostgreSQL upgrade candidate.".to_string());
    }
    let (actual, manifest) = inspect_backup(directory, backup_root, planner).await?;
    let source_image = manifest["source"]["image"]
        .as_str()
        .ok_or_else(|| "Unsupported or incomplete backup.".to_string())?;
    let image = checked_database_image(candidate_image.unwrap_or(source_image), None)?;
    let upgrading = image != source_image;
    if upgrading && (source_image != ORIGINAL_DATABASE_IMAGE || image != CANDIDATE_DATABASE_IMAGE) {
        return Err("Unsupported PostgreSQL upgrade path.".to_string());
    }

    let objects_bytes = manifest["objects"]["bytes"]
        .as_u64()
        .ok_or_else(|| "Unsupported or incomplete backup.".to_string())?;
    let required_bytes = objects_bytes
        .checked_add(1024 * 1024 * 1024)
        .ok_or_else(|| {
            "Insufficient local disk for an isolated Storage restore check.".to_string()
        })?;
    check_free_space(&actual, required_bytes)?;

    let temporary = actual.join(format!("restore-{}.partial", random_uuid_v4()?));
    create_private_dir(&temporary)
        .map_err(|_| "Could not create isolated restore scratch directory.".to_string())?;

    let diagnostic = actual.join(format!("restore-error-{}.stderr", random_uuid_v4()?));
    let mut database: Option<IsolatedDatabase> = None;
    let mut stage = "storage-bytes";

    let run_result: Result<Value, String> = async {
        let objects = verify_storage(planner, &actual, Some(&temporary.join("objects"))).await?;
        if objects != manifest["objects"] {
            return Err("Restored Storage objects differ from manifest.".to_string());
        }

        stage = "isolated-database-start";
        let db = IsolatedDatabase::create(Some(&image), None).await?;
        database = Some(db);
        let db_ref = database
            .as_ref()
            .ok_or_else(|| "Isolated database was not initialized.".to_string())?;

        let roles = fs::read_to_string(actual.join("roles.sql"))
            .map_err(|_| "Could not read roles.sql".to_string())?;
        if roles.len() > 4 * 1024 * 1024 {
            return Err("Role definitions exceeded their safe bound.".to_string());
        }

        stage = "role-restore";
        db_ref
            .sql(
                &strip_bootstrap_supabase_admin_role(&roles),
                Some(&diagnostic),
            )
            .await?;

        stage = "database-archive";
        stream_into_container(
            &db_ref.name,
            &[
                "pg_restore",
                "-U",
                &db_ref.operator,
                "-d",
                "postgres",
                "--exit-on-error",
                "--single-transaction",
                "--clean",
                "--if-exists",
            ],
            &actual.join("database.dump"),
            Some(&diagnostic),
        )
        .await?;

        stage = "restored-summary";
        let evidence = db_ref.evidence(planner, repository, upgrading).await?;
        let restored = evidence["summary"].clone();
        let collation = evidence["collation"].clone();
        if collation["provider"].as_str() != Some("i")
            || collation["locale"].as_str() != Some("en-US")
            || collation["storedVersion"] != collation["actualVersion"]
        {
            return Err("Restored database collation mismatch.".to_string());
        }

        let restored_roles = collect_command(
            Path::new("docker"),
            &[
                "exec",
                &db_ref.name,
                "pg_dumpall",
                "-U",
                &db_ref.operator,
                "--roles-only",
                "--no-role-passwords",
            ],
            CommandOptions::default(),
        )
        .await?;
        if normalize_roles(&restored_roles, Some(&db_ref.operator)) != normalize_roles(&roles, None)
        {
            return Err(
                "Restored source role attributes, membership grantors or ADMIN/INHERIT/SET options differ."
                    .to_string(),
            );
        }

        let mut comparable = restored.clone();
        let mut expected = manifest["summary"].clone();
        if upgrading {
            if restored["server_version"].as_str() != reviewed_database_image_version(&image)
                || manifest["summary"]["server_version"].as_str()
                    != reviewed_database_image_version(source_image)
            {
                return Err("Restored PostgreSQL version mismatch during upgrade.".to_string());
            }
            if let Some(obj) = comparable.as_object_mut() {
                obj.remove("server_version");
            }
            if let Some(obj) = expected.as_object_mut() {
                obj.remove("server_version");
            }
        }
        if comparable != expected {
            return Err("Restored counts, migration history, policy state or allocation differ.".to_string());
        }
        for table in PROTECTED_TABLES {
            if restored["rls"][table].as_bool() != Some(true) {
                return Err("Restored application RLS is disabled.".to_string());
            }
        }
        let migrations_count = restored["migrations"]
            .as_array()
            .filter(|arr| !arr.is_empty())
            .ok_or_else(|| "Migration history is missing.".to_string())?
            .len();
        let protection = restored["protection"]
            .as_object()
            .ok_or_else(|| "A restored permission boundary is missing.".to_string())?;
        if !protection.values().all(|v| v.as_bool() == Some(true)) {
            return Err("A restored permission boundary is missing.".to_string());
        }

        let mut result = json!({
            "status": "passed",
            "checkedAt": jiff::Timestamp::now().to_string(),
            "image": image,
            "sourceImage": source_image,
            "sourcePostgresVersion": manifest["summary"]["server_version"],
            "restoredPostgresVersion": restored["server_version"],
            "upgradeCandidate": upgrading,
            "restoredCollation": collation,
            "method": "isolated local reviewed-image PostgreSQL restore; no network/host ports; every Storage file verified byte-for-byte against source SHA256 inventory",
            "migrations": migrations_count,
            "sourceRolesAndMembershipsExact": true,
            "objects": objects,
            "limitations": [
                "No Auth/Storage HTTP services or frontend were started against this restored copy.",
                "Logical restore rebuilds indexes; an in-place image upgrade must separately reindex all affected databases and refresh collation versions when ICU changes.",
                "Runtime secrets, role passwords and Vault encryption keys require their separate secure recovery source.",
                "This development restore does not establish production recovery time or future 100GB restore capacity.",
            ],
        });
        if upgrading
            && let Some(obj) = result.as_object_mut()
        {
            obj.insert("migrationSourcesExact".to_string(), json!(true));
        }

        let prefix = if upgrading {
            "postgres-upgrade-result-"
        } else {
            "restore-result-"
        };
        let result_file = actual.join(format!("{prefix}{}.json", random_uuid_v4()?));
        let body = format!(
            "{}\n",
            serde_json::to_string_pretty(&result).map_err(|_| "JSON serialization error".to_string())?
        );
        write_private_file_exclusive(&result_file, body.as_bytes())
            .map_err(|_| "Failed to write restore result.".to_string())?;
        let final_name = if upgrading {
            "postgres-upgrade-result.json"
        } else {
            "restore-result.json"
        };
        fs::rename(&result_file, actual.join(final_name))
            .map_err(|_| "Failed to publish restore result.".to_string())?;

        Ok(result)
    }
    .await;

    let mut failure = false;
    if let Err(ref error) = run_result {
        failure = true;
        let fail_name = if upgrading {
            "postgres-upgrade-failure.json"
        } else {
            "restore-failure.json"
        };
        let payload = format!(
            "{}\n",
            json!({
                "stage": stage,
                "checkedAt": jiff::Timestamp::now().to_string(),
                "error": error,
                "diagnostic": diagnostic.to_string_lossy(),
            })
        );
        let _ = super::backup::write_private_file_overwrite(
            &actual.join(fail_name),
            payload.as_bytes(),
        );
    }

    let mut cleanup_errors = Vec::new();
    if let Some(mut db) = database
        && db.cleanup().await.is_err()
    {
        cleanup_errors.push("database");
    }
    if fs::remove_dir_all(&temporary).is_err() {
        cleanup_errors.push("objects");
    }
    if !cleanup_errors.is_empty() {
        failure = true;
    }

    if failure {
        return Err(
            "Isolated development restore or cleanup did not pass; private details were withheld and unrelated resources were not targeted."
                .to_string(),
        );
    }
    run_result
}

#[cfg(test)]
mod tests {
    use super::super::backup::create_private_dir_all;
    use super::*;
    use luminovia_backend::hex::sha256_hex;

    #[test]
    fn checked_database_image_accepts_reviewed_and_rejects_unreviewed() {
        assert_eq!(
            checked_database_image(ORIGINAL_DATABASE_IMAGE, None).unwrap(),
            ORIGINAL_DATABASE_IMAGE
        );
        assert_eq!(
            checked_database_image(CANDIDATE_DATABASE_IMAGE, None).unwrap(),
            CANDIDATE_DATABASE_IMAGE
        );
        assert!(checked_database_image("supabase/postgres:latest", None).is_err());
    }

    #[test]
    fn strip_bootstrap_role_removes_only_supabase_admin_create() {
        let input = "CREATE ROLE anon;\nCREATE ROLE supabase_admin;\r\nALTER ROLE supabase_admin WITH NOLOGIN;\n";
        let stripped = strip_bootstrap_supabase_admin_role(input);
        assert_eq!(
            stripped,
            "CREATE ROLE anon;\nALTER ROLE supabase_admin WITH NOLOGIN;\n"
        );
    }

    #[test]
    fn normalize_roles_filters_comments_metacommands_and_operator() {
        let op = "portal_restore_1234";
        let raw = format!(
            "-- comment\n\\connect postgres\n\nCREATE ROLE {op};\nALTER ROLE {op} WITH SUPERUSER;\nCREATE ROLE anon;\nALTER ROLE anon WITH NOLOGIN;\n"
        );
        assert_eq!(
            normalize_roles(&raw, Some(op)),
            vec![
                "ALTER ROLE anon WITH NOLOGIN;".to_string(),
                "CREATE ROLE anon;".to_string(),
            ]
        );
    }

    #[test]
    fn read_bounded_operator_file_enforces_size_and_rejects_symlinks() {
        let dir = tempfile::tempdir().unwrap();
        let file_path = dir.path().join("manifest.json");
        write_private_file_exclusive(&file_path, b"{\"ok\":true}").unwrap();
        let bytes = read_bounded_operator_file(&file_path, 64, true).unwrap();
        assert_eq!(bytes, b"{\"ok\":true}");
        assert!(read_bounded_operator_file(&file_path, 4, true).is_err());

        #[cfg(unix)]
        {
            use std::os::unix::fs::{PermissionsExt, symlink};
            let link_path = dir.path().join("link.json");
            symlink(&file_path, &link_path).unwrap();
            assert!(read_bounded_operator_file(&link_path, 64, false).is_err());

            fs::set_permissions(&file_path, fs::Permissions::from_mode(0o644)).unwrap();
            assert!(read_bounded_operator_file(&file_path, 64, true).is_err());
            assert!(read_bounded_operator_file(&file_path, 64, false).is_ok());
        }
    }

    #[tokio::test]
    async fn inspect_backup_rejects_non_child_and_incomplete_manifests() {
        let dir = tempfile::tempdir().unwrap();
        let backup_root = dir.path().join("backups");
        let child = backup_root.join("2026-12-17");
        create_private_dir_all(&child).unwrap();
        let planner = Path::new("migration-history");

        // Outside backup_root
        assert!(
            inspect_backup(dir.path(), &backup_root, planner)
                .await
                .is_err()
        );

        // Missing manifest
        assert!(inspect_backup(&child, &backup_root, planner).await.is_err());

        // Invalid manifest format
        let bad_manifest = json!({
            "format": "wrong-format",
            "status": "complete",
            "source": {"image": ORIGINAL_DATABASE_IMAGE},
            "summary": {},
            "objects": {"files": 0, "bytes": 0},
            "artifacts": {}
        });
        write_private_file_exclusive(
            &child.join("manifest.json"),
            bad_manifest.to_string().as_bytes(),
        )
        .unwrap();
        assert!(inspect_backup(&child, &backup_root, planner).await.is_err());

        // Checksum mismatch on an artifact
        let mut artifacts = serde_json::Map::new();
        for name in ["database.dump", "objects.jsonl", "roles.sql", "storage.tar"] {
            let p = child.join(name);
            write_private_file_exclusive(&p, b"data").unwrap();
            artifacts.insert(
                name.to_string(),
                json!({
                    "sha256": sha256_hex(b"different"),
                    "bytes": 4
                }),
            );
        }
        let mismatch_manifest = json!({
            "format": "luminovia-development-backup-v1",
            "status": "complete",
            "source": {"image": ORIGINAL_DATABASE_IMAGE},
            "summary": {},
            "objects": {"files": 0, "bytes": 0},
            "artifacts": artifacts,
        });
        super::super::backup::write_private_file_overwrite(
            &child.join("manifest.json"),
            mismatch_manifest.to_string().as_bytes(),
        )
        .unwrap();
        assert!(inspect_backup(&child, &backup_root, planner).await.is_err());
    }
}
