//! Authenticate the private complete-backup manifest and its ciphertext parts.
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom},
    path::Path,
};

const FORMAT: &str = "luminovia-complete-backup-v1";
const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;
const AGE_HEADER: &[u8] = b"age-encryption.org/v1\n";
const INVALID: &str = "invalid complete backup manifest";
const INVALID_PART: &str = "invalid encrypted backup part";
const CHECKSUM: &str = "encrypted backup part checksum mismatch";

fn error(message: &'static str) -> io::Error {
    io::Error::other(message)
}

pub(super) fn valid_hash(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'))
}

fn part_name(name: &str) -> bool {
    matches!(
        name,
        "catalog.json.age" | "globals.sql.age" | "files.tar.gz.age"
    ) || (name.len() == "database-000.dump.age".len()
        && name.starts_with("database-")
        && name.ends_with(".dump.age")
        && name[9..12].bytes().all(|byte| byte.is_ascii_digit()))
}

fn part_metadata(value: &Value) -> Option<(u64, &str)> {
    let object = value.as_object()?;
    let bytes = object.get("bytes")?.as_u64().filter(|bytes| *bytes >= 22)?;
    let sha256 = object.get("sha256")?.as_str()?;
    valid_hash(sha256).then_some((bytes, sha256))
}

fn private_backup_directory(backup: &Path) -> io::Result<()> {
    let metadata = fs::symlink_metadata(backup).map_err(|_| error("unsafe backup set"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let uid = rustix::process::geteuid().as_raw();
        if metadata.file_type().is_symlink()
            || !metadata.is_dir()
            || metadata.uid() != uid
            || metadata.mode() & 0o077 != 0
        {
            return Err(error("unsafe backup set"));
        }
    }
    #[cfg(not(unix))]
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(error("unsafe backup set"));
    }
    Ok(())
}

pub(super) fn read(backup: &Path, pin: Option<&str>) -> io::Result<Value> {
    private_backup_directory(backup)?;
    let path = backup.join("manifest.json");
    let contents = crate::private_file::text(&path, MAX_MANIFEST_BYTES)
        .map_err(|_| error("invalid backup manifest file"))?;
    if contents.len() as u64 > MAX_MANIFEST_BYTES {
        return Err(error("backup manifest too large"));
    }
    if pin.is_some_and(|expected| migration_history::sha256(contents.as_bytes()) != expected) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "backup manifest pin mismatch",
        ));
    }
    let manifest: Value = serde_json::from_str(&contents).map_err(|_| error(INVALID))?;
    let object = manifest.as_object().ok_or_else(|| error(INVALID))?;
    if object.get("format").and_then(Value::as_str) != Some(FORMAT)
        || object.get("status").and_then(Value::as_str) != Some("complete")
    {
        return Err(error("incomplete backup set"));
    }
    let parts = object
        .get("parts")
        .and_then(Value::as_object)
        .ok_or_else(|| error("missing backup parts"))?;
    if !["catalog.json.age", "globals.sql.age", "files.tar.gz.age"]
        .iter()
        .all(|name| parts.contains_key(*name))
    {
        return Err(error("missing backup parts"));
    }
    let mut databases: Vec<_> = parts
        .keys()
        .filter(|name| name.starts_with("database-"))
        .collect();
    databases.sort();
    if databases.len() < 2
        || databases
            .iter()
            .enumerate()
            .any(|(index, name)| *name != &format!("database-{index:03}.dump.age"))
        || object.get("databaseCount").and_then(Value::as_u64) != Some(databases.len() as u64)
    {
        return Err(error("missing database archives"));
    }
    for (name, metadata) in parts {
        if !part_name(name) || part_metadata(metadata).is_none() {
            return Err(error(INVALID_PART));
        }
    }
    Ok(manifest)
}

