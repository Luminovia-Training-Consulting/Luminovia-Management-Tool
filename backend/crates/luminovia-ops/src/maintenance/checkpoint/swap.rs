//! Exchange each mount with its verified copy on the same filesystem.
//! The originals remain in failed-state. No rename leaves a live path absent.
use super::{INVALID, Outcome, Record, Status, files, fingerprint, verified_copy};
use rustix::fs::{RenameFlags, renameat_with};
use std::{
    fs::File,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
};

const FAILURE: &str = "runtime_restore_swap_failed";

pub(super) async fn prepare(record: &Record) -> Outcome<()> {
    record.check()?;
    let dir = record.dir();
    let mut total = 0u64;
    let copies = dir.join("copies");
    for item in &record.mounts {
        let expected = item.fingerprint.as_ref().ok_or(INVALID)?;
        let src = copies.join(&item.mount.id);
        if &fingerprint(&src)? != expected {
            return Err("runtime_recovery_checkpoint_corrupted");
        }
        total = total.checked_add(expected.bytes).ok_or(INVALID)?;
    }
    files::space(&record.backup, total)?;
    let dest = dir.join("failed-state");
    files::create(&dest)?;
    for item in &record.mounts {
        verified_copy(
            &copies.join(&item.mount.id),
            &dest.join(&item.mount.id),
            item.fingerprint.as_ref().ok_or(INVALID)?,
        )
        .await?;
    }
    Ok(())
}

fn directory(path: &Path) -> Outcome<File> {
    if path.canonicalize().map_err(|_| FAILURE)? != path {
        return Err(FAILURE);
    }
    File::options()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(path)
        .map_err(|_| FAILURE)
}

fn exchange(source: &Path, prepared: &Path) -> Outcome<()> {
    let left = directory(source.parent().ok_or(FAILURE)?)?;
    let right = directory(prepared.parent().ok_or(FAILURE)?)?;
    let a = directory(source)?.metadata().map_err(|_| FAILURE)?;
    let b = directory(prepared)?.metadata().map_err(|_| FAILURE)?;
    if a.dev() != b.dev() || a.ino() == b.ino() {
        return Err(FAILURE);
    }
    renameat_with(
        &left,
        source.file_name().ok_or(FAILURE)?,
        &right,
        prepared.file_name().ok_or(FAILURE)?,
        RenameFlags::EXCHANGE,
    )
    .map_err(|_| FAILURE)
}

fn flush(source: &Path, prepared: &Path) -> Outcome<()> {
    for path in [source, prepared] {
        directory(path.parent().ok_or(FAILURE)?)?
            .sync_all()
            .map_err(|_| FAILURE)?;
    }
    Ok(())
}

pub(super) fn replace(record: &mut Record) -> Outcome<()> {
    replace_with(record, exchange)
}

fn replace_with(
    record: &mut Record,
    mut switch: impl FnMut(&Path, &Path) -> Outcome<()>,
) -> Outcome<()> {
    record.check()?;
    let dest = record.dir().join("failed-state");
    let mut moved = Vec::new();
    record.save(Status::Restoring)?;
    let result = (|| {
        for item in &record.mounts {
            record.check()?;
            let source = &item.mount.source;
            let target = dest.join(&item.mount.id);
            if &fingerprint(&target)? != item.fingerprint.as_ref().ok_or(INVALID)? {
                return Err(FAILURE);
            }
            switch(source, &target)?;
            moved.push((source.clone(), target.clone()));
            flush(source, &target)?;
        }
        record.check()
    })();
    if result.is_err() {
        let mut complete = true;
        for (source, target) in moved.iter().rev() {
            if exchange(source, target)
                .and_then(|_| flush(source, target))
                .is_err()
            {
                complete = false;
            }
        }
        record.save(Status::RestoreSwapFailed)?;
        return Err(if complete {
            FAILURE
        } else {
            "runtime_restore_swaps_need_manual_review"
        });
    }
    record.failed_data_preserved = true;
    record.save(Status::DataRestoredPendingHealth)
}

#[cfg(test)]
mod tests {
    use super::super::{Action, Mount, Request, run};
    use super::*;
    use serde_json::json;
    use std::{fs, os::unix::fs::PermissionsExt};

