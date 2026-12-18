//! PostgreSQL image witness, restored migration journal, and credential verification.
use super::backup::{CommandOptions, StartedCommand, collect_command, start_command};
use luminovia_backend::hex::{is_lower_hex, sha256_hex};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    pin::Pin,
    time::Duration,
};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, BufReader};

const SOURCE_PREFIX: &str = "opt/luminovia-portal/source/";
const PROOF_REL_PATH: &str = "deploy/hostinger/selfhost/postgres-candidate-proof.json";
const MAX_PROOF_BYTES: usize = 1024 * 1024;
const MAX_JOURNAL_BYTES: usize = 80 * 1024 * 1024;
const MAX_INVENTORY_ROWS: usize = 10_000;

/// Exact streaming query emitted by `migration-history restore-query journal`.
pub(crate) const JOURNAL_STREAM_SQL: &str = "SELECT pg_catalog.row_to_json(\"record\") FROM (SELECT \"version\", \"statements\" FROM \"supabase_migrations\".\"schema_migrations\" ORDER BY \"version\" ASC) AS \"record\";\n";

pub(crate) struct ReadOnlyStream {
    reader: Option<Pin<Box<dyn AsyncRead + Send + Unpin>>>,
    process: Option<StartedCommand>,
}

impl ReadOnlyStream {
    pub(crate) fn from_command(mut started: StartedCommand) -> Result<Self, String> {
        let stdout = started
            .take_stdout()
            .ok_or_else(|| "Backup/restore command could not start.".to_string())?;
        Ok(Self {
            reader: Some(Box::pin(stdout)),
            process: Some(started),
        })
    }

    #[allow(dead_code)]
    pub(crate) fn from_reader<R: AsyncRead + Send + Unpin + 'static>(reader: R) -> Self {
        Self {
            reader: Some(Box::pin(reader)),
            process: None,
        }
    }

    pub(crate) fn reader_mut(&mut self) -> Option<&mut Pin<Box<dyn AsyncRead + Send + Unpin>>> {
        self.reader.as_mut()
    }

    pub(crate) async fn finish(mut self) -> Result<(), String> {
        drop(self.reader.take());
        if let Some(process) = self.process.take() {
            process.wait().await?;
        }
        Ok(())
    }

    pub(crate) async fn abort(mut self) {
        drop(self.reader.take());
        if let Some(mut process) = self.process.take() {
            process.kill();
            let _ = process.wait().await;
        }
    }
}

pub(crate) trait ReadOnlyDatabase {
    fn read_only_stream(
        &self,
        sql: &str,
    ) -> impl std::future::Future<Output = Result<ReadOnlyStream, String>>;
}

fn is_postgres_17_immutable_image(image: &str) -> bool {
    let Some((tag, digest)) = image
        .strip_prefix("supabase/postgres:")
        .and_then(|rest| rest.split_once('@'))
    else {
        return false;
    };
    let mut parts = tag.split('.');
    parts.next() == Some("17")
        && (0..3).all(|_| {
            parts
                .next()
                .is_some_and(|seg| !seg.is_empty() && seg.bytes().all(|b| b.is_ascii_digit()))
        })
        && parts.next().is_none()
        && digest
            .strip_prefix("sha256:")
            .is_some_and(|hex| is_lower_hex(hex, 64))
}

fn parse_migration_version_prefix(path: &str) -> Option<&str> {
    let filename = path.strip_prefix("supabase/migrations/")?;
    let stem = filename.strip_suffix(".sql")?;
    if stem.len() < 16 {
        return None;
    }
    let (version, rest) = stem.split_at(14);
    let name = rest.strip_prefix('_')?;
    if version.bytes().all(|b| b.is_ascii_digit())
        && !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    {
        Some(version)
    } else {
        None
    }
}

