//! Recheck the licensed release immediately before opening the Academy session.
use crate::release_git::git;
use sha1::{Digest, Sha1};
use std::{env, fs, io, path::Path};

// Keep this list aligned with RELEASE_CHECKOUT_SCOPE in backend/src/bin/ops/academy_a/installation.rs.
const SCOPE: &[&str] = &[
    "supabase/migrations",
    "supabase/migration-history.gz",
    "deploy/academy",
    "deploy/hostinger/selfhost",
    "backend/src/bin/ops/academy_a.rs",
    "backend/src/bin/ops/academy_a",
    "backend/src/bin/ops/local_ops.rs",
    "backend/src/bin/ops/academy_cli_b",
    "backend/src/bin/luminovia-maintenance.rs",
    "backend/src/bin/maintenance/academy",
    "backend/src/bin/luminovia-academy.rs",
    "backend/src/bin/academy_operator",
    "backend/src/bin/academy_export",
    "backend/src/bin/luminovia-storage-export.rs",
    "backend/src/bin/storage_export",
    "backend/Cargo.toml",
    "backend/Cargo.lock",
    "scripts/build-academy-storage-export.sh",
    "backend/src/transaction_dao.rs",
    "scripts/revamp/migration-history",
];

fn invalid() -> io::Error {
    io::Error::other("academy_migration_release_checkout")
}

// Git's stat cache, clean filters and assume-unchanged flags must not hide a
// different file from the reader. Compare the actual bytes to each signed blob.
fn check_blobs(root: &Path, commit: &str) -> io::Result<()> {
    let listing = git(root, &["ls-tree", "-r", "-z", commit], SCOPE)?;
    let listing = std::str::from_utf8(&listing).map_err(|_| invalid())?;
    if listing.is_empty() {
        return Err(invalid());
    }
    for entry in listing.split_terminator('\0') {
        let (header, name) = entry.split_once('\t').ok_or_else(invalid)?;
        let (mode, oid) = header.split_once(" blob ").ok_or_else(invalid)?;
        let path = root.join(name);
        if !matches!(mode, "100644" | "100755") || path.canonicalize()? != path || !path.is_file() {
            return Err(invalid());
        }
        let mut file = fs::File::open(path)?;
        let mut sha = Sha1::new();
        sha.update(format!("blob {}\0", file.metadata()?.len()));
        let mut buffer = [0u8; 8192];
        loop {
            let count = io::Read::read(&mut file, &mut buffer)?;
            if count == 0 {
                break;
            }
            sha.update(&buffer[..count]);
        }
        if migration_history::hex_lower(&sha.finalize()) != oid {
            return Err(invalid());
        }
    }
    Ok(())
}

pub(crate) fn check(root: &Path, commit: &str) -> io::Result<()> {
    let root = root.canonicalize()?;
    if root != env::current_dir()?.canonicalize()? {
        return Err(invalid());
    }
    check_checkout(&root, commit)
}

fn check_checkout(root: &Path, commit: &str) -> io::Result<()> {
    if commit.len() != 40
        || !commit
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err(invalid());
    }
    let top = git(root, &["rev-parse", "--show-toplevel"], &[])?;
    let top = top.strip_suffix(b"\n").ok_or_else(invalid)?;
    #[cfg(windows)]
    let same_root =
        Path::new(std::str::from_utf8(top).map_err(|_| invalid())?).canonicalize()? == root;
    #[cfg(not(windows))]
    let same_root = top == root.as_os_str().as_encoded_bytes();
    if !same_root
        || git(root, &["rev-parse", "--verify", "HEAD^{commit}"], &[])? != format!("{commit}\n").as_bytes()
        || !git(root, &["status", "--porcelain=v1", "-z", "--untracked-files=all"], SCOPE)?.is_empty()
        // No ignore rules here: a hidden loose migration could otherwise be replayed.
        || !git(root, &["ls-files", "--others", "-z"], &SCOPE[..2])?.is_empty()
    {
        return Err(invalid());
    }
    check_blobs(root, commit)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn prebuild_and_native_guards_cover_the_same_paths() {
        let rs = include_str!("../../../../backend/src/bin/ops/academy_a/installation.rs");
        let paths = rs
            .split_once("pub const RELEASE_CHECKOUT_SCOPE: &[&str] = &[")
            .unwrap()
            .1
            .split_once("];")
            .unwrap()
            .0
            .lines()
            .map(str::trim)
            .filter_map(|line| line.strip_prefix('"')?.strip_suffix("\","))
            .collect::<Vec<_>>();
        assert_eq!(paths, SCOPE);
    }

    #[test]
    fn checks_root_head_dirty_ignored_and_hidden_changes() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?;
        let run = |args: &[&str]| git(&root, args, &[]);
        run(&["init", "-q"])?;
        fs::create_dir_all(root.join("supabase/migrations"))?;
        fs::create_dir_all(root.join("backend/src/bin/ops"))?;
        fs::write(root.join(".gitignore"), "*.sql\n")?;
        let source = root.join("backend/src/bin/ops/academy_a.rs");
        fs::write(&source, "first")?;
        run(&["add", "."])?;
        run(&[
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "-qm",
            "fixture",
        ])?;
        let head = String::from_utf8(run(&["rev-parse", "HEAD"])?).unwrap();
        let commit = head.trim();
        check_checkout(&root, commit)?;
        assert!(check(&root, commit).is_err());
        assert!(check_checkout(&root.join("backend"), commit).is_err());
        assert!(check_checkout(&root, &"a".repeat(40)).is_err());
        assert!(check_checkout(&root, &"A".repeat(40)).is_err());
        fs::write(root.join("unrelated"), "ok")?;
        check_checkout(&root, commit)?;
        for path in [
            "supabase/migrations/new.sql",
            "supabase/migration-history.gz",
        ] {
            fs::write(root.join(path), "unexpected")?;
            assert!(check_checkout(&root, commit).is_err());
            fs::remove_file(root.join(path))?;
        }
        run(&[
            "update-index",
            "--assume-unchanged",
            "backend/src/bin/ops/academy_a.rs",
        ])?;
        fs::write(&source, "other")?;
        assert!(check_checkout(&root, commit).is_err());
        run(&[
            "update-index",
            "--no-assume-unchanged",
            "backend/src/bin/ops/academy_a.rs",
        ])?;
        run(&["add", "."])?;
        assert!(check_checkout(&root, commit).is_err());
        Ok(())
    }
}
