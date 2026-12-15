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
            let mut hash = Sha1::new();
            hash.update(format!("blob {}\0", bytes.len()));
            hash.update(&bytes);
            if row.path != format!("supabase/migrations/{name}")
                || row.blob != format!("{:x}", hash.finalize())
            {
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
