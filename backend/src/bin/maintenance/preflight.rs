//! Only consume the framed, redacted output of the release-bound preflight DAO.
//! No raw rows, names or credential material belong in a diagnostic.
use luminovia_backend::hex::is_lower_hex_bytes;
use sha2::{Digest, Sha256};
use std::io::{self, BufRead, Read};

const SECTIONS: &[&[u8]] = &[
    b"roles",
    b"roleSettings",
    b"memberships",
    b"policies",
    b"functions",
    b"tables",
];
const INVALID: &str = "invalid preflight fingerprint stream";

#[cfg(target_os = "linux")]
mod candidate {
    //! Build an isolated, networkless Docker candidate from the reviewed Compose settings.
    use serde::Deserialize;
    use std::{
        collections::BTreeMap, fs::OpenOptions, io::Write, os::unix::fs::OpenOptionsExt, path::Path,
    };

    const INVALID: &str = "invalid PostgreSQL candidate configuration";
    const SOCKET_DIR: &str = "/run/luminovia-postgres";
    const SOCKET_SOURCE: &str = "/run/luminovia-postgres/socket";
    const SOCKET_SETTING: &str = "unix_socket_directories";

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub(super) struct Settings {
        image: String,
        #[serde(default)]
        command: Vec<String>,
        environment: BTreeMap<String, String>,
        #[serde(default)]
        volumes: Vec<Volume>,
    }

    #[derive(Debug, Deserialize)]
    struct Volume {
        #[serde(rename = "type", default)]
        kind: String,
        #[serde(default)]
        source: String,
        #[serde(default)]
        target: String,
    }

    pub(super) fn valid_image(image: &str) -> bool {
        let Some(rest) = image.strip_prefix("supabase/postgres:17.") else {
            return false;
        };
        let Some((tag, digest)) = rest.split_once("@sha256:") else {
            return false;
        };
        !tag.is_empty()
            && tag
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
            && digest.len() == 64
            && digest
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    }

