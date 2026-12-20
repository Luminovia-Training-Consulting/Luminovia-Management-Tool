//! Single-use physical checkpoints for the installed, fenced KVM instance.
//! The caller owns the maintenance lock. No command accepts arbitrary mounts.
use super::host_files as files;
mod fingerprint;
#[cfg(test)]
pub(super) mod fixture;
mod mounts;
use super::host_services as services;
mod swap;

use super::preflight::{copy, docker};
use fingerprint::{Fingerprint, fingerprint};
use mounts::Mount;
use serde::{Deserialize, Serialize};
use std::{
    io,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

pub(super) const ROOT: &str = "/opt/luminovia-portal";
const INVALID: &str = "invalid_runtime_checkpoint";
const FORMAT: &str = "luminovia-atomic-runtime-checkpoint-v2";
type Outcome<T> = Result<T, &'static str>;

#[derive(Deserialize, Serialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Status {
    Incomplete,
    Complete,
    Restoring,
    RestoreSwapFailed,
    DataRestoredPendingHealth,
    Restored,
    Released,
}

#[derive(Deserialize, Serialize, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Fence {
    device: u64,
    inode: u64,
    changed: i64,
    nanos: i64,
}

pub(super) fn fence(root: &Path) -> Outcome<Fence> {
    files::gate(root)?;
    let m = root
        .join("www/maintenance.enabled")
        .symlink_metadata()
        .map_err(|_| INVALID)?;
    if !m.is_file()
        || m.nlink() != 1
        || m.uid() != rustix::process::geteuid().as_raw()
        || m.mode() & 0o022 != 0
    {
        return Err(INVALID);
    }
    Ok(Fence {
        device: m.dev(),
        inode: m.ino(),
        changed: m.ctime(),
        nanos: m.ctime_nsec(),
    })
}

#[derive(Serialize, Deserialize)]
struct Entry {
    #[serde(flatten)]
    mount: Mount,
    #[serde(skip_serializing_if = "Option::is_none")]
    fingerprint: Option<Fingerprint>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Record {
    format: String,
    id: String,
    status: Status,
    root: PathBuf,
    backup: PathBuf,
    created_at: String,
    updated_at: String,
    no_edge: bool,
    fence: Fence,
    mounts: Vec<Entry>,
    failed_data_preserved: bool,
}

impl Record {
    fn dir(&self) -> PathBuf {
        self.backup.join("rollback-state")
    }
    fn save(&mut self, status: Status) -> Outcome<()> {
        self.status = status;
        self.updated_at = jiff::Timestamp::now().to_string();
        files::save(&self.dir().join("manifest.json"), self)
    }
    fn check(&self) -> Outcome<()> {
        if fence(&self.root)? != self.fence {
            return Err("runtime_checkpoint_fence_changed");
        }
        let state: serde_json::Value =
            serde_json::from_slice(&files::read(&self.root.join("private/updates/state.json"))?)
                .map_err(|_| INVALID)?;
        if state.get("checkpointOwner").and_then(|v| v.as_str()) != Some("runtime-checkpoint-v2")
            || state.get("lastBackup").and_then(|v| v.as_str()) != self.backup.to_str()
        {
            return Err("runtime_checkpoint_backup_changed");
        }
        Ok(())
    }
    fn matches(&self, mounts: &[Mount]) -> Outcome<()> {
        if !self.mounts.iter().map(|e| &e.mount).eq(mounts) {
            return Err("runtime_recovery_mount_identity_changed");
        }
        for item in mounts {
            let m = item.source.symlink_metadata().map_err(|_| INVALID)?;
            if !m.is_dir() || m.dev() != self.backup.metadata().map_err(|_| INVALID)?.dev() {
                return Err("recovery_cross_filesystem_mount_requires_review");
            }
        }
        Ok(())
    }
    fn begin(root: &Path, backup: &Path, no_edge: bool, mounts: Vec<Mount>) -> Outcome<Self> {
        let now = jiff::Timestamp::now().to_string();
        let mut record = Self {
            format: FORMAT.into(),
            id: luminovia_backend::hex::random_hex(16).expect("system RNG unavailable"),
            status: Status::Incomplete,
            root: root.into(),
            backup: backup.into(),
            created_at: now.clone(),
            updated_at: now,
            no_edge,
            fence: fence(root)?,
            mounts: vec![],
            failed_data_preserved: false,
        };
        record.check()?;
        if mounts.is_empty() {
            return Err(INVALID);
        }
        let mut size = 0u64;
        for mount in mounts {
            size = size
                .checked_add(fingerprint::live_size(&mount.source)?)
                .ok_or(INVALID)?;
            record.mounts.push(Entry {
                mount,
                fingerprint: None,
            });
        }
        files::space(backup, size.checked_mul(2).ok_or(INVALID)?)?;
        let dir = record.dir();
        files::create(&dir)?;
        files::create(&dir.join("copies"))?;
        files::save(&dir.join(".owner"), &record.id)?;
        record.save(Status::Incomplete)?;
        Ok(record)
    }
    fn load(root: &Path, request: &Request, status: Status) -> Outcome<Self> {
        let dir = request.backup.join("rollback-state");
        let s: Self = serde_json::from_slice(&files::read(&dir.join("manifest.json"))?)
            .map_err(|_| INVALID)?;
        let owner: String =
            serde_json::from_slice(&files::read(&dir.join(".owner"))?).map_err(|_| INVALID)?;
        if s.format != FORMAT
            || s.id != owner
            || s.status != status
            || s.root != root
            || s.backup != request.backup
            || s.no_edge != request.no_edge
            || s.mounts.is_empty()
            || request.id.as_ref() != Some(&s.id)
        {
            return Err("invalid_or_consumed_runtime_checkpoint");
        }
        s.check()?;
        Ok(s)
    }
    async fn capture(&mut self) -> Outcome<()> {
        self.check()?;
        let mut total = 0u64;
        for item in &mut self.mounts {
            let fp = fingerprint(&item.mount.source)?;
            total = total.checked_add(fp.bytes).ok_or(INVALID)?;
            item.fingerprint = Some(fp);
        }
        files::space(&self.backup, total.checked_mul(2).ok_or(INVALID)?)?;
        let copies = self.dir().join("copies");
        for item in &self.mounts {
            verified_copy(
                &item.mount.source,
                &copies.join(&item.mount.id),
                item.fingerprint.as_ref().ok_or(INVALID)?,
            )
            .await?;
        }
        self.check()?;
        self.save(Status::Complete)
    }
}

async fn verified_copy(source: &Path, target: &Path, expected: &Fingerprint) -> Outcome<()> {
    files::create(target)?;
    copy(source, target, 600).await?;
    if &fingerprint(target)? != expected {
        return Err("recovery_checkpoint_copy_mismatch");
    }
    Ok(())
}

#[derive(Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Action {
    Capture,
    Restore,
    Confirm,
    Release,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    action: Action,
    backup: PathBuf,
    no_edge: bool,
    public_unblocked: bool,
    id: Option<String>,
}