pub(crate) fn valid_inventory_rows(rows: &[Value]) -> bool {
    if rows.is_empty() || rows.len() > MAX_INVENTORY_ROWS {
        return false;
    }
    let mut previous = "";
    for entry in rows {
        let Some(obj) = entry.as_object() else {
            return false;
        };
        if obj.len() != 2 {
            return false;
        }
        let Some(version) = entry
            .get("path")
            .and_then(Value::as_str)
            .and_then(parse_migration_version_prefix)
        else {
            return false;
        };
        if version <= previous {
            return false;
        }
        let Some(hash) = entry.get("sha256").and_then(Value::as_str) else {
            return false;
        };
        if !is_lower_hex(hash, 64) {
            return false;
        }
        previous = version;
    }
    true
}

/// Extract compact JSON bytes for the top-level `"migrationInventory"` array in `proof_text`
/// while preserving object key insertion order for historical wire-hash compatibility.
fn extract_migration_inventory_wire(proof_text: &str) -> Option<String> {
    let bytes = proof_text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    if bytes.get(i) != Some(&b'{') {
        return None;
    }
    i += 1;
    let mut depth = 1usize;
    let mut in_string = false;
    let mut escaped = false;
    let mut key_start: Option<usize> = None;
    let mut expecting_key_or_end = true;

    while i < bytes.len() {
        let b = bytes[i];
        if in_string {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_string = false;
                if depth == 1 && expecting_key_or_end {
                    let start = key_start.take()?;
                    let key_slice = &proof_text[start..i];
                    if key_slice == "migrationInventory" {
                        let mut j = i + 1;
                        while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                            j += 1;
                        }
                        if bytes.get(j) == Some(&b':') {
                            j += 1;
                            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                                j += 1;
                            }
                            if bytes.get(j) == Some(&b'[') {
                                return extract_compact_json_array(&proof_text[j..]);
                            }
                        }
                    }
                    expecting_key_or_end = false;
                }
            }
            i += 1;
            continue;
        }

        match b {
            b'"' => {
                in_string = true;
                if depth == 1 && expecting_key_or_end {
                    key_start = Some(i + 1);
                }
            }
            b'{' | b'[' => {
                depth += 1;
            }
            b'}' | b']' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return None;
                }
            }
            b',' if depth == 1 => {
                expecting_key_or_end = true;
            }
            _ => {}
        }
        i += 1;
    }
    None
}

fn extract_compact_json_array(slice: &str) -> Option<String> {
    let bytes = slice.as_bytes();
    if bytes.first() != Some(&b'[') {
        return None;
    }
    let mut out = String::with_capacity(slice.len().min(4096));
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    let mut idx = 0usize;

    while idx < bytes.len() {
        let b = bytes[idx];
        if in_string {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_string = false;
            }
            let ch = slice[idx..].chars().next()?;
            out.push(ch);
            idx += ch.len_utf8();
            continue;
        }

        match b {
            b'"' => {
                in_string = true;
                out.push('"');
                idx += 1;
            }
            b'[' | b'{' => {
                depth += 1;
                out.push(b as char);
                idx += 1;
            }
            b']' | b'}' => {
                depth = depth.checked_sub(1)?;
                out.push(b as char);
                idx += 1;
                if depth == 0 {
                    return Some(out);
                }
            }
            b' ' | b'\t' | b'\r' | b'\n' => {
                idx += 1;
            }
            _ => {
                let ch = slice[idx..].chars().next()?;
                out.push(ch);
                idx += ch.len_utf8();
            }
        }
    }
    None
}

