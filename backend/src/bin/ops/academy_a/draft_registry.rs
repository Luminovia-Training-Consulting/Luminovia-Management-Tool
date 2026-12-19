//! Registry I/O, advisory locking, and draft planning helpers.

use super::AcademyError;
use super::common::{
    MAX_REG_BYTES, RESERVED_ROOTS, checkout_root, decide_registry, read_private_file,
    require_private_directory, write_private_file_atomic,
};
use super::draft_parse::parse_draft;
use super::draft_schema::{
    AcademyCustomerDraft, DraftReceipt, DraftRegistry, LicenceReceipt, academy_paths_overlap,
};
use luminovia_backend::hex::is_lower_hex;
use luminovia_backend::identifiers::is_uuid_any_case;
use serde_json::{Value, json};
use std::fs::{self, OpenOptions};
use std::io::Read;
use std::path::Path;

pub const REGISTRY_FILE: &str = "approved-drafts.json";
pub const LOCK_FILE: &str = ".academy-drafts.lock";

#[derive(Clone, Debug)]
pub struct PlannedDraft {
    pub draft: AcademyCustomerDraft,
    pub runtime: Value,
    pub unsigned_licence_selection: Value,
    pub approval_sha256: String,
}

fn inside(candidate: &Path, parent: &Path) -> bool {
    candidate == parent || candidate.starts_with(parent)
}

pub fn require_registry_root(root: &Path) -> Result<(), AcademyError> {
    let checkout = fs::canonicalize(checkout_root()).unwrap_or_else(|_| checkout_root());
    if !root.is_absolute() {
        return Err(AcademyError::new(
            "academy_registry_root",
            "Use a private registry directory outside the checkout and runtime.",
        ));
    }
    let canon = fs::canonicalize(root).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            AcademyError::new(
                "ENOENT",
                "Could not open or update the private draft files.",
            )
        } else {
            AcademyError::new(
                "academy_registry_root",
                "Use a private registry directory outside the checkout and runtime.",
            )
        }
    })?;
    if canon != root
        || inside(&canon, &checkout)
        || RESERVED_ROOTS
            .iter()
            .any(|r| academy_paths_overlap(&canon.to_string_lossy(), r))
    {
        return Err(AcademyError::new(
            "academy_registry_root",
            "Use a private registry directory outside the checkout and runtime.",
        ));
    }
    require_private_directory(root, "academy_registry_private").map_err(|_| {
        AcademyError::new(
            "academy_registry_private",
            "The registry directory must be private to the current operator.",
        )
    })
}

pub fn read_private_outside_checkout(
    path: &Path,
    max_bytes: usize,
) -> Result<Vec<u8>, AcademyError> {
    let checkout = fs::canonicalize(checkout_root()).unwrap_or_else(|_| checkout_root());
    if !path.is_absolute() {
        return Err(AcademyError::new(
            "academy_private_input",
            "Use an absolute private input outside the checkout.",
        ));
    }
    let canon = fs::canonicalize(path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            AcademyError::new("ENOENT", "ENOENT")
        } else {
            AcademyError::new(
                "academy_private_input",
                "Use an absolute private input outside the checkout.",
            )
        }
    })?;
    if canon != path || inside(&canon, &checkout) {
        return Err(AcademyError::new(
            "academy_private_input",
            "Use an absolute private input outside the checkout.",
        ));
    }
    read_private_file(path, max_bytes, "academy_private_input").map_err(|e| {
        if e.code == "ENOENT" {
            e
        } else {
            AcademyError::new(
                "academy_private_input",
                "The input file must be private to the current operator.",
            )
        }
    })
}

pub fn read_private_json(path: &Path, max_bytes: usize) -> Result<Value, AcademyError> {
    let bytes = read_private_outside_checkout(path, max_bytes)?;
    serde_json::from_slice(&bytes).map_err(|_| {
        AcademyError::new(
            "academy_private_json",
            "The private input is not valid UTF-8 JSON.",
        )
    })
}

