//! Inspect a Git commit's tracked runtime-related blobs without checking them out.
//!
//! Usage: runtime_inventory <full-commit-sha>
//! Output is deterministic TSV. `confirmed` means inspected blob contents
//! directly support the classification; `candidate` means path or mode signals
//! suggest it, but the inspected contents do not confirm it.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::process::{Command, Stdio};

const MAX_BLOB_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
struct TreeEntry {
    mode: Vec<u8>,
    kind: Vec<u8>,
    oid: Vec<u8>,
    path: Vec<u8>,
}

fn parse_tree(data: &[u8]) -> Result<Vec<TreeEntry>, String> {
    let mut entries = Vec::new();
    for record in data.split(|b| *b == 0) {
        if record.is_empty() {
            continue;
        }
        let tab = record
            .iter()
            .position(|b| *b == b'\t')
            .ok_or("tree record lacks tab")?;
        let mut fields = record[..tab].split(|b| *b == b' ');
        let mode = fields.next().ok_or("tree record lacks mode")?;
        let kind = fields.next().ok_or("tree record lacks object type")?;
        let oid = fields.next().ok_or("tree record lacks object id")?;
        if fields.next().is_some() || mode.is_empty() || kind.is_empty() || oid.is_empty() {
            return Err("malformed tree metadata".into());
        }
        entries.push(TreeEntry {
            mode: mode.to_vec(),
            kind: kind.to_vec(),
            oid: oid.to_vec(),
            path: record[tab + 1..].to_vec(),
        });
    }
    Ok(entries)
}

fn valid_full_sha(sha: &str) -> bool {
    sha.len() == 40 && sha.bytes().all(|b| b.is_ascii_hexdigit())
}

fn escaped(bytes: &[u8]) -> String {
    let mut out = String::new();
    for &b in bytes {
        match b {
            b'\\' => out.push_str("\\\\"),
            b'\t' => out.push_str("\\t"),
            b'\n' => out.push_str("\\n"),
            b'\r' => out.push_str("\\r"),
            0x20..=0x7e => out.push(b as char),
            _ => out.push_str(&format!("\\x{b:02x}")),
        }
    }
    out
}

fn leaf(path: &[u8]) -> &[u8] {
    path.rsplit(|b| *b == b'/').next().unwrap_or(path)
}

fn lower(bytes: &[u8]) -> Vec<u8> {
    bytes.iter().map(u8::to_ascii_lowercase).collect()
}

fn has_suffix(path: &[u8], suffix: &[u8]) -> bool {
    lower(path).ends_with(suffix)
}

fn has_component(path: &[u8], component: &[u8]) -> bool {
    path.split(|b| *b == b'/')
        .any(|part| lower(part) == component)
}

fn starts_with_ascii_case(line: &[u8], prefix: &[u8]) -> bool {
    line.get(..prefix.len())
        .is_some_and(|head| lower(head) == prefix)
}

fn has_shebang(blob: &[u8]) -> bool {
    blob.starts_with(b"#!")
}

fn is_dockerfile_path(path: &[u8]) -> bool {
    let name = lower(leaf(path));
    name == b"dockerfile" || name.starts_with(b"dockerfile.")
}

fn is_compose_path(path: &[u8]) -> bool {
    let name = lower(leaf(path));
    name == b"compose.yml"
        || name == b"compose.yaml"
        || name == b"docker-compose.yml"
        || name == b"docker-compose.yaml"
        || name.starts_with(b"docker-compose.")
            && (name.ends_with(b".yml") || name.ends_with(b".yaml"))
        || name.starts_with(b"compose.") && (name.ends_with(b".yml") || name.ends_with(b".yaml"))
}

fn is_edge_path(path: &[u8]) -> bool {
    let parts: Vec<Vec<u8>> = path.split(|b| *b == b'/').map(lower).collect();
    parts
        .windows(2)
        .any(|w| w[0] == b"functions" && w[1] != b"_shared")
        || parts.iter().any(|p| p == b"edge" || p == b"edge-functions")
}

fn is_runtime_source_path(path: &[u8]) -> bool {
    let name = lower(leaf(path));
    let source_ext = [
        b".rs".as_slice(),
        b".js",
        b".mjs",
        b".cjs",
        b".ts",
        b".tsx",
        b".py",
        b".sh",
        b".ps1",
        b".sql",
        b".deno",
        b".php",
    ]
    .iter()
    .any(|ext| name.ends_with(ext));
    source_ext
        && ([
            b"backend".as_slice(),
            b"scripts",
            b"supabase",
            b"deploy",
            b"api",
            b"worker",
            b"src",
        ]
        .iter()
        .any(|part| has_component(path, part)))
}

