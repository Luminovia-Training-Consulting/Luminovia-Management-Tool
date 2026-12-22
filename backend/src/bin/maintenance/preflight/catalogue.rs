//! Pinned PostgreSQL preflight query catalogue and bounded result validators.
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, OpenOptions},
    io::Read,
    os::unix::fs::OpenOptionsExt,
    path::Path,
};

const PLAN_PATH: &str = "deploy/hostinger/backups/database-queries.json";
const PLAN_SHA256: &str = "504bfdedcc30464ade763cb6e68768cdb36237bec30ccd08df810b806551f87f";
const MAX_PLAN_BYTES: u64 = 1024 * 1024;
const INVALID_PLAN: &str = "invalid_postgres_preflight_plan";
const UNREVIEWED_PLAN: &str = "unreviewed_postgres_preflight_plan";
const UNSAFE_PLAN: &str = "unsafe_postgres_preflight_plan";

pub(super) struct Plan {
    pub(super) version: String,
    pub(super) databases: String,
    pub(super) collations: String,
    pub(super) database_collations: String,
    pub(super) fingerprint: String,
}

fn digest(bytes: &[u8]) -> String {
    luminovia_backend::hex::encode_lower(&Sha256::digest(bytes))
}

pub(super) fn load(tree: &Path) -> Result<Plan, &'static str> {
    let path = tree.join(PLAN_PATH);
    let metadata = fs::symlink_metadata(&path).map_err(|_| INVALID_PLAN)?;
    if metadata.file_type().is_symlink()
        || !metadata.is_file()
        || path.canonicalize().map_err(|_| INVALID_PLAN)? != path
    {
        return Err(UNSAFE_PLAN);
    }
    let mut file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(&path)
        .map_err(|_| INVALID_PLAN)?;
    if !file.metadata().map_err(|_| INVALID_PLAN)?.is_file() {
        return Err(UNSAFE_PLAN);
    }
    let mut bytes = Vec::new();
    file.by_ref()
        .take(MAX_PLAN_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| INVALID_PLAN)?;
    if bytes.len() as u64 > MAX_PLAN_BYTES {
        return Err(UNREVIEWED_PLAN);
    }
    if digest(&bytes) != PLAN_SHA256 {
        return Err(UNREVIEWED_PLAN);
    }

    let document: Value = serde_json::from_slice(&bytes).map_err(|_| INVALID_PLAN)?;
    let object = document
        .get("preflight")
        .and_then(Value::as_object)
        .ok_or(INVALID_PLAN)?;
    let expected = [
        "version",
        "databases",
        "collations",
        "databaseCollations",
        "fingerprint",
    ];
    if object.len() != expected.len() {
        return Err(INVALID_PLAN);
    }
    let mut values = BTreeMap::new();
    for key in expected {
        let value = object
            .get(key)
            .and_then(Value::as_str)
            .filter(|value| !value.trim().is_empty())
            .ok_or(INVALID_PLAN)?;
        values.insert(key, value.to_owned());
    }
    Ok(Plan {
        version: values.remove("version").ok_or(INVALID_PLAN)?,
        databases: values.remove("databases").ok_or(INVALID_PLAN)?,
        collations: values.remove("collations").ok_or(INVALID_PLAN)?,
        database_collations: values.remove("databaseCollations").ok_or(INVALID_PLAN)?,
        fingerprint: values.remove("fingerprint").ok_or(INVALID_PLAN)?,
    })
}

fn record(raw: &str, keys: &[&str]) -> Result<Map<String, Value>, &'static str> {
    let value: Value =
        serde_json::from_str(raw).map_err(|_| "invalid_postgres_preflight_record")?;
    let object = value
        .as_object()
        .filter(|object| object.len() == keys.len())
        .ok_or("invalid_postgres_preflight_record")?;
    if keys.iter().any(|key| !object.contains_key(*key)) {
        return Err("invalid_postgres_preflight_record");
    }
    Ok(object.clone())
}

fn database_name(value: &str) -> bool {
    let bytes = value.as_bytes();
    (1..=63).contains(&bytes.len())
        && (bytes[0].is_ascii_alphabetic() || bytes[0] == b'_')
        && bytes[1..]
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
}

