//! Verify committed migration sources without checking them out or connecting to Postgres.
mod git;
mod manifests;
use crate::{History, sha256};
use git::{git, verify_loose};
use manifests::{MANIFESTS, parse};
use serde_json::{Value, json};
use sha1::{Digest, Sha1};
use std::collections::BTreeMap;

type Result<T> = std::result::Result<T, String>;
struct Row {
    version: String,
    path: String,
    blob: String,
    sha: String,
}
const ARCHIVE: &str = "supabase/migration-history.gz";
const MISMATCH: &str = "manifest union membership/blob mismatch";

fn tree(commit: &str) -> Result<BTreeMap<String, String>> {
    let mut args = vec![
        "ls-tree",
        "-r",
        "-z",
        "--full-tree",
        commit,
        "--",
        "supabase/migrations",
        ARCHIVE,
    ];
    args.extend(MANIFESTS);
    let raw = git(&args, &[])?;
    let mut files = BTreeMap::new();
    for entry in std::str::from_utf8(&raw)
        .map_err(|_| "invalid tree path")?
        .split_terminator('\0')
    {
        let (meta, path) = entry.split_once('\t').ok_or("invalid tree")?;
        let (mode, oid) = meta.split_once(" blob ").ok_or("not a blob")?;
        if mode != "100644" && !(mode == "100755" && path.starts_with("supabase/migrations/")) {
            return Err(format!("{path}: not a regular tracked blob"));
        }
        if files.insert(path.to_owned(), oid.to_owned()).is_some() {
            return Err("duplicate tree entry".into());
        }
    }
    Ok(files)
}

