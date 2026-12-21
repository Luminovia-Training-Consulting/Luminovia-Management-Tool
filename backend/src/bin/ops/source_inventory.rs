//! Git-tree static Supabase call-site inventory and portal registry contract check.
//! Ported from `scripts/revamp/source-inventory.mjs` and
//! `scripts/revamp/generate-portal-registry.mjs`.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;
use std::process::{Command, ExitCode, Stdio};

use luminovia_backend::hex::is_lower_hex;
use serde::Serialize;
use serde_json::Value;

use super::ts_rpc_scan::{SourceCandidate, scan_ts_source_inventory};

const ROOTS: &[&str] = &["frontend/app", "src", "supabase/functions"];
const USAGE: &str =
    "Usage: luminovia-ops --source-inventory --revision <commit-ish> [--repo <path>]";

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct InventoryScope {
    roots: &'static [&'static str],
    includes_tests: bool,
    note: &'static str,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct SourceInventory {
    revision: String,
    scope: InventoryScope,
    candidates: Vec<SourceCandidate>,
    edge_entrypoints: Vec<SourceCandidate>,
}

fn run_git(repo: &Path, args: &[&str], stdin_data: Option<&[u8]>) -> Result<Vec<u8>, String> {
    let mut cmd = Command::new("git");
    cmd.arg("--no-replace-objects")
        .arg("-C")
        .arg(repo)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if stdin_data.is_some() {
        cmd.stdin(Stdio::piped());
    } else {
        cmd.stdin(Stdio::null());
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("failed to spawn git: {e}"))?;
    if let Some(input) = stdin_data
        && let Some(mut stdin) = child.stdin.take()
    {
        stdin
            .write_all(input)
            .map_err(|e| format!("failed to write git stdin: {e}"))?;
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        let detail = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        return Err(if detail.is_empty() {
            "git command failed".to_owned()
        } else {
            detail
        });
    }
    Ok(out.stdout)
}

fn read_blobs(repo: &Path, objects: &[(&str, &str)]) -> Result<BTreeMap<String, String>, String> {
    if objects.is_empty() {
        return Ok(BTreeMap::new());
    }
    let mut input = String::new();
    for (_, oid) in objects {
        input.push_str(oid);
        input.push('\n');
    }
    let output = run_git(repo, &["cat-file", "--batch"], Some(input.as_bytes()))?;
    let mut blobs = BTreeMap::new();
    let mut offset = 0usize;

    for (path, oid) in objects {
        let Some(rel) = output[offset..].iter().position(|&b| b == b'\n') else {
            return Err("Truncated git cat-file header".to_owned());
        };
        let header_end = offset + rel;
        let header = std::str::from_utf8(&output[offset..header_end])
            .map_err(|_| "Non-UTF-8 git cat-file header".to_owned())?;
        let Some((resp_oid, size_str)) = header.split_once(" blob ") else {
            return Err(format!("Unexpected git cat-file response: {header}"));
        };
        if resp_oid != *oid {
            return Err(format!("Unexpected git cat-file response: {header}"));
        }
        let size: usize = size_str
            .parse()
            .map_err(|_| format!("Invalid git cat-file blob size: {size_str}"))?;
        let start = header_end + 1;
        let end = start + size;
        if end >= output.len() || output[end] != b'\n' {
            return Err(format!("Truncated git cat-file blob: {path}"));
        }
        let source = std::str::from_utf8(&output[start..end])
            .map_err(|_| format!("Invalid UTF-8 source blob: {path}"))?
            .to_owned();
        blobs.insert((*oid).to_owned(), source);
        offset = end + 1;
    }
    if offset != output.len() {
        return Err("Unexpected trailing output from git cat-file --batch".to_owned());
    }
    Ok(blobs)
}

fn build_inventory(repo: &Path, input_rev: &str) -> Result<SourceInventory, String> {
    let rev_bytes = run_git(
        repo,
        &[
            "rev-parse",
            "--verify",
            "--end-of-options",
            &format!("{input_rev}^{{commit}}"),
        ],
        None,
    )?;
    let revision = std::str::from_utf8(&rev_bytes)
        .map_err(|_| "Invalid UTF-8 revision".to_owned())?
        .trim()
        .to_owned();
    if !(is_lower_hex(&revision, 40) || is_lower_hex(&revision, 64)) {
        return Err(format!("Git returned an invalid commit ID: {revision}"));
    }

    let tree_bytes = run_git(
        repo,
        &[
            "ls-tree", "-r", "-z", &revision, "--", ROOTS[0], ROOTS[1], ROOTS[2],
        ],
        None,
    )?;
    let tree_text = std::str::from_utf8(&tree_bytes)
        .map_err(|_| "Invalid UTF-8 path in git ls-tree".to_owned())?;
    let mut files: Vec<(String, String)> = Vec::new();
    for entry in tree_text.split('\0').filter(|s| !s.is_empty()) {
        let Some((header, file)) = entry.split_once('\t') else {
            return Err("Malformed git ls-tree record".to_owned());
        };
        let Some((mode, oid)) = header.split_once(" blob ") else {
            continue;
        };
        if (mode == "100644" || mode == "100755")
            && (is_lower_hex(oid, 40) || is_lower_hex(oid, 64))
            && (file.ends_with(".ts") || file.ends_with(".tsx"))
        {
            files.push((file.to_owned(), oid.to_owned()));
        }
    }

    let mut unique_map: BTreeMap<&str, &str> = BTreeMap::new();
    for (path, oid) in &files {
        unique_map.entry(oid.as_str()).or_insert(path.as_str());
    }
    let unique: Vec<(&str, &str)> = unique_map
        .into_iter()
        .map(|(oid, path)| (path, oid))
        .collect();
    let blobs = read_blobs(repo, &unique)?;

    let mut candidates = Vec::new();
    let mut edge_entrypoints = Vec::new();
    for (file, oid) in &files {
        if let Some(source) = blobs.get(oid) {
            scan_ts_source_inventory(file, source, &mut candidates, &mut edge_entrypoints);
        }
    }

    Ok(SourceInventory {
        revision,
        scope: InventoryScope {
            roots: ROOTS,
            includes_tests: true,
            note: "Syntactic candidates may include unrelated method calls or miss indirect calls. Runtime dependencies, deployment, external consumers and actor visibility require separate evidence. Git paths and source blobs must be valid UTF-8.",
        },
        candidates,
        edge_entrypoints,
    })
}

