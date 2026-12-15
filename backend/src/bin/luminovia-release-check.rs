//! Offline, bounded validation of a CMS release manifest, archive digest, or imported migration
//! history snapshot from standard input. Migration snapshots use a deterministic 8 MiB UTF-8 JSON
//! input bound and serde_json parsing, which rejects invalid UTF-8 and malformed JSON Unicode.
//! Archive integrity verification hashes the original compressed bytes. The Linux installed mode
//! reads local release evidence while holding the updater lock. All modes run offline.

use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io::{self, Read};
use std::process::ExitCode;

#[path = "release_check/installed.rs"]
mod installed_release;
#[path = "release_check/public_build.rs"]
mod public_build;

const MAX_INPUT: usize = 8 * 1024 * 1024;
const MAX_ARCHIVE: u64 = 64 * 1024 * 1024;
const MAX_FILE: u64 = 64 * 1024 * 1024;
const MAX_TOTAL: u64 = 512 * 1024 * 1024;
const MAX_PATH: usize = 250;
const REPOSITORY: &str = "Luminovia-Training-Consulting/Luminovia-Management-Tool";
const BRANCH: &str = "main";
#[path = "common/storage_pin.rs"]
mod storage_pin;
use storage_pin::{PREFIX_COUNT, PREFIX_HASH, PREFIX_THROUGH};
// The CLI owns its input budget (the Python API receives an already-parsed value).
// serde_json also requires valid Unicode and integer JSON numbers; Python's `str`/equality
// coercions can accept some non-string fields and values such as 1.0 where this cannot.
type Check<T> = Result<T, &'static str>;

