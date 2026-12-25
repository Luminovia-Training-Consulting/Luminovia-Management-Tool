//! Stage exactly the two reviewed Cargo trees in a new private workspace.
//! Never reuse a previous target directory, Cargo configuration or build script.
use super::{checkout_dir, invalid, release_paths};
use crate::release_git::git;
use migration_history::{sha256, sources::blob_id};
use serde_json::json;
use std::{
    fs,
    io::{self, Write},
    path::Path,
};

const SCOPE: &[&str] = &[
    "Cargo.lock",
    "Cargo.toml",
    "rust-toolchain.toml",
    "src",
    "crates",
    "examples",
    "tests",
];
const LIMIT: u64 = 64 << 20;
const PLANNER: &str = "scripts/revamp/migration-history";

fn oid(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(|b| matches!(b,b'0'..=b'9'|b'a'..=b'f'))
}

fn entry(line: &str) -> io::Result<(&str, &str)> {
    let (meta, name) = line.split_once('\t').ok_or_else(invalid)?;
    let (mode, id) = meta.split_once(" blob ").ok_or_else(invalid)?;
    if !matches!(mode, "100644" | "100755")
        || !oid(id)
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_./-".contains(&b))
        || !release_paths::allowed::<true>(&format!("deploy/hostinger/rust/{name}"))
        || !matches!(
            name.split_once('/'),
            Some(("src" | "crates" | "examples" | "tests", _))
        ) && !SCOPE[..3].contains(&name)
    {
        return Err(invalid());
    }
    Ok((name, id))
}

fn stage(
    root: &Path,
    dest: &Path,
    revision: &str,
    package: &str,
    toolchain: &str,
) -> io::Result<(String, String)> {
    let tree = git(
        root,
        &["rev-parse", "--verify", &format!("{revision}:{package}")],
        &[],
    )?;
    let tree = std::str::from_utf8(&tree).map_err(|_| invalid())?.trim();
    if !oid(tree) {
        return Err(invalid());
    }
    let listing = git(root, &["ls-tree", "-r", "-z", tree], SCOPE)?;
    let listing = std::str::from_utf8(&listing).map_err(|_| invalid())?;
    let mut remaining = LIMIT;
    let mut lock = None;
    let mut manifest = false;
    let mut pinned = package != "backend";
    let source = root.join(package);
    for line in listing.split_terminator('\0') {
        let (name, id) = entry(line)?;
        let (directory, file) = name.rsplit_once('/').unwrap_or(("", name));
        let dir = checkout_dir::open_directory(&source, directory)?;
        let data = checkout_dir::read_bounded(&dir, file, remaining)?;
        if blob_id(&data) != id {
            return Err(invalid());
        }
        remaining -= data.len() as u64;
        match name {
            "Cargo.lock" => lock = Some(sha256(&data)),
            "Cargo.toml" => manifest = true,
            "rust-toolchain.toml" => {
                let expected = format!("channel = \"{toolchain}\"");
                pinned = std::str::from_utf8(&data)
                    .map_err(|_| invalid())?
                    .lines()
                    .any(|line| line == expected);
            }
            _ => {}
        }
        let output = dest.join(package).join(name);
        fs::create_dir_all(output.parent().ok_or_else(invalid)?)?;
        let mut options = fs::OpenOptions::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        options
            .write(true)
            .create_new(true)
            .open(output)?
            .write_all(&data)?;
    }
    if !manifest || !pinned {
        return Err(invalid());
    }
    Ok((tree.to_owned(), lock.ok_or_else(invalid)?))
}

fn stage_extra_file(root: &Path, dest: &Path, revision: &str, rel_path: &str) -> io::Result<()> {
    let listing = git(root, &["ls-tree", "-z", revision, "--", rel_path], &[])?;
    let listing = std::str::from_utf8(&listing).map_err(|_| invalid())?;
    let line = listing.split_terminator('\0').next().ok_or_else(invalid)?;
    let (meta, name) = line.split_once('\t').ok_or_else(invalid)?;
    let (mode, id) = meta.split_once(" blob ").ok_or_else(invalid)?;
    if mode != "100644" || !oid(id) || name != rel_path {
        return Err(invalid());
    }
    let (directory, file) = rel_path.rsplit_once('/').ok_or_else(invalid)?;
    let dir = checkout_dir::open_directory(root, directory)?;
    let data = checkout_dir::read_bounded(&dir, file, LIMIT)?;
    if blob_id(&data) != id {
        return Err(invalid());
    }
    let output = dest.join(rel_path);
    fs::create_dir_all(output.parent().ok_or_else(invalid)?)?;
    let mut options = fs::OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options
        .write(true)
        .create_new(true)
        .open(output)?
        .write_all(&data)?;
    Ok(())
}

pub(crate) fn run(root: &Path, dest: &Path, revision: &str, toolchain: &str) -> io::Result<()> {
    if !oid(revision) || toolchain != env!("CARGO_PKG_RUST_VERSION") || !dest.is_absolute() {
        return Err(invalid());
    }
    let mut dir = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        dir.mode(0o700);
    }
    dir.create(dest)?;
    let (tree, lock) = stage(root, dest, revision, "backend", toolchain)?;
    stage(root, dest, revision, PLANNER, toolchain)?;
    stage_extra_file(
        root,
        dest,
        revision,
        "deploy/hostinger/backups/extension-recovery.json",
    )?;
    stage_extra_file(
        root,
        dest,
        revision,
        "deploy/academy/api-ingress.template.yml",
    )?;
    serde_json::to_writer(
        io::stdout().lock(),
        &json!({"sourceTree":tree,"cargoLockSha256":lock}),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_regular_cargo_inputs_are_staged() {
        let id = "1".repeat(40);
        for name in [
            "src/../outside",
            "src/.env",
            "src//file",
            "build.rs",
            "src/secret file",
            "Cargo.lock/x",
            "target/bin",
            "/src/a",
        ] {
            assert!(entry(&format!("100644 blob {id}\t{name}")).is_err());
        }
        assert!(entry(&format!("120000 blob {id}\tsrc/main.rs")).is_err());
        assert!(entry(&format!("100755 blob {id}\tsrc/main.rs")).is_ok());
    }
}
