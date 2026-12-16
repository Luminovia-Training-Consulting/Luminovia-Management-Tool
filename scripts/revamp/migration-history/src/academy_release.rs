//! Recheck the licensed release immediately before opening the Academy session.
use sha1::{Digest, Sha1};
use std::{
    env, fs,
    io::{self, Read},
    path::Path,
    process::{Command, Stdio},
};

// Keep this list aligned with the pre-build guard in academy-installation.mjs.
const SCOPE: &[&str] = &[
    "supabase/migrations",
    "supabase/migration-history.gz",
    "scripts/migration-history.mjs",
    "deploy/academy",
    "deploy/hostinger/selfhost",
    "scripts/academy-installation.mjs",
    "scripts/academy-target.mjs",
    "scripts/academy-mail-profile.mjs",
    "scripts/native-maintenance.mjs",
    "scripts/academy-licence.mjs",
    "scripts/academy-operator-bin.mjs",
    "scripts/academy-staging-plan.mjs",
    "scripts/academy-install-browser.mjs",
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
    "scripts/academy-planner.mjs",
    "scripts/revamp/migration-history",
];

fn invalid() -> io::Error {
    io::Error::other("academy_migration_release_checkout")
}

fn git(root: &Path, args: &[&str], paths: &[&str]) -> io::Result<Vec<u8>> {
    let mut command = Command::new("git");
    command
        .current_dir(root)
        .env_clear()
        .env("PATH", env::var_os("PATH").ok_or_else(invalid)?)
        .args([
            "--no-replace-objects",
            "--no-optional-locks",
            "-c",
            "core.fsmonitor=false",
        ])
        .args(args);
    if !paths.is_empty() {
        command.arg("--").args(paths);
    }
    let mut child = command
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut bytes = Vec::new();
    const LIMIT: u64 = 4 << 20;
    let read = child
        .stdout
        .take()
        .ok_or_else(invalid)?
        .take(LIMIT + 1)
        .read_to_end(&mut bytes);
    if read.is_err() || bytes.len() as u64 > LIMIT {
        let _ = child.kill();
        let _ = child.wait();
        return Err(invalid());
    }
    if !child.wait()?.success() {
        return Err(invalid());
    }
    Ok(bytes)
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
        io::copy(&mut file, &mut sha)?;
        if format!("{:x}", sha.finalize()) != oid {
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
    if top.strip_suffix(b"\n") != Some(root.as_os_str().as_encoded_bytes())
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
        let js = include_str!("../../../../scripts/academy-installation.mjs");
        let paths = js
            .split_once("\"--untracked-files=all\",")
            .unwrap()
            .1
            .split_once("])")
            .unwrap()
            .0
            .lines()
            .map(str::trim)
            .filter_map(|line| line.strip_prefix('"')?.strip_suffix("\","))
            .filter(|s| *s != "--")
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
        fs::create_dir_all(root.join("scripts"))?;
        fs::write(root.join(".gitignore"), "*.sql\n")?;
        let source = root.join("scripts/academy-planner.mjs");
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
        assert!(check_checkout(&root.join("scripts"), commit).is_err());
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
            "scripts/academy-planner.mjs",
        ])?;
        fs::write(&source, "other")?;
        assert!(check_checkout(&root, commit).is_err());
        run(&[
            "update-index",
            "--no-assume-unchanged",
            "scripts/academy-planner.mjs",
        ])?;
        run(&["add", "."])?;
        assert!(check_checkout(&root, commit).is_err());
        Ok(())
    }
}