pub fn project_draft(receipt: &DraftReceipt) -> Value {
    let mut licence = serde_json::Map::new();
    licence.insert(
        "release_commit".to_owned(),
        json!(receipt.draft.licence.release_commit),
    );
    licence.insert("limits".to_owned(), json!(receipt.draft.licence.limits));
    if let Some(ref pkg) = receipt.draft.licence.lms_package {
        licence.insert("lms_package".to_owned(), json!(pkg));
    }
    json!({
        "installation_id": receipt.installation_id,
        "approval_sha256": receipt.approval_sha256,
        "approved_at": receipt.approved_at,
        "draft": {
            "request_id": receipt.draft.request_id,
            "target": { "edition": receipt.draft.target.edition },
            "licence": Value::Object(licence),
        },
    })
}

pub fn project_licence(receipt: Option<&LicenceReceipt>) -> Value {
    match receipt {
        None => Value::Null,
        Some(r) => json!({
            "request": r.request,
            "installation_id": r.installation_id,
            "tier": r.tier,
            "licence_sha256": r.licence_sha256,
            "recorded_at": r.recorded_at,
        }),
    }
}

pub fn handoff_target(receipt: &DraftReceipt) -> Value {
    json!({
        "installation_id": receipt.installation_id,
        "edition": receipt.draft.target.edition,
        "portal_origin": receipt.draft.target.portal_origin,
        "runtime_directory": receipt.draft.target.runtime_directory,
        "source_revision": receipt.draft.licence.release_commit,
    })
}

/// Compute canonical draft runtime targets and approval digest without secrets.
pub fn plan_customer_academy_draft(input: &Value) -> Result<PlannedDraft, AcademyError> {
    let draft = parse_draft(input)?;
    let wire = serde_json::to_string(&draft)
        .map_err(|e| AcademyError::new("academy_draft_plan", e.to_string()))?;
    let plan = decide_registry("draft-plan", json!({ "drafts": [wire] }), None)?;
    if plan.get("error").and_then(Value::as_str) == Some("invalid_target") {
        return Err(AcademyError::new(
            "academy_draft_invalid",
            "Invalid draft fields: target.portal_origin, target.runtime_directory",
        ));
    }
    let id = plan
        .pointer("/runtime/installation_id")
        .and_then(Value::as_str)
        .unwrap_or("");
    let sel_id = plan
        .pointer("/unsigned_licence_selection/installation_id")
        .and_then(Value::as_str)
        .unwrap_or("");
    let approval = plan
        .get("approval_sha256")
        .and_then(Value::as_str)
        .unwrap_or("");
    if !is_uuid_any_case(id) || sel_id != id || !is_lower_hex(approval, 64) {
        return Err(AcademyError::new(
            "academy_draft_plan",
            "Invalid Academy draft plan.",
        ));
    }
    Ok(PlannedDraft {
        draft,
        runtime: plan["runtime"].clone(),
        unsigned_licence_selection: plan["unsigned_licence_selection"].clone(),
        approval_sha256: approval.to_owned(),
    })
}

