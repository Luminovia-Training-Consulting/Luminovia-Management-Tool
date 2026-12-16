//! Byte framing and all-or-nothing validation at the native reader boundary.
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn snapshot(directory: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_migration-history"))
        .env_clear()
        .arg("source-files")
        .arg(directory)
        .output()
        .unwrap()
}

fn rejected(directory: &Path) {
    let output = snapshot(directory);
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(!String::from_utf8_lossy(&output.stderr).contains("private fixture"));
}

#[test]
fn ordered_utf8_byte_lengths_and_no_partial_output() {
    let dir = tempfile::tempdir().unwrap();
    let first = "20261213161000_first.sql";
    let last = "20261214161000_last.sql";
    let data = "-- private fixture\r\nselect 'über';\n";
    fs::write(dir.path().join(last), "select 2;").unwrap();
    fs::write(dir.path().join(first), data).unwrap();
    let output = snapshot(dir.path());
    assert!(output.status.success());
    let expected = serde_json::json!([[first, data.len()], [last, 9]]);
    assert_eq!(
        output.stdout,
        format!("{expected}\n{data}select 2;").as_bytes()
    );
    fs::write(dir.path().join("20261214161000_conflict.sql"), data).unwrap();
    rejected(dir.path());
}

#[test]
fn pinned_prefix_survives_without_loose_directory_and_rejects_bad_tail() {
    let temp = tempfile::tempdir().unwrap();
    let db = temp.path().join("supabase");
    let loose = db.join("migrations");
    let archive = db.join("migration-history.gz");
    fs::create_dir(&db).unwrap();
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(3)
        .unwrap();
    fs::copy(root.join("supabase/migration-history.gz"), &archive).unwrap();
    let output = snapshot(&loose);
    assert!(output.status.success());
    let index = output.stdout.split(|b| *b == b'\n').next().unwrap();
    let rows: Vec<(String, usize)> = serde_json::from_slice(index).unwrap();
    assert_eq!(rows.len(), migration_history::CHECKOUT_PREFIX_COUNT);
    assert_eq!(
        index.len() + 1 + rows.iter().map(|(_, size)| size).sum::<usize>(),
        output.stdout.len()
    );
    fs::create_dir(&loose).unwrap();
    let overlap = loose.join("20261213161000_overlap.sql");
    fs::write(&overlap, "select 'private fixture';").unwrap();
    rejected(&loose);
    fs::rename(overlap, loose.join("20990101000000_tail.sql")).unwrap();
    fs::write(archive, "private fixture").unwrap();
    rejected(&loose);
}

#[cfg(unix)]
#[test]
fn symlinked_sources_are_never_read() {
    let dir = tempfile::tempdir().unwrap();
    let external = tempfile::NamedTempFile::new().unwrap();
    fs::write(external.path(), "private fixture").unwrap();
    std::os::unix::fs::symlink(external.path(), dir.path().join("20261213161000_link.sql"))
        .unwrap();
    rejected(dir.path());
}