pub(super) fn open(backup: &Path, name: &str, part: &Value) -> io::Result<File> {
    if !part_name(name) {
        return Err(error(INVALID_PART));
    }
    let (expected_bytes, expected_hash) = part_metadata(part).ok_or_else(|| error(INVALID_PART))?;
    let path = backup.join(name);
    let mut file = crate::private_file::open_private(&path)?;
    let opened = file.metadata()?;
    if opened.len() != expected_bytes {
        return Err(error(CHECKSUM));
    }
    let mut header = [0u8; 22];
    file.read_exact(&mut header).map_err(|_| error(CHECKSUM))?;
    if header != AGE_HEADER {
        return Err(error("invalid ciphertext header"));
    }
    file.seek(SeekFrom::Start(0))?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0u8; 128 * 1024];
    let mut read_bytes = 0u64;
    loop {
        let remaining = expected_bytes.saturating_sub(read_bytes).saturating_add(1);
        let limit =
            usize::try_from(remaining.min(buffer.len() as u64)).map_err(|_| error(CHECKSUM))?;
        let size = file.read(&mut buffer[..limit])?;
        if size == 0 {
            break;
        }
        read_bytes = read_bytes
            .checked_add(size as u64)
            .ok_or_else(|| error(CHECKSUM))?;
        if read_bytes > expected_bytes {
            return Err(error(CHECKSUM));
        }
        hash.update(&buffer[..size]);
    }
    if migration_history::hex_lower(&hash.finalize()) != expected_hash {
        return Err(error(CHECKSUM));
    }
    let after = file.metadata()?;
    let current = fs::symlink_metadata(&path).map_err(|_| error(CHECKSUM))?;
    if read_bytes != expected_bytes
        || !crate::private_file::same_file(&opened, &after)
        || !crate::private_file::same_file(&opened, &current)
    {
        return Err(error(CHECKSUM));
    }
    file.seek(SeekFrom::Start(0))?;
    Ok(file)
}

