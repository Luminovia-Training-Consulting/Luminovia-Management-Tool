//! Two-phase native upgrade witness: create owned password accounts/object bytes
//! before upgrading, then verify the same data afterward. A private ledger joins
//! the phases without publishing credentials.

use super::runner::{ProofEnvironment, proof_verifier_path, require_replay_mode};
use jiff::{SignedDuration, Timestamp};
use luminovia_backend::hex::{is_lower_hex, sha256_hex};
use serde::Serialize;
use serde_json::{Map, Value, json};
#[cfg(unix)]
use std::fs::File;
#[cfg(not(unix))]
use std::fs::OpenOptions;
use std::{
    collections::BTreeMap,
    env,
    ffi::OsString,
    fs,
    future::Future,
    io::{Read as _, Write as _},
    path::Path,
    process::{Command, Stdio},
    time::Duration,
};

pub(crate) const LEDGER_NAME: &str = ".candidate-upgrade-probe.json";
const MAX_LEDGER_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FinancialIds {
    pub(crate) actor_id: String,
    pub(crate) contract_id: String,
    pub(crate) invoice_id: String,
    pub(crate) claim_ids: Vec<String>,
    pub(crate) commissioned_claim_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SnapshotPlan {
    pub(crate) statement: String,
    pub(crate) variables: Vec<(String, String)>,
}

#[derive(Serialize)]
struct SessionDigestRow<'a> {
    id: &'a Value,
    claim_id: &'a Value,
    lecturer_id: &'a Value,
    starts_at: &'a Value,
    ends_at: &'a Value,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FinancialDocRef {
    pub(crate) id: String,
    pub(crate) version_id: String,
    pub(crate) sha256: String,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct ActorIdentity {
    pub(crate) id: String,
    pub(crate) email: String,
    pub(crate) password: String,
}

pub(crate) fn random_uuid_v4() -> Result<String, String> {
    luminovia_backend::identifiers::random_uuid_v4()
        .map_err(|e| format!("Failed to generate UUID entropy: {e}"))
}

/// Rebuild an exact UUID from bounded numeric components; private file bytes never become arbitrary request data.
pub(crate) fn canonical_probe_uuid(value: &str) -> Result<String, String> {
    if value.len() != 36 {
        return Err("A canonical probe UUID is required.".to_owned());
    }
    let widths = [8usize, 4, 4, 4, 12];
    let parts: Vec<&str> = value.split('-').collect();
    if parts.len() != 5 {
        return Err("A canonical probe UUID is required.".to_owned());
    }
    let mut out = Vec::with_capacity(5);
    for (part, width) in parts.iter().zip(widths.iter()) {
        if part.len() != *width || !part.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("A canonical probe UUID is required.".to_owned());
        }
        let parsed = u64::from_str_radix(part, 16)
            .map_err(|_| "A canonical probe UUID is required.".to_owned())?;
        out.push(format!("{parsed:0width$x}"));
    }
    Ok(out.join("-"))
}

/// Verify every pre-upgrade private event field and the explicitly added defaults.
pub(crate) fn assert_retained_private_event(before: &Value, after: &Value) -> Result<(), String> {
    let before_obj = before
        .as_object()
        .ok_or_else(|| "Private event before must be an object.".to_owned())?;
    let after_obj = after
        .as_object()
        .ok_or_else(|| "Private event after must be an object.".to_owned())?;
    let mut expected = Map::new();
    expected.insert("description".to_owned(), Value::String(String::new()));
    expected.insert("meeting_url".to_owned(), Value::String(String::new()));
    expected.insert("edit_version".to_owned(), json!(1));
    for (k, v) in before_obj {
        expected.insert(k.clone(), v.clone());
    }
    if after_obj != &expected {
        return Err("Retained private event fields changed during upgrade.".to_owned());
    }
    Ok(())
}

fn is_probe_owner(owner: &str) -> bool {
    owner
        .strip_prefix("luminovia-portal-test-")
        .is_some_and(|hex| is_lower_hex(hex, 24))
}

/// Persist one bounded complete witness in the pinned private directory;
/// exclusive creation never replaces an earlier ledger.
pub(crate) fn write_upgrade_probe_ledger(probe: &Value, directory: &Path) -> Result<(), String> {
    let obj = probe
        .as_object()
        .ok_or_else(|| "An owned upgrade probe ledger is required.".to_owned())?;
    let owner = obj.get("owner").and_then(Value::as_str).unwrap_or("");
    if !is_probe_owner(owner) {
        return Err("An owned upgrade probe ledger is required.".to_owned());
    }
    let financial = obj
        .get("financial")
        .ok_or_else(|| "A pre-upgrade financial witness is required".to_owned())?;
    assert_financial_witness(financial)?;
    let doc_id = obj
        .get("documentId")
        .and_then(Value::as_str)
        .ok_or_else(|| "A canonical probe UUID is required.".to_owned())?;
    let mut normalized = obj.clone();
    normalized.insert(
        "documentId".to_owned(),
        Value::String(canonical_probe_uuid(doc_id)?),
    );
    let json_bytes = serde_json::to_vec(&Value::Object(normalized))
        .map_err(|e| format!("Failed to serialize probe ledger: {e}"))?;
    if json_bytes.len() > MAX_LEDGER_BYTES {
        return Err("Private upgrade probe JSON exceeds its bounded size.".to_owned());
    }
    write_private_ledger_bytes(directory, &json_bytes)
}

#[cfg(unix)]
fn write_private_ledger_bytes(directory: &Path, bytes: &[u8]) -> Result<(), String> {
    use rustix::fs::{AtFlags, CWD, Mode, OFlags, openat, unlinkat};
    use std::os::unix::fs::MetadataExt;

    let uid = rustix::process::geteuid().as_raw();
    let parent_fd = openat(
        CWD,
        directory,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW,
        Mode::empty(),
    )
    .map_err(|e| format!("Failed to open upgrade probe directory: {e}"))?;
    let parent = File::from(parent_fd);
    let parent_meta = parent
        .metadata()
        .map_err(|e| format!("Failed to stat upgrade probe directory: {e}"))?;
    if !parent_meta.is_dir() || parent_meta.uid() != uid || (parent_meta.mode() & 0o7777) != 0o700 {
        return Err("The upgrade probe requires an owned 0700 directory.".to_owned());
    }

    let file_fd = openat(
        &parent,
        LEDGER_NAME,
        OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW,
        Mode::RUSR | Mode::WUSR,
    )
    .map_err(|e| format!("EEXIST/open failed for upgrade probe ledger: {e}"))?;

    let write_result = (|| -> Result<(), String> {
        let mut file = File::from(file_fd);
        let file_meta = file
            .metadata()
            .map_err(|e| format!("Failed to stat upgrade probe ledger: {e}"))?;
        if !file_meta.is_file()
            || file_meta.uid() != uid
            || file_meta.nlink() != 1
            || (file_meta.mode() & 0o7777) != 0o600
        {
            return Err("The upgrade probe requires an owned private file.".to_owned());
        }
        file.write_all(bytes)
            .map_err(|e| format!("Failed to write upgrade probe ledger: {e}"))?;
        file.sync_all()
            .map_err(|e| format!("Failed to sync upgrade probe ledger: {e}"))?;
        parent
            .sync_all()
            .map_err(|e| format!("Failed to sync upgrade probe directory: {e}"))?;
        Ok(())
    })();

    if write_result.is_err() {
        let _ = unlinkat(&parent, LEDGER_NAME, AtFlags::empty());
    }
    write_result
}

#[cfg(not(unix))]
fn write_private_ledger_bytes(directory: &Path, bytes: &[u8]) -> Result<(), String> {
    let dir_meta = fs::symlink_metadata(directory)
        .map_err(|e| format!("Failed to stat upgrade probe directory: {e}"))?;
    if !dir_meta.is_dir() || dir_meta.file_type().is_symlink() {
        return Err("The upgrade probe requires a real directory.".to_owned());
    }
    let target = directory.join(LEDGER_NAME);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&target)
        .map_err(|e| format!("Failed to create upgrade probe ledger: {e}"))?;
    let write_result = (|| -> Result<(), String> {
        file.write_all(bytes)
            .map_err(|e| format!("Failed to write upgrade probe ledger: {e}"))?;
        file.sync_all()
            .map_err(|e| format!("Failed to sync upgrade probe ledger: {e}"))?;
        Ok(())
    })();
    if write_result.is_err() {
        drop(file);
        let _ = fs::remove_file(&target);
    }
    write_result
}

