#![cfg(any(target_os = "linux", target_os = "macos"))]
//! Exercise the reviewed Storage archive interface with local synthetic objects.

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};
use tar::{Builder, EntryType, Header};

const NAME: &str = "private-fixture/bucket/object";
const BODY: &[u8] = b"\0private fixture bytes\n";

struct Member<'a> {
    path: &'a str,
    bytes: &'a [u8],
    kind: EntryType,
}

impl<'a> Member<'a> {
    fn file(path: &'a str, bytes: &'a [u8]) -> Self {
        Self {
            path,
            bytes,
            kind: EntryType::Regular,
        }
    }
}

fn entry(path: &str, bytes: &[u8]) -> Value {
    json!({
        "path": path,
        "bytes": bytes.len(),
        "sha256": format!("{:x}", Sha256::digest(bytes)),
    })
}

fn fixture(members: &[Member<'_>], inventory: &[Value]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let mut archive = Builder::new(fs::File::create(dir.path().join("storage.tar")).unwrap());
    for member in members {
        let mut header = Header::new_gnu();
        header.set_entry_type(member.kind);
        header.set_size(member.bytes.len() as u64);
        header.set_mode(0o777);
        // Builder::append_data rejects traversal while constructing a fixture.
        // Set the fixed-size path field directly so the CLI receives that case.
        header.as_gnu_mut().unwrap().name[..member.path.len()]
            .copy_from_slice(member.path.as_bytes());
        if matches!(member.kind, EntryType::Symlink | EntryType::Link) {
            header.set_link_name("other-object").unwrap();
        }
        header.set_cksum();
        archive.append(&header, member.bytes).unwrap();
    }
    archive.finish().unwrap();
    let jsonl: String = inventory.iter().map(|row| format!("{row}\n")).collect();
    fs::write(dir.path().join("objects.jsonl"), jsonl).unwrap();
    dir
}

fn verify(dir: &Path, destination: Option<&Path>) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_migration-history"));
    command.env_clear().arg("verify-storage");
    command
        .arg(dir.join("storage.tar"))
        .arg(dir.join("objects.jsonl"));
    if let Some(destination) = destination {
        command.arg(destination);
    }
    command.output().unwrap()
}

fn summary(output: Output, files: usize, bytes: usize) {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let actual: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(actual, json!({"files": files, "bytes": bytes}));
}

fn reject(output: Output) {
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(!String::from_utf8_lossy(&output.stderr).contains("private-fixture"));
}

#[test]
fn matching_inventory_can_be_checked_and_extracted() {
    let empty = "private-fixture/bucket/empty";
    let dir = fixture(
        &[
            Member {
                path: "./",
                bytes: b"",
                kind: EntryType::Directory,
            },
            Member::file(&format!("./{NAME}"), BODY),
            Member::file(empty, b""),
        ],
        &[entry(empty, b""), entry(NAME, BODY)],
    );
    let destination = dir.path().join("extracted");
    summary(verify(dir.path(), None), 2, BODY.len());
    assert!(!destination.exists());
    summary(verify(dir.path(), Some(&destination)), 2, BODY.len());
    use std::os::unix::fs::PermissionsExt;
    for path in [
        destination.clone(),
        destination.join("private-fixture/bucket"),
        destination.join(NAME),
    ] {
        assert_eq!(fs::metadata(path).unwrap().permissions().mode() & 0o077, 0);
    }
    assert_eq!(fs::read(destination.join(NAME)).unwrap(), BODY);
    assert!(fs::read(destination.join(empty)).unwrap().is_empty());
    let existing = dir.path().join("existing");
    fs::create_dir(&existing).unwrap();
    fs::write(existing.join("sentinel"), b"keep").unwrap();
    reject(verify(dir.path(), Some(&existing)));
    assert_eq!(fs::read(existing.join("sentinel")).unwrap(), b"keep");
    assert_eq!(fs::read_dir(&existing).unwrap().count(), 1);
}

#[test]
fn extraction_checks_sha256() {
    let mut same_size = BODY.to_vec();
    same_size[0] = 1;
    let dir = fixture(&[Member::file(NAME, BODY)], &[entry(NAME, &same_size)]);
    summary(verify(dir.path(), None), 1, BODY.len());
    let destination = dir.path().join("extracted");
    reject(verify(dir.path(), Some(&destination)));
}

#[test]
fn unsafe_entry_paths_and_links_are_rejected() {
    for unsafe_member in [
        Member::file("../private-fixture-escaped", BODY),
        Member::file("/private-fixture-escaped", BODY),
        Member {
            path: NAME,
            bytes: b"",
            kind: EntryType::Symlink,
        },
        Member {
            path: NAME,
            bytes: b"",
            kind: EntryType::Link,
        },
    ] {
        let dir = fixture(&[unsafe_member], &[entry(NAME, b"")]);
        reject(verify(dir.path(), None));
        reject(verify(dir.path(), Some(&dir.path().join("extracted"))));
    }
}

#[test]
fn duplicate_missing_and_wrong_size_members_are_rejected() {
    let expected = entry(NAME, BODY);
    let duplicate = fixture(
        &[
            Member::file(NAME, BODY),
            Member::file(&format!("./{NAME}"), BODY),
        ],
        std::slice::from_ref(&expected),
    );
    reject(verify(duplicate.path(), None));
    let missing = fixture(&[], std::slice::from_ref(&expected));
    reject(verify(missing.path(), None));
    let wrong_size = fixture(&[Member::file(NAME, b"")], std::slice::from_ref(&expected));
    reject(verify(wrong_size.path(), None));
    let duplicate_inventory = fixture(&[Member::file(NAME, BODY)], &[expected.clone(), expected]);
    reject(verify(duplicate_inventory.path(), None));
}

#[test]
fn gnu_and_pax_long_paths_are_checked_before_publication() {
    let path = format!("bucket/{}", "ö".repeat(80));
    for pax in [true, false] {
        let dir = fixture(&[], &[entry(&path, BODY)]);
        let mut archive = Builder::new(fs::File::create(dir.path().join("storage.tar")).unwrap());
        let mut header = Header::new_gnu();
        header.set_size(BODY.len() as u64);
        header.set_mode(0o644);
        let short = if pax {
            archive
                .append_pax_extensions([("path", path.as_bytes())])
                .unwrap();
            "short"
        } else {
            &path
        };
        archive.append_data(&mut header, short, BODY).unwrap();
        archive.finish().unwrap();
        let dest = dir.path().join("result");
        summary(verify(dir.path(), Some(&dest)), 1, BODY.len());
        assert_eq!(fs::read(dest.join(&path)).unwrap(), BODY);
    }
}

#[test]
fn late_failure_keeps_destination_absent() {
    let dir = fixture(&[Member::file(NAME, BODY)], &[entry(NAME, BODY)]);
    let mut file = fs::OpenOptions::new()
        .append(true)
        .open(dir.path().join("storage.tar"))
        .unwrap();
    std::io::Write::write_all(&mut file, &[1; 512]).unwrap();
    let dest = dir.path().join("result");
    reject(verify(dir.path(), Some(&dest)));
    assert!(!dest.exists());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
}