pub fn read_registry(
    root: &Path,
    candidate: Option<&PlannedDraft>,
) -> Result<(DraftRegistry, Option<DraftReceipt>), AcademyError> {
    let path = root.join(REGISTRY_FILE);
    let registry: DraftRegistry = match read_private_json(&path, MAX_REG_BYTES) {
        Ok(val) => serde_json::from_value(val).map_err(|_| {
            AcademyError::new(
                "academy_registry_schema",
                "The private draft registry does not match its schema.",
            )
        })?,
        Err(e) if e.code == "ENOENT" => DraftRegistry {
            version: 1,
            drafts: Vec::new(),
            licences: None,
            fulfilments: None,
        },
        Err(e) => return Err(e),
    };
    if registry.version != 1 {
        return Err(AcademyError::new(
            "academy_registry_schema",
            "The private draft registry does not match its schema.",
        ));
    }
    let drafts_payload: Vec<Value> = registry
        .drafts
        .iter()
        .map(|r| {
            let wire = serde_json::to_string(&r.draft).unwrap_or_default();
            json!({
                "wire": wire,
                "installation_id": r.installation_id,
                "approval_sha256": r.approval_sha256,
            })
        })
        .collect();
    let cand_val = candidate.map(|c| {
        json!({
            "wire": serde_json::to_string(&c.draft).unwrap_or_default(),
            "installation_id": c.runtime["installation_id"],
            "approval_sha256": c.approval_sha256,
        })
    });
    let mut args = json!({ "drafts": drafts_payload });
    if let Some(c) = cand_val {
        args["candidate"] = c;
    }
    let decision = decide_registry("verify-drafts", args, None)?;
    if decision.get("conflict").and_then(Value::as_bool) == Some(true) {
        return Err(AcademyError::new(
            "academy_draft_conflict",
            "This request already has a different approved draft.",
        ));
    }
    if decision.get("conflict").and_then(Value::as_bool) != Some(false) {
        return Err(AcademyError::new(
            "academy_registry_conflict",
            "The private draft registry has conflicting or modified receipts.",
        ));
    }
    let existing = match decision.get("existing_index") {
        Some(Value::Null) | None => None,
        Some(v) => {
            let idx = v
                .as_u64()
                .and_then(|u| usize::try_from(u).ok())
                .ok_or_else(|| {
                    AcademyError::new(
                        "academy_registry_conflict",
                        "The private draft registry has conflicting or modified receipts.",
                    )
                })?;
            Some(
                registry
                    .drafts
                    .get(idx)
                    .ok_or_else(|| {
                        AcademyError::new(
                            "academy_registry_conflict",
                            "The private draft registry has conflicting or modified receipts.",
                        )
                    })?
                    .clone(),
            )
        }
    };
    Ok((registry, existing))
}

pub fn with_registry_lock<T, F>(root: &Path, op: F) -> Result<T, AcademyError>
where
    F: FnOnce() -> Result<T, AcademyError>,
{
    let lock_path = root.join(LOCK_FILE);
    #[cfg(unix)]
    let file = {
        use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
        let f = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .mode(0o600)
            .open(&lock_path)
            .map_err(|_| {
                AcademyError::new(
                    "ENOENT",
                    "Could not open or update the private draft files.",
                )
            })?;
        let meta = f.metadata().map_err(|_| {
            AcademyError::new(
                "ENOENT",
                "Could not open or update the private draft files.",
            )
        })?;
        if !meta.is_file()
            || meta.uid() != crate::ops::local_ops::current_uid()
            || (meta.mode() & 0o077) != 0
            || meta.nlink() != 1
        {
            return Err(AcademyError::new(
                "academy_registry_lock",
                "The registry lock is not an operator-private file.",
            ));
        }
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            match rustix::fs::flock(&f, rustix::fs::FlockOperation::NonBlockingLockExclusive) {
                Ok(()) => break,
                Err(_) if std::time::Instant::now() < deadline => {
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
                Err(_) => {
                    return Err(AcademyError::new(
                        "academy_registry_lock_busy",
                        "Could not lock the draft registry. Retry when it is available.",
                    ));
                }
            }
        }
        f
    };
    #[cfg(not(unix))]
    let file = {
        OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(&lock_path)
            .map_err(|_| {
                AcademyError::new(
                    "ENOENT",
                    "Could not open or update the private draft files.",
                )
            })?
    };
    let result = op();
    drop(file);
    result
}

pub fn write_registry(root: &Path, registry: &DraftRegistry) -> Result<(), AcademyError> {
    let mut bytes = serde_json::to_vec_pretty(registry)
        .map_err(|e| AcademyError::new("academy_registry_write", e.to_string()))?;
    bytes.push(b'\n');
    if bytes.len() > MAX_REG_BYTES {
        return Err(AcademyError::new(
            "academy_registry_full",
            "The private draft registry is full.",
        ));
    }
    write_private_file_atomic(root, &root.join(REGISTRY_FILE), &bytes, true)
}

fn read_stored_settings_stdin() -> Result<Value, AcademyError> {
    let mut buf = Vec::new();
    std::io::stdin()
        .lock()
        .take(16385)
        .read_to_end(&mut buf)
        .map_err(|e| AcademyError::new("academy_stdin", e.to_string()))?;
    if buf.len() > 16384 {
        return Err(AcademyError::new(
            "academy_settings_size",
            "The settings receipt is too large.",
        ));
    }
    let val: Value = serde_json::from_slice(&buf).map_err(|_| {
        AcademyError::new(
            "academy_settings_json",
            "The settings receipt is not valid UTF-8 JSON.",
        )
    })?;
    Ok(val.get("settings").cloned().unwrap_or(val))
}