/// Read bounded private JSON from an owned 0700 directory without following symlinks.
/// Returns `Ok(None)` only when the target file is absent.
#[cfg(unix)]
pub(crate) fn read_private_json(file: &Path) -> Result<Option<Value>, String> {
    use rustix::fs::{CWD, Mode, OFlags, openat};
    use std::os::unix::fs::MetadataExt;

    let abs = if file.is_absolute() {
        file.to_path_buf()
    } else {
        env::current_dir().map_err(|e| e.to_string())?.join(file)
    };
    let parent_path = abs
        .parent()
        .ok_or_else(|| "Invalid private JSON path.".to_owned())?;
    let file_name = abs
        .file_name()
        .ok_or_else(|| "Invalid private JSON filename.".to_owned())?;

    let dir_flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW;
    let mut dir_fd = openat(CWD, "/", dir_flags, Mode::empty())
        .map_err(|e| format!("Failed to open root directory: {e}"))?;
    for component in parent_path.components() {
        match component {
            std::path::Component::RootDir | std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                return Err("Parent traversal is forbidden for private JSON.".to_owned());
            }
            std::path::Component::Normal(seg) => {
                dir_fd = openat(&dir_fd, seg, dir_flags, Mode::empty())
                    .map_err(|e| format!("Failed to open private fixture parent: {e}"))?;
            }
            std::path::Component::Prefix(_) => {}
        }
    }
    let dir_file = File::from(dir_fd);
    let uid = rustix::process::geteuid().as_raw();
    let dir_meta = dir_file
        .metadata()
        .map_err(|e| format!("Failed to stat private parent: {e}"))?;
    if !dir_meta.is_dir() || dir_meta.uid() != uid || (dir_meta.mode() & 0o7777) != 0o700 {
        return Err("Private fixture parent must be an owned 0700 directory.".to_owned());
    }

    let file_fd = match openat(
        &dir_file,
        file_name,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK,
        Mode::empty(),
    ) {
        Ok(fd) => fd,
        Err(err) => {
            let io_err = std::io::Error::from(err);
            if io_err.kind() == std::io::ErrorKind::NotFound {
                return Ok(None);
            }
            return Err(format!("Failed to open private fixture state: {io_err}"));
        }
    };
    let mut opened = File::from(file_fd);
    let meta = opened
        .metadata()
        .map_err(|e| format!("Failed to stat private fixture state: {e}"))?;
    if !meta.is_file() || meta.uid() != uid || meta.nlink() != 1 || (meta.mode() & 0o077) != 0 {
        return Err(
            "Private fixture state must be an owned private regular file with one link.".to_owned(),
        );
    }

    let mut bytes = Vec::new();
    std::io::Read::take(&mut opened, (MAX_LEDGER_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Failed to read private fixture state: {e}"))?;
    if bytes.len() > MAX_LEDGER_BYTES {
        return Err("Private fixture JSON exceeds its bounded size.".to_owned());
    }
    let parsed: Value = serde_json::from_slice(&bytes)
        .map_err(|_| "Private fixture JSON is malformed.".to_owned())?;
    Ok(Some(parsed))
}

#[cfg(not(unix))]
pub(crate) fn read_private_json(file: &Path) -> Result<Option<Value>, String> {
    let meta = match fs::symlink_metadata(file) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("Failed to stat private fixture state: {e}")),
    };
    if !meta.is_file() || meta.file_type().is_symlink() {
        return Err("Private fixture state must be a regular file.".to_owned());
    }
    let mut opened = OpenOptions::new()
        .read(true)
        .open(file)
        .map_err(|e| format!("Failed to open private fixture state: {e}"))?;
    let mut bytes = Vec::new();
    std::io::Read::take(&mut opened, (MAX_LEDGER_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Failed to read private fixture state: {e}"))?;
    if bytes.len() > MAX_LEDGER_BYTES {
        return Err("Private fixture JSON exceeds its bounded size.".to_owned());
    }
    let parsed: Value = serde_json::from_slice(&bytes)
        .map_err(|_| "Private fixture JSON is malformed.".to_owned())?;
    Ok(Some(parsed))
}

/// Exact fixture cents, without tolerances that could hide an altered accepted fee.
fn cents(value: &Value) -> Result<u128, String> {
    let text = match value {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => return Err("Invalid retained monetary value".to_owned()),
    };
    let (whole, fraction) = match text.split_once('.') {
        Some((w, f)) => {
            if w.is_empty()
                || !w.bytes().all(|b| b.is_ascii_digit())
                || f.is_empty()
                || f.len() > 2
                || !f.bytes().all(|b| b.is_ascii_digit())
            {
                return Err("Invalid retained monetary value".to_owned());
            }
            (w, f)
        }
        None => {
            if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
                return Err("Invalid retained monetary value".to_owned());
            }
            (text.as_str(), "")
        }
    };
    let whole_num: u128 = whole
        .parse()
        .map_err(|_| "Invalid retained monetary value".to_owned())?;
    let frac_padded = match fraction.len() {
        0 => 0u128,
        1 => fraction.parse::<u128>().unwrap_or(0) * 10,
        2 => fraction.parse::<u128>().unwrap_or(0),
        _ => return Err("Invalid retained monetary value".to_owned()),
    };
    whole_num
        .checked_mul(100)
        .and_then(|v| v.checked_add(frac_padded))
        .ok_or_else(|| "Invalid retained monetary value".to_owned())
}

/// A small genuine PDF for the existing private upload gateway, never renamed text.
pub(crate) fn financial_probe_pdf(text: &str) -> Result<Vec<u8>, String> {
    if text.is_empty()
        || !text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b' ' | b'.' | b'!' | b'-'))
    {
        return Err("Invalid PDF probe text.".to_owned());
    }
    let stream = format!("BT /F1 12 Tf 30 100 Td ({text}) Tj ET\n");
    let obj4 = format!("<< /Length {} >>\nstream\n{stream}endstream", stream.len());
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>",
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 500 200] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>",
        obj4.as_str(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
    ];
    let mut pdf = String::from("%PDF-1.7\n");
    let mut offsets = vec![0usize];
    for (idx, obj) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.push_str(&format!("{} 0 obj\n{obj}\nendobj\n", idx + 1));
    }
    let xref = pdf.len();
    pdf.push_str(&format!(
        "xref\n0 {}\n0000000000 65535 f \n",
        objects.len() + 1
    ));
    for offset in &offsets[1..] {
        pdf.push_str(&format!("{offset:010} 00000 n \n"));
    }
    pdf.push_str(&format!(
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
        objects.len() + 1
    ));
    Ok(pdf.into_bytes())
}

fn candidate_query(variant: &str) -> Result<String, String> {
    let repo = super::runner::repo_root();
    let proof_env = ProofEnvironment::from_process();
    let planner = proof_verifier_path(&repo, &proof_env)?;
    let out = Command::new(planner)
        .args(["candidate-query", variant])
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("Failed to run migration planner: {e}"))?;
    if !out.status.success() || out.stdout.len() > 64 * 1024 {
        return Err("Migration planner candidate-query failed.".to_owned());
    }
    String::from_utf8(out.stdout)
        .map(|s| s.trim().to_owned())
        .map_err(|_| "Invalid UTF-8 from migration planner.".to_owned())
}

pub(crate) fn financial_snapshot_plan_with<F>(
    ids: &FinancialIds,
    revenue_available: Option<bool>,
    query_fn: F,
) -> Result<SnapshotPlan, String>
where
    F: FnOnce(&str) -> Result<String, String>,
{
    if !(1..=2).contains(&ids.claim_ids.len()) {
        return Err("Financial snapshot requires 1 or 2 claim IDs.".to_owned());
    }
    let revenue = revenue_available.unwrap_or_else(|| ids.commissioned_claim_id.is_some());
    let actor_id = canonical_probe_uuid(&ids.actor_id)?;
    let contract_id = canonical_probe_uuid(&ids.contract_id)?;
    let invoice_id = canonical_probe_uuid(&ids.invoice_id)?;
    let claim1 = canonical_probe_uuid(&ids.claim_ids[0])?;

    let mut variables = vec![
        ("actorId".to_owned(), actor_id),
        ("contractId".to_owned(), contract_id),
        ("invoiceId".to_owned(), invoice_id),
        ("claim1".to_owned(), claim1.clone()),
    ];
    let two = ids.claim_ids.len() == 2;
    let mut claim2_opt = None;
    if two {
        let claim2 = canonical_probe_uuid(&ids.claim_ids[1])?;
        if claim1 == claim2 {
            return Err("Duplicate claim ID in financial snapshot plan.".to_owned());
        }
        variables.push(("claim2".to_owned(), claim2.clone()));
        claim2_opt = Some(claim2);
    }
    if let Some(comm) = &ids.commissioned_claim_id {
        let commissioned = canonical_probe_uuid(comm)?;
        if commissioned != claim1 && claim2_opt.as_deref() != Some(commissioned.as_str()) {
            return Err("Commissioned claim ID is not in claimIds.".to_owned());
        }
    }
    let variant = format!(
        "{}{}",
        if two { "two" } else { "one" },
        if revenue { "-revenue" } else { "" }
    );
    let statement = query_fn(&variant)?;
    Ok(SnapshotPlan {
        statement,
        variables,
    })
}

pub(crate) fn financial_snapshot_plan(
    ids: &FinancialIds,
    revenue_available: Option<bool>,
) -> Result<SnapshotPlan, String> {
    financial_snapshot_plan_with(ids, revenue_available, candidate_query)
}

/// Added schema columns may appear after upgrading; every pre-existing value must survive exactly.
pub(crate) fn existing_projection(actual: &Value, expected: &Value) -> Result<Value, String> {
    match (expected, actual) {
        (Value::Array(exp_arr), Value::Array(act_arr)) => {
            if act_arr.len() != exp_arr.len() {
                return Err("Retained row count changed".to_owned());
            }
            let mut out = Vec::with_capacity(exp_arr.len());
            for (act_row, exp_row) in act_arr.iter().zip(exp_arr.iter()) {
                out.push(existing_projection(act_row, exp_row)?);
            }
            Ok(Value::Array(out))
        }
        (Value::Array(_), _) => Err("Expected array in retained projection.".to_owned()),
        (Value::Object(exp_map), Value::Object(act_map)) => {
            let mut out = Map::new();
            for (key, exp_val) in exp_map {
                let act_val = act_map
                    .get(key)
                    .ok_or_else(|| format!("Retained snapshot field disappeared: {key}"))?;
                out.insert(key.clone(), existing_projection(act_val, exp_val)?);
            }
            Ok(Value::Object(out))
        }
        (Value::Object(_), _) => Err("Expected object in retained projection.".to_owned()),
        _ => Ok(actual.clone()),
    }
}

fn sessions_digest_for_claim(sessions: &[Value], claim_id: &str) -> Result<String, String> {
    let mut rows = Vec::new();
    for row in sessions {
        if row.get("claim_id").and_then(Value::as_str) == Some(claim_id) {
            rows.push(SessionDigestRow {
                id: row.get("id").unwrap_or(&Value::Null),
                claim_id: row.get("claim_id").unwrap_or(&Value::Null),
                lecturer_id: row.get("lecturer_id").unwrap_or(&Value::Null),
                starts_at: row.get("starts_at").unwrap_or(&Value::Null),
                ends_at: row.get("ends_at").unwrap_or(&Value::Null),
            });
        }
    }
    let json = serde_json::to_vec(&rows)
        .map_err(|e| format!("Failed to serialize sessions digest: {e}"))?;
    Ok(sha256_hex(&json))
}