fn validate_proof_document(proof: &Value, wire: &str) -> Option<()> {
    if proof.get("schemaVersion").and_then(Value::as_u64) != Some(1)
        || proof.get("postgresMajor").and_then(Value::as_u64) != Some(17)
        || proof
            .get("requiresLiveDataPreflight")
            .and_then(Value::as_bool)
            != Some(true)
        || !proof
            .get("sourceCommit")
            .and_then(Value::as_str)
            .is_some_and(|s| is_lower_hex(s, 40))
        || !proof
            .get("migrationInventorySha256")
            .and_then(Value::as_str)
            .is_some_and(|s| is_lower_hex(s, 64))
    {
        return None;
    }

    let source_image = proof.get("sourceImage").and_then(Value::as_str)?;
    let target_image = proof.get("targetImage").and_then(Value::as_str)?;
    if !is_postgres_17_immutable_image(source_image)
        || !is_postgres_17_immutable_image(target_image)
        || source_image == target_image
    {
        return None;
    }

    let validation = proof.get("validation")?;
    if validation.get("kind").and_then(Value::as_str) != Some("isolated-selfhost-upgrade-fixture") {
        return None;
    }
    for key in [
        "passed",
        "migrationSourcesExact",
        "existingCredentialsAndFileExact",
        "roleAndMembershipExact",
    ] {
        if validation.get(key).and_then(Value::as_bool) != Some(true) {
            return None;
        }
    }

    let rows = proof.get("migrationInventory").and_then(Value::as_array)?;
    if !valid_inventory_rows(rows) {
        return None;
    }
    if proof
        .get("migrationInventorySha256")
        .and_then(Value::as_str)
        != Some(sha256_hex(wire.as_bytes()).as_str())
    {
        return None;
    }
    let canonical = serde_json::to_string(rows).ok()?;
    if canonical != wire
        && (canonical.len() != wire.len()
            || serde_json::from_str::<Vec<Value>>(wire).as_ref().ok() != Some(rows))
    {
        return None;
    }
    Some(())
}