    async fn fixture() -> (tempfile::TempDir, Record, Request) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for path in [
            "www",
            "private",
            "private/updates",
            "private/update-backups",
            "private/update-backups/current",
            "data",
        ] {
            files::create(&root.join(path)).unwrap();
        }
        let backup = root.join("private/update-backups/current");
        files::save(
            &backup.join("manifest.json"),
            &json!({"status":"complete","createdAt":jiff::Timestamp::now().to_string()}),
        )
        .unwrap();
        files::save(
            &root.join("private/updates/state.json"),
            &json!({"checkpointOwner":"runtime-checkpoint-v2","lastBackup":backup}),
        )
        .unwrap();
        fs::write(root.join("www/maintenance.enabled"), b"fenced").unwrap();
        let mut mounts = Vec::new();
        for name in [
            "postgres",
            "postgres-keys",
            "mailpit",
            "storage",
            "caddy-data",
            "caddy-config",
        ] {
            let source = root.join("data").join(name);
            files::create(&source).unwrap();
            fs::write(source.join("state.bin"), format!("current-{name}")).unwrap();
            mounts.push(Mount {
                id: name.into(),
                source,
                project: "test".into(),
                service: "test".into(),
                destination: "test".into(),
                kind: "bind".into(),
            });
        }
        let mut record = Record::begin(root, &backup, true, mounts.clone()).unwrap();
        record.matches(&mounts).unwrap();
        record.capture().await.unwrap();
        let request = Request {
            action: Action::Restore,
            backup,
            no_edge: true,
            public_unblocked: false,
            id: Some(record.id.clone()),
        };
        let record = Record::load(root, &request, Status::Complete).unwrap();
        assert_eq!(
            record
                .dir()
                .join("manifest.json")
                .metadata()
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
        for item in &record.mounts {
            fs::write(item.mount.source.join("state.bin"), b"candidate").unwrap();
        }
        (dir, record, request)
    }

    #[tokio::test]
    async fn exchanges_preserve_both_versions_and_require_explicit_health_confirmation() {
        let (_dir, mut record, mut request) = fixture().await;
        prepare(&record).await.unwrap();
        replace(&mut record).unwrap();
        assert_eq!(record.status, Status::DataRestoredPendingHealth);
        assert!(Record::load(&record.root, &request, Status::Complete).is_err());
        for item in &record.mounts {
            assert_eq!(
                fs::read_to_string(item.mount.source.join("state.bin")).unwrap(),
                format!("current-{}", item.mount.id)
            );
            assert_eq!(
                fs::read(
                    record
                        .dir()
                        .join("failed-state")
                        .join(&item.mount.id)
                        .join("state.bin")
                )
                .unwrap(),
                b"candidate"
            );
        }
        request.action = Action::Confirm;
        assert_eq!(
            run(&record.root, request).await.unwrap().status,
            Status::Restored
        );
        assert!(record.root.join("www/maintenance.enabled").exists());
    }
    #[tokio::test]
    async fn midway_exchange_failure_undoes_completed_steps_without_erasing_either_tree() {
        let (_dir, mut record, request) = fixture().await;
        prepare(&record).await.unwrap();
        let mut calls = 0;
        let result = replace_with(&mut record, |a, b| {
            calls += 1;
            if calls == 3 {
                return Err(FAILURE);
            }
            exchange(a, b)
        });
        assert_eq!(result, Err(FAILURE));
        assert!(Record::load(&record.root, &request, Status::RestoreSwapFailed).is_ok());
        for item in &record.mounts {
            assert_eq!(
                fs::read(item.mount.source.join("state.bin")).unwrap(),
                b"candidate"
            );
            assert_eq!(
                fs::read_to_string(
                    record
                        .dir()
                        .join("failed-state")
                        .join(&item.mount.id)
                        .join("state.bin")
                )
                .unwrap(),
                format!("current-{}", item.mount.id)
            );
        }
    }
    #[tokio::test]
    async fn restored_only_under_original_fence_for_current_backup() {
        let (_dir, record, mut request) = fixture().await;
        request.public_unblocked = true;
        assert!(run(&record.root, request).await.is_err());
        fs::write(record.dir().join("copies/postgres/state.bin"), b"changed").unwrap();
        assert_eq!(
            prepare(&record).await,
            Err("runtime_recovery_checkpoint_corrupted")
        );
        let path = record.root.join("www/maintenance.enabled");
        fs::rename(&path, path.with_extension("old")).unwrap();
        fs::write(path, b"new maintenance window").unwrap();
        assert!(record.check().is_err());
    }
    #[tokio::test]
    async fn release_and_new_backup_invalidate_old_receipts() {
        let (_dir, record, mut request) = fixture().await;
        request.action = Action::Release;
        let root = &record.root;
        assert_eq!(run(root, request).await.unwrap().status, Status::Released);
        let request = Request {
            action: Action::Restore,
            backup: record.backup.clone(),
            no_edge: true,
            public_unblocked: false,
            id: Some(record.id.clone()),
        };
        assert!(Record::load(root, &request, Status::Complete).is_err());
        files::save(
            &root.join("private/updates/state.json"),
            &json!({"lastBackup":"another"}),
        )
        .unwrap();
        assert!(record.check().is_err());
    }
}