/// Reject incomplete witnesses as well as changed claims, splits, original currencies,
/// sessions, invoices and file hashes.
pub(crate) fn assert_financial_witness(witness: &Value) -> Result<(), String> {
    let obj = witness
        .as_object()
        .ok_or_else(|| "A pre-upgrade financial witness is required".to_owned())?;
    if obj.get("version").and_then(Value::as_u64) != Some(1) {
        return Err("A pre-upgrade financial witness is required".to_owned());
    }
    let ids = obj
        .get("ids")
        .and_then(Value::as_object)
        .ok_or_else(|| "A pre-upgrade financial witness is required".to_owned())?;
    let claim_ids: Vec<&str> = ids
        .get("claimIds")
        .and_then(Value::as_array)
        .ok_or_else(|| "Witness claimIds missing".to_owned())?
        .iter()
        .filter_map(Value::as_str)
        .collect();
    if claim_ids.is_empty() {
        return Err("Witness claimIds must be non-empty".to_owned());
    }
    let actor_id = ids
        .get("actorId")
        .and_then(Value::as_str)
        .ok_or_else(|| "Witness actorId missing".to_owned())?;
    let contract_id = ids
        .get("contractId")
        .and_then(Value::as_str)
        .ok_or_else(|| "Witness contractId missing".to_owned())?;
    let invoice_id = ids
        .get("invoiceId")
        .and_then(Value::as_str)
        .ok_or_else(|| "Witness invoiceId missing".to_owned())?;

    let database = obj
        .get("database")
        .and_then(Value::as_object)
        .ok_or_else(|| "Witness database missing".to_owned())?;
    let db_claims = database
        .get("claims")
        .and_then(Value::as_array)
        .ok_or_else(|| "Witness database.claims missing".to_owned())?;
    let own_claims = obj
        .get("ownClaims")
        .and_then(Value::as_array)
        .ok_or_else(|| "Witness ownClaims missing".to_owned())?;
    if db_claims.len() != claim_ids.len() || own_claims.len() != claim_ids.len() {
        return Err("Witness claim count mismatch".to_owned());
    }

    let db_invoices = database
        .get("invoices")
        .and_then(Value::as_array)
        .ok_or_else(|| "Witness database.invoices missing".to_owned())?;
    let own_invoices = obj
        .get("ownInvoiceRows")
        .and_then(Value::as_array)
        .ok_or_else(|| "Witness ownInvoiceRows missing".to_owned())?;
    if own_invoices != db_invoices {
        return Err(
            "The caller's invoice RLS projection differs from the physical invoice".to_owned(),
        );
    }
    if db_invoices.len() != 1 {
        return Err("Expected exactly one database invoice".to_owned());
    }
    let db_invoice = &db_invoices[0];
    let invoice_doc = obj
        .get("invoiceDocument")
        .and_then(Value::as_object)
        .ok_or_else(|| "Witness invoiceDocument missing".to_owned())?;
    let contract_doc = obj
        .get("contractDocument")
        .and_then(Value::as_object)
        .ok_or_else(|| "Witness contractDocument missing".to_owned())?;

    if db_invoice.get("id").and_then(Value::as_str) != Some(invoice_id)
        || db_invoice.get("user_id").and_then(Value::as_str) != Some(actor_id)
        || db_invoice.get("status").and_then(Value::as_str) != Some("submitted")
        || db_invoice.get("currency").and_then(Value::as_str) != Some("AUD")
        || db_invoice.get("document_version_id") != invoice_doc.get("versionId")
    {
        return Err("Database invoice snapshot mismatch".to_owned());
    }
    let invoice = obj
        .get("invoice")
        .and_then(Value::as_object)
        .ok_or_else(|| "Witness invoice missing".to_owned())?;
    if invoice.get("id").and_then(Value::as_str) != Some(invoice_id) {
        return Err("Invoice projection id mismatch".to_owned());
    }

    let db_items = database
        .get("items")
        .and_then(Value::as_array)
        .ok_or_else(|| "Witness database.items missing".to_owned())?;
    if db_items.len() != claim_ids.len() {
        return Err("Invoice items count mismatch".to_owned());
    }
    let mut item_claims: Vec<&str> = db_items
        .iter()
        .filter_map(|row| row.get("claim_id").and_then(Value::as_str))
        .collect();
    item_claims.sort_unstable();
    let mut expected_claims = claim_ids.clone();
    expected_claims.sort_unstable();
    if item_claims != expected_claims
        || !db_items
            .iter()
            .all(|row| row.get("active").and_then(Value::as_bool) == Some(true))
    {
        return Err("Invoice items mismatch".to_owned());
    }

    let db_contracts = database
        .get("contracts")
        .and_then(Value::as_array)
        .ok_or_else(|| "Witness database.contracts missing".to_owned())?;
    let contract = obj
        .get("contract")
        .and_then(Value::as_object)
        .ok_or_else(|| "Witness contract missing".to_owned())?;
    let db_receipts = database
        .get("receipts")
        .and_then(Value::as_array)
        .ok_or_else(|| "Witness database.receipts missing".to_owned())?;
    if db_contracts.len() != 1
        || db_contracts[0].get("id").and_then(Value::as_str) != Some(contract_id)
        || contract.get("id").and_then(Value::as_str) != Some(contract_id)
        || db_receipts.len() != 1
        || db_receipts[0].get("user_id").and_then(Value::as_str) != Some(actor_id)
        || db_receipts[0].get("contract_id").and_then(Value::as_str) != Some(contract_id)
        || db_contracts[0].get("user_id").and_then(Value::as_str) != Some(actor_id)
        || db_contracts[0].get("document_version_id") != contract_doc.get("versionId")
    {
        return Err("Contract or receipt snapshot mismatch".to_owned());
    }

    let db_versions = database
        .get("versions")
        .and_then(Value::as_array)
        .ok_or_else(|| "Witness database.versions missing".to_owned())?;
    let db_sessions = database
        .get("sessions")
        .and_then(Value::as_array)
        .ok_or_else(|| "Witness database.sessions missing".to_owned())?;
    if db_versions.len() != 2 || db_sessions.len() != claim_ids.len() * 2 {
        return Err("Versions or sessions count mismatch".to_owned());
    }
    if !db_sessions
        .iter()
        .all(|row| row.get("released_at").is_none_or(Value::is_null))
    {
        return Err("Confirmed retained intervals must not be released".to_owned());
    }

    let accepted_digests = obj
        .get("acceptedDigests")
        .and_then(Value::as_array)
        .ok_or_else(|| "Witness acceptedDigests missing".to_owned())?;

    let mut total: u128 = 0;
    for claim in db_claims {
        let cid = claim
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| "Claim id missing".to_owned())?;
        if !claim_ids.contains(&cid)
            || claim.get("lecturer_id").and_then(Value::as_str) != Some(actor_id)
            || claim.get("status").and_then(Value::as_str) != Some("confirmed")
            || claim.get("currency").and_then(Value::as_str) != Some("AUD")
            || claim.get("contract_id").and_then(Value::as_str) != Some(contract_id)
        {
            return Err("Claim snapshot mismatch".to_owned());
        }
        let matching_own = own_claims
            .iter()
            .find(|row| row.get("id").and_then(Value::as_str) == Some(cid));
        if matching_own != Some(claim) {
            return Err(
                "The caller's retained claim differs from the physical snapshot".to_owned(),
            );
        }
        let claim_sessions_count = db_sessions
            .iter()
            .filter(|row| row.get("claim_id").and_then(Value::as_str) == Some(cid))
            .count();
        if claim_sessions_count != 2 {
            return Err("Expected 2 sessions per claim".to_owned());
        }
        let terms = claim
            .get("terms")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "Claim terms missing".to_owned())?;
        if claim.get("terms_version").and_then(Value::as_i64).is_none() {
            return Err("Claim terms_version must be an integer".to_owned());
        }
        let digest_row = accepted_digests
            .iter()
            .find(|row| row.get("claimId").and_then(Value::as_str) == Some(cid))
            .ok_or_else(|| "Accepted digest missing for claim".to_owned())?;
        if digest_row.get("termsSha256").and_then(Value::as_str)
            != Some(sha256_hex(terms.as_bytes()).as_str())
        {
            return Err("Claim terms digest mismatch".to_owned());
        }
        let expected_sess_hash = sessions_digest_for_claim(db_sessions, cid)?;
        if digest_row.get("sessionsSha256").and_then(Value::as_str)
            != Some(expected_sess_hash.as_str())
        {
            return Err("Claim sessions digest mismatch".to_owned());
        }
        let _ = cents(claim.get("amount").unwrap_or(&Value::Null))?;
        total += cents(claim.get("total_amount").unwrap_or(&Value::Null))?;
    }

    if cents(db_invoice.get("total_amount").unwrap_or(&Value::Null))? != total
        || cents(invoice.get("total_amount").unwrap_or(&Value::Null))? != total
        || invoice.get("currency").and_then(Value::as_str) != Some("AUD")
    {
        return Err("Invoice total or currency mismatch".to_owned());
    }

    for doc in [contract_doc, invoice_doc] {
        let ver_id = doc.get("versionId");
        let doc_id = doc.get("id");
        let sha = doc.get("sha256").and_then(Value::as_str).unwrap_or("");
        let version = db_versions
            .iter()
            .find(|row| row.get("id") == ver_id)
            .ok_or_else(|| "Retained exact document version missing".to_owned())?;
        if version.get("document_id") != doc_id
            || version.get("status").and_then(Value::as_str) != Some("clean")
            || version.get("sha256").and_then(Value::as_str) != Some(sha)
            || !super::is_sha64_lower(sha)
        {
            return Err("Document version hash mismatch".to_owned());
        }
    }

    let db_revenue = database
        .get("revenue")
        .and_then(Value::as_array)
        .ok_or_else(|| "Witness database.revenue missing".to_owned())?;
    let commission = obj
        .get("commission")
        .and_then(Value::as_array)
        .ok_or_else(|| "Witness commission missing".to_owned())?;

    if let Some(comm_claim_id) = ids.get("commissionedClaimId").and_then(Value::as_str) {
        if db_revenue.len() != 1 {
            return Err("Expected one revenue ledger row".to_owned());
        }
        let rev = &db_revenue[0];
        if rev.get("claim_id").and_then(Value::as_str) != Some(comm_claim_id)
            || rev.get("currency").and_then(Value::as_str) != Some("AUD")
        {
            return Err("Revenue ledger claim or currency mismatch".to_owned());
        }
        let gross = cents(rev.get("gross_total_amount").unwrap_or(&Value::Null))?;
        let platform = cents(rev.get("platform_total_amount").unwrap_or(&Value::Null))?;
        let net = cents(rev.get("lecturer_net_total_amount").unwrap_or(&Value::Null))?;
        if gross != platform + net {
            return Err("Revenue split does not conserve total".to_owned());
        }
        let matching_claim = db_claims
            .iter()
            .find(|row| row.get("id") == rev.get("claim_id"))
            .ok_or_else(|| "Revenue claim missing".to_owned())?;
        if cents(matching_claim.get("total_amount").unwrap_or(&Value::Null))? != net {
            return Err("Claim net amount differs from revenue ledger".to_owned());
        }
        if commission.len() != 1 || commission[0].get("claim_id") != rev.get("claim_id") {
            return Err("Commission projection mismatch".to_owned());
        }
        for field in [
            "gross_total_amount",
            "platform_total_amount",
            "lecturer_net_total_amount",
        ] {
            if cents(commission[0].get(field).unwrap_or(&Value::Null))?
                != cents(rev.get(field).unwrap_or(&Value::Null))?
            {
                return Err(
                    "The administrative finance projection differs from the physical ledger"
                        .to_owned(),
                );
            }
        }
    } else if !db_revenue.is_empty() || !commission.is_empty() {
        return Err("Unexpected commission/revenue rows for non-commissioned witness".to_owned());
    }

    Ok(())
}

/// Physical DB rows and current caller-authorised projections must both retain their old values.
pub(crate) fn assert_retained_financial_witness(
    before: &Value,
    after: &Value,
) -> Result<(), String> {
    assert_financial_witness(before)?;
    assert_financial_witness(after)?;
    let projected = existing_projection(after, before)?;
    if &projected != before {
        return Err("Accepted financial snapshots changed during upgrade".to_owned());
    }
    Ok(())
}