fn object_id(id: &str) -> bool {
    id.len() == 40
        && id
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

pub fn blob_id(bytes: &[u8]) -> String {
    let mut hash = Sha1::new();
    hash.update(format!("blob {}\0", bytes.len()));
    hash.update(bytes);
    crate::hex_lower(&hash.finalize())
}

fn release_files(raw: &[u8]) -> Result<BTreeMap<&str, &str>> {
    let mut files = BTreeMap::new();
    for entry in std::str::from_utf8(raw)
        .map_err(|_| "invalid tree path")?
        .split_terminator('\0')
    {
        let (meta, path) = entry.split_once('\t').ok_or("invalid tree")?;
        if matches!(path, "supabase" | "supabase/migrations") && meta.starts_with("040000 tree ") {
            continue;
        }
        let (mode, oid) = meta
            .split_once(" blob ")
            .ok_or("unexpected migration directory")?;
        if !object_id(oid) || !(mode == "100644" || (mode == "100755" && path != ARCHIVE)) {
            return Err("invalid migration blob".into());
        }
        if path != ARCHIVE {
            let filename = path
                .strip_prefix("supabase/migrations/")
                .ok_or("invalid migration path")?;
            crate::migration_version(filename).map_err(|_| "invalid migration filename")?;
        }
        if files.insert(path, oid).is_some() || files.len() > crate::MAX_FILES + 1 {
            return Err("duplicate or excessive migration files".into());
        }
    }
    if files.is_empty() {
        return Err("missing committed migration history".into());
    }
    Ok(files)
}

// Batch responses contain arbitrary bytes, including newlines. Consume each
// object by length and verify its Git identity before decoding any source.
fn release_blobs(files: BTreeMap<&str, &str>, mut raw: &[u8]) -> Result<History> {
    let mut history = History::default();
    for (path, oid) in files {
        let end = raw
            .iter()
            .position(|&b| b == b'\n')
            .ok_or("truncated git batch")?;
        let size = std::str::from_utf8(&raw[..end])
            .ok()
            .and_then(|line| line.strip_prefix(oid))
            .and_then(|line| line.strip_prefix(" blob "))
            .and_then(|length| length.parse::<usize>().ok())
            .ok_or("invalid migration object")?;
        let (bytes, tail) = raw[end + 1..]
            .split_at_checked(size)
            .ok_or("truncated migration object")?;
        raw = tail
            .strip_prefix(b"\n")
            .ok_or("missing git batch separator")?;
        if blob_id(bytes) != oid {
            return Err("migration blob identity mismatch".into());
        }
        // The archive sorts before all loose paths. Never replace a failed
        // prefix with a loose tree or accept a forward file that overlaps it.
        if path == ARCHIVE {
            history = History::checkout_prefix_bytes(bytes)
                .map_err(|_| "invalid committed migration archive")?;
        } else {
            let name = path
                .strip_prefix("supabase/migrations/")
                .ok_or("invalid migration path")?;
            history
                .append(name.to_owned(), bytes.to_vec())
                .map_err(|e| e.to_string())?;
        }
    }
    if !raw.is_empty() || history.count() == 0 {
        return Err("unexpected git batch output".into());
    }
    Ok(history)
}

/// Resolve the exact release commit, without consulting the index, checkout
/// files or historical source manifests. The caller selects the trusted repo.
pub fn release_history(commit: &str) -> Result<History> {
    if !object_id(commit)
        || git(
            &[
                "rev-parse",
                "--verify",
                "--end-of-options",
                &format!("{commit}^{{commit}}"),
            ],
            &[],
        )? != format!("{commit}\n").as_bytes()
    {
        return Err("expected a full release commit id".into());
    }
    let tree = git(
        &[
            "ls-tree",
            "-r",
            "-t",
            "-z",
            "--full-tree",
            commit,
            "--",
            "supabase/migrations",
            ARCHIVE,
        ],
        &[],
    )?;
    let files = release_files(&tree)?;
    let mut input = Vec::with_capacity(files.len() * 41);
    for oid in files.values() {
        input.extend_from_slice(oid.as_bytes());
        input.push(b'\n');
    }
    release_blobs(files, &git(&["cat-file", "--batch"], &input)?)
}

pub fn check(revision: &str) -> Result<Value> {
    if revision.is_empty() || revision.starts_with('-') {
        return Err("invalid revision".into());
    }
    let commit = String::from_utf8(git(
        &[
            "rev-parse",
            "--verify",
            "--end-of-options",
            &format!("{revision}^{{commit}}"),
        ],
        &[],
    )?)
    .map_err(|_| "invalid commit")?;
    let commit = commit.trim();
    let mut files = tree(commit)?;
    let mut rows = Vec::new();
    for name in MANIFESTS {
        let oid = files
            .remove(name)
            .ok_or_else(|| format!("{name}: missing manifest"))?;
        rows.extend(parse(&git(&["cat-file", "blob", &oid], &[])?, name)?);
    }
    if rows
        .windows(2)
        .any(|pair| pair[0].version >= pair[1].version)
    {
        return Err("manifest sequence is not globally chronological".into());
    }
    let mut loose = rows.as_slice();
    if let Some(oid) = files.remove(ARCHIVE) {
        let history = History::unpack(&git(&["cat-file", "blob", &oid], &[])?)
            .map_err(|_| "invalid migration archive")?;
        let (packed, tail) = loose.split_at_checked(history.count()).ok_or(MISMATCH)?;
        for (row, (name, bytes)) in packed.iter().zip(history.sources) {
            // The original Git objects need not be present in a shallow clone.
            if row.path != format!("supabase/migrations/{name}") || row.blob != blob_id(&bytes) {
                return Err(MISMATCH.into());
            }
            if sha256(&bytes) != row.sha {
                return Err(format!("archived source digest mismatch: {}", row.path));
            }
        }
        loose = tail;
    }
    if loose.len() != files.len()
        || loose
            .iter()
            .any(|row| files.get(&row.path) != Some(&row.blob))
    {
        return Err(MISMATCH.into());
    }
    if !loose.is_empty() {
        verify_loose(loose)?;
    }
    Ok(
        json!({"format_version":1,"revision":commit,"scope":"migration manifests and tracked SQL source blobs","manifest_count":MANIFESTS.len(),"migration_count":rows.len(),"verified":true}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(path: &str, data: &[u8]) -> (String, Vec<u8>) {
        let id = blob_id(data);
        let mut blob = format!("{id} blob {}\n", data.len()).into_bytes();
        blob.extend_from_slice(data);
        blob.push(b'\n');
        (format!("100644 blob {id}\t{path}\0"), blob)
    }

    #[test]
    fn release_rejects_revisions_symlinks_subtrees_and_absent_history() {
        for revision in ["HEAD", "--help", "abcd", &"A".repeat(40), &"1".repeat(41)] {
            assert!(release_history(revision).is_err());
        }
        let id = "a".repeat(40);
        for entry in [
            String::new(),
            format!("120000 blob {id}\t{ARCHIVE}\0"),
            format!("120000 blob {id}\tsupabase/migrations\0"),
            format!("040000 tree {id}\tsupabase/migrations/subdir\0"),
            format!("100644 blob {id}\tsupabase/migrations/subdir/20270101000000_a.sql\0"),
            format!("100644 blob {id}\tsupabase/migrations/invalid.sql\0"),
        ] {
            assert!(release_files(entry.as_bytes()).is_err());
        }
    }

    #[test]
    fn committed_forward_files_are_checked_by_identity_and_version() {
        let (path, blob) = fixture("supabase/migrations/20270101000000_a.sql", b"-- fixture\n");
        let files = release_files(path.as_bytes()).unwrap();
        let history = release_blobs(files.clone(), &blob).unwrap();
        assert_eq!(
            history.academy_sources().next(),
            Some(("20270101000000_a.sql", "-- fixture\n"))
        );
        let mut changed = blob.clone();
        let last = changed.len() - 2;
        changed[last] = b'X';
        assert!(release_blobs(files.clone(), &changed).is_err());
        assert!(release_blobs(files, &blob[..last]).is_err());
        let duplicate = format!("{path}{}", path.replace("_a.sql", "_b.sql"));
        let files = release_files(duplicate.as_bytes()).unwrap();
        assert!(release_blobs(files, &blob.repeat(2)).is_err());
    }

    #[test]
    fn committed_prefix_must_match_the_checkout_pin_and_precede_loose_files() {
        let archive = std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../..")
                .join(ARCHIVE),
        )
        .unwrap();
        let (archive_path, archive_blob) = fixture(ARCHIVE, &archive);
        for (version, valid) in [("20261213161000", false), ("20270101000000", true)] {
            let (path, blob) = fixture(
                &format!("supabase/migrations/{version}_forward.sql"),
                b"-- fixture",
            );
            let entries = format!("{path}{archive_path}");
            let files = release_files(entries.as_bytes()).unwrap();
            let history = release_blobs(files, &[archive_blob.as_slice(), &blob].concat());
            if valid {
                assert_eq!(history.unwrap().count(), crate::CHECKOUT_PREFIX_COUNT + 1);
            } else {
                assert!(history.is_err());
            }
        }
        let (path, blob) = fixture(ARCHIVE, b"wrong archive");
        assert!(release_blobs(release_files(path.as_bytes()).unwrap(), &blob).is_err());
    }
}
