//! Exact committed-source secret scan and reviewed fixture verification.

use super::security_source_archive::{extract_git_archive, git_bytes, git_text, verify_snapshot};
use super::{CiError, is_sha40, write_private_file};
use luminovia_backend::hex::sha256_hex;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{ExitCode, Stdio};
use tokio::process::Command;

/// Bind a secret-scan exception to the exact reviewed fixture path, rule, and line bytes.
pub fn secret_fixture_key(
    file: &str,
    rule: &str,
    content: &str,
    start: usize,
    end: usize,
) -> Result<String, CiError> {
    let file_ok = !file.is_empty()
        && !file.starts_with('/')
        && file
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'/' | b'-'))
        && file.split('/').all(|part| !matches!(part, "" | "." | ".."));
    if !file_ok {
        return Err(CiError::SecurityScan(
            "Unexpected scan finding path".to_owned(),
        ));
    }
    let rule_ok = !rule.is_empty()
        && rule
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'));
    if !rule_ok {
        return Err(CiError::SecurityScan(
            "Unexpected scan rule identifier".to_owned(),
        ));
    }
    let lines: Vec<&str> = content.split('\n').collect();
    if start < 1 || start > end || end > lines.len() {
        return Err(CiError::SecurityScan(
            "Unexpected source span for a scan finding".to_owned(),
        ));
    }
    let span = lines[start - 1..end].join("\n");
    let line_sha256 = sha256_hex(span.as_bytes());
    Ok(format!("{file}:{rule}:{line_sha256}"))
}

