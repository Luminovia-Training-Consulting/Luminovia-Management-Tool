//! Inspect an installed baseline without expanding the historical archive.
use super::inventory::{PREFIX_THROUGH, receipt};
use serde_json::{Value, json};
use std::{
    fs::{self, File, Metadata},
    io::{self, Read},
    path::Path,
};

const BUILD: &str = "d9d0bed6";
const ARCHIVE_SHA256: &str = "afdb96f29ec8011e1768913fc642983dc3828f56da44d0c51ce3254e98f48e3f";
const ARCHIVE_LIMIT: u64 = 4 * 1024 * 1024;
const BASELINE_ERROR: &str = "Unverified installed migration baseline.";
const DIRECTORY_ERROR: &str = "Invalid migration source directory";
const TAIL_ERROR: &str = "Migration overlaps or predates the archived history";
const STORAGE_ERROR: &str = "Storage-only releases cannot include SQL migrations.";

fn metadata(path: &Path) -> io::Result<Option<Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(info) => Ok(Some(info)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn verify_archive(path: &Path, tracked: Option<bool>) -> io::Result<()> {
    let invalid = || io::Error::other(BASELINE_ERROR);
    let Some(info) = metadata(path).map_err(|_| invalid())? else {
        return if tracked == Some(true) {
            Err(invalid())
        } else {
            Ok(())
        };
    };
    if tracked == Some(false) || !info.is_file() || info.len() > ARCHIVE_LIMIT {
        return Err(invalid());
    }
    let file = File::open(path).map_err(|_| invalid())?;
    if !file.metadata().map_err(|_| invalid())?.is_file() {
        return Err(invalid());
    }
    let mut bytes = Vec::new();
    file.take(ARCHIVE_LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| invalid())?;
    if bytes.len() as u64 > ARCHIVE_LIMIT
        || migration_history::sha256(&bytes) != ARCHIVE_SHA256
        || !metadata(path)
            .map_err(|_| invalid())?
            .is_some_and(|info| info.is_file())
    {
        return Err(invalid());
    }
    Ok(())
}

fn tail(directory: &Path) -> io::Result<Vec<String>> {
    let invalid = || io::Error::other(DIRECTORY_ERROR);
    let Some(info) = metadata(directory).map_err(|_| invalid())? else {
        return Ok(Vec::new());
    };
    if !info.is_dir() {
        return Err(invalid());
    }
    let mut names = Vec::new();
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| io::Error::other(TAIL_ERROR))?;
        let version = migration_history::migration_version(&name)
            .map_err(|_| io::Error::other(TAIL_ERROR))?;
        if version <= PREFIX_THROUGH {
            return Err(io::Error::other(TAIL_ERROR));
        }
        if !entry.file_type()?.is_file() {
            return Err(invalid());
        }
        names.push(name);
    }
    names.sort_unstable();
    // Validated ASCII names start with the journal's 14-digit primary key.
    if names.windows(2).any(|pair| pair[0][..14] == pair[1][..14]) {
        return Err(io::Error::other(TAIL_ERROR));
    }
    Ok(names)
}

