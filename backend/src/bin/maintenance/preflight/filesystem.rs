use crate::maintenance::host_files;
use std::{
    fs,
    path::{Component, Path, PathBuf},
};

const MAX_DATA_BYTES: u64 = 1024 * 1024 * 1024;
fn unsafe_path() -> &'static str {
    "unsafe_postgres_source_directory"
}

fn kind(path: &Path) -> Result<fs::FileType, &'static str> {
    if !path.is_absolute() {
        return Err(unsafe_path());
    }
    let mut component = PathBuf::new();
    for part in path.components() {
        if matches!(part, Component::ParentDir) {
            return Err(unsafe_path());
        }
        component.push(part.as_os_str());
        if fs::symlink_metadata(&component)
            .map_err(|_| unsafe_path())?
            .is_symlink()
        {
            return Err(unsafe_path());
        }
    }
    Ok(fs::symlink_metadata(path)
        .map_err(|_| unsafe_path())?
        .file_type())
}

/// Reject symlinked path components and special entries in a cluster tree.
pub(super) fn plain(path: &Path) -> Result<(), &'static str> {
    if !kind(path)?.is_dir() {
        return Err(unsafe_path());
    }
    tree_bytes(path, false).map(drop)
}

fn tree_bytes(root: &Path, count_bytes: bool) -> Result<u64, &'static str> {
    let mut total = 0u64;
    let mut pending = vec![root.to_owned()];
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(directory)
            .map_err(|_| "postgres_external_tablespace_or_special_file_requires_review")?
        {
            let entry = entry
                .map_err(|_| "postgres_external_tablespace_or_special_file_requires_review")?;
            let kind = entry
                .file_type()
                .map_err(|_| "postgres_external_tablespace_or_special_file_requires_review")?;
            if kind.is_dir() {
                pending.push(entry.path());
            } else if !kind.is_file() {
                return Err("postgres_external_tablespace_or_special_file_requires_review");
            } else if count_bytes {
                let len = entry
                    .metadata()
                    .map_err(|_| "postgres_external_tablespace_or_special_file_requires_review")?
                    .len();
                total = total
                    .checked_add(len)
                    .ok_or("postgres_preflight_development_size_limit")?;
                if total > MAX_DATA_BYTES {
                    return Err("postgres_preflight_development_size_limit");
                }
            }
        }
    }
    Ok(total)
}

pub(super) fn check(
    root: &Path,
    backup: &Path,
    data: &Path,
    config: &Path,
) -> Result<(), &'static str> {
    if !root.is_absolute()
        || fs::symlink_metadata(root)
            .map_err(|_| "unsafe_postgres_source_directory")?
            .file_type()
            .is_symlink()
        || !root.is_dir()
        || root
            .canonicalize()
            .map_err(|_| "unsafe_postgres_source_directory")?
            != root
    {
        return Err("unsafe_postgres_source_directory");
    }

    host_files::gate(root).map_err(|_| "postgres_preflight_requires_maintenance")?;
    host_files::backup(root, backup, true)
        .map_err(|_| "postgres_preflight_requires_fresh_update_backup")?;
    let expected_data = root.join("data/postgres");
    if !kind(data)?.is_dir()
        || data
            .canonicalize()
            .map_err(|_| "unexpected_postgres_data_directory")?
            != expected_data
    {
        return Err("unexpected_postgres_data_directory");
    }
    plain(config)?;

    let size = tree_bytes(data, true)?;
    host_files::space(
        root,
        size.checked_mul(2)
            .ok_or("insufficient_space_for_postgres_preflight")?,
    )
    .map_err(|_| "insufficient_space_for_postgres_preflight")
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::Timestamp;
    use std::os::unix::fs::{PermissionsExt, symlink};

    #[test]
    fn plain_rejects_symlink_and_special_entries_but_accepts_regular_trees() {
        let temp = tempfile::tempdir().unwrap();
        let tree = temp.path().join("tree");
        fs::create_dir_all(tree.join("nested")).unwrap();
        fs::write(tree.join("nested/file"), b"fixture").unwrap();
        assert_eq!(plain(&tree), Ok(()));
        symlink("nested/file", tree.join("link")).unwrap();
        assert!(plain(&tree).is_err());
    }

    #[test]
    fn check_requires_maintenance_fresh_backup_data_and_space() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let maintenance = root.join("www/maintenance.enabled");
        fs::create_dir_all(maintenance.parent().unwrap()).unwrap();
        fs::write(&maintenance, b"enabled").unwrap();
        let backup = root.join("private/update-backups/latest");
        fs::create_dir_all(&backup).unwrap();
        let manifest =
            serde_json::json!({"status":"complete", "createdAt":Timestamp::now().to_string()});
        fs::set_permissions(&backup, fs::Permissions::from_mode(0o700)).unwrap();
        host_files::save(&backup.join("manifest.json"), &manifest).unwrap();
        let data = root.join("data/postgres");
        fs::create_dir_all(&data).unwrap();
        fs::write(data.join("PG_VERSION"), b"17\n").unwrap();
        let config = root.join("postgres-config");
        fs::create_dir_all(&config).unwrap();

        assert_eq!(check(root, &backup, &data, &config), Ok(()));
        fs::remove_file(&maintenance).unwrap();
        assert_eq!(
            check(root, &backup, &data, &config),
            Err("postgres_preflight_requires_maintenance")
        );
    }
}