    fn command_without_extra_socket(settings: &Settings) -> Result<Vec<String>, &'static str> {
        let mut command = settings.command.clone();
        let special_mounts: Vec<_> = settings
            .volumes
            .iter()
            .filter(|volume| volume.target == SOCKET_DIR || volume.source == SOCKET_SOURCE)
            .collect();
        let command_mentions_socket = command.iter().any(|arg| arg.contains(SOCKET_DIR));
        if special_mounts.is_empty() && !command_mentions_socket {
            return Ok(command);
        }
        if special_mounts.len() != 1
            || special_mounts[0].kind != "bind"
            || special_mounts[0].source != SOCKET_SOURCE
            || special_mounts[0].target != SOCKET_DIR
            || command.len() < 2
            || command[command.len() - 2] != "-c"
            || command.last().map(String::as_str)
                != Some("unix_socket_directories=/var/run/postgresql,/run/luminovia-postgres")
            || command[..command.len() - 2]
                .iter()
                .any(|arg| arg.contains(SOCKET_DIR) || arg.contains(SOCKET_SETTING))
        {
            return Err("postgres_candidate_socket_configuration_mismatch");
        }
        command.truncate(command.len() - 2);
        Ok(command)
    }

    fn valid_environment(environment: &BTreeMap<String, String>) -> bool {
        environment.iter().all(|(key, value)| {
            let mut bytes = key.bytes();
            bytes
                .next()
                .is_some_and(|first| first.is_ascii_uppercase() || first == b'_')
                && bytes
                    .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_')
                && !value
                    .chars()
                    .any(|character| matches!(character, '\n' | '\r' | '\0'))
        })
    }

    pub(super) fn prepare(
        settings: Settings,
        image: &str,
        dir: &Path,
    ) -> Result<Vec<String>, &'static str> {
        if !valid_image(image) {
            return Err("postgres_major_or_unpinned_image_requires_migration");
        }
        if settings.image != image {
            return Err("postgres_candidate_configuration_mismatch");
        }
        if !valid_environment(&settings.environment) {
            return Err("unsafe_postgres_candidate_environment");
        }
        if settings.command.iter().any(|arg| arg.contains('\0')) {
            return Err(INVALID);
        }
        let command = command_without_extra_socket(&settings)?;
        let env_file = dir.join("candidate.env");
        let env_file_arg = env_file.to_str().ok_or(INVALID)?;
        let data = mount_source(&dir.join("data"))?;
        let config = mount_source(&dir.join("config"))?;
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&env_file)
            .map_err(|_| "postgres_candidate_setup_failed")?;
        for (key, value) in settings.environment {
            writeln!(file, "{key}={value}").map_err(|_| "postgres_candidate_setup_failed")?;
        }
        file.sync_all()
            .map_err(|_| "postgres_candidate_setup_failed")?;

        let mut args = vec![
            "--network".into(),
            "none".into(),
            "--log-driver".into(),
            "none".into(),
            "--memory".into(),
            "384m".into(),
            "--pids-limit".into(),
            "256".into(),
            "--security-opt".into(),
            "no-new-privileges:true".into(),
            "--env-file".into(),
            env_file_arg.into(),
            "--mount".into(),
            format!("type=bind,source={},target=/var/lib/postgresql/data", data),
            "--mount".into(),
            format!("type=bind,source={},target=/etc/postgresql-custom", config),
            image.into(),
        ];
        args.extend(command);
        Ok(args)
    }

    fn mount_source(path: &Path) -> Result<String, &'static str> {
        let source = path.to_str().ok_or(INVALID)?;
        if source.chars().any(|character| {
            character == ',' || character == '\'' || character == '"' || character.is_control()
        }) {
            return Err(INVALID);
        }
        Ok(source.to_owned())
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::{fs, os::unix::fs::PermissionsExt};

        fn settings() -> Settings {
            serde_json::from_str(
            r#"{
                "image":"supabase/postgres:17.12.0.000@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                "command":["postgres","-c","shared_buffers=128MB"],
                "environment":{"POSTGRES_PASSWORD":"fixture-secret"}
            }"#,
        )
        .unwrap()
        }

        #[test]
        fn immutable_major_17_image_pin_is_exact() {
            assert!(valid_image(&format!(
                "supabase/postgres:17.12@sha256:{}",
                "a".repeat(64)
            )));
            for image in [
                "supabase/postgres:latest",
                "supabase/postgres:18.1@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                "supabase/postgres:17.@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                "supabase/postgres:17.1@sha256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
                "supabase/postgres:17.1@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa:extra",
            ] {
                assert!(!valid_image(image));
            }
        }

        #[test]
        fn creates_private_networkless_candidate_and_secret_env_file() {
            let temp = tempfile::tempdir().unwrap();
            let dir = temp.path();
            let image = settings().image.clone();
            let args = prepare(settings(), &image, dir).unwrap();
            assert_eq!(args[0], "--network");
            assert_eq!(args[1], "none");
            assert!(!args.join(" ").contains("fixture-secret"));
            let env = fs::read_to_string(dir.join("candidate.env")).unwrap();
            assert_eq!(env, "POSTGRES_PASSWORD=fixture-secret\n");
            assert_eq!(
                fs::metadata(dir.join("candidate.env"))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o600
            );
        }

        #[test]
        fn rejects_docker_mount_delimiters_before_writing_credentials() {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("candidate,readonly");
            fs::create_dir(&path).unwrap();
            let settings = settings();
            let image = settings.image.clone();
            assert_eq!(prepare(settings, &image, &path), Err(INVALID));
            assert!(!path.join("candidate.env").exists());
        }

        #[test]
        fn strips_only_the_reviewed_extra_socket_mount_and_setting() {
            let input = r#"{
            "image":"supabase/postgres:17.12.0.000@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "command":["postgres","-c","shared_buffers=128MB","-c","unix_socket_directories=/var/run/postgresql,/run/luminovia-postgres"],
            "environment":{},
            "volumes":[{"type":"bind","source":"/run/luminovia-postgres/socket","target":"/run/luminovia-postgres"}]
        }"#;
            let value: Settings = serde_json::from_str(input).unwrap();
            let command = command_without_extra_socket(&value).unwrap();
            assert_eq!(command, ["postgres", "-c", "shared_buffers=128MB"]);
        }

        #[test]
        fn rejects_mismatched_image_socket_shape_and_unsafe_environment() {
            let image = settings().image.clone();
            assert_eq!(
                prepare(settings(), "supabase/postgres:latest", Path::new("/tmp")),
                Err("postgres_major_or_unpinned_image_requires_migration")
            );
            let bad_socket = r#"{
            "image":"supabase/postgres:17.12.0.000@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "command":["postgres","-c","unix_socket_directories=/tmp"],
            "environment":{},
            "volumes":[{"type":"bind","source":"/tmp/socket","target":"/run/luminovia-postgres"}]
        }"#;
            assert_eq!(
                command_without_extra_socket(&serde_json::from_str(bad_socket).unwrap()),
                Err("postgres_candidate_socket_configuration_mismatch")
            );
            let mut unsafe_settings = settings();
            unsafe_settings
                .environment
                .insert("POSTGRES_PASSWORD".into(), "x\ny".into());
            assert_eq!(
                prepare(unsafe_settings, &image, Path::new("/tmp")),
                Err("unsafe_postgres_candidate_environment")
            );
        }
    }
}
#[cfg(target_os = "linux")]
mod catalogue;
#[cfg(target_os = "linux")]
mod engine;
#[cfg(target_os = "linux")]
mod filesystem {
    use crate::maintenance::host_files;
    use std::{
        fs,
        path::{Component, Path, PathBuf},
    };