fn object(v: &Value) -> Option<&serde_json::Map<String, Value>> {
    v.as_object()
}
fn str_field<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key)?.as_str()
}
fn is_hex(s: &str, n: usize) -> bool {
    s.len() == n
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn is_hash(v: Option<&Value>) -> bool {
    v.and_then(Value::as_str).is_some_and(|s| is_hex(s, 64))
}
fn is_sha(v: Option<&Value>) -> bool {
    v.and_then(Value::as_str).is_some_and(|s| is_hex(s, 40))
}
fn is_image(s: &str) -> bool {
    let Some((repo, digest)) = s.split_once("@sha256:") else {
        return false;
    };
    if !is_hex(digest, 64) || repo.is_empty() || !repo.is_ascii() {
        return false;
    }
    let (name, tag) = match repo.rsplit_once(':') {
        Some((name, tag)) => (name, Some(tag)),
        None => (repo, None),
    };
    let bytes = name.as_bytes();
    if bytes.is_empty() {
        return false;
    }
    if bytes
        .iter()
        .any(|b| !(b.is_ascii_alphanumeric() || b"./_-".contains(b)))
    {
        return false;
    }
    tag.is_none_or(|tag| {
        !tag.is_empty()
            && tag
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    })
}
fn allowed_path(name: &str) -> bool {
    // UTF-16 length is always at least the Unicode scalar count, so it
    // enforces both path-length bounds in one traversal.
    if name.is_empty()
        || name.encode_utf16().count() > MAX_PATH
        || name.contains(['\\', '\0'])
    {
        return false;
    }
    if name.starts_with('/') || name.split('/').any(|p| matches!(p, "" | "." | "..")) {
        return false;
    }
    let parts: Vec<&str> = name.split('/').collect();
    if parts
        .iter()
        .any(|p| matches!(*p, "private" | ".local" | ".git" | "node_modules"))
    {
        return false;
    }
    if name.starts_with("site/") {
        if parts.iter().any(|p| p.starts_with(".env")) {
            return false;
        }
        return true;
    }
    if parts
        .iter()
        .any(|p| p.starts_with(".env") && *p != ".env.example")
    {
        return false;
    }
    name == "scripts/mail-relay.py"
        || name.starts_with("supabase/functions/")
        || name.starts_with("supabase/migrations/")
        || name.starts_with("deploy/hostinger/")
}
fn err<T>(reason: &'static str) -> Check<T> {
    Err(reason)
}

fn validate_manifest(v: &Value) -> Check<()> {
    let Some(root) = object(v) else {
        return err("invalid_release_manifest");
    };
    if root.get("schemaVersion").and_then(Value::as_u64) != Some(1) {
        return err("invalid_release_manifest");
    }
    if str_field(v, "repository") != Some(REPOSITORY) || str_field(v, "branch") != Some(BRANCH) {
        return err("wrong_release_repository_or_branch");
    }
    if !is_sha(v.get("commit")) || !is_hash(v.get("archiveSha256")) {
        return err("invalid_release_identity");
    }
    let Some(files) = v.get("files").and_then(Value::as_array) else {
        return err("invalid_release_file_list");
    };
    if files.is_empty() || files.len() > 4096 {
        return err("invalid_release_file_list");
    }
    let mut by_path = std::collections::BTreeMap::<&str, (&Value, u64)>::new();
    let mut total = 0u64;
    for item in files {
        if object(item).is_none() || !str_field(item, "path").is_some_and(allowed_path) {
            return err("unsafe_release_path");
        }
        let name = str_field(item, "path").unwrap();
        let size = item.get("size").and_then(Value::as_u64);
        if by_path.contains_key(name) || size.is_none_or(|n| n > MAX_FILE) {
            return err("invalid_release_file_size_or_duplicate");
        }
        let size = size.unwrap();
        if !is_hash(item.get("sha256")) {
            return err("invalid_release_file_hash");
        }
        total = total.saturating_add(size);
        by_path.insert(name, (item, size));
    }
    if total > MAX_TOTAL || !by_path.contains_key("site/index.html") {
        return err("invalid_release_total_size_or_entrypoint");
    }
    for required in [
        "deploy/hostinger/compose.yml",
        "deploy/hostinger/selfhost/compose.yml",
        "deploy/hostinger/Caddyfile",
    ] {
        if !by_path.contains_key(required) {
            return err("missing_runtime_configuration");
        }
    }
    let runtime = v.get("runtime");
    if !runtime.is_some_and(|r| {
        object(r).is_some() && r.get("postgresMajor").and_then(Value::as_u64) == Some(17)
    }) {
        return err("postgres_major_requires_manual_migration");
    }
    let Some(images) = runtime
        .and_then(|r| r.get("images"))
        .and_then(Value::as_array)
    else {
        return err("missing_reviewed_image_inventory");
    };
    if images.is_empty() {
        return err("missing_reviewed_image_inventory");
    }
    let mut seen = std::collections::BTreeSet::new();
    for item in images {
        let Some(service) = str_field(item, "service") else {
            return err("invalid_image_inventory");
        };
        if service.is_empty()
            || !service.bytes().enumerate().all(|(i, b)| {
                if i == 0 {
                    b.is_ascii_lowercase()
                } else {
                    b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'
                }
            })
        {
            return err("invalid_image_inventory");
        }
        if service == "clamav" {
            return err("retired_runtime_service");
        }
        if !seen.insert(service) || !str_field(item, "image").is_some_and(is_image) {
            return err("unpinned_or_duplicate_runtime_image");
        }
    }
    if !v
        .get("publicBuild")
        .is_some_and(|b| object(b).is_some() && is_hash(b.get("publishableKeySha256")))
    {
        return err("missing_public_build_identity");
    }
    let Some(migrations) = v.get("migrations").and_then(Value::as_array) else {
        return err("missing_migration_inventory");
    };
    let mut versions = std::collections::BTreeSet::<&str>::new();
    let mut migration_paths = std::collections::BTreeSet::<&str>::new();
    for migration in migrations {
        let Some(version) = str_field(migration, "version") else {
            return err("invalid_migration_inventory");
        };
        if version.len() != 14 || !version.bytes().all(|b| b.is_ascii_digit()) {
            return err("invalid_migration_inventory");
        }
        let Some(path) = str_field(migration, "path") else {
            return err("invalid_migration_inventory");
        };
        let prefix = "supabase/migrations/";
        let valid = path.strip_prefix(prefix).is_some_and(|tail| {
            let bytes = tail.as_bytes();
            bytes.len() > 19
                && bytes[..14].iter().all(u8::is_ascii_digit)
                && bytes[14] == b'_'
                && tail.ends_with(".sql")
                && bytes[15..bytes.len() - 4]
                    .iter()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'_')
        });
        if !by_path.contains_key(path) || !valid {
            return err("invalid_migration_inventory");
        }
        if path.get(prefix.len()..prefix.len() + 14) != Some(version) || !versions.insert(version) {
            return err("duplicate_or_mismatched_migration");
        }
        if str_field(migration, "sha256") != str_field(by_path[path].0, "sha256") {
            return err("mismatched_migration_hash");
        }
        migration_paths.insert(path);
    }
    if let Some(installed) = v.get("installedMigrationPrefix") {
        let valid = installed.as_object().is_some_and(|fields| {
            fields.len() == 3
                && fields.get("count").and_then(Value::as_u64) == Some(PREFIX_COUNT)
                && fields.get("through").and_then(Value::as_str) == Some(PREFIX_THROUGH)
                && fields.get("sha256").and_then(Value::as_str) == Some(PREFIX_HASH)
        });
        if !valid || versions.iter().any(|version| *version <= PREFIX_THROUGH) {
            return err("invalid_installed_migration_prefix");
        }
    }
    let expected: std::collections::BTreeSet<&str> = by_path
        .keys()
        .filter(|p| p.starts_with("supabase/migrations/"))
        .copied()
        .collect();
    if expected != migration_paths {
        return err("incomplete_migration_inventory");
    }
    Ok(())
}

