//! Offline equality check on two quiescent installations, never a migration.
//! Reports differences without logging credentials, filenames or row values.
#[path = "retained_data/columns_dao.rs"]
mod columns;
#[path = "retained_data/dao.rs"]
mod dao;
#[path = "retained_data/policies_dao.rs"]
mod policies;
#[path = "retained_data/roles_dao.rs"]
mod roles;
#[path = "retained_data/routines_dao.rs"]
mod routines;
#[path = "retained_data/sequences_dao.rs"]
mod sequences;
#[path = "retained_data/storage.rs"]
mod storage;
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fs, path::Path, process::ExitCode};
use storage::storage;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type Fingerprint = [u8; 32];
type Tables = BTreeMap<(String, String), Vec<Fingerprint>>;
const MAX_ITEMS: usize = 5_000_000;

fn field(h: &mut Sha256, value: Option<&[u8]>) {
    match value {
        Some(bytes) => {
            h.update((bytes.len() as u64).to_be_bytes());
            h.update(bytes);
        }
        None => h.update(u64::MAX.to_be_bytes()),
    }
}

fn digest(fields: &[Option<&[u8]>]) -> Fingerprint {
    let mut hash = Sha256::new();
    for &value in fields {
        field(&mut hash, value);
    }
    hash.finalize().into()
}

struct Snapshot {
    rows: Tables,
    metadata: [(&'static str, Tables); 6],
    broken_document_links: i64,
}

fn differences(label: &str, left: Tables, mut right: Tables) -> usize {
    let mut changed = 0;
    for (key, data) in left {
        let Some(other) = right.remove(&key) else {
            changed += 1;
            eprintln!("missing {label} {key:?}");
            continue;
        };
        let (removed, added) = difference(&data, &other);
        if removed + added > 0 {
            changed += 1;
            eprintln!("{label} {key:?} unmatched source={removed} target={added}");
        }
    }
    for key in right.keys() {
        eprintln!("additional {label} {key:?}");
    }
    changed + right.len()
}

// Inputs sorted by fingerprint. Equal rows with different multiplicity matter.
fn difference(left: &[Fingerprint], right: &[Fingerprint]) -> (usize, usize) {
    let (mut i, mut j, mut matched) = (0, 0, 0);
    while i < left.len() && j < right.len() {
        match left[i].cmp(&right[j]) {
            std::cmp::Ordering::Equal => {
                matched += 1;
                i += 1;
                j += 1;
            }
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
        }
    }
    (left.len() - matched, right.len() - matched)
}
fn check_coverage(tables: &Tables, files: &[Fingerprint]) -> Result<()> {
    for name in [
        ("auth", "users"),
        ("public", "profiles"),
        ("public", "jobs"),
    ] {
        if tables
            .get(&(name.0.to_owned(), name.1.to_owned()))
            .is_none_or(Vec::is_empty)
        {
            return Err("unpopulated course installation".into());
        }
    }
    if files.is_empty()
        && tables
            .get(&("storage".to_owned(), "objects".to_owned()))
            .is_some_and(|objects| !objects.is_empty())
    {
        return Err("empty object directory".into());
    }
    Ok(())
}
async fn run() -> Result<bool> {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    let [a, before, first, c, after, second] = args.as_slice() else {
        eprintln!("retained_data SOCKET_A DATABASE_A STORAGE_A SOCKET_B DATABASE_B STORAGE_B");
        return Err("invalid arguments".into());
    };
    let (a, c, first_path, second_path) = (
        fs::canonicalize(a)?,
        fs::canonicalize(c)?,
        fs::canonicalize(first)?,
        fs::canonicalize(second)?,
    );
    if (a == c && before == after)
        || first_path.starts_with(&second_path)
        || second_path.starts_with(&first_path)
    {
        return Err("separate snapshots required".into());
    }
    let left = dao::scan(&a, before.to_str().ok_or("database name")?).await?;
    let right = dao::scan(&c, after.to_str().ok_or("database name")?).await?;
    let x = storage(Path::new(first))?;
    let y = storage(Path::new(second))?;
    check_coverage(&left.rows, &x)?;
    check_coverage(&right.rows, &y)?;
    let links_ok = left.broken_document_links == 0 && right.broken_document_links == 0;
    println!(
        "source_broken_document_links={} target_broken_document_links={}",
        left.broken_document_links, right.broken_document_links
    );
    let count = left.rows.len();
    let rows = left.rows.values().map(Vec::len).sum::<usize>();
    let changed = differences("table", left.rows, right.rows);
    let mut metadata_changes = 0;
    for ((label, source), (other, target)) in left.metadata.into_iter().zip(right.metadata) {
        if label != other {
            return Err("metadata categories differ".into());
        }
        let n = differences(label, source, target);
        println!("differing_{label}={n}");
        metadata_changes += n;
    }
    let (lost, new) = difference(&x, &y);
    println!(
        "source_tables={count} source_rows={rows} differing_tables={changed} source_files={} storage_source_only={lost} storage_target_only={new}",
        x.len()
    );
    Ok(links_ok && metadata_changes == 0 && changed == 0 && lost == 0 && new == 0)
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    match run().await {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(_) => {
            eprintln!(
                "incomplete verification: check source coverage, read privileges, limits and storage paths"
            );
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn duplicate_and_changed_rows_do_not_cancel() {
        assert_eq!(
            difference(&[[1; 32], [1; 32], [2; 32]], &[[1; 32], [2; 32], [3; 32]]),
            (1, 1)
        );
    }
    #[test]
    fn null_empty_and_field_boundaries_are_distinct() {
        let digest = |a: Option<&[u8]>, b: Option<&[u8]>| {
            let mut h = Sha256::new();
            field(&mut h, a);
            field(&mut h, b);
            h.finalize()
        };
        assert_ne!(digest(None, None), digest(Some(b""), None));
        assert_ne!(
            digest(Some(b"ab"), Some(b"c")),
            digest(Some(b"a"), Some(b"bc"))
        );
    }
    #[cfg(unix)]
    #[test]
    fn storage_requires_matching_bytes_and_relative_path() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path();
        fs::write(p.join("x"), b"abc").unwrap();
        let original = storage(p).unwrap();
        fs::write(p.join("x"), b"abd").unwrap();
        assert_ne!(original, storage(p).unwrap());
        fs::write(p.join("x"), b"abc").unwrap();
        fs::rename(p.join("x"), p.join("y")).unwrap();
        assert_ne!(original, storage(p).unwrap());
        std::os::unix::fs::symlink(p.join("y"), p.join("z")).unwrap();
        assert!(storage(p).is_err());
    }
    #[cfg(not(unix))]
    #[test]
    fn storage_snapshot_requires_unix() {
        let dir = tempfile::tempdir().unwrap();
        assert!(storage(dir.path()).is_err());
    }
}
