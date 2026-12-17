//! Pinned ciphertext replication and freshness checks for the independent
//! recovery reader. Replication copies immutable encrypted parts only.
use super::*;

use std::{
    fs::{self, File},
    io::{Read, Write},
    os::unix::fs::DirBuilderExt,
};

const MAX_MANIFEST: u64 = 1 << 20;

fn manifest(backup: &Path, pin: &str) -> Result<Value> {
    super::super::manifest::read(backup, Some(pin)).map_err(|_| "reader_source_backup_invalid")
}

fn verify_files(path: &Path, pin: &str) -> Result<Value> {
    let manifest = super::super::manifest::read(path, Some(pin)).map_err(|e| match e.kind() {
        io::ErrorKind::InvalidData => "manifest_pin_mismatch",
        _ => "reader_replica_verification_failed",
    })?;
    for (name, part) in manifest["parts"].as_object().ok_or(IO)? {
        super::super::manifest::open(path, name, part).map_err(|_| IO)?;
    }
    Ok(manifest)
}
pub(super) fn verify(path: &Path, pin: &str, hours: u64) -> Result<Value> {
    if !super::super::manifest::valid_hash(pin) {
        return Err("invalid_manifest_pin");
    }
    let manifest = verify_files(path, pin)?;
    let mut result = freshness(&manifest, hours)?;
    result["status"] = json!("replica_ciphertext_verified");
    result["manifestSha256"] = json!(pin);
    result["decryptionPerformed"] = json!(false);
    Ok(result)
}
fn checked(root: &Path, backup: &str, pin: &str, hours: u64) -> Result<Value> {
    let mut receipt = verify(&root.join(backup), pin, hours)?;
    receipt["backup"] = json!(backup);
    Ok(receipt)
}

fn prevent_rollback(replicas: &Path, candidate: &Value) -> Result<()> {
    let path = replicas.join("verified-replica.json");
    match fs::symlink_metadata(&path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(_) => return Err(IO),
        Ok(_) => {}
    }
    let previous = read(&path)?;
    let (old_backup, old_pin) = pin_fields(&previous)?;
    let (new_backup, new_pin) = pin_fields(candidate)?;
    if old_backup == new_backup && old_pin == new_pin {
        return Ok(());
    }
    if old_backup == new_backup {
        return Err("reader_rejects_replaced_backup_pin");
    }
    if timestamp(&candidate["backupCompletedAt"])? <= timestamp(&previous["backupCompletedAt"])? {
        return Err("reader_rejects_older_backup_pin");
    }
    Ok(())
}

fn sync_dir(path: &Path) -> Result<()> {
    File::open(path)
        .and_then(|directory| directory.sync_all())
        .map_err(|_| IO)
}

fn copy_manifest(source: &Path, destination: &Path, pin: &str) -> Result<()> {
    let bytes =
        crate::private_file::text(&source.join("manifest.json"), MAX_MANIFEST).map_err(|_| IO)?;
    if migration_history::sha256(bytes.as_bytes()) != pin {
        return Err("reader_source_manifest_changed");
    }
    let mut out = super::super::create(destination).map_err(|_| IO)?;
    out.write_all(bytes.as_bytes())
        .and_then(|_| out.sync_all())
        .map_err(|_| IO)
}

fn copy_part(source: &Path, destination: &Path, expected: u64) -> Result<()> {
    let input = crate::private_file::open_private(source).map_err(|_| IO)?;
    if input.metadata().map_err(|_| IO)?.len() != expected {
        return Err("reader_source_backup_part_length_changed");
    }
    let mut output = super::super::create(destination).map_err(|_| IO)?;
    if io::copy(
        &mut input.take(expected.checked_add(1).ok_or(IO)?),
        &mut output,
    )
    .map_err(|_| IO)?
        != expected
    {
        return Err("reader_source_backup_part_length_changed");
    }
    output.sync_all().map_err(|_| IO)
}

fn prevent_destination_collision(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(_) => Err(IO),
    }
}

pub(super) fn check(c: &Config) -> Result<Value> {
    let path = c.replicas.join("verified-replica.json");
    if path
        .symlink_metadata()
        .is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
    {
        return Err("no_verified_replica");
    }
    let receipt = read(&path)?;
    let (backup, pin) = pin_fields(&receipt)?;
    checked(&c.replicas, backup, pin, c.hours)
}

pub(super) fn replicate(c: &Config) -> Result<Value> {
    let requested = read(&c.pin)?;
    let (backup, pin) = pin_fields(&requested)?;
    let destination = c.replicas.join(backup);
    if prevent_destination_collision(&destination)? {
        let verified = checked(&c.replicas, backup, pin, c.hours)?;
        prevent_rollback(&c.replicas, &verified)?;
        write(&c.replicas.join("verified-replica.json"), &verified)?;
        return Ok(verified);
    }

    let source = c.source.join(backup);
    let manifest = manifest(&source, pin)?;
    let freshness = freshness(&manifest, c.hours)?;
    let candidate = json!({
        "backup": backup,
        "manifestSha256": pin,
        "backupCompletedAt": freshness["backupCompletedAt"],
    });
    prevent_rollback(&c.replicas, &candidate)?;
    let parts = manifest["parts"].as_object().ok_or(IO)?;
    let required = parts
        .values()
        .try_fold(MAX_MANIFEST, |sum, part| {
            sum.checked_add(part["bytes"].as_u64()?)
        })
        .ok_or(IO)?;
    space(&c.replicas, required)?;

    let incoming = tempfile::Builder::new()
        .prefix(".incoming-")
        .tempdir_in(&c.replicas)
        .map_err(|_| IO)?;
    let staged = incoming.path().join(backup);
    fs::DirBuilder::new()
        .mode(0o700)
        .create(&staged)
        .map_err(|_| IO)?;
    copy_manifest(&source, &staged.join("manifest.json"), pin)?;
    super::super::manifest::read(&staged, Some(pin)).map_err(|_| "reader_staged_backup_invalid")?;
    for (name, metadata) in parts {
        let bytes = metadata["bytes"].as_u64().ok_or(IO)?;
        copy_part(&source.join(name), &staged.join(name), bytes)?;
    }
    let verified = checked(incoming.path(), backup, pin, c.hours)?;
    sync_dir(&staged)?;
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    renameat_with(CWD, &staged, CWD, &destination, RenameFlags::NOREPLACE).map_err(|error| {
        match error {
            rustix::io::Errno::EXIST => "reader_replica_destination_already_exists",
            _ => IO,
        }
    })?;
    sync_dir(&c.replicas)?;
    write(&c.replicas.join("verified-replica.json"), &verified)?;
    Ok(verified)
}

pub(super) fn emit_pin(path: &Path) -> Result<Value> {
    let path = configured(path)?;
    let raw =
        crate::private_file::text(&path.join("manifest.json"), MAX_MANIFEST).map_err(|_| IO)?;
    let pin = migration_history::sha256(raw.as_bytes());
    verify_files(&path, &pin)?;
    let backup = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("invalid_reader_manifest_receipt")?;
    let receipt = json!({"backup":backup,"manifestSha256":pin});
    pin_fields(&receipt)?;
    Ok(receipt)
}