fn validate_archive<R: Read>(mut reader: R, expected: &str) -> Check<()> {
    let mut digest = Sha256::new();
    let mut buffer = [0u8; 8192];
    let mut size = 0u64;
    loop {
        // Never consume more than the archive allowance plus one byte. That
        // final byte distinguishes an oversized archive without buffering it.
        let remaining = MAX_ARCHIVE + 1 - size;
        let limit = buffer.len().min(remaining as usize);
        let count = match reader.read(&mut buffer[..limit]) {
            Ok(0) => break,
            Ok(count) => count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return err("archive_hash_or_size_mismatch"),
        };
        size += count as u64;
        if size > MAX_ARCHIVE {
            return err("archive_hash_or_size_mismatch");
        }
        digest.update(&buffer[..count]);
    }
    if format!("{:x}", digest.finalize()) != expected {
        return err("archive_hash_or_size_mismatch");
    }
    Ok(())
}

fn run_with_args<R: Read>(args: &[std::ffi::OsString], reader: R) -> Check<()> {
    if args.is_empty() {
        return run_manifest(reader);
    }
    if args.len() == 1 && args[0] == "--migration-ledger" {
        return run_migration_ledger(reader);
    }
    if args.len() == 1 && args[0] == "--verify-public-build" {
        return public_build::run(reader);
    }
    if args.len() != 2 || args[0] != "--archive-sha256" {
        return err(
            "usage: luminovia-release-check [--archive-sha256 <64-lowercase-hex> | --migration-ledger | --verify-public-build | --installed --root ABSOLUTE_PATH]",
        );
    }
    let Some(expected) = args[1].to_str() else {
        return err("invalid archive SHA-256 argument: expected 64 lowercase hex characters");
    };
    if !is_hex(expected, 64) {
        return err("invalid archive SHA-256 argument: expected 64 lowercase hex characters");
    }
    validate_archive(reader, expected)
}

