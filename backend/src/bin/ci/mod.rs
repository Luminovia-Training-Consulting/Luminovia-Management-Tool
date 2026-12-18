//! Unified CI, pull-request, and security-scan subcommand dispatcher for `luminovia-ci`.

pub mod change_scope;
pub mod github;
pub mod pr_auto_merge;
pub mod pr_auto_merge_inspect;
pub mod pr_auto_merge_policy;
pub mod pr_auto_merge_probe;
pub mod pr_check;
pub mod pr_check_runner;
pub mod pr_check_sql;
pub mod pr_metadata;
pub mod pr_previews;
pub mod pr_previews_cleanup;
pub mod security_inventory;
pub mod security_source_archive;
pub mod security_source_scan;

#[cfg(test)]
mod change_scope_tests;
#[cfg(test)]
mod change_scope_workflow_tests;
#[cfg(test)]
mod pr_auto_merge_cli_tests;
#[cfg(test)]
mod pr_auto_merge_provenance_tests;
#[cfg(test)]
mod pr_auto_merge_tests;
#[cfg(test)]
mod pr_check_tests;
#[cfg(test)]
mod pr_metadata_tests;
#[cfg(test)]
mod pr_previews_tests;
#[cfg(test)]
mod security_scans_tests;

use jiff::Timestamp;
use luminovia_backend::hex::is_lower_hex;
use serde_json::Value;
use std::ffi::OsString;
use std::fmt;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// JavaScript safe integer upper bound (`2^53 - 1`) preserved for JSON protocol compatibility.
pub const MAX_SAFE_INTEGER: u64 = 9_007_199_254_740_991;

/// Subcommands supported by `luminovia-ci`.
pub const SUBCOMMANDS: &[&str] = &[
    "change-scope",
    "pr-check",
    "pr-auto-merge",
    "pr-metadata",
    "pr-previews",
    "security-inventory",
    "security-source-scan",
];

/// Typed error for CI and PR automation subcommands.
#[derive(Debug)]
pub enum CiError {
    InvalidInput(String),
    GitHub(String),
    Git(String),
    Docker(String),
    Io(String),
    Json(String),
    Policy(String),
    Subprocess(String),
    SecurityScan(String),
    Aggregate(Vec<CiError>, String),
}

impl CiError {
    pub fn message(&self) -> String {
        self.to_string()
    }
}

impl fmt::Display for CiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidInput(msg)
            | Self::GitHub(msg)
            | Self::Git(msg)
            | Self::Docker(msg)
            | Self::Io(msg)
            | Self::Json(msg)
            | Self::Policy(msg)
            | Self::Subprocess(msg)
            | Self::SecurityScan(msg)
            | Self::Aggregate(_, msg) => f.write_str(msg),
        }
    }
}

impl std::error::Error for CiError {}

/// Return `true` when `s` is a 40-character lowercase hexadecimal Git SHA.
pub fn is_sha40(s: &str) -> bool {
    is_lower_hex(s, 40)
}

/// Extract a JSON safe positive integer (`1..=2^53-1`).
pub fn safe_positive_int(value: &Value) -> Option<u64> {
    value
        .as_u64()
        .filter(|&n| (1..=MAX_SAFE_INTEGER).contains(&n))
}

/// Extract a JSON safe non-negative integer (`0..=2^53-1`).
pub fn safe_non_negative_int(value: &Value) -> Option<u64> {
    value.as_u64().filter(|&n| n <= MAX_SAFE_INTEGER)
}

/// Parse an exact positive base-10 integer string without leading zeroes (`^[1-9][0-9]*$`).
pub fn parse_positive_decimal(raw: &str) -> Option<u64> {
    let bytes = raw.as_bytes();
    if bytes.is_empty() || bytes[0] == b'0' || !bytes.iter().all(u8::is_ascii_digit) {
        return None;
    }
    raw.parse::<u64>()
        .ok()
        .filter(|&n| (1..=MAX_SAFE_INTEGER).contains(&n))
}

/// Parse an ISO-8601/RFC-3339 timestamp (including minute-precision `YYYY-MM-DDTHH:MMZ`)
/// into Unix epoch milliseconds.
pub fn parse_github_timestamp_ms(raw: &str) -> Option<i64> {
    if let Ok(ts) = raw.parse::<Timestamp>() {
        return Some(ts.as_millisecond());
    }
    // Support minute-precision timestamps such as "2026-11-16T05:00Z" that `Date.parse` accepts.
    if let Some((date_part, rest)) = raw.split_once('T')
        && rest.matches(':').count() == 1
        && let Some((hm, tz)) = split_minute_tz(rest)
    {
        let normalized = format!("{date_part}T{hm}:00{tz}");
        return normalized
            .parse::<Timestamp>()
            .ok()
            .map(|ts| ts.as_millisecond());
    }
    None
}