/// Validate a non-default PostgreSQL recovery image against the encrypted catalog witness.
pub(crate) fn validate_recovery_image_witness(
    image: &str,
    catalog: &Value,
) -> Result<String, String> {
    let evidence = catalog
        .get("postgresRecoveryEvidence")
        .filter(|v| !v.is_null());
    let Some(proof_text) = evidence
        .and_then(|e| e.get("proofText"))
        .and_then(Value::as_str)
    else {
        return Err("Missing or oversized PostgreSQL image proof.".to_string());
    };
    if proof_text.len() > MAX_PROOF_BYTES {
        return Err("Missing or oversized PostgreSQL image proof.".to_string());
    }

    let reject = || "PostgreSQL image does not match verified recovery evidence.".to_string();
    let evidence = evidence.ok_or_else(reject)?;
    let proof: Value = serde_json::from_str(proof_text).map_err(|_| reject())?;
    let wire = extract_migration_inventory_wire(proof_text)
        .or_else(|| serde_json::to_string(&proof.get("migrationInventory")?).ok())
        .ok_or_else(reject)?;

    let expected_proof_path = format!("{SOURCE_PREFIX}{PROOF_REL_PATH}");
    if catalog.get("format").and_then(Value::as_str) != Some("luminovia-complete-backup-v1")
        || catalog.get("image").and_then(Value::as_str) != Some(image)
        || evidence.get("format").and_then(Value::as_str)
            != Some("luminovia-installed-postgres-recovery-proof-v1")
        || evidence.get("proofPath").and_then(Value::as_str) != Some(expected_proof_path.as_str())
        || evidence.get("proofSha256").and_then(Value::as_str)
            != Some(sha256_hex(proof_text.as_bytes()).as_str())
    {
        return Err(reject());
    }

    validate_proof_document(&proof, &wire).ok_or_else(reject)?;
    if proof.get("targetImage").and_then(Value::as_str) != Some(image) {
        return Err(reject());
    }

    let applied = evidence
        .get("appliedMigrationInventory")
        .and_then(Value::as_array)
        .filter(|rows| valid_inventory_rows(rows))
        .ok_or_else(reject)?;
    let initial = proof
        .get("migrationInventory")
        .and_then(Value::as_array)
        .ok_or_else(reject)?;
    if !applied.starts_with(initial) {
        return Err(reject());
    }

    let mut target_paths = BTreeSet::new();
    target_paths.insert(expected_proof_path);
    for entry in applied {
        let rel = entry
            .get("path")
            .and_then(Value::as_str)
            .ok_or_else(reject)?;
        target_paths.insert(format!("{SOURCE_PREFIX}{rel}"));
    }

    let catalog_files = catalog
        .get("files")
        .and_then(Value::as_array)
        .ok_or_else(reject)?;
    let mut files_by_source_rel: BTreeMap<&str, &Value> = BTreeMap::new();
    for file in catalog_files {
        let Some(full_path) = file.get("path").and_then(Value::as_str) else {
            continue;
        };
        if !target_paths.contains(full_path) {
            continue;
        }
        let rel = full_path.strip_prefix(SOURCE_PREFIX).ok_or_else(reject)?;
        if file.get("type").and_then(Value::as_str) != Some("file")
            || files_by_source_rel.insert(rel, file).is_some()
        {
            return Err(reject());
        }
    }

    let saved_proof = files_by_source_rel.get(PROOF_REL_PATH).ok_or_else(reject)?;
    if saved_proof.get("sha256") != evidence.get("proofSha256")
        || saved_proof.get("bytes").and_then(Value::as_u64) != Some(proof_text.len() as u64)
    {
        return Err(reject());
    }

    for entry in applied {
        let rel = entry
            .get("path")
            .and_then(Value::as_str)
            .ok_or_else(reject)?;
        let saved = files_by_source_rel.get(rel).ok_or_else(reject)?;
        if saved.get("sha256") != entry.get("sha256") {
            return Err(reject());
        }
    }

    let container_rows: Vec<&Value> = catalog
        .get("containerConfiguration")
        .and_then(Value::as_array)
        .ok_or_else(reject)?
        .iter()
        .filter(|row| row.get("Name").and_then(Value::as_str) == Some("/luminovia-supabase-db-1"))
        .collect();
    let [db] = container_rows.as_slice() else {
        return Err(reject());
    };
    let db_image_id = db.get("Image").and_then(Value::as_str).ok_or_else(reject)?;
    if db
        .get("Config")
        .and_then(|c| c.get("Image"))
        .and_then(Value::as_str)
        != Some(image)
        || db
            .get("State")
            .and_then(|s| s.get("Running"))
            .and_then(Value::as_bool)
            != Some(true)
        || db
            .get("Config")
            .and_then(|c| c.get("Labels"))
            .and_then(|l| l.get("com.docker.compose.project"))
            .and_then(Value::as_str)
            != Some("luminovia-supabase")
        || db
            .get("Config")
            .and_then(|c| c.get("Labels"))
            .and_then(|l| l.get("com.docker.compose.service"))
            .and_then(Value::as_str)
            != Some("db")
        || !db_image_id
            .strip_prefix("sha256:")
            .is_some_and(|hex| is_lower_hex(hex, 64))
    {
        return Err(reject());
    }

    let matching_images: Vec<&Value> = catalog
        .get("imageInventory")
        .and_then(Value::as_array)
        .ok_or_else(reject)?
        .iter()
        .filter(|row| row.get("Id").and_then(Value::as_str) == Some(db_image_id))
        .collect();
    let [installed] = matching_images.as_slice() else {
        return Err(reject());
    };
    let digest_part = image.split_once('@').map(|(_, d)| d).ok_or_else(reject)?;
    let expected_repo_digest = format!("supabase/postgres@{digest_part}");
    let has_digest = installed
        .get("RepoDigests")
        .and_then(Value::as_array)
        .is_some_and(|digests| {
            digests
                .iter()
                .any(|d| d.as_str() == Some(expected_repo_digest.as_str()))
        });
    if !has_digest {
        return Err(reject());
    }

    Ok(image.to_owned())
}