pub async fn run_source_inventory(args: &[String]) -> ExitCode {
    if args.len() == 1 && (args[0] == "--help" || args[0] == "-h") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let mut revision: Option<&str> = None;
    let mut repo: Option<&str> = None;
    let mut i = 0;
    while i < args.len() {
        let flag = args[i].as_str();
        let Some(val) = args.get(i + 1).map(String::as_str) else {
            eprintln!("Source inventory failed: Missing value for {flag}");
            return ExitCode::FAILURE;
        };
        if val.starts_with("--") {
            eprintln!("Source inventory failed: Missing value for {flag}");
            return ExitCode::FAILURE;
        }
        match flag {
            "--revision" if revision.is_none() => revision = Some(val),
            "--repo" if repo.is_none() => repo = Some(val),
            _ => {
                eprintln!("Source inventory failed: Unknown or repeated option: {flag}");
                return ExitCode::FAILURE;
            }
        }
        i += 2;
    }
    let Some(rev) = revision else {
        eprintln!("Source inventory failed: {USAGE}");
        return ExitCode::FAILURE;
    };
    match build_inventory(Path::new(repo.unwrap_or(".")), rev) {
        Ok(inv) => {
            println!("{}", serde_json::to_string_pretty(&inv).unwrap_or_default());
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("Source inventory failed: {err}");
            ExitCode::FAILURE
        }
    }
}

pub async fn run_validate_portal_registry(args: &[String]) -> ExitCode {
    if !args.is_empty() {
        eprintln!("Usage: luminovia-ops --validate-portal-registry");
        return ExitCode::FAILURE;
    }
    let accounts: Value = match serde_json::from_str(include_str!("../../contracts/accounts.json"))
    {
        Ok(v) => v,
        Err(e) => {
            eprintln!("Invalid accounts contract JSON: {e}");
            return ExitCode::FAILURE;
        }
    };
    if !accounts.get("paths").is_some_and(Value::is_object) {
        eprintln!("Missing accounts contract paths.");
        return ExitCode::FAILURE;
    }
    let portal: Value = match serde_json::from_str(include_str!("../../contracts/portal.json")) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("Invalid portal contract JSON: {e}");
            return ExitCode::FAILURE;
        }
    };
    for field in [
        "portalHttpMethods",
        "portalHttpPutTargets",
        "portalHttpPutVersions",
        "portalHttpActions",
    ] {
        if !portal.get(field).is_some_and(Value::is_object) {
            eprintln!("Missing {field}.");
            return ExitCode::FAILURE;
        }
    }
    println!("Portal and accounts contracts verified; Edge compatibility targets are retired.");
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_rpc_invoke_channel_and_deno_serve_candidates() {
        let mut candidates = Vec::new();
        let mut entrypoints = Vec::new();
        let src = r#"
            const a = client.rpc("claim_job", { p_id: 1 });
            const b = supabase.functions.invoke("accounts", { body: {} });
            const c = supabase.channel("room-1");
            Deno.serve(handler);
        "#;
        scan_ts_source_inventory(
            "supabase/functions/accounts/index.ts",
            src,
            &mut candidates,
            &mut entrypoints,
        );
        assert_eq!(candidates.len(), 3);
        assert_eq!(candidates[0].kind, "edge-rpc");
        assert_eq!(candidates[0].name.as_deref(), Some("claim_job"));
        assert_eq!(candidates[1].kind, "edge-invoke");
        assert_eq!(candidates[1].name.as_deref(), Some("accounts"));
        assert_eq!(candidates[2].kind, "realtime-channel");
        assert_eq!(candidates[2].name.as_deref(), Some("room-1"));
        assert_eq!(entrypoints.len(), 1);
        assert_eq!(entrypoints[0].kind, "deno-serve");
    }

    #[test]
    fn special_handlers_use_second_argument_for_rpc_name() {
        let mut candidates = Vec::new();
        let mut entrypoints = Vec::new();
        scan_ts_source_inventory(
            "supabase/functions/accounts/handler.ts",
            r#"deps.rpc(token, "reserve_account_invitation", {});"#,
            &mut candidates,
            &mut entrypoints,
        );
        assert_eq!(
            candidates[0].name.as_deref(),
            Some("reserve_account_invitation")
        );
    }
}
