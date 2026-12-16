//! Authenticate the migration bytes used by fresh and partial-proof packages.
use migration_history::{CHECKOUT_PREFIX_COUNT, History};
use serde_json::{Value, json};
use std::{io, path::Path};

const ARCHIVE_MAX: u64 = 4 * 1024 * 1024;

/// Authenticate the entire archive before emitting a length index and raw bytes.
pub(crate) fn decode_prefix() -> io::Result<()> {
    use io::Read;
    let mut bytes = Vec::new();
    io::stdin()
        .lock()
        .take(ARCHIVE_MAX + 1)
        .read_to_end(&mut bytes)?;
    write_sources(&History::checkout_prefix_bytes(&bytes)?)
}

/// A snapshot is fully validated before its index or first byte can escape.
pub(crate) fn write_sources(history: &History) -> io::Result<()> {
    use io::Write;
    let index: Vec<_> = history
        .academy_sources()
        .map(|(name, text)| (name, text.len()))
        .collect();
    let mut out = io::BufWriter::new(io::stdout().lock());
    serde_json::to_writer(&mut out, &index)?;
    out.write_all(b"\n")?;
    for (_, text) in history.academy_sources() {
        out.write_all(text.as_bytes())?;
    }
    out.flush()
}

pub(crate) fn stage(root: &Path, destination: &Path, tracked: Option<bool>) -> io::Result<Value> {
    let source = root.join("supabase");
    if !root.symlink_metadata()?.is_dir() || !source.symlink_metadata()?.is_dir() {
        return Err(io::Error::other("Invalid migration source directory"));
    }
    let archive = source.join("migration-history.gz");
    let archived = match archive.symlink_metadata() {
        Ok(info) => {
            if !info.is_file() || info.len() > ARCHIVE_MAX || tracked == Some(false) {
                return Err(io::Error::other("Invalid or untracked migration history"));
            }
            true
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            if tracked == Some(true) {
                return Err(io::Error::other("Missing tracked migration history"));
            }
            false
        }
        Err(error) => return Err(error),
    };
    match source.join("migrations").symlink_metadata() {
        Ok(info) if info.is_dir() => {}
        Err(error) if archived && error.kind() == io::ErrorKind::NotFound => {}
        _ => return Err(io::Error::other("Invalid migration source directory")),
    }

    let history = if archived {
        History::from_compact_checkout(root).map_err(|error| {
            let message = error.to_string();
            if message.contains("overlaps") || message == "Unexpected migration file" {
                io::Error::other("Migration overlaps or predates the archived history")
            } else if message == "unrecognized checkout migration payload" {
                io::Error::other("Migration history does not match the reviewed release")
            } else {
                error
            }
        })?
    } else {
        // The layout was selected above. Do not silently include a new
        // archive if the checkout changes while the packager is running.
        let loose = History::from_directory(&source.join("migrations"))?;
        if archive.try_exists()? {
            return Err(io::Error::other("Invalid or untracked migration history"));
        }
        loose
    };
    let names = history
        .academy_sources()
        .map(|(name, _)| name)
        .collect::<Vec<_>>();
    let (archived, loose) = names.split_at(if archived { CHECKOUT_PREFIX_COUNT } else { 0 });
    if !archived.is_empty() {
        history.materialize(destination)?;
    }
    Ok(json!({"archived": archived, "loose": loose}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn loose_names_stay_ordered_and_no_archive_is_materialized() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("supabase/migrations");
        let destination = root.path().join("staged-history");
        fs::create_dir_all(&directory).unwrap();
        let names = ["20261213161001_a.sql", "20261213161002_b.sql"];
        for file in names.into_iter().rev() {
            fs::write(directory.join(file), "select 1;\n").unwrap();
        }
        assert_eq!(
            stage(root.path(), &destination, Some(false)).unwrap(),
            json!({"archived": [], "loose": names}),
        );
        assert!(!destination.exists());
        assert_eq!(
            stage(root.path(), &destination, Some(true))
                .unwrap_err()
                .to_string(),
            "Missing tracked migration history",
        );
        fs::write(
            root.path().join("supabase/migration-history.gz"),
            b"untracked",
        )
        .unwrap();
        assert_eq!(
            stage(root.path(), &destination, Some(false))
                .unwrap_err()
                .to_string(),
            "Invalid or untracked migration history",
        );
        assert!(!destination.exists());
    }
}