    const MAX_DATA_BYTES: u64 = 1024 * 1024 * 1024;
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
                        .map_err(
                            |_| "postgres_external_tablespace_or_special_file_requires_review",
                        )?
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

        host_files::gate(root).map_err(|_| "postgres_preflight_requires_maintenance")?;
        host_files::backup(root, backup, true)
            .map_err(|_| "postgres_preflight_requires_fresh_update_backup")?;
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
        host_files::space(
            root,
            size.checked_mul(2)
                .ok_or("insufficient_space_for_postgres_preflight")?,
        )
        .map_err(|_| "insufficient_space_for_postgres_preflight")
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use jiff::Timestamp;
        use std::os::unix::fs::{PermissionsExt, symlink};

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
            fs::set_permissions(&backup, fs::Permissions::from_mode(0o700)).unwrap();
            host_files::save(&backup.join("manifest.json"), &manifest).unwrap();
            let data = root.join("data/postgres");
            fs::create_dir_all(&data).unwrap();
            fs::write(data.join("PG_VERSION"), b"17\n").unwrap();
            let config = root.join("postgres-config");
            fs::create_dir_all(&config).unwrap();

            assert_eq!(check(root, &backup, &data, &config), Ok(()));
            fs::remove_file(&maintenance).unwrap();
            assert_eq!(
                check(root, &backup, &data, &config),
                Err("postgres_preflight_requires_maintenance")
            );
        }
    }
}
#[cfg(target_os = "linux")]
mod process {
    //! Host commands are fixed executables without shell expansion or inherited
    //! Docker contexts. Never capture engine diagnostics or buffer a row stream.
    use super::Fingerprint;
    use std::{path::Path, process::Stdio, time::Duration};
    use tokio::{
        io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWriteExt, BufReader},
        process::Command,
        time::timeout,
    };
    const ERROR: &str = "postgres_preflight_process_failed";
    const LIMIT: u64 = 1024 * 1024;
    type Result<T> = std::result::Result<T, &'static str>;

    async fn read(stdout: impl AsyncRead + Unpin, fingerprint: bool) -> Result<String> {
        if fingerprint {
            let mut stream = BufReader::new(stdout);
            let mut hash = Fingerprint::default();
            let mut line = Vec::with_capacity(80);
            loop {
                line.clear();
                if (&mut stream)
                    .take(80)
                    .read_until(b'\n', &mut line)
                    .await
                    .map_err(|_| ERROR)?
                    == 0
                {
                    return hash.finish();
                }
                hash.record(&line)?;
            }
        }
        let mut out = String::new();
        if stdout
            .take(LIMIT + 1)
            .read_to_string(&mut out)
            .await
            .map_err(|_| ERROR)?
            > LIMIT as usize
        {
            return Err(ERROR);
        }
        Ok(out.trim().to_owned())
    }

    async fn run(
        mut cmd: Command,
        input: Option<&str>,
        seconds: u64,
        fingerprint: bool,
    ) -> Result<String> {
        let mut child = cmd
            .env_clear()
            .envs([
                ("PATH", "/usr/bin:/bin"),
                ("HOME", "/root"),
                ("LC_ALL", "C"),
            ])
            .kill_on_drop(true)
            .stdin(if input.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| ERROR)?;
        let writer = child.stdin.take();
        let reader = child.stdout.take().ok_or(ERROR)?;
        let send = async move {
            if let Some(mut writer) = writer {
                writer
                    .write_all(input.ok_or(ERROR)?.as_bytes())
                    .await
                    .map_err(|_| ERROR)?;
            }
            Ok(())
        };
        let result = timeout(Duration::from_secs(seconds), async {
            let (_, output) = tokio::try_join!(send, read(reader, fingerprint))?;
            if !child.wait().await.map_err(|_| ERROR)?.success() {
                return Err(ERROR);
            }
            Ok(output)
        })
        .await
        .unwrap_or(Err(ERROR));
        if result.is_err() {
            let _ = child.kill().await;
        }
        result
    }

    fn cli() -> Command {
        let mut cmd = Command::new("/usr/bin/docker");
        cmd.arg("--host=unix:///var/run/docker.sock");
        cmd
    }

    #[cfg(not(test))]
    pub(in crate::maintenance) async fn docker(
        args: &[&str],
        input: Option<&str>,
        seconds: u64,
    ) -> Result<String> {
        let mut cmd = cli();
        cmd.args(args);
        run(cmd, input, seconds, false).await
    }

    pub(in crate::maintenance) async fn copy(
        source: &Path,
        dest: &Path,
        seconds: u64,
    ) -> Result<()> {
        let mut cmd = Command::new("/usr/bin/cp");
        cmd.args(["-a", "--reflink=auto", "--"])
            .arg(source.join("."))
            .arg(dest);
        run(cmd, None, seconds, false).await.map(drop)
    }

    pub(super) async fn query(
        id: &str,
        database: &str,
        script: &str,
        fingerprint: bool,
    ) -> Result<String> {
        #[cfg(test)]
        if let Some(result) = super::fixture::query(id, database, script) {
            return result;
        }
        let mut cmd = cli();
        cmd.args(["exec","-i","-e",r"PGOPTIONS=-c default_transaction_read_only=on -c default_transaction_isolation=repeatable\ read -c search_path=pg_catalog,pg_temp -c timezone=UTC -c extra_float_digits=3",
        id,"psql","-XwqAt","-h","/var/run/postgresql","-p","5432","-U","supabase_admin","-d",database,"-v","ON_ERROR_STOP=1","-1","-f","-"]);
        run(cmd, Some(script), 150, fingerprint).await
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[tokio::test]
        async fn bounded_streams_use_one_validator() {
            let sample = b"roles\nroleSettings\nmemberships\npolicies\nfunctions\ntables\nend\n";
            assert_eq!(
                read(&sample[..], true).await,
                super::super::digest(&sample[..])
            );
            assert!(read(&sample[..sample.len() - 1], true).await.is_err());
            assert!(read(tokio::io::repeat(0), true).await.is_err());
            assert!(read(tokio::io::repeat(0), false).await.is_err());
            assert!(
                run(Command::new("/usr/bin/false"), None, 2, false)
                    .await
                    .is_err()
            );
        }
        #[tokio::test]
        async fn copy_contents_without_a_nested_source() {
            let tmp = tempfile::tempdir().unwrap();
            let source = tmp.path().join("source");
            let target = tmp.path().join("target");
            std::fs::create_dir(&source).unwrap();
            std::fs::create_dir(&target).unwrap();
            std::fs::write(source.join("PG_VERSION"), b"17").unwrap();
            copy(&source, &target, 5).await.unwrap();
            std::fs::write(target.join("PG_VERSION"), b"18").unwrap();
            assert_eq!(std::fs::read(source.join("PG_VERSION")).unwrap(), b"17");
            assert!(!target.join("source").exists());
        }
    }
}
#[cfg(target_os = "linux")]
use super::host_services as workers;
#[cfg(target_os = "linux")]
pub(crate) use engine::{check_plan, execute};
#[cfg(all(target_os = "linux", not(test)))]
pub(super) use process::docker;
#[cfg(all(target_os = "linux", test))]
mod fixture {
    //! Test-only Docker boundary. Use real filesystem and copy operations, no daemon.
    use serde_json::json;
    use std::{cell::RefCell, path::PathBuf};
    type Result<T> = std::result::Result<T, &'static str>;
    pub(super) struct State {
        pub root: PathBuf,
        pub fault: &'static str,
        pub log: Vec<String>,
        pub stopped: bool,
        pub candidate: String,
    }
    tokio::task_local! {pub(super) static STATE:RefCell<State>;}
    pub(in crate::maintenance) async fn docker(
        args: &[&str],
        _: Option<&str>,
        _: u64,
    ) -> Result<String> {
        if let Some(result) = crate::maintenance::checkpoint::fixture::reply(args) {
            return result;
        }
        STATE.with(|slot|{
    let mut s=slot.borrow_mut();
    let original="a".repeat(64);
    let clone="b".repeat(64);
    let source=s.root.join("data/postgres");
    let config=s.root.join("config");
    s.log.push(args[0].to_owned());
    let Some(&last) = args.last() else {
        panic!("empty docker args");
    };
    match args{
        ["ps","--all","--quiet",..]=>Ok(if s.fault=="orphan"{"old"}else{""}.into()),
        ["inspect","--type=container","--format",fields,name] if fields.contains(".State.Running")=>{
            let Some(service) = name.strip_prefix("luminovia-supabase-").and_then(|rest| rest.strip_suffix("-1")) else {
                panic!("unexpected container name {name}");
            };
            Ok(json!({"project":"luminovia-supabase","service":service,"id":"d".repeat(64),"running":false,"paused":false,"health":null}).to_string())
        }
        ["inspect","--type=container",..] if last=="luminovia-supabase-db-1" =>Ok(json!({
            "project":"luminovia-supabase","service":"db","id":original,
            "health":if s.stopped{"starting"}else{"healthy"},
            "mounts":[{"Destination":"/var/lib/postgresql/data","Source":source},{"Destination":"/etc/postgresql-custom","Source":config}]
        }).to_string()),
        ["stop",..]=>{assert_eq!(last,original);s.stopped=true;if s.fault=="copy"{std::fs::remove_dir(&config).map_err(|_| "copy fault")?;}Ok(String::new())}
        ["inspect","--format","{{.State.Status}}",_]=>{assert!(s.stopped);Ok("exited".into())}
        ["start",_] if last==original=>{s.stopped=false;Ok(String::new())}
        ["create","--name",name,"--label",label,..]=>{
            assert!(!s.stopped);
            assert_eq!(label,&format!("org.luminovia.postgres-preflight={name}"));
            assert!(args.windows(2).any(|p|p==["--network","none"]));
            let Some(env_pos) = args.iter().position(|v|*v=="--env-file") else {
                panic!("missing --env-file");
            };
            let env=args[env_pos+1];
            let Some(dir) = std::path::Path::new(env).parent() else {
                panic!("missing env parent");
            };
            assert_eq!(std::fs::read(dir.join("data/PG_VERSION")).map_err(|_| "pg version")?,b"17");
            assert!(dir.join("config").is_dir());
            assert!(dir.starts_with(s.root.join("private/postgres-preflight")));
            let source_str = source.to_string_lossy();
            assert!(!args.iter().any(|arg|arg.contains("fixture-password")||arg.contains(source_str.as_ref())));
            s.candidate=name.to_string();
            if s.fault=="create"{return Err("docker timeout");}
            Ok(clone)
        }
        ["inspect","--type=container",..] if last==s.candidate=>Ok(format!("{clone} {}",if s.fault=="owner"{"foreign"}else{last})),
        ["start",id] if *id==clone=>Ok(String::new()),
        ["exec",id,"pg_isready",..] if *id==clone=>Ok(String::new()),
        ["ps","--all",..]=>Ok(clone),
        ["rm","--force","--volumes",id] if *id==clone=>Ok(String::new()),
        _=>panic!("unexpected Docker operation {}",args[0])
    }
 })
    }
    pub(super) fn query(id: &str, db: &str, key: &str) -> Option<Result<String>> {
        STATE
            .try_with(|slot| {
                let s = slot.borrow();
                assert_eq!(db, "postgres");
                assert!(!s.stopped);
                let candidate = id == "b".repeat(64);
                Ok(match key {
                    "version" => "170012",
                    "databases" if candidate && s.fault == "inventory" => r#"{"name":"new"}"#,
                    "databases" => r#"{"name":"postgres"}"#,
                    "fingerprint" if candidate && s.fault == "data" => "changed",
                    "fingerprint" => "original",
                    "collations" if s.fault == "collation" => r#"{"stored":"1","actual":"2"}"#,
                    "collations" | "database_collations" => "",
                    _ => panic!("unrecognized probe"),
                }
                .into())
            })
            .ok()
    }
}
#[cfg(all(target_os = "linux", test))]
pub(super) use fixture::docker;
#[cfg(target_os = "linux")]
pub(super) use process::copy;

