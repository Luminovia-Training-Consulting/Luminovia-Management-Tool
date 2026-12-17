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
            && bytes.all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_')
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