async fn verify_journal_stream(
    mut stream: ReadOnlyStream,
    expected: &[Value],
) -> Result<usize, String> {
    let fail_msg = "Restored live migration sources differ from the image witness.";
    let outcome: Result<usize, String> = async {
        let reader_ref = stream.reader_mut().ok_or_else(|| fail_msg.to_string())?;
        let mut buf_reader = BufReader::new(reader_ref);
        let mut remaining = MAX_JOURNAL_BYTES;
        let mut line = Vec::new();

        for entry in expected {
            line.clear();
            let read_len = (&mut buf_reader)
                .take((remaining + 1) as u64)
                .read_until(b'\n', &mut line)
                .await
                .map_err(|_| fail_msg.to_string())?;
            if read_len == 0 || line.pop() != Some(b'\n') {
                return Err(fail_msg.to_string());
            }
            remaining = remaining
                .checked_sub(read_len)
                .ok_or_else(|| fail_msg.to_string())?;

            let row: Value = serde_json::from_slice(&line).map_err(|_| fail_msg.to_string())?;
            let statements = row
                .get("statements")
                .and_then(Value::as_array)
                .ok_or_else(|| fail_msg.to_string())?;
            let [Value::String(source)] = statements.as_slice() else {
                return Err(fail_msg.to_string());
            };
            let version = entry
                .get("path")
                .and_then(Value::as_str)
                .and_then(|path| path.strip_prefix("supabase/migrations/"))
                .and_then(|name| name.get(..14))
                .ok_or_else(|| fail_msg.to_string())?;
            if row.get("version").and_then(Value::as_str) != Some(version)
                || entry.get("sha256").and_then(Value::as_str)
                    != Some(sha256_hex(source.as_bytes()).as_str())
            {
                return Err(fail_msg.to_string());
            }
        }

        let mut trailing = [0u8; 1];
        let extra = buf_reader
            .read(&mut trailing)
            .await
            .map_err(|_| fail_msg.to_string())?;
        if extra != 0 {
            return Err(fail_msg.to_string());
        }
        Ok(expected.len())
    }
    .await;

    match outcome {
        Ok(count) => {
            stream.finish().await.map_err(|_| fail_msg.to_string())?;
            Ok(count)
        }
        Err(err) => {
            stream.abort().await;
            Err(err)
        }
    }
}

/// Verify that the restored `supabase_migrations.schema_migrations` ledger matches
/// every migration source recorded in `catalog.postgresRecoveryEvidence.appliedMigrationInventory`.
pub(crate) async fn verify_restored_recovery_inventory<D: ReadOnlyDatabase>(
    database: &D,
    catalog: &Value,
    planner: Option<&Path>,
) -> Result<bool, String> {
    let Some(evidence) = catalog
        .get("postgresRecoveryEvidence")
        .filter(|v| !v.is_null())
    else {
        return Ok(false);
    };
    let Some(expected) = evidence
        .get("appliedMigrationInventory")
        .and_then(Value::as_array)
    else {
        return Err("Invalid recovery migration inventory.".to_string());
    };
    if expected.is_empty() || expected.len() > MAX_INVENTORY_ROWS {
        return Err("Invalid recovery migration inventory.".to_string());
    }

    let query = match planner {
        Some(bin) => {
            collect_command(
                bin,
                &["restore-query", "journal"],
                CommandOptions {
                    timeout: Duration::from_secs(30),
                    ..CommandOptions::with_empty_env()
                },
            )
            .await?
        }
        None => JOURNAL_STREAM_SQL.to_string(),
    };

    let stream = database.read_only_stream(&query).await.map_err(|_| {
        "Restored live migration sources differ from the image witness.".to_string()
    })?;
    let count = verify_journal_stream(stream, expected).await?;
    if count != expected.len() {
        return Err("Restored live migration sources differ from the image witness.".to_string());
    }
    Ok(true)
}