pub(super) fn names(raw: &str) -> Result<Vec<String>, &'static str> {
    let mut names = Vec::new();
    let mut seen = BTreeSet::new();
    for line in raw.lines() {
        let object = record(line, &["name"])?;
        let name = object
            .get("name")
            .and_then(Value::as_str)
            .filter(|name| database_name(name))
            .ok_or("unsupported_postgres_database_name")?;
        if !seen.insert(name.to_owned()) {
            return Err("unsupported_postgres_database_name");
        }
        names.push(name.to_owned());
    }
    if names.is_empty() {
        return Err("unsupported_postgres_database_name");
    }
    names.sort();
    Ok(names)
}

pub(super) fn collations(raw: &str) -> Result<(), &'static str> {
    for line in raw.lines() {
        let object = record(line, &["stored", "actual"])?;
        let stored = object
            .get("stored")
            .and_then(Value::as_str)
            .ok_or("postgres_collation_migration_requires_review")?;
        if object.get("actual").and_then(Value::as_str) != Some(stored) {
            return Err("postgres_collation_migration_requires_review");
        }
    }
    Ok(())
}

pub(super) fn witness(
    image: &str,
    baseline: &BTreeMap<String, String>,
) -> Result<Value, &'static str> {
    let canonical = serde_json::to_vec(baseline).map_err(|_| "baseline_serialization_failed")?;
    Ok(json!({
        "status": "passed",
        "candidateImage": image,
        "major": 17,
        "databasesChecked": baseline.len(),
        "baselineDigest": digest(&canonical),
        "dataAndPermissionsExact": true,
        "network": "none",
        "sourceClusterNeverMounted": true,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn database_inventory_is_exact_safe_unique_and_sorted() {
        assert_eq!(
            names("{\"name\":\"postgres\"}\n{\"name\":\"_supabase\"}").unwrap(),
            ["_supabase", "postgres"]
        );
        for invalid in [
            "",
            "null",
            "{}",
            "{\"name\":\"host=foo\"}",
            "{\"name\":\"postgres\"}\n{\"name\":\"postgres\"}",
            "{\"name\":\"a\",\"other\":1}",
        ] {
            assert!(names(invalid).is_err(), "{invalid}");
        }
        assert!(names(&format!("{{\"name\":\"{}\"}}", "a".repeat(64))).is_err());
    }

    #[test]
    fn collation_rows_fail_closed_on_null_or_changed_versions() {
        assert!(collations("").is_ok());
        assert!(collations("{\"stored\":\"v1\",\"actual\":\"v1\"}").is_ok());
        for invalid in [
            "{\"stored\":null,\"actual\":null}",
            "{\"stored\":\"x\"}",
            "invalid",
            "{\"stored\":\"x\",\"actual\":\"y\"}",
        ] {
            assert!(collations(invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn loader_rejects_modified_and_linked_catalogues_before_parsing() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join(PLAN_PATH);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"{}").unwrap();
        assert_eq!(load(root.path()).err(), Some(UNREVIEWED_PLAN));

        let link_target = root.path().join("catalogue-target.json");
        std::fs::write(&link_target, b"{}").unwrap();
        std::fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink(&link_target, &path).unwrap();
        assert_eq!(load(root.path()).err(), Some(UNSAFE_PLAN));
    }

    #[test]
    fn witness_hashes_canonically_ordered_baseline() {
        let baseline = BTreeMap::from([
            ("postgres".to_owned(), "a".repeat(64)),
            ("academy".to_owned(), "b".repeat(64)),
        ]);
        let proof = witness("supabase/postgres:17.12@sha256:abc", &baseline).unwrap();
        let expected = digest(
            br#"{"academy":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb","postgres":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}"#,
        );
        assert_eq!(proof["baselineDigest"], expected);
        assert_eq!(proof["databasesChecked"], 2);
        assert_eq!(proof["network"], "none");
        assert_eq!(proof["sourceClusterNeverMounted"], true);
    }
}