async fn run(root: &Path, request: Request) -> Outcome<Record> {
    if request.public_unblocked {
        return Err("automatic_data_restore_forbidden_after_public_unblock");
    }
    files::gate(root)?;
    files::backup(root, &request.backup, request.action == Action::Capture)?;
    match request.action {
        Action::Capture => {
            if request.id.is_some() {
                return Err(INVALID);
            }
            services::stopped(request.no_edge).await?;
            let mounts = mounts::inventory(root, request.no_edge).await?;
            let mut record = Record::begin(root, &request.backup, request.no_edge, mounts)?;
            let token = services::quiesce().await?;
            let result = async {
                services::stopped(request.no_edge).await?;
                record.matches(&mounts::inventory(root, request.no_edge).await?)?;
                record.capture().await
            }
            .await;
            services::resume(token).await?;
            result?;
            Ok(record)
        }
        Action::Restore => {
            let mut record = Record::load(root, &request, Status::Complete)?;
            services::verify_offline(request.no_edge).await?;
            record.matches(&mounts::inventory(root, request.no_edge).await?)?;
            swap::prepare(&record).await?;
            services::verify_offline(request.no_edge).await?;
            record.matches(&mounts::inventory(root, request.no_edge).await?)?;
            swap::replace(&mut record)?;
            Ok(record)
        }
        Action::Confirm | Action::Release => {
            let confirm = request.action == Action::Confirm;
            let mut record = Record::load(
                root,
                &request,
                if confirm {
                    Status::DataRestoredPendingHealth
                } else {
                    Status::Complete
                },
            )?;
            record.save(if confirm {
                Status::Restored
            } else {
                Status::Released
            })?;
            Ok(record)
        }
    }
}

// A failed candidate is retained for operator review even after a successful restore.
pub(super) fn released_checkpoint(backup: &Path) -> Outcome<()> {
    let dir = backup.join("rollback-state");
    let copies = dir.join("copies");
    if !files::private_dir(&dir)
        || !files::private_dir(&copies)
        || std::fs::read_dir(&dir).map_err(|_| INVALID)?.count() != 3
    {
        return Err(INVALID);
    }
    let record: Record =
        serde_json::from_slice(&files::read(&dir.join("manifest.json"))?).map_err(|_| INVALID)?;
    let owner: String =
        serde_json::from_slice(&files::read(&dir.join(".owner"))?).map_err(|_| INVALID)?;
    let expected: Vec<_> = mounts::MOUNTS
        .iter()
        .filter(|m| !record.no_edge || m.2 != "functions")
        .map(|m| m.0)
        .collect();
    if record.format != FORMAT
        || record.status != Status::Released
        || record.failed_data_preserved
        || owner != record.id
        || owner.len() != 32
        || !owner
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        || record.backup != backup
        || record.root.join("private/update-backups") != backup.parent().ok_or(INVALID)?
        || record.mounts.len() != expected.len()
        || std::fs::read_dir(&copies).map_err(|_| INVALID)?.count() != expected.len()
    {
        return Err(INVALID);
    }
    for (entry, id) in record.mounts.iter().zip(expected) {
        if entry.mount.id != id
            || entry.fingerprint.is_none()
            || !copies.join(id).symlink_metadata().is_ok_and(|m| m.is_dir())
        {
            return Err(INVALID);
        }
    }
    Ok(())
}

pub(super) async fn backup_source(root: &Path, no_edge: bool) -> Outcome<(Fence, String)> {
    let gate = fence(root)?;
    let id = services::backup_source(no_edge).await?;
    mounts::inventory(root, no_edge).await?;
    Ok((gate, id))
}

pub(crate) async fn execute() -> Outcome<()> {
    let request = files::root_request(INVALID)?;
    let record = run(Path::new(ROOT), request).await?;
    let result = serde_json::json!({"id":record.id,"status":record.status});
    serde_json::to_writer(io::stdout().lock(), &result).map_err(|_| INVALID)
}
