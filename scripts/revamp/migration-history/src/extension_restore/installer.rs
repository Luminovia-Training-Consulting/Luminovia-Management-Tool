//! Build the reviewed extension installer payload without touching a host or
//! container filesystem. The catalog is compiled into this tool so a caller
//! cannot substitute installer bytes or version metadata at runtime.
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    io::{self, Cursor},
};
use tar::{Builder, Header};

const REVIEWED: &[u8] =
    include_bytes!("../../../../../deploy/hostinger/backups/extension-recovery.json");
const BOOTSTRAP: &str = "supabase/postgres:17.6.1.136@sha256:f371b5f3f2ac0a05703f33d6e6134515fb2498cab708fb948a0aeb7481467c00";
const MAX_FILE: usize = 1024 * 1024;

fn invalid() -> io::Error {
    io::Error::other("Invalid reviewed extension installer inventory")
}

fn valid_name(name: &str) -> bool {
    let Some(stem) = name
        .strip_suffix(".control")
        .or_else(|| name.strip_suffix(".sql"))
    else {
        return false;
    };
    !stem.is_empty()
        && stem.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-' | b'.')
        })
        && !stem.starts_with('.')
        && !stem.contains("..")
}

pub(super) fn reviewed() -> io::Result<Value> {
    serde_json::from_slice(REVIEWED).map_err(|_| invalid())
}

fn checked_catalog(recovery: &Value) -> io::Result<Value> {
    let reviewed = reviewed()?;
    if recovery.get("format") != reviewed.get("format")
        || recovery.get("bootstrapImage") != reviewed.get("bootstrapImage")
        || recovery.get("versions") != reviewed.get("versions")
        || recovery.get("files") != reviewed.get("files")
        || reviewed.get("format").and_then(Value::as_str) != Some("luminovia-extension-recovery-v1")
        || reviewed.get("bootstrapImage").and_then(Value::as_str) != Some(BOOTSTRAP)
        || reviewed
            .get("versions")
            .and_then(Value::as_object)
            .is_none()
        || reviewed.get("files").and_then(Value::as_object).is_none()
    {
        return Err(invalid());
    }
    Ok(reviewed)
}

/// Select exact reviewed versions, verify every catalog file against its
/// embedded digest, and return a flat, normalized tar plus the JS-compatible
/// install report.
pub(super) fn archive(
    requested: &BTreeMap<String, String>,
    recovery: &Value,
) -> io::Result<(Vec<u8>, Value)> {
    let catalog = checked_catalog(recovery)?;
    let versions = catalog["versions"].as_object().ok_or_else(invalid)?;
    let mut extensions = Vec::new();
    for (name, version) in requested {
        if !valid_extension(name) {
            return Err(invalid());
        }
        if versions.get(name).and_then(Value::as_str) == Some(version.as_str()) {
            extensions.push(name.clone());
        }
    }

    let files = catalog["files"].as_object().ok_or_else(invalid)?;
    let mut payloads = Vec::new();
    for (name, metadata) in files {
        if !valid_name(name) {
            return Err(invalid());
        }
        let encoded = metadata["base64"].as_str().ok_or_else(invalid)?;
        let contents = STANDARD.decode(encoded).map_err(|_| invalid())?;
        if STANDARD.encode(&contents) != encoded
            || contents.len() >= MAX_FILE
            || metadata["bytes"].as_u64() != Some(contents.len() as u64)
            || metadata["sha256"].as_str() != Some(&format!("{:x}", Sha256::digest(&contents)))
        {
            return Err(invalid());
        }
        if !extensions.iter().any(|extension| {
            name == &format!("{extension}.control") || name.starts_with(&format!("{extension}--"))
        }) {
            continue;
        }
        payloads.push((name.clone(), contents));
    }

    let mut builder = Builder::new(Vec::new());
    for (name, contents) in &payloads {
        let mut header = Header::new_gnu();
        header.set_entry_type(tar::EntryType::Regular);
        header.set_mode(0o644);
        header.set_uid(0);
        header.set_gid(0);
        header.set_mtime(0);
        header.set_size(contents.len() as u64);
        header.set_cksum();
        builder
            .append_data(&mut header, name, Cursor::new(contents))
            .map_err(|_| invalid())?;
    }
    let archive = builder.into_inner().map_err(|_| invalid())?;
    let report = json!({
        "extensions": extensions,
        "installerFiles": payloads.len(),
        "bootstrapImage": BOOTSTRAP,
    });
    Ok((archive, report))
}

fn valid_extension(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    fn catalog() -> Value {
        serde_json::from_slice(REVIEWED).unwrap()
    }

    #[test]
    fn full_reviewed_catalog_includes_hyphenated_names() {
        let catalog = catalog();
        let requested = serde_json::from_value(catalog["versions"].clone()).unwrap();
        let (_, receipt) = archive(&requested, &catalog).unwrap();
        assert_eq!(
            receipt["installerFiles"],
            catalog["files"].as_object().unwrap().len()
        );
    }

    #[test]
    fn selects_only_exact_reviewed_versions_and_emits_flat_regular_entries() {
        let recovery = catalog();
        let requested = BTreeMap::from([
            ("pg_net".to_owned(), "0.20.3".to_owned()),
            ("pgcrypto".to_owned(), "wrong".to_owned()),
        ]);
        let (bytes, report) = archive(&requested, &recovery).unwrap();
        assert_eq!(report["extensions"], json!(["pg_net"]));
        assert_eq!(report["bootstrapImage"], BOOTSTRAP);
        assert!(report["installerFiles"].as_u64().unwrap() > 0);
        let mut archive = tar::Archive::new(Cursor::new(bytes));
        let mut entries = archive.entries().unwrap();
        let mut count = 0;
        for entry in &mut entries {
            let mut entry = entry.unwrap();
            let header = entry.header();
            assert!(header.entry_type().is_file());
            assert_eq!(header.uid().unwrap(), 0);
            assert_eq!(header.gid().unwrap(), 0);
            assert_eq!(header.mode().unwrap(), 0o644);
            let path = entry.path().unwrap().to_string_lossy().into_owned();
            assert!(path.starts_with("pg_net.") || path.starts_with("pg_net--"));
            let mut contents = Vec::new();
            entry.read_to_end(&mut contents).unwrap();
            let expected = &recovery["files"][&path];
            assert_eq!(contents.len() as u64, expected["bytes"].as_u64().unwrap());
            count += 1;
        }
        assert_eq!(count, report["installerFiles"].as_u64().unwrap() as usize);
    }

    #[test]
    fn rejects_runtime_catalog_substitution_and_invalid_extension_names() {
        let mut recovery = catalog();
        recovery["versions"]["pg_net"] = json!("0.0.0");
        assert!(archive(&BTreeMap::new(), &recovery).is_err());
        assert!(
            archive(
                &BTreeMap::from([("../pg_net".into(), "0.20.3".into())]),
                &catalog()
            )
            .is_err()
        );
    }
}