pub(crate) trait ProbeBackend {
    fn rpc(
        &self,
        actor: &str,
        name: &str,
        args: Value,
    ) -> impl Future<Output = Result<Value, String>> + Send;

    fn legacy_job_offer(&self, job_id: &str) -> impl Future<Output = Result<Value, String>> + Send;

    fn upload(
        &self,
        actor: &str,
        bytes: &[u8],
        kind: &str,
    ) -> impl Future<Output = Result<FinancialDocRef, String>> + Send;

    fn collect(
        &self,
        ids: &Value,
        contract_doc: &FinancialDocRef,
        invoice_doc: &FinancialDocRef,
    ) -> impl Future<Output = Result<Value, String>> + Send;

    fn wait_until_delivered(
        &self,
        ends_at_ms: i64,
    ) -> impl Future<Output = Result<(), String>> + Send;
}

pub(crate) struct CreateWitnessOptions {
    pub(crate) actor_id: String,
    pub(crate) commissions: bool,
    pub(crate) offer_projection_available: bool,
    pub(crate) role_pricing_available: bool,
}

/// Create retained business evidence through real caller-authenticated RPCs and upload gateway.
pub(crate) async fn create_financial_witness<B: ProbeBackend>(
    backend: &B,
    opts: &CreateWitnessOptions,
) -> Result<Value, String> {
    if opts.role_pricing_available && !opts.offer_projection_available {
        return Err(
            "Role-priced baselines require their actor quote API; raw sentinel values are never a fallback"
                .to_owned(),
        );
    }
    let cv_bytes = financial_probe_pdf("Fictional lecturer CV - native upgrade witness only.")?;
    backend.upload("lecturer", &cv_bytes, "cv").await?;

    let contract_bytes =
        financial_probe_pdf("Fictional executed agreement - native upgrade witness only.")?;
    let contract_doc = backend
        .upload("lecturer", &contract_bytes, "contract")
        .await?;

    let now = Timestamp::now();
    let effective_from = now
        .checked_sub(SignedDuration::from_hours(24))
        .map_err(|e| e.to_string())?
        .to_string();
    let expires_at = now
        .checked_add(SignedDuration::from_hours(365 * 24))
        .map_err(|e| e.to_string())?
        .to_string();

    let contract_id_val = backend
        .rpc(
            "manager",
            "register_executed_contract",
            json!({
                "p_user_id": opts.actor_id,
                "p_title": "Existing fictional agreement",
                "p_document_version_id": contract_doc.version_id,
                "p_effective_from": effective_from,
                "p_expires_at": expires_at,
                "p_kind": "master",
                "p_parent_id": null,
                "p_client_id": random_uuid_v4()?,
            }),
        )
        .await?;
    let contract_id = contract_id_val
        .as_str()
        .ok_or_else(|| "Contract ID missing".to_owned())?
        .to_owned();

    backend
        .rpc(
            "lecturer",
            "acknowledge_contract",
            json!({
                "p_contract_id": contract_id,
                "p_sha256": contract_doc.sha256,
                "p_client_id": random_uuid_v4()?,
            }),
        )
        .await?;

    let mut claim_ids: Vec<String> = Vec::new();
    let mut commissioned_claim_id: Option<String> = None;
    let first_start = now
        .checked_add(SignedDuration::from_secs(30))
        .map_err(|e| e.to_string())?;
    let mut last_end_ms = first_start.as_millisecond();

    let phases: &[bool] = if opts.commissions {
        &[false, true]
    } else {
        &[false]
    };
    for &commissioned in phases {
        let start = first_start
            .checked_add(SignedDuration::from_secs(if commissioned { 6 } else { 0 }))
            .map_err(|e| e.to_string())?;
        last_end_ms = start.as_millisecond() + 4_000;
        let sessions: Vec<Value> = [0i64, 1]
            .into_iter()
            .map(|offset| {
                let s = start
                    .checked_add(SignedDuration::from_secs(offset * 3))
                    .map_err(|e| e.to_string())?;
                let e = s
                    .checked_add(SignedDuration::from_secs(1))
                    .map_err(|e| e.to_string())?;
                Ok::<_, String>(json!({
                    "starts_at": s.to_string(),
                    "ends_at": e.to_string(),
                }))
            })
            .collect::<Result<_, _>>()?;
        let mut payload = json!({
            "title": format!(
                "Existing fictional {} assignment {}",
                if commissioned { "commissioned" } else { "legacy" },
                random_uuid_v4()?
            ),
            "customer_name": "Existing fictional financial witness",
            "description": "Disposable upgrade retention fixture only.",
            "delivery_type": "online",
            "location": "Online",
            "time_zone": "Australia/Brisbane",
            "status": "published",
            "currency": "AUD",
            "rate_unit": "fixed_total",
            "terms": "Exact existing accepted conditions - preserve this snapshot.",
            "requires_contract": true,
            "topic_ids": [],
            "sessions": sessions,
        });
        if commissioned {
            payload["gross_amount"] = json!(271.83);
            payload["gross_total_amount"] = json!(271.83);
        } else {
            payload["amount"] = json!(89.17);
            payload["total_amount"] = json!(89.17);
        }

        let job_id_val = if commissioned {
            backend
                .rpc(
                    "manager",
                    "create_commission_job",
                    json!({
                        "p_organisation_id": null,
                        "p_payload": payload,
                        "p_client_id": random_uuid_v4()?,
                    }),
                )
                .await?
        } else {
            backend
                .rpc("manager", "create_job", json!({ "p_payload": payload }))
                .await?
        };
        let job_id = job_id_val
            .as_str()
            .ok_or_else(|| "Job ID missing".to_owned())?
            .to_owned();

        let offer = if opts.offer_projection_available {
            let offers = backend.rpc("lecturer", "job_offers", json!({})).await?;
            offers
                .as_array()
                .and_then(|arr| {
                    arr.iter()
                        .find(|row| row.get("id").and_then(Value::as_str) == Some(job_id.as_str()))
                        .cloned()
                })
                .ok_or_else(|| "Matching job offer not found".to_owned())?
        } else {
            backend.legacy_job_offer(&job_id).await?
        };
        if offer.get("amount").is_none_or(Value::is_null)
            || offer.get("total_amount").is_none_or(Value::is_null)
        {
            return Err("Job offer lacks exact amount".to_owned());
        }
        let terms_version = offer
            .get("terms_version")
            .cloned()
            .ok_or_else(|| "Job offer lacks terms_version".to_owned())?;

        let receipt = backend
            .rpc(
                "lecturer",
                "claim_job",
                json!({
                    "p_job_id": job_id,
                    "p_idempotency_key": random_uuid_v4()?,
                    "p_terms_version": terms_version,
                }),
            )
            .await?;
        if receipt.get("status").and_then(Value::as_str) != Some("confirmed") {
            return Err("Claim job was not confirmed".to_owned());
        }
        let claim_id = receipt
            .get("claim_id")
            .and_then(Value::as_str)
            .ok_or_else(|| "Claim ID missing".to_owned())?;
        let claim_id = canonical_probe_uuid(claim_id)?;
        claim_ids.push(claim_id.clone());
        if commissioned {
            commissioned_claim_id = Some(claim_id);
        }
    }

    let invoice_bytes =
        financial_probe_pdf("Fictional existing invoice - native upgrade witness only.")?;
    let invoice_doc = backend
        .upload("lecturer", &invoice_bytes, "invoice")
        .await?;
    backend.wait_until_delivered(last_end_ms).await?;

    let issued_on = Timestamp::now().to_string()[..10].to_owned();
    let due_on = Timestamp::now()
        .checked_add(SignedDuration::from_hours(30 * 24))
        .map_err(|e| e.to_string())?
        .to_string()[..10]
        .to_owned();

    let invoice_id_val = backend
        .rpc(
            "lecturer",
            "submit_invoice",
            json!({
                "p_number": format!("EXISTING-{}", random_uuid_v4()?),
                "p_claim_ids": claim_ids,
                "p_document_version_id": invoice_doc.version_id,
                "p_issued_on": issued_on,
                "p_due_on": due_on,
                "p_client_id": random_uuid_v4()?,
            }),
        )
        .await?;
    let invoice_id = invoice_id_val
        .as_str()
        .ok_or_else(|| "Invoice ID missing".to_owned())?
        .to_owned();

    let ids = json!({
        "actorId": opts.actor_id,
        "contractId": contract_id,
        "claimIds": claim_ids,
        "invoiceId": invoice_id,
        "commissionedClaimId": commissioned_claim_id,
    });
    let witness = backend.collect(&ids, &contract_doc, &invoice_doc).await?;
    assert_financial_witness(&witness)?;
    Ok(witness)
}

fn parse_env_file(path: &Path) -> Result<BTreeMap<String, String>, String> {
    let text =
        fs::read_to_string(path).map_err(|e| format!("Failed to read {}: {e}", path.display()))?;
    let mut map = BTreeMap::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            let val = v.trim();
            let unquoted = if (val.starts_with('\'') && val.ends_with('\''))
                || (val.starts_with('"') && val.ends_with('"'))
            {
                &val[1..val.len() - 1]
            } else {
                val
            };
            map.insert(k.trim().to_owned(), unquoted.to_owned());
        }
    }
    Ok(map)
}

fn build_http_client(env_map: &BTreeMap<String, String>) -> Result<reqwest::Client, String> {
    let mut builder = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(90));
    if let Some(cert_path) =
        env::var_os("SSL_CERT_FILE").or_else(|| env_map.get("SSL_CERT_FILE").map(OsString::from))
    {
        let pem = fs::read(Path::new(&cert_path))
            .map_err(|e| format!("Failed to read TLS certificate: {e}"))?;
        let cert = reqwest::Certificate::from_pem(&pem)
            .map_err(|e| format!("Invalid TLS certificate PEM: {e}"))?;
        builder = builder.add_root_certificate(cert);
    }
    builder
        .build()
        .map_err(|e| format!("Failed to build HTTP client: {e}"))
}

fn encode_multipart_form(
    fields: &[(&str, &str)],
    file_field: &str,
    filename: &str,
    content_type: &str,
    file_bytes: &[u8],
) -> Result<(String, Vec<u8>), String> {
    let boundary = format!("----LuminoviaProbe{}", random_uuid_v4()?);
    let mut body = Vec::new();
    for (name, value) in fields {
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n")
                .as_bytes(),
        );
    }
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        format!(
            "Content-Disposition: form-data; name=\"{file_field}\"; filename=\"{filename}\"\r\nContent-Type: {content_type}\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(file_bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    Ok((format!("multipart/form-data; boundary={boundary}"), body))
}

struct LiveProbeContext {
    client: reqwest::Client,
    base_url: String,
    anon_key: String,
    service_key: String,
    app_origin: String,
    owner: String,
    tokens: tokio::sync::Mutex<BTreeMap<String, String>>,
}