async fn run_findings(
    repo_root: &Path,
    scanner: &Path,
    args: &[&str],
    cwd: &Path,
    directory: &Path,
    trust: &BTreeSet<String>,
    snapshot: Option<&str>,
) -> Result<Vec<Value>, CiError> {
    let report = directory.join("findings.json");
    let config_arg = format!("--config={}", directory.join("gitleaks.toml").display());
    let report_arg = format!("--report-path={}", report.display());
    let ignore_arg = format!(
        "--gitleaks-ignore-path={}",
        directory.join("empty-ignore").display()
    );
    let mut full_args: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
    full_args.extend([
        "--no-banner".to_owned(),
        config_arg,
        "--redact=100".to_owned(),
        "--report-format=json".to_owned(),
        report_arg,
        ignore_arg,
        "--ignore-gitleaks-allow".to_owned(),
        "--exit-code=23".to_owned(),
    ]);

    let status = Command::new(scanner)
        .args(&full_args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await
        .map_err(|_| CiError::SecurityScan("Secret scanner did not finish".to_owned()))?;
    let code = status.code();
    if code != Some(0) && code != Some(23) {
        return Err(CiError::SecurityScan(
            "Secret scanner did not finish".to_owned(),
        ));
    }

    let raw_report = tokio::fs::read_to_string(&report)
        .await
        .map_err(|_| CiError::SecurityScan("Invalid secret report".to_owned()))?;
    let _ = tokio::fs::remove_file(&report).await;
    let rows_val: Value = serde_json::from_str(&raw_report)
        .map_err(|_| CiError::SecurityScan("Invalid secret report".to_owned()))?;
    let rows = rows_val
        .as_array()
        .ok_or_else(|| CiError::SecurityScan("Invalid secret report".to_owned()))?;

    let mut suspect = Vec::new();
    for row in rows {
        let file = row
            .get("File")
            .and_then(Value::as_str)
            .ok_or_else(|| CiError::SecurityScan("Invalid secret report".to_owned()))?;
        let commit = snapshot
            .or_else(|| row.get("Commit").and_then(Value::as_str))
            .unwrap_or("");
        if !is_sha40(commit) {
            return Err(CiError::SecurityScan(
                "Secret finding has no exact commit".to_owned(),
            ));
        }
        let rule = row
            .get("RuleID")
            .and_then(Value::as_str)
            .ok_or_else(|| CiError::SecurityScan("Unexpected scan rule identifier".to_owned()))?;
        let start = row
            .get("StartLine")
            .and_then(Value::as_u64)
            .and_then(|n| usize::try_from(n).ok())
            .ok_or_else(|| {
                CiError::SecurityScan("Unexpected source span for a scan finding".to_owned())
            })?;
        let end = row
            .get("EndLine")
            .and_then(Value::as_u64)
            .and_then(|n| usize::try_from(n).ok())
            .ok_or_else(|| {
                CiError::SecurityScan("Unexpected source span for a scan finding".to_owned())
            })?;

        let content = git_text(repo_root, &["show", &format!("{commit}:{file}")]).await?;
        let key = secret_fixture_key(file, rule, &content, start, end)?;
        if !trust.contains(&key) {
            suspect.push(json!({
                "path": file,
                "line": start,
                "rule": rule,
                "commit": commit,
            }));
        }
    }
    if code != Some(0) && rows.is_empty() {
        return Err(CiError::SecurityScan(
            "Empty report from failing secret scan".to_owned(),
        ));
    }
    Ok(suspect)
}

fn compare_from(event: &str, payload: &Value) -> Result<Option<String>, CiError> {
    match event {
        "push" => Ok(payload
            .get("before")
            .and_then(Value::as_str)
            .map(str::to_owned)),
        "pull_request" => Ok(payload
            .get("pull_request")
            .and_then(|p| p.get("base"))
            .and_then(|b| b.get("sha"))
            .and_then(Value::as_str)
            .map(str::to_owned)),
        "workflow_dispatch" | "schedule" => Ok(None),
        _ => Err(CiError::SecurityScan("Unknown scan event".to_owned())),
    }
}

async fn run_source_scan(repo_root: &Path, args: &[String]) -> Result<String, CiError> {
    if args.is_empty() || args.len() > 2 {
        return Err(CiError::SecurityScan(
            "Specify the secret scanner and optional base commit".to_owned(),
        ));
    }
    let scanner = fs::canonicalize(&args[0]).unwrap_or_else(|_| PathBuf::from(&args[0]));
    let local_base = args.get(1).filter(|s| !s.is_empty()).cloned();
    let target = git_text(repo_root, &["rev-parse", "HEAD"]).await?;
    let target = target.trim().to_owned();

    let mut base = local_base.clone();
    if std::env::var("GITHUB_ACTIONS").as_deref() == Ok("true")
        || std::env::var_os("GITHUB_SHA").is_some()
    {
        if std::env::var("GITHUB_SHA").as_deref() != Ok(target.as_str()) {
            return Err(CiError::SecurityScan(
                "Secret scan requires the exact GitHub checkout".to_owned(),
            ));
        }
        let event_name = std::env::var("GITHUB_EVENT_NAME").unwrap_or_default();
        if local_base.is_some() {
            if event_name != "workflow_dispatch" {
                return Err(CiError::SecurityScan(
                    "Only a manual workflow run can provide a base commit".to_owned(),
                ));
            }
        } else {
            let event_path = std::env::var("GITHUB_EVENT_PATH")
                .map_err(|_| CiError::SecurityScan("Missing GITHUB_EVENT_PATH".to_owned()))?;
            let payload: Value =
                serde_json::from_str(&tokio::fs::read_to_string(&event_path).await.map_err(
                    |_| CiError::SecurityScan("Unable to read event payload".to_owned()),
                )?)
                .map_err(|_| CiError::SecurityScan("Invalid event payload".to_owned()))?;
            base = compare_from(&event_name, &payload)?;
        }
    }

    if let Some(ref b) = base
        && !is_sha40(b)
    {
        return Err(CiError::SecurityScan(
            "Invalid security scan base".to_owned(),
        ));
    }
    if let Some(ref lb) = local_base {
        let status = Command::new("git")
            .args(["merge-base", "--is-ancestor", lb, &target])
            .current_dir(repo_root)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await
            .map_err(|_| CiError::SecurityScan("Ancestor check failed".to_owned()))?;
        if !status.success() {
            return Err(CiError::SecurityScan(
                "The selected base is not an ancestor of the scanned commit".to_owned(),
            ));
        }
    }

    let fixtures_raw = git_text(
        repo_root,
        &[
            "show",
            &format!("{target}:.github/security/secret-fixtures.json"),
        ],
    )
    .await?;
    let fixture_list: Value = serde_json::from_str(&fixtures_raw)
        .map_err(|_| CiError::SecurityScan("Invalid secret-fixtures.json".to_owned()))?;
    let mut trust = BTreeSet::new();
    for entry in fixture_list
        .as_array()
        .ok_or_else(|| CiError::SecurityScan("Invalid secret-fixtures.json".to_owned()))?
    {
        let path = entry.get("path").and_then(Value::as_str).unwrap_or("");
        let rule = entry.get("rule").and_then(Value::as_str).unwrap_or("");
        let sha256 = entry
            .get("lineSha256")
            .and_then(Value::as_str)
            .unwrap_or("");
        trust.insert(format!("{path}:{rule}:{sha256}"));
    }

    let dir = tempfile::Builder::new()
        .prefix("portal-secrets-")
        .tempdir()
        .map_err(|e| CiError::Io(format!("Unable to create scratch dir: {e}")))?;
    write_private_file(&dir.path().join("empty-ignore"), b"")?;
    let gitleaks_toml = git_bytes(
        repo_root,
        &["show", &format!("{target}:.github/security/gitleaks.toml")],
    )
    .await?;
    write_private_file(&dir.path().join("gitleaks.toml"), &gitleaks_toml)?;

    let source_dir = dir.path().join("source");
    fs::create_dir(&source_dir)
        .map_err(|e| CiError::Io(format!("Unable to create source dir: {e}")))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&source_dir, fs::Permissions::from_mode(0o700));
    }

    extract_git_archive(repo_root, &target, &source_dir).await?;
    verify_snapshot(repo_root, &target, &source_dir).await?;

    let mut suspect = run_findings(
        repo_root,
        &scanner,
        &["dir", "."],
        &source_dir,
        dir.path(),
        &trust,
        Some(&target),
    )
    .await?;

    if let Some(ref b) = base {
        let zero_sha = "0".repeat(40);
        if b != &zero_sha {
            let _ = git_bytes(repo_root, &["cat-file", "-e", &format!("{b}^{{commit}}")]).await?;
        }
        let range = if b == &zero_sha {
            target.clone()
        } else {
            format!("{b}..{target}")
        };
        let log_opt = format!("--log-opts={range}");
        suspect.extend(
            run_findings(
                repo_root,
                &scanner,
                &["git", ".", &log_opt],
                repo_root,
                dir.path(),
                &trust,
                None,
            )
            .await?,
        );
    }

    for loc in &suspect {
        eprintln!("{loc}");
    }
    if !suspect.is_empty() {
        return Err(CiError::SecurityScan(
            "Review the reported secret locations before release".to_owned(),
        ));
    }
    Ok(if base.is_none() {
        "Secret scan passed for the exact source snapshot.".to_owned()
    } else {
        "Secret scan passed for the exact source snapshot and selected commit range.".to_owned()
    })
}

/// CLI entrypoint for `luminovia-ci security-source-scan`.
pub async fn cli(args: &[String]) -> ExitCode {
    let Ok(root) = std::env::current_dir() else {
        eprintln!("Could not complete the exact source secret scan.");
        return ExitCode::FAILURE;
    };
    match run_source_scan(&root, args).await {
        Ok(msg) => {
            println!("{msg}");
            ExitCode::SUCCESS
        }
        Err(CiError::SecurityScan(msg)) => {
            eprintln!("{msg}");
            ExitCode::FAILURE
        }
        Err(_) => {
            eprintln!("Could not complete the exact source secret scan.");
            ExitCode::FAILURE
        }
    }
}