fn is_runtime_manifest(path: &[u8]) -> bool {
    let name = lower(leaf(path));
    name == b"cargo.toml"
        || name == b"package.json"
        || name == b"deno.json"
        || name == b"deno.jsonc"
        || name == b"dockerfile"
        || name.starts_with(b"dockerfile.")
        || name == b"containerfile"
        || name.starts_with(b"containerfile.")
        || has_component(path, b"workflows")
            && path
                .windows(b".github/workflows/".len())
                .any(|w| lower(w) == b".github/workflows/")
}

fn script_candidate(path: &[u8], mode: &[u8], blob: &[u8]) -> Option<(&'static str, &'static str)> {
    let executable = mode == b"100755";
    let shebang = has_shebang(blob);
    let script_ext = [
        b".sh".as_slice(),
        b".bash",
        b".py",
        b".js",
        b".mjs",
        b".cjs",
        b".ts",
        b".ps1",
    ]
    .iter()
    .any(|ext| has_suffix(path, ext));
    if !(executable || shebang || script_ext) {
        return None;
    }
    if shebang {
        Some(("script-entry", "confirmed"))
    } else {
        Some(("script-entry", "candidate"))
    }
}

fn classify(entry: &TreeEntry, blob: &[u8]) -> Vec<(String, &'static str, String)> {
    if entry.kind != b"blob" {
        return Vec::new();
    }
    let mut rows = Vec::new();

    // A symlink blob is a path string, never inspect it as executable content.
    if entry.mode == b"120000" {
        rows.push((
            "symlink-review".into(),
            "candidate",
            "symlink-target-not-followed".into(),
        ));
        return rows;
    }

    if let Some((kind, confidence)) = script_candidate(&entry.path, &entry.mode, blob) {
        let evidence = if has_shebang(blob) {
            "shebang"
        } else if entry.mode == b"100755" {
            "git-executable-mode"
        } else {
            "script-extension"
        };
        rows.push((kind.to_string(), confidence, evidence.to_string()));
    }
    if is_compose_path(&entry.path) {
        if blob
            .split(|byte| *byte == b'\n')
            .any(|line| starts_with_ascii_case(line, b"services:"))
        {
            rows.push(("compose".into(), "confirmed", "services-key".into()));
        } else {
            rows.push(("compose".into(), "candidate", "compose-filename".into()));
        }
    }
    if is_dockerfile_path(&entry.path) {
        let has_from = blob
            .split(|byte| *byte == b'\n')
            .any(|line| starts_with_ascii_case(line, b"FROM "));
        rows.push((
            "dockerfile".into(),
            if has_from { "confirmed" } else { "candidate" },
            if has_from {
                "from-directive"
            } else {
                "dockerfile-filename"
            }
            .into(),
        ));
    }
    if is_edge_path(&entry.path) {
        rows.push((
            "edge-runtime-source".into(),
            "candidate",
            "edge-function-path-content-review-required".into(),
        ));
    }
    if is_runtime_source_path(&entry.path) {
        rows.push((
            "runtime-source".into(),
            "candidate",
            "runtime-source-path-and-extension".into(),
        ));
    }
    if is_runtime_manifest(&entry.path) {
        rows.push((
            "runtime-manifest".into(),
            "candidate",
            "manifest-path".into(),
        ));
    }
    rows
}