fn split_minute_tz(rest: &str) -> Option<(&str, &str)> {
    if let Some(idx) = rest.find(['Z', '+', '-']) {
        Some((&rest[..idx], &rest[idx..]))
    } else {
        None
    }
}

/// Resolve `.github/labels.json` relative to the repository working directory.
pub fn resolve_labels_path() -> Result<PathBuf, CiError> {
    let direct = PathBuf::from(".github/labels.json");
    if direct.is_file() {
        return Ok(direct);
    }
    let cwd = std::env::current_dir()
        .map_err(|e| CiError::Io(format!("Unable to resolve working directory: {e}")))?;
    if cwd.file_name().is_some_and(|name| name == "backend") {
        let parent = cwd.join("../.github/labels.json");
        if parent.is_file() {
            return Ok(parent);
        }
    }
    Err(CiError::Io(
        "Unable to locate .github/labels.json.".to_owned(),
    ))
}

/// Append UTF-8 text to a file synchronously (for small CI summary/output files).
pub fn append_file_text(path: &Path, content: &str) -> Result<(), CiError> {
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|e| CiError::Io(format!("Failed to open {}: {e}", path.display())))?;
    file.write_all(content.as_bytes())
        .map_err(|e| CiError::Io(format!("Failed to append {}: {e}", path.display())))
}

/// Create or overwrite a file with restrictive `0o600` permissions on Unix.
pub fn write_private_file(path: &Path, content: &[u8]) -> Result<(), CiError> {
    let mut opts = OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts
        .open(path)
        .map_err(|e| CiError::Io(format!("Failed to write {}: {e}", path.display())))?;
    file.write_all(content)
        .map_err(|e| CiError::Io(format!("Failed to write {}: {e}", path.display())))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).map_err(|e| {
            CiError::Io(format!(
                "Failed to set permissions on {}: {e}",
                path.display()
            ))
        })?;
    }
    Ok(())
}

fn print_usage() {
    eprintln!("Usage: luminovia-ci <subcommand> [args...]\n\nSubcommands:");
    for cmd in SUBCOMMANDS {
        eprintln!("  {cmd}");
    }
}

/// Dispatches CLI arguments (excluding `argv[0]`) to the matching CI subcommand.
pub async fn run(args: &[OsString]) -> ExitCode {
    let mut parsed = Vec::with_capacity(args.len());
    for arg in args {
        let Some(s) = arg.to_str() else {
            eprintln!("arguments must be valid UTF-8");
            return ExitCode::FAILURE;
        };
        parsed.push(s.to_owned());
    }

    let Some((cmd, rest)) = parsed.split_first() else {
        print_usage();
        return ExitCode::FAILURE;
    };

    if cmd == "--help" || cmd == "-h" {
        print_usage();
        return ExitCode::SUCCESS;
    }

    match cmd.as_str() {
        "change-scope" => change_scope::cli(rest).await,
        "pr-check" => pr_check_sql::cli(rest).await,
        "pr-auto-merge" => pr_auto_merge::cli(rest).await,
        "pr-metadata" => pr_metadata::cli(rest).await,
        "pr-previews" => pr_previews::cli(rest).await,
        "security-inventory" => security_inventory::cli(rest),
        "security-source-scan" => security_source_scan::cli(rest).await,
        other => {
            eprintln!("unknown subcommand: {other}");
            print_usage();
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(flavor = "current_thread")]
    async fn help_and_unknown_subcommand_return_expected_exit_codes() {
        assert_eq!(run(&[OsString::from("--help")]).await, ExitCode::SUCCESS);
        assert_eq!(run(&[]).await, ExitCode::FAILURE);
        assert_eq!(
            run(&[OsString::from("--nonexistent")]).await,
            ExitCode::FAILURE
        );
        assert_eq!(SUBCOMMANDS.len(), 7);
    }

    #[test]
    fn github_timestamp_parses_seconds_and_minute_precision() {
        assert!(parse_github_timestamp_ms("2026-11-16T04:00:00Z").is_some());
        assert!(parse_github_timestamp_ms("2026-11-16T05:00Z").is_some());
        assert!(parse_github_timestamp_ms("2026-11-16T03:00Z").is_some());
        assert!(
            parse_github_timestamp_ms("2026-11-16T05:00Z").unwrap()
                > parse_github_timestamp_ms("2026-11-16T04:00:00Z").unwrap()
        );
        assert!(parse_github_timestamp_ms("not-a-timestamp").is_none());
    }
}
