//! Offline equality check on two quiescent installations, never a migration.
//! Reports differences without logging credentials, filenames or row values.
#[path = "retained_data/dao.rs"]
mod dao;
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fs, io::Read, path::Path, process::ExitCode};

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

fn storage(root: &Path) -> Result<Vec<Fingerprint>> {
    let mut files = vec![];
    let mut pending = vec![root.to_owned()];
    let mut buffer = vec![0; 128 * 1024];
    let mut seen = 0;
    while let Some(dir) = pending.pop() {
        for item in fs::read_dir(dir)? {
            let entry = item?;
            seen += 1;
            if seen > MAX_ITEMS {
                return Err("storage limit exceeded".into());
            }
            let path = entry.path();
            let kind = entry.file_type()?;
            if kind.is_dir() {
                pending.push(path);
                continue;
            }
            if !kind.is_file() {
                return Err("unexpected storage entry".into());
            }
            let mut hash = Sha256::new();
            field(
                &mut hash,
                Some(path.strip_prefix(root)?.as_os_str().as_encoded_bytes()),
            );
            let mut file = fs::File::open(&path)?;
            let before = file.metadata()?;
            let mut bytes = 0;
            loop {
                let n = file.read(&mut buffer)?;
                if n == 0 {
                    break;
                }
                hash.update(&buffer[..n]);
                bytes += n as u64;
            }
            let after = file.metadata()?;
            if before.len() != bytes
                || after.len() != bytes
                || before.modified()? != after.modified()?
            {
                return Err("storage changed during scan".into());
            }
            files.push(hash.finalize().into());
        }
    }
    files.sort_unstable();
    Ok(files)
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
    let (a, c, first, second) = (
        fs::canonicalize(a)?,
        fs::canonicalize(c)?,
        fs::canonicalize(first)?,
        fs::canonicalize(second)?,
    );
    if (a == c && before == after) || first.starts_with(&second) || second.starts_with(&first) {
        return Err("separate snapshots required".into());
    }
    let left = dao::scan(&a, before.to_str().ok_or("database name")?).await?;
    let mut right = dao::scan(&c, after.to_str().ok_or("database name")?).await?;
    let x = storage(&first)?;
    let y = storage(&second)?;
    check_coverage(&left, &x)?;
    check_coverage(&right, &y)?;
    let mut changed = 0;
    let count = left.len();
    let mut rows = 0;
    for (key, data) in left {
        rows += data.len();
        let Some(other) = right.remove(&key) else {
            changed += 1;
            eprintln!("missing table {key:?}");
            continue;
        };
        let (removed, added) = difference(&data, &other);
        if removed + added > 0 {
            changed += 1;
            eprintln!("table {key:?} unmatched source={removed} target={added}");
        }
    }
    changed += right.len();
    for key in right.keys() {
        eprintln!("additional table {key:?}");
    }
    let (lost, new) = difference(&x, &y);
    println!(
        "source_tables={count} source_rows={rows} differing_tables={changed} source_files={} storage_source_only={lost} storage_target_only={new}",
        x.len()
    );
    Ok(changed == 0 && lost == 0 && new == 0)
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
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(p.join("y"), p.join("z")).unwrap();
            assert!(storage(p).is_err());
        }
    }
}