/// Verify restored database role SCRAM credentials and optional fictional Auth account passwords
/// without placing passwords on any command line.
pub(crate) async fn verify_recovered_credentials<D: ReadOnlyDatabase>(
    database: &D,
    temporary: &Path,
    catalog: &Value,
    ledger_path: Option<&Path>,
    planner: &Path,
) -> Result<Value, String> {
    let server = "opt/luminovia-portal/private/selfhost.env";
    let notif = "opt/luminovia-portal/private/selfhost.env.notification.env";
    let has_path = |target: &str| {
        catalog
            .get("files")
            .and_then(Value::as_array)
            .is_some_and(|files| {
                files
                    .iter()
                    .any(|file| file.get("path").and_then(Value::as_str) == Some(target))
            })
    };

    if !has_path(server) {
        if ledger_path.is_some() || has_path(notif) {
            return Err("Missing recovered server environment.".to_string());
        }
        return Ok(json!({
            "applicable": false,
            "reason": "This disposable fixture has no deployed environment or Auth accounts."
        }));
    }

    let metadata = json!({
        "temporary": temporary.to_string_lossy(),
        "notification": has_path(notif),
        "ledger": ledger_path.map(|p| p.to_string_lossy().into_owned()),
    });
    let metadata_line = format!("{}\n", metadata);
    let query = collect_command(
        planner,
        &["restore-credential-query"],
        CommandOptions {
            input: Some(metadata_line.as_bytes().to_vec()),
            timeout: Duration::from_secs(30),
            ..CommandOptions::with_empty_env()
        },
    )
    .await?;

    let mut stream = database
        .read_only_stream(&query)
        .await
        .map_err(|_| "Restored credential verification failed.".to_string())?;
    let mut rows_buf = metadata_line.into_bytes();
    let read_res = async {
        let reader = stream
            .reader_mut()
            .ok_or_else(|| "Restored credential verification failed.".to_string())?;
        let mut chunk = [0u8; 16384];
        loop {
            let n = reader
                .read(&mut chunk)
                .await
                .map_err(|_| "Restored credential verification failed.".to_string())?;
            if n == 0 {
                break;
            }
            if rows_buf.len().saturating_add(n) > 4 * 1024 * 1024 {
                return Err("Restored credential verification failed.".to_string());
            }
            rows_buf.extend_from_slice(&chunk[..n]);
        }
        Ok(())
    }
    .await;

    if let Err(err) = read_res {
        stream.abort().await;
        return Err(err);
    }
    stream
        .finish()
        .await
        .map_err(|_| "Restored credential verification failed.".to_string())?;

    let mut verify_opts = CommandOptions::with_empty_env();
    verify_opts.timeout = Duration::from_secs(300);
    verify_opts.input = Some(rows_buf);
    let started = start_command(planner, &["verify-restored-credentials"], verify_opts);
    let mut started = match started {
        Ok(s) => s,
        Err(_) => return Err("Restored credential verification failed.".to_string()),
    };
    let mut out_bytes = Vec::new();
    if let Some(mut stdout) = started.take_stdout() {
        let mut buf = [0u8; 4096];
        loop {
            match stdout.read(&mut buf).await {
                Ok(0) => break,
                Ok(n) => {
                    if out_bytes.len().saturating_add(n) > 64 * 1024 {
                        started.kill();
                        let _ = started.wait().await;
                        return Err("Restored credential verification failed.".to_string());
                    }
                    out_bytes.extend_from_slice(&buf[..n]);
                }
                Err(_) => {
                    started.kill();
                    let _ = started.wait().await;
                    return Err("Restored credential verification failed.".to_string());
                }
            }
        }
    }
    started
        .wait()
        .await
        .map_err(|_| "Restored credential verification failed.".to_string())?;
    serde_json::from_slice(&out_bytes)
        .map_err(|_| "Restored credential verification failed.".to_string())
}

#[cfg(test)]
mod tests {
    use super::super::restore_check::checked_database_image;
    use super::*;
    use std::io::Cursor;

    fn target_image() -> String {
        format!("supabase/postgres:17.13.0.000@sha256:{}", "a".repeat(64))
    }

    fn source_image() -> String {
        format!("supabase/postgres:17.12.0.000@sha256:{}", "b".repeat(64))
    }