fn git(args: &[&str]) -> Result<Vec<u8>, String> {
    let output = Command::new("git")
        .args(args)
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .output()
        .map_err(|e| format!("cannot run git: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "git {} failed with {}: {}",
            args.join(" "),
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(output.stdout)
}

fn verify_commit(sha: &str) -> Result<(), String> {
    if !valid_full_sha(sha) {
        return Err("expected one full 40-character hexadecimal commit SHA".into());
    }
    let kind = git(&["cat-file", "-t", sha])?;
    if kind != b"commit\n" {
        return Err("SHA does not identify a commit object".into());
    }
    Ok(())
}

fn validate_batch_header(header: &[u8], expected_oid: &[u8]) -> Result<u64, String> {
    let header = header.strip_suffix(b"\n").unwrap_or(header);
    let mut fields = header.split(|b| *b == b' ');
    let oid = fields.next().unwrap_or_default();
    let kind = fields.next().unwrap_or_default();
    let size = fields.next().unwrap_or_default();
    if oid != expected_oid || kind != b"blob" || fields.next().is_some() {
        return Err("git cat-file returned an unexpected or missing blob".into());
    }
    std::str::from_utf8(size)
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .ok_or_else(|| "git cat-file returned an invalid blob size".into())
}

fn read_batch_blob<R: Read>(reader: &mut R, size: u64) -> Result<Vec<u8>, String> {
    if size > MAX_BLOB_BYTES {
        return Err(format!(
            "blob size {size} exceeds the {MAX_BLOB_BYTES} byte inspection limit"
        ));
    }
    let mut blob = vec![0; size as usize];
    reader
        .read_exact(&mut blob)
        .map_err(|e| format!("read blob contents: {e}"))?;
    let mut delimiter = [0];
    reader
        .read_exact(&mut delimiter)
        .map_err(|e| format!("read blob delimiter: {e}"))?;
    if delimiter[0] != b'\n' {
        return Err("git cat-file blob delimiter is malformed".into());
    }
    Ok(blob)
}

fn inspect_blobs(entries: &[TreeEntry]) -> Result<String, String> {
    let mut child = Command::new("git")
        .args(["cat-file", "--batch"])
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|e| format!("cannot start git cat-file: {e}"))?;
    let mut input = child.stdin.take().ok_or("git cat-file stdin unavailable")?;
    let ids: Vec<Vec<u8>> = entries
        .iter()
        .filter(|e| e.kind == b"blob")
        .map(|e| e.oid.clone())
        .collect();
    let writer_ids = ids.clone();
    let writer = std::thread::spawn(move || -> io::Result<()> {
        for id in writer_ids {
            input.write_all(&id)?;
            input.write_all(b"\n")?;
        }
        Ok(())
    });
    let stdout = child
        .stdout
        .take()
        .ok_or("git cat-file stdout unavailable")?;
    let mut reader = BufReader::new(stdout);
    let mut out = String::new();
    let result = (|| -> Result<(), String> {
        for (blob_index, entry) in entries
            .iter()
            .filter(|entry| entry.kind == b"blob")
            .enumerate()
        {
            let expected = &ids[blob_index];
            let mut header = Vec::new();
            if reader
                .read_until(b'\n', &mut header)
                .map_err(|e| format!("read cat-file header: {e}"))?
                == 0
            {
                return Err("git cat-file ended before returning every blob".into());
            }
            let size = validate_batch_header(&header, expected)?;
            let blob = read_batch_blob(&mut reader, size).map_err(|err| {
                format!(
                    "blob {} at {}: {err}",
                    String::from_utf8_lossy(expected),
                    escaped(&entry.path)
                )
            })?;
            for (kind, confidence, evidence) in classify(entry, &blob) {
                out.push_str(&escaped(&entry.path));
                out.push('\t');
                out.push_str(&escaped(&entry.mode));
                out.push('\t');
                out.push_str(&kind);
                out.push('\t');
                out.push_str(confidence);
                out.push('\t');
                out.push_str(&evidence);
                out.push('\n');
            }
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = child.kill();
    }
    drop(reader);
    let writer_result = writer
        .join()
        .map_err(|_| "git cat-file request writer panicked")?;
    if result.is_ok() {
        writer_result.map_err(|e| format!("write cat-file requests: {e}"))?;
    }
    let status = child
        .wait()
        .map_err(|e| format!("wait for git cat-file: {e}"))?;
    result?;
    if !status.success() {
        return Err(format!("git cat-file --batch failed with {status}"));
    }
    Ok(out)
}

fn run(sha: &str) -> Result<String, String> {
    verify_commit(sha)?;
    let tree_bytes = git(&["ls-tree", "-r", "-z", "--full-tree", sha])?;
    let entries = parse_tree(&tree_bytes)?;
    let mut out = String::from("path\tmode\tkind\tconfidence\tevidence\n");
    out.push_str(&inspect_blobs(&entries)?);
    Ok(out)
}

fn main() {
    let mut args = std::env::args().skip(1);
    let Some(sha) = args.next() else {
        eprintln!("usage: runtime_inventory <full-commit-sha>");
        std::process::exit(2);
    };
    if args.next().is_some() {
        eprintln!("expected exactly one commit SHA");
        std::process::exit(2);
    }
    match run(&sha) {
        Ok(output) => print!("{output}"),
        Err(error) => {
            eprintln!("runtime inventory failed closed: {error}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_odd_and_non_utf8_paths_without_loss() {
        let input = b"100755 blob abc123\t.hidden name\twith-tab\xff\0";
        let entries = parse_tree(input).unwrap();
        assert_eq!(entries[0].path, b".hidden name\twith-tab\xff");
        assert_eq!(escaped(&entries[0].path), ".hidden name\\twith-tab\\xff");
    }

    #[test]
    fn rejects_malformed_tree_records() {
        assert!(parse_tree(b"not-a-tree-record\0").is_err());
        assert!(parse_tree(b"100644 blob\tmissing-oid\0").is_err());
    }

    #[test]
    fn validates_only_full_sha_hex() {
        assert!(valid_full_sha("0123456789abcdef0123456789abcdef01234567"));
        assert!(!valid_full_sha("0123456789abcdef"));
        assert!(!valid_full_sha("g123456789abcdef0123456789abcdef01234567"));
    }

    #[test]
    fn rejects_invalid_and_missing_commit_objects() {
        assert!(verify_commit("not-a-sha").is_err());
        assert!(verify_commit("0000000000000000000000000000000000000000").is_err());
    }

    #[test]
    fn detects_hidden_and_renamed_shebang_executables() {
        let hidden = TreeEntry {
            mode: b"100644".to_vec(),
            kind: b"blob".to_vec(),
            oid: b"oid".to_vec(),
            path: b".launch".to_vec(),
        };
        assert_eq!(
            classify(&hidden, b"#!/usr/bin/env python\nprint(1)\n")[0].1,
            "confirmed"
        );
        let renamed = TreeEntry {
            mode: b"100755".to_vec(),
            path: b"bin/no-extension".to_vec(),
            ..hidden
        };
        assert_eq!(classify(&renamed, b"binary\0payload")[0].1, "candidate");
    }

    #[test]
    fn binary_non_script_is_ignored_and_extension_is_only_candidate() {
        let ordinary = TreeEntry {
            mode: b"100644".to_vec(),
            kind: b"blob".to_vec(),
            oid: b"oid".to_vec(),
            path: b"data/image.bin".to_vec(),
        };
        assert!(classify(&ordinary, b"\0\xff\x01").is_empty());
        let named = TreeEntry {
            path: b"scripts/tool.py".to_vec(),
            ..ordinary
        };
        assert_eq!(classify(&named, b"print('runtime')")[0].1, "candidate");
    }

    #[test]
    fn identifies_compose_and_edge_from_blob_evidence() {
        let compose = TreeEntry {
            mode: b"100644".to_vec(),
            kind: b"blob".to_vec(),
            oid: b"oid".to_vec(),
            path: b"deploy/compose.yaml".to_vec(),
        };
        assert_eq!(classify(&compose, b"services:\n  api:\n")[0].1, "confirmed");
        let edge = TreeEntry {
            path: b"supabase/functions/x/index.ts".to_vec(),
            ..compose
        };
        assert_eq!(
            classify(&edge, b"Deno.serve(() => new Response('ok'))")
                .iter()
                .find(|row| row.0 == "edge-runtime-source")
                .unwrap()
                .1,
            "candidate"
        );
        let variant = TreeEntry {
            path: b"docker-compose.dev.yml".to_vec(),
            ..edge
        };
        assert_eq!(classify(&variant, b"services:\n")[0].0, "compose");
    }

    #[test]
    fn output_is_deterministic_for_same_input() {
        let entry = TreeEntry {
            mode: b"100644".to_vec(),
            kind: b"blob".to_vec(),
            oid: b"oid".to_vec(),
            path: b".hidden".to_vec(),
        };
        let first = classify(&entry, b"#!/bin/sh\n");
        let second = classify(&entry, b"#!/bin/sh\n");
        assert_eq!(first, second);
        assert_eq!(escaped(b"a\t\n\xff\\"), "a\\t\\n\\xff\\\\");
    }

    #[test]
    fn bounded_reader_rejects_oversized_blob_before_allocating() {
        let size = validate_batch_header(
            format!("oid blob {}\n", MAX_BLOB_BYTES + 1).as_bytes(),
            b"oid",
        )
        .unwrap();
        assert!(read_batch_blob(&mut io::empty(), size).is_err());
    }

    #[test]
    fn incomplete_batch_blob_is_detected_as_truncation() {
        assert!(read_batch_blob(&mut b"#!".as_slice(), 12).is_err());
        assert!(read_batch_blob(&mut b"#!\0".as_slice(), 2).is_err());
        assert_eq!(read_batch_blob(&mut b"#!\n".as_slice(), 2).unwrap(), b"#!");
    }

    #[test]
    fn rejects_missing_object_response_and_non_blob_mode_is_not_read_as_blob() {
        assert!(validate_batch_header(b"abc missing\n", b"abc").is_err());
        let symlink = TreeEntry {
            mode: b"120000".to_vec(),
            kind: b"blob".to_vec(),
            oid: b"abc".to_vec(),
            path: b"scripts/link.sh".to_vec(),
        };
        let symlink_rows = classify(&symlink, b"#!/bin/sh\nnot-followed");
        assert_eq!(symlink_rows.len(), 1);
        assert_eq!(symlink_rows[0].0, "symlink-review");
        assert_eq!(symlink_rows[0].1, "candidate");
        assert_eq!(symlink_rows[0].2, "symlink-target-not-followed");
        let executable = TreeEntry {
            mode: b"100755".to_vec(),
            ..symlink
        };
        assert_eq!(classify(&executable, b"contents")[0].1, "candidate");
    }
}