pub(super) fn validate(manifest: &Value, catalog: &Value) -> io::Result<u64> {
    if catalog.get("format").and_then(Value::as_str) != Some(FORMAT) {
        return Err(error("unexpected recovery catalog"));
    }
    let manifest_parts = manifest
        .get("parts")
        .and_then(Value::as_object)
        .ok_or_else(|| error(INVALID))?;
    let catalog_parts = catalog
        .get("parts")
        .and_then(Value::as_object)
        .ok_or_else(|| error("encrypted catalog parts differ"))?;
    let expected_names: BTreeSet<_> = manifest_parts
        .keys()
        .filter(|name| name.as_str() != "catalog.json.age")
        .collect();
    let actual_names: BTreeSet<_> = catalog_parts.keys().collect();
    if actual_names != expected_names {
        return Err(error("encrypted catalog parts differ"));
    }
    let databases = catalog["databases"]
        .as_array()
        .ok_or_else(|| error(INVALID))?;
    if manifest["databaseCount"].as_u64() != Some(databases.len() as u64) {
        return Err(error(INVALID));
    }
    let mut names = BTreeSet::new();
    for (index, database) in databases.iter().enumerate() {
        let name = database["name"].as_str().ok_or_else(|| error(INVALID))?;
        let expected = format!("database-{index:03}.dump.age");
        if name.is_empty()
            || !names.insert(name)
            || database["part"] != expected
            || !catalog_parts.contains_key(&expected)
        {
            return Err(error(INVALID));
        }
    }
    let mut total = 0u64;
    for (name, metadata) in catalog_parts {
        let manifest_metadata = manifest_parts
            .get(name)
            .ok_or_else(|| error("encrypted catalog parts differ"))?;
        for key in ["sha256", "bytes"] {
            if metadata.get(key) != manifest_metadata.get(key) {
                return Err(error("encrypted catalog checksum differs"));
            }
        }
        if !metadata["plaintextSha256"].as_str().is_some_and(valid_hash)
            || !metadata["plaintextBytes"].is_u64()
        {
            return Err(error(INVALID));
        }
        if name != "files.tar.gz.age" {
            let plaintext = metadata
                .get("plaintextBytes")
                .and_then(Value::as_u64)
                .ok_or_else(|| error(INVALID))?;
            total = total
                .checked_add(plaintext)
                .ok_or_else(|| error("recovery size estimate overflow"))?;
        }
    }
    let files = catalog
        .get("files")
        .and_then(Value::as_array)
        .ok_or_else(|| error(INVALID))?;
    let mut regular = std::collections::HashMap::new();
    for item in files {
        let size = match item["type"].as_str() {
            Some("file") => {
                let size = item["bytes"].as_u64().ok_or_else(|| error(INVALID))?;
                let path = item["path"].as_str().ok_or_else(|| error(INVALID))?;
                if regular.insert(path, size).is_some() {
                    return Err(error(INVALID));
                }
                size
            }
            Some("hardlink") => *regular
                .get(item["link"].as_str().ok_or_else(|| error(INVALID))?)
                .ok_or_else(|| error(INVALID))?,
            Some("directory" | "symlink") => 0,
            _ => return Err(error(INVALID)),
        };
        total = total
            .checked_add(size)
            .ok_or_else(|| error("recovery size estimate overflow"))?;
    }
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Map, json};
    use std::{
        io::Write,
        os::unix::fs::{OpenOptionsExt, PermissionsExt},
    };

    fn hash(text: &str) -> String {
        migration_history::sha256(text.as_bytes())
    }

    fn metadata(ciphertext: &str) -> Value {
        json!({"bytes": ciphertext.len(), "sha256": hash(ciphertext)})
    }

    fn manifest_parts() -> Map<String, Value> {
        let cipher = format!("{}payload", String::from_utf8_lossy(AGE_HEADER));
        [
            ("catalog.json.age", metadata(&cipher)),
            ("globals.sql.age", metadata(&cipher)),
            ("files.tar.gz.age", metadata(&cipher)),
            ("database-000.dump.age", metadata(&cipher)),
            ("database-001.dump.age", metadata(&cipher)),
        ]
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value))
        .collect()
    }

    #[test]
    fn reads_only_pinned_complete_private_manifest() {
        let backup = tempfile::tempdir().unwrap();
        #[cfg(unix)]
        fs::set_permissions(backup.path(), fs::Permissions::from_mode(0o700)).unwrap();
        let parts = manifest_parts();
        let bytes = serde_json::to_vec(&json!({
            "format": FORMAT,
            "status": "complete",
            "databaseCount": 2,
            "parts": parts,
        }))
        .unwrap();
        let path = backup.path().join("manifest.json");
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
            .unwrap();
        file.write_all(&bytes).unwrap();
        drop(file);
        read(backup.path(), Some(&migration_history::sha256(&bytes)))
            .expect("manifest read failed");
        assert!(read(backup.path(), Some(&"0".repeat(64))).is_err());
    }

    #[test]
    fn verifies_and_rewinds_the_same_ciphertext_descriptor() {
        let backup = tempfile::tempdir().unwrap();
        let name = "globals.sql.age";
        let ciphertext = format!("{}payload", String::from_utf8_lossy(AGE_HEADER));
        std::fs::write(backup.path().join(name), ciphertext.as_bytes()).unwrap();
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(backup.path().join(name))
            .unwrap();
        file.set_permissions(std::fs::Permissions::from_mode(0o600))
            .unwrap();
        drop(file);
        let part = metadata(&ciphertext);
        let mut verified = open(backup.path(), name, &part).unwrap();
        assert_eq!(verified.stream_position().unwrap(), 0);
        std::fs::rename(backup.path().join(name), backup.path().join("original")).unwrap();
        std::fs::write(backup.path().join(name), b"replaced").unwrap();
        let mut bytes = Vec::new();
        verified.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, ciphertext.as_bytes());
        assert!(
            open(
                backup.path(),
                name,
                &json!({"bytes": 22, "sha256": "0".repeat(64)})
            )
            .is_err()
        );
    }

    #[test]
    fn accounts_for_materialized_links_and_checks_database_mapping() {
        let parts: Map<String, Value> = manifest_parts()
            .into_iter()
            .filter(|(name, _)| name != "catalog.json.age")
            .map(|(name, mut metadata)| {
                metadata["plaintextSha256"] = json!(hash("sample"));
                metadata["plaintextBytes"] =
                    json!(if name == "files.tar.gz.age" { 100 } else { 3 });
                (name, metadata)
            })
            .collect();
        let manifest = json!({"parts": manifest_parts(),"databaseCount":2});
        let mut catalog = json!({
            "databases":[{"name":"a","part":"database-000.dump.age"},{"name":"b","part":"database-001.dump.age"}],
            "format": FORMAT,
            "parts": parts,
            "files": [
                {"type":"file", "path":"one", "bytes":7},
                {"type":"hardlink","link":"one", "bytes":0},
                {"type":"directory", "bytes":0}
            ]
        });
        assert_eq!(validate(&manifest, &catalog).unwrap(), 23);
        catalog["databases"][1]["part"] = json!("database-000.dump.age");
        assert!(validate(&manifest, &catalog).is_err());
    }

    #[test]
    fn rejects_catalog_part_or_plaintext_inventory_mismatches() {
        let manifest = json!({"parts": manifest_parts(),"databaseCount":2});
        let catalog = json!({"format": FORMAT, "parts": {}, "files": []});
        assert!(validate(&manifest, &catalog).is_err());
    }
}