    fn witness() -> Value {
        let first = json!({
            "path": "supabase/migrations/20260101000000_first.sql",
            "sha256": sha256_hex(b"first SQL"),
        });
        let appended = json!({
            "path": "supabase/migrations/20260102000000_second.sql",
            "sha256": sha256_hex(b"second SQL"),
        });
        let target = target_image();
        let source = source_image();
        let inventory_wire = serde_json::to_string(&vec![&first]).unwrap();
        let proof = json!({
            "schemaVersion": 1,
            "postgresMajor": 17,
            "requiresLiveDataPreflight": true,
            "sourceCommit": "c".repeat(40),
            "sourceImage": source,
            "targetImage": target,
            "migrationInventory": [first],
            "migrationInventorySha256": sha256_hex(inventory_wire.as_bytes()),
            "validation": {
                "kind": "isolated-selfhost-upgrade-fixture",
                "passed": true,
                "migrationSourcesExact": true,
                "existingCredentialsAndFileExact": true,
                "roleAndMembershipExact": true,
            },
        });
        let proof_text = serde_json::to_string(&proof).unwrap();
        let proof_path = format!("{SOURCE_PREFIX}{PROOF_REL_PATH}");
        let image_id = format!("sha256:{}", "d".repeat(64));
        let target_digest = target.split('@').nth(1).unwrap();

        json!({
            "format": "luminovia-complete-backup-v1",
            "image": target,
            "postgresRecoveryEvidence": {
                "format": "luminovia-installed-postgres-recovery-proof-v1",
                "proofPath": proof_path,
                "proofText": proof_text,
                "proofSha256": sha256_hex(proof_text.as_bytes()),
                "appliedMigrationInventory": [first, appended],
            },
            "files": [
                {
                    "path": proof_path,
                    "type": "file",
                    "sha256": sha256_hex(proof_text.as_bytes()),
                    "bytes": proof_text.len(),
                },
                {
                    "path": format!("{SOURCE_PREFIX}supabase/migrations/20260101000000_first.sql"),
                    "type": "file",
                    "sha256": first["sha256"],
                },
                {
                    "path": format!("{SOURCE_PREFIX}supabase/migrations/20260102000000_second.sql"),
                    "type": "file",
                    "sha256": appended["sha256"],
                },
            ],
            "containerConfiguration": [
                {
                    "Name": "/luminovia-supabase-db-1",
                    "Image": image_id,
                    "State": {"Running": true},
                    "Config": {
                        "Image": target,
                        "Labels": {
                            "com.docker.compose.project": "luminovia-supabase",
                            "com.docker.compose.service": "db",
                        },
                    },
                },
            ],
            "imageInventory": [
                {
                    "Id": image_id,
                    "RepoDigests": [format!("supabase/postgres@{target_digest}")],
                },
            ],
        })
    }

    struct MockDb {
        lines: String,
    }

    impl ReadOnlyDatabase for MockDb {
        async fn read_only_stream(&self, _sql: &str) -> Result<ReadOnlyStream, String> {
            Ok(ReadOnlyStream::from_reader(Cursor::new(
                self.lines.as_bytes().to_vec(),
            )))
        }
    }

    #[test]
    fn legacy_factory_rejects_unknown_pin_unless_complete_set_witness_passes() {
        let target = target_image();
        assert!(checked_database_image(&target, None).is_err());
        assert_eq!(
            checked_database_image(&target, Some(&witness())).unwrap(),
            target
        );
    }