fn run_migration_ledger<R: Read>(reader: R) -> Check<()> {
    let mut bytes = Vec::new();
    reader
        .take((MAX_INPUT + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| "invalid_reviewed_plan_history_input")?;
    if bytes.len() > MAX_INPUT {
        return err("invalid_reviewed_plan_history_input");
    }
    let value: Value =
        serde_json::from_slice(&bytes).map_err(|_| "invalid_reviewed_plan_history_input")?;
    let result = migration_ledger(&value)?;
    println!("{result}");
    Ok(())
}

fn migration_ledger(value: &Value) -> Check<Value> {
    let Some(rows) = value.as_array() else {
        return err("invalid_reviewed_plan_history_input");
    };
    if rows.is_empty() || rows.len() > 4096 {
        return err("invalid_reviewed_plan_history_input");
    }
    let mut history = std::collections::BTreeMap::<&str, &str>::new();
    for row in rows {
        let Some(fields) = row.as_object() else {
            return err("invalid_reviewed_plan_history_input");
        };
        if fields.len() != 2 {
            return err("invalid_reviewed_plan_history_input");
        }
        let (Some(version), Some(source)) = (
            row.get("version").and_then(Value::as_str),
            row.get("source").and_then(Value::as_str),
        ) else {
            return err("invalid_reviewed_plan_history_input");
        };
        if version.len() != 14
            || !version.bytes().all(|b| b.is_ascii_digit())
            || history.insert(version, source).is_some()
        {
            return err("invalid_reviewed_plan_history_input");
        }
    }
    let inventory: Vec<Value> = history
        .iter()
        .map(|(version, source)| {
            serde_json::json!({
                "sha256": format!("{:x}", Sha256::digest(source.as_bytes())),
                "version": version
            })
        })
        .collect();
    let canonical =
        serde_json::to_vec(&inventory).map_err(|_| "invalid_reviewed_plan_history_input")?;
    let digest = format!("{:x}", Sha256::digest(canonical));
    let through = history.keys().next_back().copied().unwrap_or("");
    Ok(serde_json::json!({"count": history.len(), "through": through, "sha256": digest}))
}

fn run_manifest<R: Read>(reader: R) -> Check<()> {
    let mut bytes = Vec::new();
    // Bound stdin before parsing to cap memory and parser work for this offline probe.
    reader
        .take((MAX_INPUT + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| "invalid_release_manifest")?;
    if bytes.len() > MAX_INPUT {
        return err("invalid_release_manifest");
    }
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| "invalid_release_manifest")?;
    validate_manifest(&value)
}
fn main() -> ExitCode {
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    if let Some(result) = installed_release::dispatch(&args) {
        return match result {
            Ok(value) => {
                println!("{value}");
                ExitCode::SUCCESS
            }
            Err(reason) => {
                println!(
                    "{}",
                    serde_json::json!({"status":"failed","failureCode":reason})
                );
                ExitCode::FAILURE
            }
        };
    }
    match run_with_args(&args, io::stdin().lock()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(reason) => {
            eprintln!("{reason}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::Cursor;

    struct SyntheticReader {
        remaining: u64,
        byte: u8,
        interrupted: bool,
        fail_after: Option<u64>,
        read: u64,
    }

    impl Read for SyntheticReader {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            if self.interrupted {
                self.interrupted = false;
                return Err(io::ErrorKind::Interrupted.into());
            }
            if self.fail_after.is_some_and(|limit| self.read >= limit) {
                return Err(io::ErrorKind::Other.into());
            }
            if self.remaining == 0 {
                return Ok(0);
            }
            let mut count = out.len().min(self.remaining as usize);
            if let Some(limit) = self.fail_after {
                count = count.min((limit - self.read) as usize);
            }
            out[..count].fill(self.byte);
            self.remaining -= count as u64;
            self.read += count as u64;
            Ok(count)
        }
    }

    fn synthetic(size: u64, byte: u8) -> SyntheticReader {
        SyntheticReader {
            remaining: size,
            byte,
            interrupted: false,
            fail_after: None,
            read: 0,
        }
    }

    fn repeated_sha256(byte: u8, size: usize) -> String {
        let mut digest = Sha256::new();
        let block = [byte; 8192];
        let mut remaining = size;
        while remaining > 0 {
            let count = remaining.min(block.len());
            digest.update(&block[..count]);
            remaining -= count;
        }
        format!("{:x}", digest.finalize())
    }
    fn fixture() -> Value {
        let files = json!([
            {"path":"site/index.html","size":0,"sha256":"e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"},
            {"path":"deploy/hostinger/compose.yml","size":0,"sha256":"e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"},
            {"path":"deploy/hostinger/selfhost/compose.yml","size":0,"sha256":"e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"},
            {"path":"deploy/hostinger/Caddyfile","size":0,"sha256":"e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"}
        ]);
        json!({"schemaVersion":1,"repository":REPOSITORY,"branch":"main","commit":"a".repeat(40),"archiveSha256":"b".repeat(64),"files":files,"migrations":[],"runtime":{"postgresMajor":17,"images":[{"service":"db","image":format!("supabase/postgres:17.1@sha256:{}","c".repeat(64))}]},"publicBuild":{"publishableKeySha256":"d".repeat(64)}})
    }
    fn add_migration(v: &mut Value, version: &str, hash: &str) {
        let path = format!("supabase/migrations/{version}_fictional_example.sql");
        v["files"].as_array_mut().unwrap().push(json!({
            "path":path,"size":0,"sha256":hash
        }));
        v["migrations"].as_array_mut().unwrap().push(json!({
            "version":version,"path":path,"sha256":hash
        }));
    }
    #[test]
    fn minimal_manifest_and_unicode_boundary() {
        assert!(validate_manifest(&fixture()).is_ok());
        let path = format!("site/{}😀", "a".repeat(MAX_PATH - 7));
        assert!(allowed_path(&path));
        assert!(!allowed_path(&(path + "a")));
    }
    #[test]
    fn duplicate_and_file_limits() {
        let mut v = fixture();
        let f = v["files"][0].clone();
        v["files"].as_array_mut().unwrap().push(f);
        assert_eq!(
            validate_manifest(&v),
            Err("invalid_release_file_size_or_duplicate")
        );
        let mut v = fixture();
        v["files"][0]["size"] = json!(MAX_FILE + 1);
        assert_eq!(
            validate_manifest(&v),
            Err("invalid_release_file_size_or_duplicate")
        );
    }
    #[test]
    fn schema_contract_and_prefix() {
        let mut v = fixture();
        v["schemaVersion"] = json!(2);
        assert_eq!(validate_manifest(&v), Err("invalid_release_manifest"));
        let mut v = fixture();
        v["installedMigrationPrefix"] =
            json!({"count":784,"through":PREFIX_THROUGH,"sha256":PREFIX_HASH});
        assert!(validate_manifest(&v).is_ok());
        v["installedMigrationPrefix"]["extra"] = json!(true);
        assert_eq!(
            validate_manifest(&v),
            Err("invalid_installed_migration_prefix")
        );
    }
    #[test]
    fn ascii_path_pin_rules() {
        for p in [
            "site/../x",
            "site/a\\b",
            "site/.env",
            "site/.env.example",
            "site/.env.production",
            "site/nested/.env.example",
            "site/private/a",
            "site//a",
        ] {
            assert!(!allowed_path(p), "{p}");
        }
        assert!(allowed_path("site/example.env"));
        assert!(allowed_path("deploy/hostinger/.env.example"));
        assert!(is_image(&format!(
            "repo/name:tag@sha256:{}",
            "e".repeat(64)
        )));
        assert!(is_image(&format!("/repo/name@sha256:{}", "e".repeat(64))));
        assert!(!is_image(&format!(
            "repo/name:tag@sha256:{}",
            "E".repeat(64)
        )));
    }
    #[test]
    fn error_precedence() {
        let mut v = fixture();
        v["repository"] = json!("other");
        v["commit"] = json!("bad");
        assert_eq!(
            validate_manifest(&v),
            Err("wrong_release_repository_or_branch")
        );
        let mut v = fixture();
        v["files"][0]["path"] = json!("site/../x");
        v["files"][0]["size"] = json!(-1);
        assert_eq!(validate_manifest(&v), Err("unsafe_release_path"));
    }
    #[test]
    fn migration_hash_inventory_and_prefix_rules() {
        let hash = "e".repeat(64);
        let version = "20261213170000";
        let mut valid = fixture();
        add_migration(&mut valid, version, &hash);
        assert!(validate_manifest(&valid).is_ok());

        let mut wrong_hash = valid.clone();
        wrong_hash["migrations"][0]["sha256"] = json!("f".repeat(64));
        assert_eq!(
            validate_manifest(&wrong_hash),
            Err("mismatched_migration_hash")
        );

        let mut mismatched_version = valid.clone();
        mismatched_version["migrations"][0]["version"] = json!("20261213170001");
        assert_eq!(
            validate_manifest(&mismatched_version),
            Err("duplicate_or_mismatched_migration")
        );

        let mut below_prefix = fixture();
        add_migration(&mut below_prefix, "20261213160000", &hash);
        below_prefix["installedMigrationPrefix"] = json!({
            "count":PREFIX_COUNT,"through":PREFIX_THROUGH,"sha256":PREFIX_HASH
        });
        assert_eq!(
            validate_manifest(&below_prefix),
            Err("invalid_installed_migration_prefix")
        );

        let mut incomplete = fixture();
        incomplete["files"].as_array_mut().unwrap().push(json!({
            "path":"supabase/migrations/20261213170000_unlisted.sql",
            "size":0,"sha256":hash
        }));
        assert_eq!(
            validate_manifest(&incomplete),
            Err("incomplete_migration_inventory")
        );

        // Prefix validation precedes the final completeness comparison.
        let mut precedence = below_prefix;
        precedence["files"].as_array_mut().unwrap().push(json!({
            "path":"supabase/migrations/20261213170001_unlisted.sql",
            "size":0,"sha256":hash
        }));
        assert_eq!(
            validate_manifest(&precedence),
            Err("invalid_installed_migration_prefix")
        );
    }

    #[test]
    fn archive_sha256_mode_checks_digest_size_and_read_errors() {
        let payload = b"reviewed release archive";
        let digest = format!("{:x}", Sha256::digest(payload));
        assert!(
            run_with_args(
                &["--archive-sha256".into(), digest.clone().into()],
                Cursor::new(payload)
            )
            .is_ok()
        );
        assert_eq!(
            run_with_args(
                &["--archive-sha256".into(), "0".repeat(64).into()],
                Cursor::new(payload)
            ),
            Err("archive_hash_or_size_mismatch")
        );

        let max = MAX_ARCHIVE as usize;
        let exact_digest = repeated_sha256(b'x', max);
        assert!(validate_archive(synthetic(MAX_ARCHIVE, b'x'), &exact_digest).is_ok());
        let mut oversized = synthetic(MAX_ARCHIVE + 1, b'x');
        assert_eq!(
            validate_archive(&mut oversized, &exact_digest),
            Err("archive_hash_or_size_mismatch")
        );
        assert_eq!(oversized.read, MAX_ARCHIVE + 1);

        let mut failed = synthetic(10, b'x');
        failed.fail_after = Some(5);
        assert_eq!(
            validate_archive(failed, &repeated_sha256(b'x', 10)),
            Err("archive_hash_or_size_mismatch")
        );

        let mut interrupted = synthetic(payload.len() as u64, b'x');
        interrupted.interrupted = true;
        assert_eq!(
            validate_archive(interrupted, &repeated_sha256(b'x', payload.len())),
            Ok(())
        );
    }

    #[test]
    fn migration_ledger_matches_sorted_canonical_inventory_and_preserves_source_bytes() {
        let value: Value = serde_json::from_str(
            r#"[{"version":"20261214120001","source":"SELECT 2;"},{"version":"20261214120000","source":"SELECT 1;\r\n-- ä\n"}]"#,
        )
        .unwrap();
        let result = migration_ledger(&value).unwrap();
        assert_eq!(result["count"], 2);
        assert_eq!(result["through"], "20261214120001");
        assert_eq!(
            result["sha256"],
            "88c7b525b4632043f8daf3dbb8bc72786d15dd7278fb1049c8498d1e2bc88f3b"
        );
        assert!(
            run_with_args(
                &["--migration-ledger".into()],
                Cursor::new(serde_json::to_vec(&value).unwrap())
            )
            .is_ok()
        );
    }

    #[test]
    fn migration_ledger_rejects_invalid_snapshots_with_import_reason() {
        for bytes in [
            b"".as_slice(),
            b"{}",
            b"[]",
            b"[{\"version\":\"20261214120000\",\"source\":1}]",
            b"[{\"version\":\"2026121412000x\",\"source\":\"x\"}]",
            b"[{\"version\":\"20261214120000\",\"source\":\"x\",\"extra\":1}]",
            b"[{\"version\":\"20261214120000\",\"src\":\"x\"}]",
            b"[{\"version\":\"20261214120000\",\"source\":\"x\"},{\"version\":\"20261214120000\",\"source\":\"y\"}]",
            b"[{\"version\":\"20261214120000\",\"source\":\"x\"},]",
        ] {
            assert_eq!(
                run_with_args(&["--migration-ledger".into()], Cursor::new(bytes)),
                Err("invalid_reviewed_plan_history_input")
            );
        }
        let invalid_utf8 = [b'[', 0xff, b']'];
        assert_eq!(
            run_with_args(&["--migration-ledger".into()], Cursor::new(invalid_utf8)),
            Err("invalid_reviewed_plan_history_input")
        );
        let too_many =
            serde_json::Value::Array(vec![json!({"version":"20261214120000","source":"x"}); 4097]);
        assert_eq!(
            migration_ledger(&too_many),
            Err("invalid_reviewed_plan_history_input")
        );
    }

    #[test]
    fn argument_errors_and_manifest_mode_remain_stable() {
        assert_eq!(
            run_with_args(&["--other".into()], Cursor::new(b"")),
            Err(
                "usage: luminovia-release-check [--archive-sha256 <64-lowercase-hex> | --migration-ledger | --verify-public-build | --installed --root ABSOLUTE_PATH]"
            )
        );
        assert_eq!(
            run_with_args(
                &["--archive-sha256".into(), "A".repeat(64).into()],
                Cursor::new(b""),
            ),
            Err("invalid archive SHA-256 argument: expected 64 lowercase hex characters")
        );
        assert_eq!(
            run_with_args(&[], Cursor::new(b"{}")),
            Err("invalid_release_manifest")
        );
        assert!(run_with_args(&[], Cursor::new(serde_json::to_vec(&fixture()).unwrap())).is_ok());

        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStringExt;
            let invalid = std::ffi::OsString::from_vec(vec![0xff]);
            assert_eq!(
                run_with_args(&["--archive-sha256".into(), invalid], Cursor::new(b"")),
                Err("invalid archive SHA-256 argument: expected 64 lowercase hex characters")
            );
        }
    }
}