impl LiveProbeContext {
    async fn sign_in(&self, actor: &str, email: &str, password: &str) -> Result<String, String> {
        let resp = self
            .client
            .post(format!(
                "{}/auth/v1/token?grant_type=password",
                self.base_url
            ))
            .header("apikey", &self.anon_key)
            .json(&json!({ "email": email, "password": password }))
            .send()
            .await
            .map_err(|e| format!("Auth sign-in failed: {e}"))?;
        if !resp.status().is_success() {
            return Err("Auth sign-in rejected.".to_owned());
        }
        let body: Value = resp.json().await.map_err(|e| e.to_string())?;
        let token = body
            .get("access_token")
            .and_then(Value::as_str)
            .ok_or_else(|| "Missing access_token".to_owned())?
            .to_owned();
        let uid = body
            .get("user")
            .and_then(|u| u.get("id"))
            .and_then(Value::as_str)
            .ok_or_else(|| "Missing user.id".to_owned())?
            .to_owned();
        self.assert_password_only(&token).await?;
        self.tokens.lock().await.insert(actor.to_owned(), token);
        Ok(uid)
    }

    async fn assert_password_only(&self, token: &str) -> Result<(), String> {
        let resp = self
            .client
            .get(format!("{}/auth/v1/user", self.base_url))
            .header("apikey", &self.anon_key)
            .header("Authorization", format!("Bearer {token}"))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if !resp.status().is_success() {
            return Err("Auth user lookup failed".to_owned());
        }
        let user: Value = resp.json().await.map_err(|e| e.to_string())?;
        let factors = user
            .get("factors")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0);
        if factors != 0 {
            return Err("Probe account must not have MFA factors".to_owned());
        }
        Ok(())
    }

    async fn create_actor(&self, actor: &str, role: &str) -> Result<ActorIdentity, String> {
        let id = random_uuid_v4()?;
        let email = format!("candidate-finance-{id}@example.invalid");
        let password = format!("Retained!{}Aa9", random_uuid_v4()?);
        let resp = self
            .client
            .post(format!("{}/auth/v1/admin/users", self.base_url))
            .header("apikey", &self.service_key)
            .header("Authorization", format!("Bearer {}", self.service_key))
            .json(&json!({ "email": email, "password": password, "email_confirm": true }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if !resp.status().is_success() {
            return Err("Failed to create actor user".to_owned());
        }
        let created: Value = resp.json().await.map_err(|e| e.to_string())?;
        let user_id = created
            .get("id")
            .or_else(|| created.get("user").and_then(|u| u.get("id")))
            .and_then(Value::as_str)
            .ok_or_else(|| "Missing created user id".to_owned())?
            .to_owned();
        let role_resp = self
            .client
            .post(format!("{}/rest/v1/user_roles", self.base_url))
            .header("apikey", &self.service_key)
            .header("Authorization", format!("Bearer {}", self.service_key))
            .json(&json!({ "user_id": user_id, "role": role }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if !role_resp.status().is_success() {
            return Err("Failed to assign actor role".to_owned());
        }
        self.sign_in(actor, &email, &password).await?;
        Ok(ActorIdentity {
            id: user_id,
            email,
            password,
        })
    }

    fn read_database(&self, plan: &SnapshotPlan) -> Result<Value, String> {
        let mut args = vec![
            "exec".to_owned(),
            "-i".to_owned(),
            format!("supabase_db_{}", self.owner),
            "psql".to_owned(),
            "-X".to_owned(),
            "-A".to_owned(),
            "-t".to_owned(),
            "-q".to_owned(),
            "-v".to_owned(),
            "ON_ERROR_STOP=1".to_owned(),
            "-U".to_owned(),
            "postgres".to_owned(),
            "-d".to_owned(),
            "postgres".to_owned(),
        ];
        for (name, val) in &plan.variables {
            args.push("-v".to_owned());
            args.push(format!("{name}={val}"));
        }
        args.push("-f".to_owned());
        args.push("-".to_owned());
        let mut child = Command::new("docker")
            .args(&args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Failed to spawn psql probe: {e}"))?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(plan.statement.as_bytes())
                .map_err(|e| format!("Failed to write psql statement: {e}"))?;
        }
        let out = child
            .wait_with_output()
            .map_err(|e| format!("Failed waiting for psql probe: {e}"))?;
        if !out.status.success() {
            return Err("Probe psql query failed".to_owned());
        }
        let text = String::from_utf8(out.stdout).map_err(|e| e.to_string())?;
        serde_json::from_str(text.trim()).map_err(|e| format!("Invalid psql JSON output: {e}"))
    }

    async fn rest_get(
        &self,
        actor_token: &str,
        path: &str,
        service: bool,
    ) -> Result<Value, String> {
        let key = if service {
            &self.service_key
        } else {
            &self.anon_key
        };
        let resp = self
            .client
            .get(format!("{}{path}", self.base_url))
            .header("apikey", key)
            .header("Authorization", format!("Bearer {actor_token}"))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if !resp.status().is_success() {
            return Err(format!("REST GET {path} failed with {}", resp.status()));
        }
        resp.json().await.map_err(|e| e.to_string())
    }
}

impl ProbeBackend for LiveProbeContext {
    async fn rpc(&self, actor: &str, name: &str, args: Value) -> Result<Value, String> {
        let token = self
            .tokens
            .lock()
            .await
            .get(actor)
            .cloned()
            .ok_or_else(|| format!("Unknown actor {actor}"))?;
        let resp = self
            .client
            .post(format!("{}/rest/v1/rpc/{name}", self.base_url))
            .header("apikey", &self.anon_key)
            .header("Authorization", format!("Bearer {token}"))
            .json(&args)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if !resp.status().is_success() {
            return Err(format!("RPC {name} failed with {}", resp.status()));
        }
        let text = resp.text().await.map_err(|e| e.to_string())?;
        if text.trim().is_empty() {
            return Ok(Value::Null);
        }
        serde_json::from_str(&text).map_err(|e| e.to_string())
    }

    async fn legacy_job_offer(&self, job_id: &str) -> Result<Value, String> {
        let token = self
            .tokens
            .lock()
            .await
            .get("lecturer")
            .cloned()
            .ok_or_else(|| "Missing lecturer token".to_owned())?;
        let resp = self
            .client
            .get(format!(
                "{}/rest/v1/jobs?select=id,amount,total_amount,terms_version&id=eq.{job_id}",
                self.base_url
            ))
            .header("apikey", &self.anon_key)
            .header("Authorization", format!("Bearer {token}"))
            .header("Accept", "application/vnd.pgrst.object+json")
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if !resp.status().is_success() {
            return Err("Legacy job offer query failed".to_owned());
        }
        resp.json().await.map_err(|e| e.to_string())
    }

    async fn upload(
        &self,
        actor: &str,
        bytes: &[u8],
        kind: &str,
    ) -> Result<FinancialDocRef, String> {
        let token = self
            .tokens
            .lock()
            .await
            .get(actor)
            .cloned()
            .ok_or_else(|| format!("Unknown actor {actor}"))?;
        let client_id = random_uuid_v4()?;
        let filename = format!("existing-{kind}.pdf");
        let (ct, body) = encode_multipart_form(
            &[
                ("scope", "personal"),
                ("kind", kind),
                ("client_id", &client_id),
            ],
            "file",
            &filename,
            "application/pdf",
            bytes,
        )?;
        let resp = self
            .client
            .post(format!("{}/functions/v1/files", self.base_url))
            .header("Origin", &self.app_origin)
            .header("apikey", &self.anon_key)
            .header("Authorization", format!("Bearer {token}"))
            .header("Content-Type", ct)
            .body(body)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if resp.status().as_u16() != 200 {
            return Err("Retained financial PDF upload must pass the real gateway".to_owned());
        }
        let json: Value = resp.json().await.map_err(|e| e.to_string())?;
        let doc = &json["document"];
        if doc["status"].as_str() != Some("clean") {
            return Err("Uploaded probe document is not clean".to_owned());
        }
        Ok(FinancialDocRef {
            id: canonical_probe_uuid(doc["id"].as_str().unwrap_or(""))?,
            version_id: canonical_probe_uuid(doc["current_version_id"].as_str().unwrap_or(""))?,
            sha256: sha256_hex(bytes),
        })
    }

    async fn collect(
        &self,
        ids: &Value,
        contract_doc: &FinancialDocRef,
        invoice_doc: &FinancialDocRef,
    ) -> Result<Value, String> {
        let lecturer_token = self
            .tokens
            .lock()
            .await
            .get("lecturer")
            .cloned()
            .ok_or_else(|| "Missing lecturer token".to_owned())?;
        let claim_ids: Vec<String> = ids["claimIds"]
            .as_array()
            .ok_or_else(|| "Missing claimIds".to_owned())?
            .iter()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect();
        let invoice_id = ids["invoiceId"].as_str().unwrap_or("");
        let contract_id = ids["contractId"].as_str().unwrap_or("");
        let commissioned_claim_id = ids["commissionedClaimId"].as_str().map(str::to_owned);

        let own_claims = self
            .rest_get(
                &lecturer_token,
                &format!(
                    "/rest/v1/job_claims?select=*&id=in.({})&order=id",
                    claim_ids.join(",")
                ),
                false,
            )
            .await?;
        let invoice_rows = self.rpc("lecturer", "invoice_records", json!({})).await?;
        let invoice = invoice_rows
            .as_array()
            .and_then(|arr| {
                arr.iter()
                    .find(|row| row["id"].as_str() == Some(invoice_id))
                    .cloned()
            })
            .unwrap_or(Value::Null);
        let own_invoice_rows = self
            .rest_get(
                &lecturer_token,
                &format!("/rest/v1/invoices?select=*&id=eq.{invoice_id}"),
                false,
            )
            .await?;
        let contract_rows = self.rpc("lecturer", "contract_records", json!({})).await?;
        let contract = contract_rows
            .as_array()
            .and_then(|arr| {
                arr.iter()
                    .find(|row| row["id"].as_str() == Some(contract_id))
                    .cloned()
            })
            .unwrap_or(Value::Null);
        let commission = if let Some(comm_id) = &commissioned_claim_id {
            let rows = self.rpc("manager", "commission_report", json!({})).await?;
            Value::Array(
                rows.as_array()
                    .map(|arr| {
                        arr.iter()
                            .filter(|row| row["claim_id"].as_str() == Some(comm_id.as_str()))
                            .cloned()
                            .collect()
                    })
                    .unwrap_or_default(),
            )
        } else {
            Value::Array(Vec::new())
        };
        let caps = self.read_database(&SnapshotPlan {
            statement: candidate_query("capabilities")?,
            variables: Vec::new(),
        })?;
        let fin_ids = FinancialIds {
            actor_id: ids["actorId"].as_str().unwrap_or("").to_owned(),
            contract_id: contract_id.to_owned(),
            invoice_id: invoice_id.to_owned(),
            claim_ids,
            commissioned_claim_id,
        };
        let plan = financial_snapshot_plan(&fin_ids, caps["commission"].as_bool())?;
        let database = self.read_database(&plan)?;
        let db_claims = database["claims"].as_array().cloned().unwrap_or_default();
        let db_sessions = database["sessions"].as_array().cloned().unwrap_or_default();
        let mut accepted_digests = Vec::new();
        for claim in &db_claims {
            let cid = claim["id"].as_str().unwrap_or("");
            let terms = claim["terms"].as_str().unwrap_or("");
            accepted_digests.push(json!({
                "claimId": cid,
                "termsSha256": sha256_hex(terms.as_bytes()),
                "sessionsSha256": sessions_digest_for_claim(&db_sessions, cid)?,
            }));
        }
        Ok(json!({
            "version": 1,
            "ids": ids,
            "contractDocument": contract_doc,
            "invoiceDocument": invoice_doc,
            "ownClaims": own_claims,
            "ownInvoiceRows": own_invoice_rows,
            "invoice": invoice,
            "contract": contract,
            "commission": commission,
            "database": database,
            "acceptedDigests": accepted_digests,
        }))
    }

    async fn wait_until_delivered(&self, ends_at_ms: i64) -> Result<(), String> {
        let now_ms = Timestamp::now().as_millisecond();
        let wait_ms = (ends_at_ms - now_ms + 250).max(0) as u64;
        tokio::time::sleep(Duration::from_millis(wait_ms)).await;
        Ok(())
    }
}

/// Execute one guarded native phase; credentials and snapshots stay in the owned private ledger.
pub(crate) async fn run_upgrade_probe(mode: &str) -> Result<(), String> {
    require_replay_mode()?;
    if !matches!(mode, "--create" | "--verify") {
        return Err("Expected --create or --verify.".to_owned());
    }
    let owner = env::var("PORTAL_CANDIDATE_OWNER").unwrap_or_default();
    if !is_probe_owner(&owner) {
        return Err("Invalid PORTAL_CANDIDATE_OWNER.".to_owned());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let cwd_meta = tokio::fs::symlink_metadata(".")
            .await
            .map_err(|e| e.to_string())?;
        if cwd_meta.mode() & 0o077 != 0 {
            return Err("Current directory must remain private.".to_owned());
        }
    }
    let mut inspect_cmd = tokio::process::Command::new("docker");
    inspect_cmd
        .args(["inspect", &format!("supabase_db_{owner}")])
        .kill_on_drop(true);
    let inspect_out = tokio::time::timeout(Duration::from_secs(30), inspect_cmd.output())
        .await
        .map_err(|_| "Timed out inspecting candidate db container.".to_owned())?
        .map_err(|e| e.to_string())?;
    if !inspect_out.status.success() {
        return Err("Failed to inspect candidate db container.".to_owned());
    }
    let raw_metadata: Value =
        serde_json::from_slice(&inspect_out.stdout).map_err(|e| e.to_string())?;
    let metadata: Value = raw_metadata
        .as_array()
        .and_then(|arr| arr.first())
        .cloned()
        .ok_or_else(|| "Missing container inspect entry".to_owned())?;
    if metadata["Config"]["Labels"]["org.luminovia.candidate"].as_str() != Some(owner.as_str()) {
        return Err("Candidate DB label mismatch.".to_owned());
    }
    if metadata["HostConfig"]["PortBindings"]
        .as_object()
        .is_some_and(|m| !m.is_empty())
    {
        return Err("Candidate DB must have no published ports.".to_owned());
    }
    let env_map = tokio::task::spawn_blocking(|| parse_env_file(Path::new(".env.test.local")))
        .await
        .map_err(|e| e.to_string())??;
    let supabase_url = env_map
        .get("SUPABASE_URL")
        .cloned()
        .or_else(|| env::var("SUPABASE_URL").ok())
        .ok_or_else(|| "Missing SUPABASE_URL".to_owned())?;
    let parsed = reqwest::Url::parse(&supabase_url).map_err(|e| e.to_string())?;
    if parsed.scheme() != "https"
        || parsed.host_str() != Some("127.0.0.1")
        || parsed.port().is_none()
    {
        return Err("Candidate SUPABASE_URL must be loopback HTTPS with explicit port.".to_owned());
    }
    let anon_key = env_map
        .get("SUPABASE_ANON_KEY")
        .cloned()
        .or_else(|| env::var("SUPABASE_ANON_KEY").ok())
        .ok_or_else(|| "Missing SUPABASE_ANON_KEY".to_owned())?;
    let service_key = env_map
        .get("SUPABASE_SERVICE_ROLE_KEY")
        .cloned()
        .or_else(|| env::var("SUPABASE_SERVICE_ROLE_KEY").ok())
        .ok_or_else(|| "Missing SUPABASE_SERVICE_ROLE_KEY".to_owned())?;
    let app_origin = env_map
        .get("PORTAL_APP_ORIGIN")
        .cloned()
        .or_else(|| env::var("PORTAL_APP_ORIGIN").ok())
        .ok_or_else(|| "Missing PORTAL_APP_ORIGIN".to_owned())?;

    let ctx = LiveProbeContext {
        client: build_http_client(&env_map)?,
        base_url: supabase_url.trim_end_matches('/').to_owned(),
        anon_key,
        service_key,
        app_origin,
        owner: owner.clone(),
        tokens: tokio::sync::Mutex::new(BTreeMap::new()),
    };

    let caps = ctx.read_database(&SnapshotPlan {
        statement: candidate_query("capabilities")?,
        variables: Vec::new(),
    })?;
    if caps["invoices"].as_bool() != Some(true) {
        return Err(
            "The retained upgrade baseline must support the existing invoice business API"
                .to_owned(),
        );
    }

    let receipt = if mode == "--create" {
        let id = random_uuid_v4()?;
        let email = format!("candidate-existing-{id}@example.invalid");
        let password = format!("Existing!{}Aa9", random_uuid_v4()?);
        let create_resp = ctx
            .client
            .post(format!("{}/auth/v1/admin/users", ctx.base_url))
            .header("apikey", &ctx.service_key)
            .header("Authorization", format!("Bearer {}", ctx.service_key))
            .json(&json!({ "email": email, "password": password, "email_confirm": true }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if !create_resp.status().is_success() {
            return Err("Failed to create primary probe user".to_owned());
        }
        let created_user: Value = create_resp.json().await.map_err(|e| e.to_string())?;
        let user_id = created_user["id"]
            .as_str()
            .or_else(|| created_user["user"]["id"].as_str())
            .ok_or_else(|| "Missing created user id".to_owned())?
            .to_owned();
        let role_resp = ctx
            .client
            .post(format!("{}/rest/v1/user_roles", ctx.base_url))
            .header("apikey", &ctx.service_key)
            .header("Authorization", format!("Bearer {}", ctx.service_key))
            .json(&json!({ "user_id": user_id, "role": "lecturer" }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if !role_resp.status().is_success() {
            return Err("Failed to assign primary probe user role".to_owned());
        }
        ctx.sign_in("lecturer", &email, &password).await?;
        let lecturer_token = ctx
            .tokens
            .lock()
            .await
            .get("lecturer")
            .cloned()
            .ok_or_else(|| "Missing lecturer probe token".to_owned())?;

        let event_resp = ctx
            .client
            .post(format!("{}/rest/v1/personal_events", ctx.base_url))
            .header("apikey", &ctx.anon_key)
            .header("Authorization", format!("Bearer {lecturer_token}"))
            .header("Prefer", "return=representation")
            .json(&json!({
                "user_id": user_id,
                "title": format!("Private existing candidate event {id}"),
                "starts_at": "2046-01-01T08:00:00Z",
                "ends_at": "2046-01-01T09:00:00Z",
                "time_zone": "Europe/Berlin",
            }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if !event_resp.status().is_success() {
            return Err("Failed to insert probe personal event".to_owned());
        }
        let events: Value = event_resp.json().await.map_err(|e| e.to_string())?;
        let event = events
            .as_array()
            .and_then(|arr| arr.first())
            .cloned()
            .unwrap_or(events);

        let raw_bytes = format!("Existing private candidate file {id}").into_bytes();
        let client_id = random_uuid_v4()?;
        let (ct, form_body) = encode_multipart_form(
            &[
                ("scope", "personal"),
                ("kind", "material"),
                ("client_id", &client_id),
            ],
            "file",
            "existing-private.txt",
            "text/plain",
            &raw_bytes,
        )?;
        let upload_resp = ctx
            .client
            .post(format!("{}/functions/v1/files", ctx.base_url))
            .header("Origin", &ctx.app_origin)
            .header("apikey", &ctx.anon_key)
            .header("Authorization", format!("Bearer {lecturer_token}"))
            .header("Content-Type", ct)
            .body(form_body)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if upload_resp.status().as_u16() != 200 {
            return Err("Baseline retained-file upload failed".to_owned());
        }
        let uploaded: Value = upload_resp.json().await.map_err(|e| e.to_string())?;
        let document = &uploaded["document"];
        if document["status"].as_str() != Some("clean") {
            return Err("Uploaded private probe file is not clean".to_owned());
        }

        let roles = ctx
            .rest_get(
                &ctx.service_key,
                &format!("/rest/v1/user_roles?select=role&user_id=eq.{user_id}&order=role"),
                true,
            )
            .await?;
        let manager = ctx.create_actor("manager", "admin").await?;
        let foreign = ctx.create_actor("foreign", "lecturer").await?;

        let financial = create_financial_witness(
            &ctx,
            &CreateWitnessOptions {
                actor_id: user_id.clone(),
                commissions: caps["commission"].as_bool() == Some(true),
                offer_projection_available: caps["jobOffers"].as_bool() != Some(false),
                role_pricing_available: caps["rolePricing"].as_bool() == Some(true),
            },
        )
        .await?;

        let receipt = json!({
            "kind": "accepted-financial-witness",
            "phase": mode,
            "claims": financial["ids"]["claimIds"].as_array().map(Vec::len).unwrap_or(0),
            "invoices": 1,
            "commissioned": !financial["ids"]["commissionedClaimId"].is_null(),
            "snapshotSha256": sha256_hex(&serde_json::to_vec(&financial).map_err(|e| e.to_string())?),
            "foreignDenied": true,
        });
        let ledger = json!({
            "owner": owner,
            "id": user_id,
            "email": email,
            "password": password,
            "event": event,
            "documentId": canonical_probe_uuid(document["id"].as_str().unwrap_or(""))?,
            "sha256": sha256_hex(&raw_bytes),
            "roles": roles,
            "financial": financial,
            "financialManager": manager,
            "financialForeign": foreign,
        });
        write_upgrade_probe_ledger(&ledger, Path::new("."))?;
        receipt
    } else {
        let probe = read_private_json(Path::new(LEDGER_NAME))?
            .ok_or_else(|| "A complete private upgrade probe ledger is required.".to_owned())?;
        if probe["owner"].as_str() != Some(owner.as_str()) {
            return Err("Probe ledger owner mismatch.".to_owned());
        }
        assert_financial_witness(&probe["financial"])?;
        let uid = ctx
            .sign_in(
                "lecturer",
                probe["email"].as_str().unwrap_or(""),
                probe["password"].as_str().unwrap_or(""),
            )
            .await?;
        if uid != probe["id"].as_str().unwrap_or("") {
            return Err("Probe user ID changed after upgrade.".to_owned());
        }
        let roles = ctx
            .rest_get(
                &ctx.service_key,
                &format!("/rest/v1/user_roles?select=role&user_id=eq.{uid}&order=role"),
                true,
            )
            .await?;
        if roles != probe["roles"] {
            return Err("Probe user roles changed after upgrade.".to_owned());
        }
        let lecturer_token = ctx
            .tokens
            .lock()
            .await
            .get("lecturer")
            .cloned()
            .ok_or_else(|| "Missing lecturer probe token".to_owned())?;
        let event_id = probe["event"]["id"].as_str().unwrap_or("");
        let after_event = ctx
            .rest_get(
                &lecturer_token,
                &format!("/rest/v1/personal_events?select=*&id=eq.{event_id}"),
                false,
            )
            .await?;
        let after_row = after_event
            .as_array()
            .and_then(|arr| arr.first())
            .ok_or_else(|| "Retained personal event missing".to_owned())?;
        assert_retained_private_event(&probe["event"], after_row)?;

        ctx.sign_in(
            "manager",
            probe["financialManager"]["email"].as_str().unwrap_or(""),
            probe["financialManager"]["password"].as_str().unwrap_or(""),
        )
        .await?;
        let retained = ctx
            .collect(
                &probe["financial"]["ids"],
                &FinancialDocRef {
                    id: probe["financial"]["contractDocument"]["id"]
                        .as_str()
                        .unwrap_or("")
                        .to_owned(),
                    version_id: probe["financial"]["contractDocument"]["versionId"]
                        .as_str()
                        .unwrap_or("")
                        .to_owned(),
                    sha256: probe["financial"]["contractDocument"]["sha256"]
                        .as_str()
                        .unwrap_or("")
                        .to_owned(),
                },
                &FinancialDocRef {
                    id: probe["financial"]["invoiceDocument"]["id"]
                        .as_str()
                        .unwrap_or("")
                        .to_owned(),
                    version_id: probe["financial"]["invoiceDocument"]["versionId"]
                        .as_str()
                        .unwrap_or("")
                        .to_owned(),
                    sha256: probe["financial"]["invoiceDocument"]["sha256"]
                        .as_str()
                        .unwrap_or("")
                        .to_owned(),
                },
            )
            .await?;
        assert_retained_financial_witness(&probe["financial"], &retained)?;
        let projected = existing_projection(&retained, &probe["financial"])?;
        json!({
            "kind": "accepted-financial-witness",
            "phase": mode,
            "claims": retained["ids"]["claimIds"].as_array().map(Vec::len).unwrap_or(0),
            "invoices": 1,
            "commissioned": !retained["ids"]["commissionedClaimId"].is_null(),
            "snapshotSha256": sha256_hex(&serde_json::to_vec(&projected).map_err(|e| e.to_string())?),
            "foreignDenied": true,
        })
    };

    println!(
        "PASS scoped existing password-only Auth/no factors/roles/private-event/scanned-file/accepted-finance/invoice {mode}"
    );
    println!("{receipt}");
    Ok(())
}

pub(super) async fn cli(args: &[OsString]) -> Result<(), String> {
    let [mode_os] = args else {
        return Err("Expected probe --create or --verify.".to_owned());
    };
    let mode = mode_os
        .to_str()
        .ok_or_else(|| "Invalid probe mode.".to_owned())?;
    run_upgrade_probe(mode).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    fn test_id(n: u64) -> String {
        format!("f7000000-0000-4000-8000-{n:012}")
    }

    fn digests_for_db(database: &Value) -> Value {
        let claims = database["claims"].as_array().unwrap();
        let sessions = database["sessions"].as_array().unwrap();
        Value::Array(
            claims
                .iter()
                .map(|claim| {
                    let cid = claim["id"].as_str().unwrap();
                    let terms = claim["terms"].as_str().unwrap();
                    json!({
                        "claimId": cid,
                        "termsSha256": sha256_hex(terms.as_bytes()),
                        "sessionsSha256": sessions_digest_for_claim(sessions, cid).unwrap(),
                    })
                })
                .collect(),
        )
    }

    fn witness_fixture(commissions: bool) -> Value {
        let claim_indices: &[u64] = if commissions { &[4, 5] } else { &[4] };
        let claims: Vec<Value> = claim_indices
            .iter()
            .map(|&n| {
                let amt = if n == 4 { 89.17 } else { 100.01 };
                json!({
                    "id": test_id(n),
                    "job_id": test_id(n + 10),
                    "lecturer_id": test_id(1),
                    "status": "confirmed",
                    "amount": amt,
                    "total_amount": amt,
                    "currency": "AUD",
                    "rate_unit": "fixed_total",
                    "contract_id": test_id(2),
                    "terms": "Exact original accepted conditions.",
                    "terms_version": 1,
                })
            })
            .collect();
        let contract_doc = json!({
            "id": test_id(6),
            "versionId": test_id(8),
            "sha256": "a".repeat(64),
        });
        let invoice_doc = json!({
            "id": test_id(7),
            "versionId": test_id(9),
            "sha256": "b".repeat(64),
        });
        let sessions: Vec<Value> = claims
            .iter()
            .enumerate()
            .flat_map(|(index, row)| {
                let cid = row["id"].as_str().unwrap().to_owned();
                [0usize, 1].into_iter().map(move |day| {
                    let d = 1 + index * 3 + day;
                    json!({
                        "id": test_id(20 + (index as u64) * 2 + (day as u64)),
                        "claim_id": cid,
                        "lecturer_id": test_id(1),
                        "starts_at": format!("2039-01-0{d}T08:00:00+00:00"),
                        "ends_at": format!("2039-01-0{d}T09:00:00+00:00"),
                        "released_at": null,
                    })
                })
            })
            .collect();
        let items: Vec<Value> = claims
            .iter()
            .map(|row| {
                json!({
                    "claim_id": row["id"],
                    "invoice_id": test_id(3),
                    "active": true,
                })
            })
            .collect();
        let total = if commissions { 189.18 } else { 89.17 };
        let invoices = vec![json!({
            "id": test_id(3),
            "user_id": test_id(1),
            "total_amount": total,
            "currency": "AUD",
            "status": "submitted",
            "document_version_id": test_id(9),
        })];
        let database = json!({
            "claims": claims,
            "sessions": sessions,
            "contracts": [{ "id": test_id(2), "user_id": test_id(1), "document_version_id": test_id(8) }],
            "receipts": [{
                "id": test_id(10),
                "contract_id": test_id(2),
                "user_id": test_id(1),
                "document_sha256": "a".repeat(64),
            }],
            "invoices": invoices.clone(),
            "items": items,
            "payments": [],
            "versions": [
                {
                    "id": test_id(8),
                    "document_id": test_id(6),
                    "status": "clean",
                    "sha256": "a".repeat(64),
                },
                {
                    "id": test_id(9),
                    "document_id": test_id(7),
                    "status": "clean",
                    "sha256": "b".repeat(64),
                }
            ],
            "revenue": if commissions {
                json!([{
                    "claim_id": test_id(5),
                    "job_id": test_id(15),
                    "currency": "AUD",
                    "gross_total_amount": 271.83,
                    "platform_total_amount": 171.82,
                    "lecturer_net_total_amount": 100.01,
                    "platform_percent": 63.21,
                }])
            } else {
                json!([])
            },
        });
        let accepted_digests = digests_for_db(&database);
        json!({
            "version": 1,
            "ids": {
                "actorId": test_id(1),
                "contractId": test_id(2),
                "invoiceId": test_id(3),
                "claimIds": claim_indices.iter().map(|&n| test_id(n)).collect::<Vec<_>>(),
                "commissionedClaimId": if commissions { json!(test_id(5)) } else { Value::Null },
            },
            "contractDocument": contract_doc,
            "invoiceDocument": invoice_doc,
            "ownClaims": database["claims"],
            "ownInvoiceRows": invoices,
            "contract": { "id": test_id(2), "document_version_id": test_id(8), "sha256": "a".repeat(64) },
            "invoice": { "id": test_id(3), "total_amount": total, "currency": "AUD", "status": "submitted", "document_version_id": test_id(9) },
            "commission": if commissions {
                json!([{
                    "claim_id": test_id(5),
                    "gross_total_amount": 271.83,
                    "platform_total_amount": 171.82,
                    "lecturer_net_total_amount": 100.01,
                }])
            } else {
                json!([])
            },
            "database": database,
            "acceptedDigests": accepted_digests,
        })
    }

    #[test]
    fn retained_private_event_requires_exact_old_fields_and_defaults() {
        let before = json!({
            "id": test_id(1),
            "title": "Fictional appointment",
            "time_zone": "Europe/Berlin",
        });
        let migrated = json!({
            "id": test_id(1),
            "title": "Fictional appointment",
            "time_zone": "Europe/Berlin",
            "description": "",
            "meeting_url": "",
            "edit_version": 1,
        });
        assert!(assert_retained_private_event(&before, &migrated).is_ok());
        let mut altered = migrated.clone();
        altered["title"] = json!("Changed");
        assert!(assert_retained_private_event(&before, &altered).is_err());
        let mut extra = migrated.clone();
        extra["extra"] = json!(true);
        assert!(assert_retained_private_event(&before, &extra).is_err());
    }

    #[test]
    fn canonical_probe_uuid_accepts_hex_and_rejects_injection() {
        for value in [
            test_id(77),
            "ABCDEF01-00AB-4CDE-8F01-0123456789AB".to_owned(),
            "ffffffff-ffff-ffff-ffff-ffffffffffff".to_owned(),
            "00000000-0000-0000-0000-000000000000".to_owned(),
        ] {
            assert_eq!(
                canonical_probe_uuid(&value).unwrap(),
                value.to_ascii_lowercase()
            );
        }
        for bad in [
            "FICTIONAL_PRIVATE_BYTES".to_owned(),
            format!("{}\n", test_id(77)),
            format!("{}/../../private", test_id(77)),
            format!("https://example.invalid/{}", test_id(77)),
            test_id(77)[1..].to_owned(),
        ] {
            assert_eq!(
                canonical_probe_uuid(&bad).unwrap_err(),
                "A canonical probe UUID is required."
            );
        }
    }

    #[test]
    fn financial_witness_validation_and_projection_checks() {
        for missing in [
            json!(null),
            json!({}),
            json!({ "version": 1 }),
            json!({ "version": 1, "ids": { "claimIds": [] } }),
        ] {
            assert!(assert_financial_witness(&missing).is_err());
        }
        for comm in [false, true] {
            let before = witness_fixture(comm);
            assert!(assert_financial_witness(&before).is_ok());
            assert!(assert_retained_financial_witness(&before, &before.clone()).is_ok());
        }

        let before = witness_fixture(true);
        let mut with_extra = before.clone();
        for row in with_extra["database"]["claims"].as_array_mut().unwrap() {
            row["new_future_column"] = json!("default");
        }
        for row in with_extra["ownClaims"].as_array_mut().unwrap() {
            row["new_future_column"] = json!("default");
        }
        assert!(assert_retained_financial_witness(&before, &with_extra).is_ok());

        let mut tampered_amount = before.clone();
        tampered_amount["database"]["claims"][0]["amount"] = json!(89.18);
        tampered_amount["ownClaims"][0]["amount"] = json!(89.18);
        assert!(assert_retained_financial_witness(&before, &tampered_amount).is_err());

        let mut tampered_split = before.clone();
        tampered_split["database"]["revenue"][0]["platform_total_amount"] = json!(171.81);
        tampered_split["database"]["revenue"][0]["lecturer_net_total_amount"] = json!(100.02);
        assert!(assert_retained_financial_witness(&before, &tampered_split).is_err());

        let mut tampered_hash = before.clone();
        tampered_hash["database"]["versions"][1]["sha256"] = json!("c".repeat(64));
        assert!(assert_retained_financial_witness(&before, &tampered_hash).is_err());
    }

    #[test]
    fn financial_pdf_has_valid_xref_and_rejects_operators() {
        let bytes = financial_probe_pdf("Fictional existing record.").unwrap();
        let text = String::from_utf8(bytes.clone()).unwrap();
        assert!(text.starts_with("%PDF-1.7"));
        let startxref_pos = text.find("startxref\n").unwrap() + "startxref\n".len();
        let end_pos = text[startxref_pos..].find('\n').unwrap();
        let offset: usize = text[startxref_pos..startxref_pos + end_pos]
            .parse()
            .unwrap();
        assert_eq!(&bytes[offset..offset + 4], b"xref");
        assert!(text.contains("/Type /Catalog"));
        assert!(financial_probe_pdf("unsafe (PDF) operators").is_err());
    }

    #[test]
    fn snapshot_plan_validates_ids_and_separates_variables() {
        let ids = FinancialIds {
            actor_id: test_id(1),
            contract_id: test_id(2),
            invoice_id: test_id(3),
            claim_ids: vec![test_id(4), test_id(5)],
            commissioned_claim_id: Some(test_id(5)),
        };
        let plan = financial_snapshot_plan_with(&ids, Some(true), |variant| {
            assert_eq!(variant, "two-revenue");
            Ok(concat!(
                "begin ",
                "read only; select :'actorId', :'contractId', :'invoiceId', :'claim1', :'claim2';"
            )
            .to_owned())
        })
        .unwrap();
        assert_eq!(plan.variables.len(), 5);
        for (_, val) in &plan.variables {
            assert!(!plan.statement.contains(val));
        }

        let dup_ids = FinancialIds {
            claim_ids: vec![test_id(1), test_id(1)],
            ..ids.clone()
        };
        assert!(financial_snapshot_plan_with(&dup_ids, None, |_| Ok(String::new())).is_err());
        let bad_comm = FinancialIds {
            commissioned_claim_id: Some(test_id(99)),
            ..ids
        };
        assert!(financial_snapshot_plan_with(&bad_comm, None, |_| Ok(String::new())).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn ledger_round_trips_and_refuses_symlinks_and_unsafe_permissions() {
        use std::os::unix::fs::{PermissionsExt, symlink};

        let dir = tempfile::tempdir().unwrap();
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
        let probe = json!({
            "owner": format!("luminovia-portal-test-{}", "a".repeat(24)),
            "documentId": test_id(77),
            "financial": witness_fixture(true),
        });
        write_upgrade_probe_ledger(&probe, dir.path()).unwrap();
        let file = dir.path().join(LEDGER_NAME);
        assert_eq!(read_private_json(&file).unwrap(), Some(probe.clone()));
        assert!(write_upgrade_probe_ledger(&probe, dir.path()).is_err());

        let unsafe_dir = tempfile::tempdir().unwrap();
        fs::set_permissions(unsafe_dir.path(), fs::Permissions::from_mode(0o755)).unwrap();
        assert!(write_upgrade_probe_ledger(&probe, unsafe_dir.path()).is_err());

        let sym_dir = tempfile::tempdir().unwrap();
        fs::set_permissions(sym_dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
        let retained = sym_dir.path().join("retained.json");
        fs::write(&retained, r#"{"retained":true}"#).unwrap();
        fs::set_permissions(&retained, fs::Permissions::from_mode(0o600)).unwrap();
        let sym_target = sym_dir.path().join(LEDGER_NAME);
        symlink(&retained, &sym_target).unwrap();
        assert!(write_upgrade_probe_ledger(&probe, sym_dir.path()).is_err());
        assert!(read_private_json(&sym_target).is_err());
    }

    struct MockProbeBackend {
        commissions: bool,
        failure: Option<&'static str>,
        trace: Arc<Mutex<Vec<String>>>,
        claimed: Arc<Mutex<u64>>,
        state: Arc<Mutex<Value>>,
    }

    impl ProbeBackend for MockProbeBackend {
        async fn rpc(&self, actor: &str, name: &str, args: Value) -> Result<Value, String> {
            self.trace.lock().unwrap().push(format!("{actor}:{name}"));
            if self.failure == Some(name) {
                return Err(format!("Rejected {name}"));
            }
            Ok(match name {
                "register_executed_contract" => json!(test_id(2)),
                "create_job" => json!(test_id(14)),
                "create_commission_job" => json!(test_id(15)),
                "job_offers" => json!([
                    { "id": test_id(14), "amount": 89.17, "total_amount": 89.17, "terms_version": 1 },
                    { "id": test_id(15), "amount": 100.01, "total_amount": 100.01, "terms_version": 1700003 },
                ]),
                "claim_job" => {
                    assert!(args.get("p_user_id").is_none());
                    let mut c = self.claimed.lock().unwrap();
                    let id = test_id(4 + *c);
                    *c += 1;
                    json!({
                        "status": if self.failure == Some("unconfirmed") { "terms_changed" } else { "confirmed" },
                        "claim_id": id,
                    })
                }
                "submit_invoice" => json!(test_id(3)),
                _ => json!(test_id(10)),
            })
        }

        async fn legacy_job_offer(&self, job_id: &str) -> Result<Value, String> {
            self.trace
                .lock()
                .unwrap()
                .push("exact-legacy-quote".to_owned());
            let amt = if job_id == test_id(14) { 89.17 } else { 100.01 };
            Ok(json!({ "id": job_id, "amount": amt, "total_amount": amt, "terms_version": 1 }))
        }

        async fn upload(
            &self,
            actor: &str,
            bytes: &[u8],
            kind: &str,
        ) -> Result<FinancialDocRef, String> {
            self.trace
                .lock()
                .unwrap()
                .push(format!("{actor}:upload:{kind}"));
            let digest = sha256_hex(bytes);
            let (id, ver_id) = match kind {
                "cv" => (test_id(30), test_id(31)),
                "contract" => (test_id(6), test_id(8)),
                _ => (test_id(7), test_id(9)),
            };
            if kind != "cv" {
                let mut st = self.state.lock().unwrap();
                let idx = if kind == "contract" { 0 } else { 1 };
                st["database"]["versions"][idx]["sha256"] = json!(digest);
                let doc_key = if kind == "contract" {
                    "contractDocument"
                } else {
                    "invoiceDocument"
                };
                st[doc_key]["sha256"] = json!(digest);
            }
            Ok(FinancialDocRef {
                id,
                version_id: ver_id,
                sha256: digest,
            })
        }

        async fn collect(
            &self,
            ids: &Value,
            contract_doc: &FinancialDocRef,
            invoice_doc: &FinancialDocRef,
        ) -> Result<Value, String> {
            self.trace.lock().unwrap().push("collect".to_owned());
            let mut st = self.state.lock().unwrap().clone();
            st["ids"] = ids.clone();
            st["contractDocument"] = serde_json::to_value(contract_doc).unwrap();
            st["invoiceDocument"] = serde_json::to_value(invoice_doc).unwrap();
            let _ = self.commissions;
            Ok(st)
        }

        async fn wait_until_delivered(&self, _ends_at_ms: i64) -> Result<(), String> {
            self.trace
                .lock()
                .unwrap()
                .push("delivery-elapsed".to_owned());
            if self.failure == Some("delivery-elapsed") {
                return Err("Fictional delivery clock did not elapse".to_owned());
            }
            Ok(())
        }
    }

    #[tokio::test]
    async fn create_financial_witness_orchestration_and_failures() {
        let trace = Arc::new(Mutex::new(Vec::new()));
        let backend = MockProbeBackend {
            commissions: true,
            failure: None,
            trace: Arc::clone(&trace),
            claimed: Arc::new(Mutex::new(0)),
            state: Arc::new(Mutex::new(witness_fixture(true))),
        };
        let witness = create_financial_witness(
            &backend,
            &CreateWitnessOptions {
                actor_id: test_id(1),
                commissions: true,
                offer_projection_available: true,
                role_pricing_available: false,
            },
        )
        .await
        .unwrap();
        assert!(assert_financial_witness(&witness).is_ok());
        assert_eq!(
            *trace.lock().unwrap(),
            vec![
                "lecturer:upload:cv",
                "lecturer:upload:contract",
                "manager:register_executed_contract",
                "lecturer:acknowledge_contract",
                "manager:create_job",
                "lecturer:job_offers",
                "lecturer:claim_job",
                "manager:create_commission_job",
                "lecturer:job_offers",
                "lecturer:claim_job",
                "lecturer:upload:invoice",
                "delivery-elapsed",
                "lecturer:submit_invoice",
                "collect",
            ]
        );

        let blocked = MockProbeBackend {
            commissions: true,
            failure: None,
            trace: Arc::new(Mutex::new(Vec::new())),
            claimed: Arc::new(Mutex::new(0)),
            state: Arc::new(Mutex::new(witness_fixture(true))),
        };
        let err = create_financial_witness(
            &blocked,
            &CreateWitnessOptions {
                actor_id: test_id(1),
                commissions: true,
                offer_projection_available: false,
                role_pricing_available: true,
            },
        )
        .await
        .unwrap_err();
        assert!(err.contains("actor quote API"));
        assert!(blocked.trace.lock().unwrap().is_empty());
    }
}
