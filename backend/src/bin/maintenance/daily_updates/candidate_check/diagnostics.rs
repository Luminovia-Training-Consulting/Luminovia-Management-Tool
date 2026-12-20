//! Diagnostic redaction, receipt validation, and bounded failure inspection.

#[path = "../../../common/api_key_prefix.rs"]
mod api_key_prefix;
use super::{
    OWNERSHIP_LABEL,
    process::{ChildCommand, compose_ps_id, inspect_owned_container, run_child, run_compose},
};
use crate::maintenance::daily_updates::is_sha64_lower;
use serde_json::{Map, Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn is_token_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'-'
}

pub(crate) fn changed_runtime_services(
    previous: &BTreeMap<String, String>,
    candidate: &BTreeMap<String, String>,
) -> Vec<String> {
    let mut names = BTreeSet::new();
    names.extend(previous.keys().cloned());
    names.extend(candidate.keys().cloned());
    names
        .into_iter()
        .filter(|name| previous.get(name) != candidate.get(name))
        .collect()
}

fn replace_jwt_tokens(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i..].starts_with(b"eyJ") && (i == 0 || !is_word_byte(bytes[i - 1])) {
            let seg1_start = i + 3;
            let mut p = seg1_start;
            while p < bytes.len() && is_token_byte(bytes[p]) {
                p += 1;
            }
            if p > seg1_start && p < bytes.len() && bytes[p] == b'.' {
                let seg2_start = p + 1;
                p = seg2_start;
                while p < bytes.len() && is_token_byte(bytes[p]) {
                    p += 1;
                }
                if p > seg2_start && p < bytes.len() && bytes[p] == b'.' {
                    let seg3_start = p + 1;
                    p = seg3_start;
                    while p < bytes.len() && is_token_byte(bytes[p]) {
                        p += 1;
                    }
                    if p > seg3_start && (p == bytes.len() || !is_word_byte(bytes[p])) {
                        out.push_str("[redacted JWT]");
                        i = p;
                        continue;
                    }
                }
            }
        }
        let Some(ch) = input.get(i..).and_then(|rest| rest.chars().next()) else {
            break;
        };
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn replace_sb_keys(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;
    while i < bytes.len() {
        let matched_prefix = if bytes[i..].starts_with(api_key_prefix::SECRET.as_bytes()) {
            Some(api_key_prefix::SECRET.len())
        } else if bytes[i..].starts_with(b"sb_publishable_") {
            Some("sb_publishable_".len())
        } else {
            None
        };
        if let Some(plen) = matched_prefix
            && (i == 0 || !is_word_byte(bytes[i - 1]))
        {
            let mut p = i + plen;
            while p < bytes.len() && is_token_byte(bytes[p]) {
                p += 1;
            }
            if p > i + plen && (p == bytes.len() || !is_word_byte(bytes[p])) {
                out.push_str("[redacted key]");
                i = p;
                continue;
            }
        }
        let Some(ch) = input.get(i..).and_then(|rest| rest.chars().next()) else {
            break;
        };
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Apply the existing candidate secret boundary before any diagnostic slicing.
pub(crate) fn redact_candidate_diagnostic(value: &str, secrets: &[String]) -> String {
    let mut output = value.to_owned();
    for secret in secrets {
        if secret.len() >= 8 {
            output = output.replace(secret.as_str(), "[redacted]");
        }
    }
    let with_jwts = replace_jwt_tokens(&output);
    replace_sb_keys(&with_jwts)
}

fn match_pg_crash_signal(line: &str) -> Option<String> {
    let lower = line.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut pos = 0usize;
    while let Some(rel) = lower[pos..].find("log:") {
        let start = pos + rel;
        if start == 0 || !is_word_byte(bytes[start - 1]) {
            let after_log =
                lower[start + 4..].trim_start_matches(|c: char| c.is_ascii_whitespace());
            if let Some(rest) = after_log.strip_prefix("server process (pid ")
                && let Some(pid_end) = rest.find(')')
            {
                let pid = &rest[..pid_end];
                if !pid.is_empty() && pid.bytes().all(|b| b.is_ascii_digit()) {
                    let after_pid = &rest[pid_end + 1..];
                    if let Some(after_term) = after_pid.strip_prefix(" was terminated by signal ") {
                        let sig_digits: String = after_term
                            .chars()
                            .take(3)
                            .take_while(|c| c.is_ascii_digit())
                            .collect();
                        let tail_pos = sig_digits.len();
                        if !sig_digits.is_empty()
                            && (tail_pos == after_term.len()
                                || after_term.as_bytes()[tail_pos] == b':')
                        {
                            return Some(format!(
                                "PostgreSQL server process terminated by signal {sig_digits}"
                            ));
                        }
                    }
                }
            }
        }
        pos = start + 4;
    }
    None
}

fn contains_word_ci(line_lower: &str, words: &[&str]) -> bool {
    let bytes = line_lower.as_bytes();
    for &word in words {
        let wbytes = word.as_bytes();
        let mut pos = 0usize;
        while let Some(rel) = line_lower[pos..].find(word) {
            let idx = pos + rel;
            let left_ok = idx == 0 || !is_word_byte(bytes[idx - 1]);
            let right_idx = idx + wbytes.len();
            let right_ok = right_idx == bytes.len() || !is_word_byte(bytes[right_idx]);
            if left_ok && right_ok {
                return true;
            }
            pos = idx + wbytes.len();
        }
    }
    false
}

fn contains_pg_severity(line: &str) -> bool {
    for marker in ["ERROR:", "FATAL:", "PANIC:"] {
        let mut pos = 0usize;
        while let Some(rel) = line[pos..].find(marker) {
            let idx = pos + rel;
            let left_ok = idx == 0 || line.as_bytes()[idx - 1].is_ascii_whitespace();
            let right_idx = idx + marker.len();
            let right_ok =
                right_idx < line.len() && line.as_bytes()[right_idx].is_ascii_whitespace();
            if left_ok && right_ok {
                return true;
            }
            pos = right_idx;
        }
    }
    false
}

fn contains_pg_suppressed_tag(line: &str) -> bool {
    let bytes = line.as_bytes();
    for tag in ["LOG:", "DETAIL:", "STATEMENT:"] {
        let mut pos = 0usize;
        while let Some(rel) = line[pos..].find(tag) {
            let idx = pos + rel;
            let left_ok = idx == 0 || !is_word_byte(bytes[idx - 1]);
            let right_idx = idx + tag.len();
            let right_ok = right_idx < bytes.len() && bytes[right_idx].is_ascii_whitespace();
            if left_ok && right_ok {
                return true;
            }
            pos = right_idx;
        }
    }
    false
}

/// Keep a few sanitized PostgreSQL crash signals before later recovery errors.
pub(crate) fn candidate_service_diagnostics(
    service: &str,
    logs: &str,
    secrets: &[String],
) -> Vec<String> {
    let redacted = redact_candidate_diagnostic(logs, secrets);
    let lines: Vec<&str> = redacted.split('\n').collect();
    let mut signals = Vec::new();
    if service == "db" {
        for line in &lines {
            if let Some(sig) = match_pg_crash_signal(line) {
                signals.push(sig);
            }
        }
        if signals.len() > 4 {
            signals = signals.split_off(signals.len() - 4);
        }
    }
    let mut errors = Vec::new();
    for line in &lines {
        if match_pg_crash_signal(line).is_some() {
            continue;
        }
        let matches_severity = if service == "db" {
            contains_pg_severity(line) && !contains_pg_suppressed_tag(line)
        } else {
            let lower = line.to_ascii_lowercase();
            contains_word_ci(&lower, &["error", "fatal", "panic", "warning"])
        };
        if matches_severity {
            errors.push(line.chars().take(500).collect::<String>());
        }
    }
    let cap = 20usize.saturating_sub(signals.len());
    if errors.len() > cap {
        errors = errors.split_off(errors.len() - cap);
    }
    signals.extend(errors);
    signals
}

/// Docker inspect and cgroup counters separate a memory kill without printing query/container details.
pub(crate) fn candidate_database_memory_diagnostics(
    inspection: &Value,
    cgroup_events: &str,
) -> Value {
    let mut map = Map::new();
    let oom_killed = inspection["State"]["OOMKilled"].as_bool() == Some(true);
    map.insert("containerOomKilled".to_owned(), Value::Bool(oom_killed));
    if let Some(limit) = inspection["HostConfig"]["Memory"].as_u64()
        && limit > 0
    {
        map.insert("limitBytes".to_owned(), json!(limit));
    }
    for raw_line in cgroup_events.lines() {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        if let Some((label, val_str)) = line.split_once(' ')
            && matches!(label, "oom" | "oom_kill")
        {
            let valid_num = val_str == "0"
                || (!val_str.is_empty()
                    && val_str.len() <= 15
                    && !val_str.starts_with('0')
                    && val_str.bytes().all(|b| b.is_ascii_digit()));
            if valid_num && let Ok(num) = val_str.parse::<u64>() {
                map.insert(label.to_owned(), json!(num));
            }
        }
    }
    Value::Object(map)
}

/// Emit only bounded, enumerated health signals from an owned Compose service.
pub(crate) fn candidate_container_health_diagnostics(
    service: &str,
    inspection: &Value,
) -> Result<Value, String> {
    if !matches!(service, "mail-relay" | "realtime" | "storage") {
        return Err("Unsupported health diagnostic service.".to_owned());
    }
    let health = &inspection["State"]["Health"];
    let status = health["Status"]
        .as_str()
        .filter(|s| matches!(*s, "healthy" | "unhealthy" | "starting" | "none"))
        .unwrap_or("unknown");
    let mut exit_codes: Vec<i64> = health["Log"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .rev()
                .take(5)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .filter_map(|entry| entry["ExitCode"].as_i64())
                .collect()
        })
        .unwrap_or_default();
    if exit_codes.len() > 5 {
        exit_codes = exit_codes.split_off(exit_codes.len() - 5);
    }
    let oom_killed = inspection["State"]["OOMKilled"].as_bool() == Some(true);
    Ok(json!({
        "healthStatus": status,
        "probeExitCodes": exit_codes,
        "oomKilled": oom_killed,
    }))
}

/// Preserve the primary failure and final cleanup context within the same bounded diagnostic budget.
pub(crate) fn candidate_command_failure(
    file: &str,
    errors: &str,
    output: &str,
    secrets: &[String],
) -> String {
    let raw = format!("{errors}\n{output}");
    let context = redact_candidate_diagnostic(&raw, secrets);
    let marker = "\n[... diagnostic middle omitted ...]\n";
    let char_count = context.chars().count();
    let excerpt = if char_count <= 12_000 {
        context
    } else {
        let head: String = context.chars().take(8_000).collect();
        let tail_len = 4_000 - marker.len();
        let skip = char_count - tail_len;
        let tail: String = context.chars().skip(skip).collect();
        format!("{head}{marker}{tail}")
    };
    format!(
        "Candidate operation failed: {} {excerpt}",
        redact_candidate_diagnostic(file, secrets)
    )
}

/// Format a bounded, redacted GitHub Actions `::error::` annotation preserving the header and tail.
pub(crate) fn format_github_actions_error_annotation(message: &str, secrets: &[String]) -> String {
    let redacted = redact_candidate_diagnostic(message, secrets);
    let char_count = redacted.chars().count();
    let bounded = if char_count <= 2_000 {
        redacted
    } else {
        let first_line = redacted.lines().next().unwrap_or("");
        let head: String = first_line.chars().take(160).collect();
        let skip = char_count - 1_800;
        let tail: String = redacted.chars().skip(skip).collect();
        format!("{head}\n...\n{tail}")
    };
    let escaped = bounded
        .replace('%', "%25")
        .replace('\r', "%0D")
        .replace('\n', "%0A");
    format!("::error title=candidate-check::{escaped}")
}

/// Accept only a completed candidate-owned probe receipt, never an empty success exit.
pub(crate) fn financial_probe_receipt(output: &str, phase: &str) -> Result<Value, String> {
    let last_line = output
        .trim()
        .lines()
        .next_back()
        .ok_or_else(|| "Missing financial probe receipt.".to_owned())?;
    let result: Value = serde_json::from_str(last_line)
        .map_err(|_| "Invalid financial probe receipt JSON.".to_owned())?;
    let claims = result["claims"].as_u64();
    let commissioned = result["commissioned"].as_bool();
    let sha = result["snapshotSha256"].as_str().unwrap_or("");
    let ok = result["kind"].as_str() == Some("accepted-financial-witness")
        && result["phase"].as_str() == Some(phase)
        && matches!(claims, Some(1 | 2))
        && result["invoices"].as_u64() == Some(1)
        && commissioned.is_some()
        && claims == Some(if commissioned == Some(true) { 2 } else { 1 })
        && result["foreignDenied"].as_bool() == Some(true)
        && is_sha64_lower(sha);
    if !ok {
        return Err("Incomplete financial probe receipt.".to_owned());
    }
    Ok(result)
}

/// Collect bounded, redacted diagnostics for owned services before cleanup removes containers.
pub(super) async fn collect_failure_diagnostics(
    project: &str,
    scratch: &Path,
    compose_file: &Path,
    environment: &BTreeMap<String, String>,
    secrets: &[String],
) {
    if !compose_file.is_file() {
        return;
    }
    for service in ["auth", "db", "functions", "clamav"] {
        let Ok(id) = compose_ps_id(
            project,
            scratch,
            compose_file,
            environment,
            secrets,
            service,
            true,
        )
        .await
        else {
            eprintln!("Candidate {service} diagnostic unavailable.");
            continue;
        };
        if id.is_empty() {
            continue;
        }
        let Ok(inspection) =
            inspect_owned_container(project, &id, scratch, environment, secrets).await
        else {
            eprintln!("Candidate {service} diagnostic unavailable.");
            continue;
        };
        if service == "db" {
            let mut cgroup_events = String::new();
            if inspection["HostConfig"]["CgroupnsMode"].as_str() == Some("private")
                && let Ok(events) = run_child(ChildCommand {
                    file: "docker",
                    args: &[
                        "exec".to_owned(),
                        id.clone(),
                        "cat".to_owned(),
                        "/sys/fs/cgroup/memory.events".to_owned(),
                    ],
                    cwd: scratch,
                    env_map: environment,
                    input: None,
                    timeout_ms: 3_000,
                    include_stderr: false,
                    journal: false,
                    secrets,
                })
                .await
            {
                cgroup_events = events;
            }
            let memory = candidate_database_memory_diagnostics(&inspection, &cgroup_events);
            eprintln!("Candidate db memory diagnostic: {memory}");
        }
        match run_child(ChildCommand {
            file: "docker",
            args: &[
                "logs".to_owned(),
                "--tail".to_owned(),
                "2000".to_owned(),
                id,
            ],
            cwd: scratch,
            env_map: environment,
            input: None,
            timeout_ms: 10_000,
            include_stderr: true,
            journal: false,
            secrets,
        })
        .await
        {
            Ok(logs) => {
                let errors = candidate_service_diagnostics(service, &logs, secrets);
                eprintln!("Candidate {service} diagnostic: {}", json!(errors));
            }
            Err(_) => eprintln!("Candidate {service} diagnostic unavailable."),
        }
    }

    for service in ["mail-relay", "realtime", "storage"] {
        let Ok(id) = compose_ps_id(
            project,
            scratch,
            compose_file,
            environment,
            secrets,
            service,
            true,
        )
        .await
        else {
            eprintln!("Candidate {service} health diagnostic unavailable.");
            continue;
        };
        if id.is_empty() {
            continue;
        }
        let Ok(inspection) =
            inspect_owned_container(project, &id, scratch, environment, secrets).await
        else {
            eprintln!("Candidate {service} health diagnostic unavailable.");
            continue;
        };
        match candidate_container_health_diagnostics(service, &inspection) {
            Ok(health) => eprintln!("Candidate {service} health diagnostic: {health}"),
            Err(_) => eprintln!("Candidate {service} health diagnostic unavailable."),
        }
    }
    let _ = run_compose; // keep helper link clear if needed
    let _ = OWNERSHIP_LABEL;
}