    #[test]
    fn proof_target_flags_prefix_physical_sources_and_actual_installed_image_are_all_required() {
        let target = target_image();
        let source = source_image();

        type Mutation = Box<dyn Fn(&mut Value)>;
        let mutations: Vec<Mutation> = vec![
            Box::new({
                let source = source.clone();
                move |c| {
                    c["image"] = json!(source);
                }
            }),
            Box::new(|c| {
                c["postgresRecoveryEvidence"]["proofSha256"] = json!("e".repeat(64));
            }),
            Box::new(|c| {
                c["postgresRecoveryEvidence"]["appliedMigrationInventory"][0]["sha256"] =
                    json!("f".repeat(64));
            }),
            Box::new(|c| {
                c["files"].as_array_mut().unwrap().pop();
            }),
            Box::new({
                let source = source.clone();
                move |c| {
                    c["containerConfiguration"][0]["Config"]["Image"] = json!(source);
                }
            }),
            Box::new(|c| {
                c["imageInventory"][0]["Id"] = json!(format!("sha256:{}", "e".repeat(64)));
            }),
            Box::new(|c| {
                c["imageInventory"][0]["RepoDigests"] = json!([]);
            }),
            Box::new(|c| {
                c["postgresRecoveryEvidence"]["appliedMigrationInventory"]
                    .as_array_mut()
                    .unwrap()
                    .reverse();
            }),
            Box::new(|c| {
                let mut p: Value = serde_json::from_str(
                    c["postgresRecoveryEvidence"]["proofText"].as_str().unwrap(),
                )
                .unwrap();
                p["validation"]["passed"] = json!(false);
                let t = serde_json::to_string(&p).unwrap();
                let h = sha256_hex(t.as_bytes());
                c["postgresRecoveryEvidence"]["proofText"] = json!(t);
                c["postgresRecoveryEvidence"]["proofSha256"] = json!(h);
                c["files"][0]["sha256"] = json!(h);
                c["files"][0]["bytes"] = json!(t.len());
            }),
        ];

        for (idx, mutate) in mutations.iter().enumerate() {
            let mut c = witness();
            mutate(&mut c);
            assert!(
                checked_database_image(&target, Some(&c)).is_err(),
                "mutation case {idx} should fail"
            );
        }

        let major_18 = target.replace(":17.", ":18.");
        assert!(checked_database_image(&major_18, Some(&witness())).is_err());
        assert!(checked_database_image("supabase/postgres:latest", Some(&witness())).is_err());
    }

    #[test]
    fn wire_extractor_preserves_original_field_order() {
        let proof_text =
            r#"{"extra":1,"migrationInventory":[{"sha256":"aaaa","path":"p1"}],"other":"x"}"#;
        let extracted = extract_migration_inventory_wire(proof_text).unwrap();
        assert_eq!(extracted, r#"[{"sha256":"aaaa","path":"p1"}]"#);
    }

    #[tokio::test]
    async fn eventual_restored_ledger_must_match_every_current_source_including_appended_history() {
        let w = witness();
        let good_lines = format!(
            "{}\n{}\n",
            json!({"version": "20260101000000", "statements": ["first SQL"]}),
            json!({"version": "20260102000000", "statements": ["second SQL"]}),
        );
        let db = MockDb { lines: good_lines };
        assert!(
            verify_restored_recovery_inventory(&db, &w, None)
                .await
                .unwrap()
        );

        let changed_lines = format!(
            "{}\n{}\n",
            json!({"version": "20260101000000", "statements": ["first SQL"]}),
            json!({"version": "20260102000000", "statements": ["changed SQL"]}),
        );
        let bad_db = MockDb {
            lines: changed_lines,
        };
        assert!(
            verify_restored_recovery_inventory(&bad_db, &w, None)
                .await
                .is_err()
        );

        assert!(
            !verify_restored_recovery_inventory(&db, &json!({}), None)
                .await
                .unwrap()
        );
    }

    #[tokio::test]
    async fn recovered_credentials_handles_disposable_fixtures_and_missing_env() {
        let db = MockDb {
            lines: String::new(),
        };
        let planner = Path::new("migration-history");
        let tmp = Path::new("/tmp/nonexistent-restore");

        let result = verify_recovered_credentials(&db, tmp, &json!({"files": []}), None, planner)
            .await
            .unwrap();
        assert_eq!(result["applicable"], false);

        assert!(
            verify_recovered_credentials(
                &db,
                tmp,
                &json!({"files": []}),
                Some(Path::new("/tmp/ledger.json")),
                planner,
            )
            .await
            .is_err()
        );

        assert!(
            verify_recovered_credentials(
                &db,
                tmp,
                &json!({"files": [{"path": "opt/luminovia-portal/private/selfhost.env.notification.env"}]}),
                None,
                planner,
            )
            .await
            .is_err()
        );
    }
}