#[derive(Default)]
struct Fingerprint {
    hash: Sha256,
    section: usize,
    complete: bool,
    table: bool,
}
impl Fingerprint {
    fn record(&mut self, line: &[u8]) -> Result<(), &'static str> {
        if self.complete || line.len() >= 80 {
            return Err(INVALID);
        }
        let record = line.strip_suffix(b"\n").ok_or(INVALID)?;
        if SECTIONS.get(self.section).copied() == Some(record) {
            self.section += 1;
        } else if self.section == SECTIONS.len() && record == b"end" {
            self.complete = true;
        } else if self.section == SECTIONS.len()
            && record
                .strip_prefix(b"table:")
                .is_some_and(|tail| is_lower_hex_bytes(tail, 64))
        {
            self.table = true;
        } else if self.section == 0
            || !is_lower_hex_bytes(record, 64)
            || (self.section == SECTIONS.len() && !self.table)
        {
            return Err(INVALID);
        }
        self.hash.update(line);
        Ok(())
    }
    fn finish(self) -> Result<String, &'static str> {
        if !self.complete {
            return Err(INVALID);
        }
        Ok(luminovia_backend::hex::encode_lower(&self.hash.finalize()))
    }
}

fn digest(mut stream: impl BufRead) -> Result<String, &'static str> {
    let mut hash = Fingerprint::default();
    let mut line = Vec::with_capacity(80);
    loop {
        line.clear();
        let size = stream
            .by_ref()
            .take(80)
            .read_until(b'\n', &mut line)
            .map_err(|_| INVALID)?;
        if size == 0 {
            return hash.finish();
        }
        hash.record(&line)?;
    }
}

pub(crate) fn run() -> Result<(), &'static str> {
    println!("{}", digest(io::stdin().lock())?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_complete_bounded_witnesses_are_hashed() {
        let sections = "roles\nroleSettings\nmemberships\npolicies\nfunctions\ntables\n";
        let row = "a".repeat(64);
        let sample = format!("{sections}table:{row}\n{row}\nend\n");
        assert_eq!(
            digest(sample.as_bytes()).unwrap(),
            luminovia_backend::hex::encode_lower(&Sha256::digest(sample.as_bytes()))
        );
        for invalid in [
            String::new(),
            sections.into(),
            format!("{sample}extra\n"),
            sample.trim_end().into(),
            format!("{sections}{row}\nend\n"),
            format!("{sections}table:{}\nend\n", "f".repeat(4096)),
            sample.replace("roleSettings", "roles"),
            sample.replace("table:", "secret:"),
        ] {
            assert_eq!(digest(invalid.as_bytes()), Err(INVALID));
        }
    }
}