pub(crate) fn inspect(
    root: &Path,
    build: &str,
    tracked: Option<bool>,
    storage_only: bool,
) -> io::Result<Value> {
    if build != BUILD {
        return Err(io::Error::other(BASELINE_ERROR));
    }
    let base = root.join("supabase");
    match metadata(&base).map_err(|_| io::Error::other(DIRECTORY_ERROR))? {
        Some(info) if info.is_dir() => {}
        None if tracked == Some(true) => return Err(io::Error::other(BASELINE_ERROR)),
        _ => return Err(io::Error::other(DIRECTORY_ERROR)),
    }
    verify_archive(&base.join("migration-history.gz"), tracked)?;
    let names = tail(&base.join("migrations"))?;
    if storage_only && !names.is_empty() {
        return Err(io::Error::other(STORAGE_ERROR));
    }
    Ok(json!({"loose": names, "installed": receipt()}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn error(root: &Path, build: &str, tracked: Option<bool>, storage_only: bool) -> String {
        inspect(root, build, tracked, storage_only)
            .unwrap_err()
            .to_string()
    }

    #[test]
    fn installed_receipt_requires_the_reviewed_build_and_matching_archive_presence() {
        let root = tempfile::tempdir().unwrap();
        let base = root.path().join("supabase");
        assert_eq!(error(root.path(), "other", None, false), BASELINE_ERROR);
        assert_eq!(error(root.path(), BUILD, None, false), DIRECTORY_ERROR);
        fs::create_dir(&base).unwrap();
        assert_eq!(error(root.path(), BUILD, Some(true), false), BASELINE_ERROR);
        for tracked in [None, Some(false)] {
            assert_eq!(
                inspect(root.path(), BUILD, tracked, true).unwrap(),
                json!({"loose": [], "installed": receipt()})
            );
        }
        let archive = base.join("migration-history.gz");
        fs::write(&archive, b"wrong bytes").unwrap();
        assert_eq!(error(root.path(), BUILD, None, false), BASELINE_ERROR);
        File::create(&archive)
            .unwrap()
            .set_len(ARCHIVE_LIMIT + 1)
            .unwrap();
        assert_eq!(error(root.path(), BUILD, Some(true), false), BASELINE_ERROR);
        let reviewed =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../supabase/migration-history.gz");
        if reviewed.is_file() {
            fs::copy(reviewed, archive).unwrap();
            assert!(inspect(root.path(), BUILD, Some(true), false).is_ok());
            assert!(inspect(root.path(), BUILD, None, false).is_ok());
            assert_eq!(
                error(root.path(), BUILD, Some(false), false),
                BASELINE_ERROR
            );
        }
    }

    #[test]
    fn tail_is_sorted_forward_only_and_forbidden_for_storage_releases() {
        let root = tempfile::tempdir().unwrap();
        let tail = root.path().join("supabase/migrations");
        fs::create_dir_all(&tail).unwrap();
        let names = ["20261213161001_a.sql", "20261213161003_b.sql"];
        for name in names.into_iter().rev() {
            fs::write(tail.join(name), []).unwrap();
        }
        assert_eq!(
            inspect(root.path(), BUILD, None, false).unwrap()["loose"],
            json!(names)
        );
        assert_eq!(error(root.path(), BUILD, None, true), STORAGE_ERROR);
        let nested = tail.join("20261213161002_directory.sql");
        fs::create_dir(&nested).unwrap();
        assert_eq!(error(root.path(), BUILD, None, false), DIRECTORY_ERROR);
        fs::remove_dir(nested).unwrap();
        for name in [
            "20261213161000_old.sql",
            "20270229000000_invalid_day.sql",
            "20261213161001_duplicate.sql",
            "20261213161002_Upper.sql",
            "README.md",
        ] {
            fs::write(tail.join(name), []).unwrap();
            assert_eq!(error(root.path(), BUILD, None, true), TAIL_ERROR);
            fs::remove_file(tail.join(name)).unwrap();
        }
    }

    #[cfg(unix)]
    #[test]
    fn installed_baseline_rejects_symlink_archive_directory_and_migration() {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir().unwrap();
        let base = root.path().join("supabase");
        let archive = base.join("migration-history.gz");
        let migrations = base.join("migrations");
        fs::create_dir(&base).unwrap();
        symlink("missing", &archive).unwrap();
        assert_eq!(error(root.path(), BUILD, None, false), BASELINE_ERROR);
        fs::remove_file(archive).unwrap();
        symlink("missing", &migrations).unwrap();
        assert_eq!(error(root.path(), BUILD, None, false), DIRECTORY_ERROR);
        fs::remove_file(&migrations).unwrap();
        fs::create_dir(&migrations).unwrap();
        symlink("missing", migrations.join("20261213161001_a.sql")).unwrap();
        assert_eq!(error(root.path(), BUILD, None, false), DIRECTORY_ERROR);
    }
}