pub fn load_plan(root: &Path, source_path: &str) -> Result<PlannedDraft, AcademyError> {
    require_registry_root(root)?;
    let reg = root.join(REGISTRY_FILE);
    let lock = root.join(LOCK_FILE);
    if Path::new(source_path) == reg || Path::new(source_path) == lock {
        return Err(AcademyError::new(
            "academy_private_input",
            "Choose a separate private draft input.",
        ));
    }
    let input = if source_path == "-" {
        read_stored_settings_stdin()?
    } else {
        read_private_json(Path::new(source_path), 16 * 1024)?
    };
    let plan = plan_customer_academy_draft(&input)?;
    if academy_paths_overlap(
        &root.to_string_lossy(),
        &plan.draft.target.runtime_directory,
    ) {
        return Err(AcademyError::new(
            "academy_runtime_overlap",
            "Choose a runtime directory separate from the draft registry.",
        ));
    }
    Ok(plan)
}

pub fn public_review(plan: &PlannedDraft, status: &str) -> Value {
    let d = &plan.draft;
    let mut out = json!({
        "status": status,
        "request_id": d.request_id,
        "installation_id": plan.runtime["installation_id"],
        "purpose": d.purpose,
        "edition": plan.runtime["edition"],
        "portal_origin": plan.runtime["portal_origin"],
        "domain_status": d.target.domain_status,
        "locale": d.preferences.locale,
        "time_zone": d.preferences.time_zone,
        "theme": d.branding.theme,
        "data_region": d.target.data_region,
        "tls": d.target.tls,
        "smtp_mode": d.smtp_mode,
        "backup_retention_days": d.backup_retention_days,
        "licensed_limits": d.licence.limits,
        "release_commit": d.licence.release_commit,
        "approval": format!("APPROVE {}", plan.approval_sha256),
    });
    if let Some(pkg) = &d.licence.lms_package {
        out["lms_package"] = json!(pkg);
    }
    out
}

pub fn history_input(registry: &DraftRegistry) -> Value {
    let drafts: Vec<Value> = registry.drafts.iter().map(project_draft).collect();
    let licences: Vec<Value> = registry
        .licences
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .map(|l| {
            json!({
                "request": serde_json::to_string(&l.request).unwrap_or_default(),
                "installation_id": l.installation_id,
                "approval_sha256": l.approval_sha256,
                "tier": l.tier,
                "licence_sha256": l.licence_sha256,
                "recorded_at": l.recorded_at,
                "envelope": l.envelope,
            })
        })
        .collect();
    json!({ "drafts": drafts, "licences": licences })
}

pub fn selected<'a, T>(rows: &'a [T], val: &Value) -> Result<Option<&'a T>, AcademyError> {
    if val.is_null() {
        return Ok(None);
    }
    let idx = val
        .as_u64()
        .and_then(|u| usize::try_from(u).ok())
        .and_then(|i| rows.get(i))
        .ok_or_else(|| {
            AcademyError::new("academy_registry_index", "Invalid Academy registry index.")
        })?;
    Ok(Some(idx))
}

pub fn read_plan(plan: &Value) -> Result<(Value, String, String), AcademyError> {
    let tier = plan.get("tier").and_then(Value::as_str).unwrap_or("");
    let terms_str = plan.get("terms").and_then(Value::as_str).unwrap_or("");
    let approval = plan
        .get("approval_sha256")
        .and_then(Value::as_str)
        .unwrap_or("");
    if !matches!(tier, "trial" | "licensed") || terms_str.is_empty() || !is_lower_hex(approval, 64)
    {
        return Err(AcademyError::new(
            "academy_registry_rejected",
            "Academy registry decision rejected. Check the approved terms, receipt chain and operator version.",
        ));
    }
    let terms: Value = serde_json::from_str(terms_str).map_err(|_| {
        AcademyError::new(
            "academy_registry_rejected",
            "Academy registry decision rejected.",
        )
    })?;
    Ok((terms, tier.to_owned(), approval.to_owned()))
}
