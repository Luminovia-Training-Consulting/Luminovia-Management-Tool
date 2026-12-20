//! Existing pre-update export. All paths derive from the installed root and a
//! locally generated identifier. Publish the manifest only after rechecking the fence.
mod retention;
mod stream;

use super::{
    checkpoint::{ROOT, backup_source},
    host_files as files,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

const INVALID: &str = "invalid_update_backup";
type Outcome<T> = Result<T, &'static str>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    commit: String,
    no_edge: bool,
}

fn prepare(root: &Path, commit: &str) -> Outcome<PathBuf> {
    if commit.len() != 40
        || !commit
            .bytes()
            .all(|v| v.is_ascii_hexdigit() && !v.is_ascii_uppercase())
    {
        return Err(INVALID);
    }
    let private = root.join("private");
    let storage = root.join("data/storage");
    if !files::private_dir(&private)
        || !storage.is_dir()
        || storage.canonicalize().map_err(|_| INVALID)? != storage
    {
        return Err(INVALID);
    }
    let parent = private.join("update-backups");
    if !parent.try_exists().map_err(|_| INVALID)? {
        files::create(&parent)?;
    }
    if !files::private_dir(&parent) {
        return Err(INVALID);
    }
    retention::prune(&parent)?;
    files::space(&parent, 0)?;
    let timestamp = jiff::Timestamp::now().strftime("%Y%m%dT%H%M%SZ");
    let suffix = luminovia_backend::hex::random_hex(4).expect("system RNG unavailable");
    let dir = parent.join(format!("{timestamp}-{}-{suffix}", &commit[..12]));
    files::create(&dir)?;
    Ok(dir)
}

fn publish(root: &Path, dir: &Path, commit: &str, artifacts: Value) -> Outcome<()> {
    let manifest = json!({
        "format":"luminovia-automatic-update-backup-v1", "status":"complete",
        "commit":commit, "createdAt":jiff::Timestamp::now().to_string(),
        "quiescence":"backend writer services stopped","offSite":false,
        "configurationSecretsIncluded":false,"artifacts":artifacts
    });
    files::save(&dir.join("manifest.json"), &manifest)?;
    files::backup(root, dir, true)
}

pub(crate) async fn execute() -> Outcome<()> {
    let request: Request = files::root_request(INVALID)?;
    let root = Path::new(ROOT);
    let initial = backup_source(root, request.no_edge).await?;
    let dir = prepare(root, &request.commit)?;
    let result = async {
        let artifacts = stream::capture(root, &dir, &initial.1).await?;
        if backup_source(root, request.no_edge).await? != initial {
            return Err("update_backup_source_changed");
        }
        publish(root, &dir, &request.commit, artifacts)
    }
    .await;
    if let Err(reason) = result {
        fs::remove_dir_all(&dir).map_err(|_| "update_backup_cleanup_failed")?;
        return Err(reason);
    }
    serde_json::to_writer(io::stdout().lock(), &json!({"directory":dir.file_name().and_then(|v|v.to_str()),"commit":request.commit,"status":"complete"})).map_err(|_|INVALID)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn only_a_complete_backup_can_enter_checkpoint_capture() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        files::create(&root.join("private")).unwrap();
        fs::create_dir_all(root.join("data/storage")).unwrap();
        let sha = "a".repeat(40);
        let dir = prepare(root, &sha).unwrap();
        assert_eq!(dir.parent().unwrap(), root.join("private/update-backups"));
        assert!(
            dir.file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .contains("-aaaaaaaaaaaa-")
        );
        assert!(files::backup(root, &dir, true).is_err());
        let artifacts = json!({"database.dump":{"size":9,"sha256":"d".repeat(64)}});
        publish(root, &dir, &sha, artifacts.clone()).unwrap();
        let saved: Value =
            serde_json::from_slice(&files::read(&dir.join("manifest.json")).unwrap()).unwrap();
        assert_eq!(saved["commit"], sha);
        assert_eq!(saved["artifacts"], artifacts);
        assert_eq!(saved["configurationSecretsIncluded"], false);
        assert_eq!(saved["offSite"], false);
        files::backup(root, &dir, true).unwrap();
    }

    #[test]
    fn no_caller_paths_or_linked_storage_and_private_directories() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let sha = "f".repeat(40);
        assert!(
            serde_json::from_value::<Request>(json!({"commit":sha,"no_edge":true,"root":"/tmp"}))
                .is_err()
        );
        files::create(&root.join("private")).unwrap();
        fs::create_dir(root.join("data")).unwrap();
        symlink(root.join("private"), root.join("data/storage")).unwrap();
        assert!(prepare(root, &sha).is_err());
        fs::remove_file(root.join("data/storage")).unwrap();
        fs::create_dir(root.join("data/storage")).unwrap();
        for bad in ["abcd", &"A".repeat(40), &".".repeat(40)] {
            assert!(prepare(root, bad).is_err());
        }
        let parent = root.join("private/update-backups");
        assert!(!parent.exists());
        symlink(root.join("private"), &parent).unwrap();
        assert!(prepare(root, &sha).is_err());
    }
}
