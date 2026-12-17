//! Reader path configuration, pin validation, and per-operation receipts.
use super::*;
use rustix::fs::{FlockOperation, flock};
use serde_json::{Value, json};
use std::{
    fs::{self, OpenOptions},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Component, Path, PathBuf},
};

#[derive(Clone, Debug)]
pub(super) struct Config {
    pub(super) source: PathBuf,
    pub(super) replicas: PathBuf,
    pub(super) pin: PathBuf,
    pub(super) hours: u64,
    pub(super) identity: Option<PathBuf>,
    pub(super) age: Option<PathBuf>,
}

fn configuration_error() -> &'static str {
    "reader_configuration_requires_absolute_paths"
}

fn is_symlink_anywhere(path: &Path) -> bool {
    path.ancestors().any(|entry| {
        fs::symlink_metadata(entry).is_ok_and(|metadata| metadata.file_type().is_symlink())
    })
}

pub(super) fn configured(path: &Path) -> Result<PathBuf> {
    if !path.is_absolute()
        || path == path.parent().unwrap_or(path)
        || path
            .components()
            .any(|part| matches!(part, Component::ParentDir))
    {
        return Err(configuration_error());
    }
    if is_symlink_anywhere(path) {
        return Err("reader_path_cannot_be_a_symbolic_link");
    }
    Ok(path.to_path_buf())
}

fn configured_value(value: Option<&Value>) -> Result<PathBuf> {
    let value = value
        .and_then(Value::as_str)
        .ok_or_else(configuration_error)?;
    configured(Path::new(value))
}

fn overlaps(first: &Path, second: &Path) -> bool {
    first == second || first.starts_with(second) || second.starts_with(first)
}

pub(super) fn load(path: &Path) -> Result<Config> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|_| configuration_error())?
            .join(path)
    };
    let config_path = configured(&absolute)?;
    let value = super::read(&config_path)?;
    let object = value.as_object().ok_or_else(configuration_error)?;
    let source = configured_value(object.get("source"))?;
    let replicas = configured_value(object.get("replicas"))?;
    let pin = configured_value(object.get("pin"))?;
    if overlaps(&source, &replicas) || overlaps(&source, &pin) || overlaps(&replicas, &pin) {
        return Err("replica_source_destination_and_pin_must_be_separate");
    }
    let directory =
        fs::symlink_metadata(&replicas).map_err(|_| "reader_requires_private_replica_directory")?;
    if directory.file_type().is_symlink()
        || !directory.is_dir()
        || directory.uid() != rustix::process::geteuid().as_raw()
        || directory.mode() & 0o077 != 0
    {
        return Err("reader_requires_private_replica_directory");
    }
    let hours = match object.get("maxAgeHours") {
        None => 26,
        Some(value) => value
            .as_u64()
            .filter(|hours| (1..=48).contains(hours))
            .ok_or("invalid_backup_freshness_limit")?,
    };
    let optional_path = |key: &str| match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_str()
            .map(PathBuf::from)
            .map(Some)
            .ok_or_else(configuration_error),
    };
    let identity = optional_path("identity")?;
    let age = optional_path("age")?;
    Ok(Config {
        source,
        replicas,
        pin,
        hours,
        identity,
        age,
    })
}

pub(super) fn pin_fields(value: &Value) -> Result<(&str, &str)> {
    let backup = value
        .get("backup")
        .and_then(Value::as_str)
        .ok_or("invalid_reader_manifest_receipt")?;
    let pin = value
        .get("manifestSha256")
        .and_then(Value::as_str)
        .ok_or("invalid_reader_manifest_receipt")?;
    let bytes = backup.as_bytes();
    let valid_backup = bytes.len() == 29
        && bytes[..8].iter().all(u8::is_ascii_digit)
        && bytes[8] == b'T'
        && bytes[9..15].iter().all(u8::is_ascii_digit)
        && bytes[15] == b'Z'
        && bytes[16] == b'-'
        && bytes[17..]
            .iter()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(byte));
    if !valid_backup || !super::super::manifest::valid_hash(pin) {
        return Err("invalid_reader_manifest_receipt");
    }
    Ok((backup, pin))
}

fn lock_file(path: &Path) -> Result<std::fs::File> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .mode(0o600)
        .custom_flags((rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK).bits() as i32)
        .open(path)
        .map_err(|_| "unsafe_reader_lock")?;
    let metadata = file.metadata().map_err(|_| "unsafe_reader_lock")?;
    if !metadata.is_file()
        || metadata.uid() != rustix::process::geteuid().as_raw()
        || metadata.mode() & 0o077 != 0
        || metadata.nlink() != 1
    {
        return Err("unsafe_reader_lock");
    }
    flock(&file, FlockOperation::NonBlockingLockExclusive)
        .map_err(|_| "reader_operation_already_running")?;
    Ok(file)
}

pub(super) fn operation(
    config: &Config,
    name: &str,
    run: impl FnOnce(&Config) -> Result<Value>,
) -> Result<Value> {
    if !matches!(name, "replicate" | "drill") {
        return Err("invalid_reader_operation");
    }
    let lock = config.replicas.join(format!("{name}.lock"));
    let _lock = lock_file(&lock).map_err(|error| {
        if error == "reader_operation_already_running" {
            if name == "replicate" {
                "reader_replicate_already_running"
            } else {
                "reader_drill_already_running"
            }
        } else {
            error
        }
    })?;
    let attempt = config.replicas.join(format!("last-{name}-attempt.json"));
    let started = super::now();
    super::write(&attempt, &json!({"status":"running","startedAt":started}))?;
    match run(config) {
        Ok(result) => {
            let mut receipt = result
                .as_object()
                .cloned()
                .ok_or("invalid_reader_operation_result")?;
            receipt.insert("startedAt".into(), json!(started));
            receipt.insert("finishedAt".into(), json!(super::now()));
            super::write(&attempt, &Value::Object(receipt))?;
            Ok(result)
        }
        Err(error) => {
            super::write(
                &attempt,
                &json!({
                    "status":"failed",
                    "startedAt":started,
                    "finishedAt":super::now(),
                    "errorCode":error,
                }),
            )?;
            Err(error)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn configured_paths_reject_relative_root_and_symlinks() {
        let temp = tempfile::tempdir().unwrap();
        assert_eq!(
            configured(Path::new("relative")),
            Err(configuration_error())
        );
        assert_eq!(configured(Path::new("/")), Err(configuration_error()));
        let target = temp.path().join("target");
        std::fs::create_dir(&target).unwrap();
        let link = temp.path().join("link");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert_eq!(
            configured(&link),
            Err("reader_path_cannot_be_a_symbolic_link")
        );
    }

    #[test]
    fn pin_receipts_require_exact_backup_id_and_hash_shapes() {
        let valid = json!({
            "backup":"20261115T201015Z-566a76ede5b4",
            "manifestSha256":"a".repeat(64),
        });
        assert_eq!(
            pin_fields(&valid).unwrap(),
            ("20261115T201015Z-566a76ede5b4", "a".repeat(64).as_str())
        );
        for backup in [
            "20261115T201015Z-566a76ede5bX",
            "20261115T201015Z-566a76ede5b4/..",
        ] {
            let invalid = json!({"backup":backup,"manifestSha256":"a".repeat(64)});
            assert_eq!(pin_fields(&invalid), Err("invalid_reader_manifest_receipt"));
        }
    }
}
