//! Native compatibility check of the full selfhost stack in an owned Compose project.
//! Preserve test data across the image switch and exercise Auth/API/Storage rather than only startup or YAML.

use super::{
    is_immutable_image_pin, is_sha40_lower,
    runner::{
        ProofEnvironment, maintenance_inventory, maintenance_queries, migration_with_history,
        require_replay_mode, verified_journal_count,
    },
};
use jiff::Timestamp;
use luminovia_backend::hex::is_lower_hex;
use serde_json::{Map, Value, json};
#[cfg(unix)]
use std::fs::File;
#[cfg(not(unix))]
use std::io::{Seek as _, SeekFrom};
use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    ffi::OsString,
    fs::{self, OpenOptions},
    io::{Read as _, Write as _},
    net::TcpListener,
    path::{Component, Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::{io::AsyncReadExt, process::Command, time::timeout};

pub(crate) const OWNERSHIP_LABEL: &str = "org.luminovia.candidate";
const EXPECTED_SERVICES: [&str; 10] = [
    "api-gw",
    "auth",
    "db",
    "functions",
    "mail-relay",
    "mailpit",
    "realtime",
    "rest",
    "storage",
    "web",
];
const MIGRATION_TRANSACTION_TIMEOUT_MS: i64 = 240_000;
const MIGRATION_BATCH_TIMEOUT_MS: i64 = 900_000;
const MIGRATION_RESERVE_BYTES: u128 = 2 * 1024 * 1024 * 1024;
const LEGACY_CLAMAV_AMD64_IMAGE: &str =
    "clamav/clamav@sha256:cc5dfc094ba3afcec914ce00a860e9263d24ac6625131fc69c943cdd2bae5f56";

const ORIGINAL_COURSE_ORIGIN_MIGRATION: &str = "20261124062130_course_run_creation_origin.sql";
const REPAIRED_COURSE_ORIGIN_MIGRATION: &str =
    "20261124072614_protect_course_run_origin_for_service_writes.sql";
const FILE_VALIDATION_MIGRATION: &str = "20261201120000_file_format_validation_only.sql";
const DEFERRED_LEGACY_MIGRATIONS: [&str; 13] = [
    "20261128123500_bound_job_discovery_authorization.sql",
    "20261128123600_include_discovery_status_projection.sql",
    "20261128123700_repair_discovery_scope_status.sql",
    "20261128123800_lecturer_expense_local_dates.sql",
    "20261128123900_dashboard_financial_summary.sql",
    "20261128124000_bound_encrypted_chat_history.sql",
    "20261128124100_notification_defaults_and_scoped_delivery.sql",
    "20261128124200_notification_channel_matrix.sql",
    "20261129024658_enforce_course_takeover_requirements.sql",
    "20261129030244_course_preparation_and_company_platform.sql",
    "20261129044000_course_meeting_response_platform_flag.sql",
    "20261129050000_owner_lecturer_prerequisites.sql",
    "20261130061000_repin_course_content_on_reactivation.sql",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CandidateScope {
    pub(crate) project: String,
    pub(crate) network: String,
    pub(crate) directory: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CandidatePorts {
    pub(crate) public: u16,
    pub(crate) api: u16,
    pub(crate) mail: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RecoveryPorts {
    pub(crate) mail: u16,
    pub(crate) public: u16,
}

#[derive(Debug, Clone)]
pub(crate) struct CandidateCheckOptions {
    pub(crate) baseline_root: Option<PathBuf>,
    pub(crate) candidate_root: Option<PathBuf>,
    pub(crate) baseline_commit: Option<String>,
    pub(crate) proof_output: Option<PathBuf>,
}

#[cfg(test)]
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

fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn is_token_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'-'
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
        let matched_prefix = if bytes[i..].starts_with(b"sb_secret_") {
            Some("sb_secret_".len())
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
#[cfg(test)]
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

/// Adjust only the in-memory Compose command for the owned verification database.
pub(crate) fn candidate_database_command(command: Option<&[String]>) -> Option<Vec<String>> {
    let cmd = command?;
    if cmd.first().map(String::as_str) != Some("postgres") {
        return Some(cmd.to_vec());
    }
    Some(
        cmd.iter()
            .enumerate()
            .map(|(index, argument)| {
                if argument == "log_min_messages=fatal" && index > 0 && cmd[index - 1] == "-c" {
                    "log_min_messages=log".to_owned()
                } else {
                    argument.clone()
                }
            })
            .collect(),
    )
}

/// Leave room for concurrent Auth, claims and retained-data probes in the disposable stack.
pub(crate) fn candidate_database_options(database: &Value) -> Value {
    let mut obj = database.as_object().cloned().unwrap_or_default();
    if let Some(cmd_arr) = database.get("command").and_then(Value::as_array) {
        let cmd_vec: Vec<String> = cmd_arr
            .iter()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect();
        if cmd_vec.len() == cmd_arr.len()
            && let Some(updated) = candidate_database_command(Some(&cmd_vec))
        {
            obj.insert("command".to_owned(), json!(updated));
        }
    }
    let bytes: Option<u64> = match database.get("mem_limit") {
        Some(Value::Number(n)) => n.as_u64(),
        Some(Value::String(s))
            if !s.is_empty() && !s.starts_with('0') && s.bytes().all(|b| b.is_ascii_digit()) =>
        {
            s.parse::<u64>().ok()
        }
        _ => None,
    };
    let candidate_minimum = 1024u64.pow(3);
    if let Some(b) = bytes
        && b > 0
        && b < candidate_minimum
    {
        obj.insert("mem_limit".to_owned(), json!(candidate_minimum));
    }
    Value::Object(obj)
}

/// Docker inspect and cgroup counters separate a memory kill without printing query/container details.
#[cfg(test)]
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
#[cfg(test)]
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

/// Build the owned one-day loopback HTTPS leaf and private-key arguments.
pub(crate) fn candidate_certificate_arguments(directory: &Path) -> Vec<String> {
    vec![
        "req".to_owned(),
        "-x509".to_owned(),
        "-newkey".to_owned(),
        "ec".to_owned(),
        "-pkeyopt".to_owned(),
        "ec_paramgen_curve:P-256".to_owned(),
        "-nodes".to_owned(),
        "-days".to_owned(),
        "1".to_owned(),
        "-subj".to_owned(),
        "/CN=Luminovia Candidate".to_owned(),
        "-addext".to_owned(),
        "subjectAltName=IP:127.0.0.1".to_owned(),
        "-addext".to_owned(),
        "basicConstraints=critical,CA:FALSE".to_owned(),
        "-keyout".to_owned(),
        directory.join("key.pem").to_string_lossy().into_owned(),
        "-out".to_owned(),
        directory.join("cert.pem").to_string_lossy().into_owned(),
    ]
}

fn is_candidate_project_name(project: &str) -> bool {
    project
        .strip_prefix("luminovia-portal-test-")
        .is_some_and(|hex| is_lower_hex(hex, 24))
}

fn relative_from(base: &Path, target: &Path) -> Option<PathBuf> {
    let base_comps: Vec<Component<'_>> = base.components().collect();
    let target_comps: Vec<Component<'_>> = target.components().collect();
    if base_comps.first() != target_comps.first() {
        return None;
    }
    let mut common = 0usize;
    while common < base_comps.len()
        && common < target_comps.len()
        && base_comps[common] == target_comps[common]
    {
        common += 1;
    }
    let mut out = PathBuf::new();
    for _ in common..base_comps.len() {
        out.push("..");
    }
    for comp in &target_comps[common..] {
        out.push(comp.as_os_str());
    }
    Some(out)
}

/// Verify project name, ports, mounts and private configuration before starting the isolated candidate.
pub(crate) fn assert_candidate_configuration(
    configuration: &Value,
    scope: &CandidateScope,
    archived_baseline: bool,
) -> Result<(), String> {
    if !is_candidate_project_name(&scope.project) {
        return Err("Invalid candidate project identity.".to_owned());
    }
    if scope.network != format!("{}-backend", scope.project) {
        return Err("Invalid candidate network name.".to_owned());
    }
    if !scope.directory.is_absolute() {
        return Err("Candidate directory must be absolute.".to_owned());
    }
    let services = configuration["services"]
        .as_object()
        .ok_or_else(|| "Missing services map.".to_owned())?;
    let actual_services: Vec<String> = services.keys().cloned().collect();
    let mut expected: Vec<String> = EXPECTED_SERVICES
        .iter()
        .filter(|&&name| !archived_baseline || name != "mail-relay" || services.contains_key(name))
        .map(|s| (*s).to_owned())
        .collect();
    if archived_baseline && services.contains_key("clamav") {
        expected.push("clamav".to_owned());
    }
    expected.sort();
    if actual_services != expected {
        return Err("Candidate service list mismatch.".to_owned());
    }

    let networks = configuration["networks"]
        .as_object()
        .ok_or_else(|| "Missing networks map.".to_owned())?;
    let net_keys: Vec<&String> = networks.keys().collect();
    if net_keys.len() != 1
        || net_keys[0] != "backend"
        || networks["backend"]["name"].as_str() != Some(scope.network.as_str())
    {
        return Err("Candidate network configuration mismatch.".to_owned());
    }

    let volumes = configuration["volumes"]
        .as_object()
        .ok_or_else(|| "Missing volumes map.".to_owned())?;

    for (name, service) in services {
        let image = service["image"].as_str().unwrap_or("");
        if !is_immutable_image_pin(image) {
            return Err("Candidate images must be immutable.".to_owned());
        }
        if service["labels"][OWNERSHIP_LABEL].as_str() != Some(scope.project.as_str()) {
            return Err("Service missing candidate ownership label.".to_owned());
        }
        if service["privileged"].as_bool() == Some(true)
            || service
                .get("pid")
                .is_some_and(|v| !matches!(v, Value::Null | Value::Bool(false)))
        {
            return Err("Privileged or host-pid services are forbidden.".to_owned());
        }
        if name == "mail-relay" && service["network_mode"].as_str() == Some("service:auth") {
            if service.get("networks").is_some_and(|v| !v.is_null()) {
                return Err("mail-relay in service:auth mode must not attach networks.".to_owned());
            }
        } else {
            if service.get("network_mode").is_some_and(|v| !v.is_null()) {
                return Err("Unexpected network_mode on service.".to_owned());
            }
            let svc_nets = service["networks"]
                .as_object()
                .ok_or_else(|| "Service missing networks.".to_owned())?;
            if svc_nets.len() != 1 || !svc_nets.contains_key("backend") {
                return Err("Service must connect only to backend network.".to_owned());
            }
        }
        if let Some(ports) = service.get("ports").and_then(Value::as_array) {
            for port in ports {
                if port["host_ip"].as_str() != Some("127.0.0.1") {
                    return Err("Candidate ports must stay loopback-only.".to_owned());
                }
                let published = port["published"]
                    .as_u64()
                    .or_else(|| port["published"].as_str().and_then(|s| s.parse().ok()))
                    .unwrap_or(0);
                if published <= 1024 {
                    return Err("Candidate ports must be unprivileged (> 1024).".to_owned());
                }
            }
        }
        if let Some(vols) = service.get("volumes").and_then(Value::as_array) {
            for vol in vols {
                let kind = vol["type"].as_str().unwrap_or("");
                if kind == "bind" {
                    let src = vol["source"].as_str().unwrap_or("");
                    let rel = relative_from(&scope.directory, Path::new(src))
                        .ok_or_else(|| "A bind escapes candidate scratch.".to_owned())?;
                    let rel_str = rel.to_string_lossy();
                    if rel_str.is_empty() || rel_str.starts_with("..") || rel.is_absolute() {
                        return Err("A bind escapes candidate scratch.".to_owned());
                    }
                    if src.contains("docker.sock") {
                        return Err("Docker socket bind mount is forbidden.".to_owned());
                    }
                } else if kind == "volume" {
                    let src = vol["source"].as_str().unwrap_or("");
                    if !volumes.contains_key(src) {
                        return Err("Unknown named volume.".to_owned());
                    }
                } else {
                    return Err("Unsupported volume type.".to_owned());
                }
            }
        }
    }

    let web_ports = services["web"]["ports"]
        .as_array()
        .map(Vec::len)
        .unwrap_or(0);
    if web_ports != 3 {
        return Err("Web service must expose exactly 3 loopback ports.".to_owned());
    }
    for name in expected.iter().filter(|n| n.as_str() != "web") {
        let count = services[name]["ports"]
            .as_array()
            .map(Vec::len)
            .unwrap_or(0);
        if count != 0 {
            return Err(format!("Service {name} must not expose ports."));
        }
    }
    for vol in volumes.values() {
        let vname = vol["name"].as_str().unwrap_or("");
        if !vname.starts_with(&format!("{}_", scope.project))
            || vol["labels"][OWNERSHIP_LABEL].as_str() != Some(scope.project.as_str())
            || vol["external"].as_bool() == Some(true)
        {
            return Err("Invalid candidate volume ownership.".to_owned());
        }
    }

    let auth_env = &services["auth"]["environment"];
    let relay = services.get("mail-relay");
    if let Some(relay_svc) = relay
        && relay_svc["network_mode"].as_str() == Some("service:auth")
    {
        let user = auth_env["GOTRUE_SMTP_USER"].as_str().unwrap_or("");
        let pass = auth_env["GOTRUE_SMTP_PASS"].as_str().unwrap_or("");
        if auth_env["GOTRUE_SMTP_HOST"].as_str() != Some("127.0.0.1")
            || auth_env["GOTRUE_SMTP_PORT"].as_str() != Some("2525")
            || relay_svc["environment"]["PORTAL_MAIL_RELAY_CAPTURE_PENDING"].as_str()
                != Some("true")
            || user.is_empty()
            || pass.is_empty()
            || relay_svc["environment"]["PORTAL_MAIL_RELAY_USERNAME"].as_str() != Some(user)
            || relay_svc["environment"]["PORTAL_MAIL_RELAY_PASSWORD"].as_str() != Some(pass)
        {
            return Err("Invalid mail-relay auth loop configuration.".to_owned());
        }
    } else if auth_env["GOTRUE_SMTP_HOST"].as_str() != Some("mailpit") {
        return Err("Auth SMTP host must point to mailpit.".to_owned());
    }
    if services["mailpit"]["environment"]["MP_SMTP_AUTH_ACCEPT_ANY"].as_str() != Some("true") {
        return Err("Mailpit must accept local candidate SMTP.".to_owned());
    }
    if let Some(relay_svc) = relay {
        let cap_drop = relay_svc["cap_drop"]
            .as_array()
            .map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>())
            .unwrap_or_default();
        if relay_svc["read_only"].as_bool() != Some(true)
            || relay_svc["user"].as_str() != Some("10001:10001")
            || cap_drop != ["ALL"]
            || relay_svc["environment"]["PORTAL_MAIL_RELAY_API_URL"].as_str()
                != Some("http://api-gw:8000/rest/v1")
            || relay_svc["environment"]["PORTAL_MAIL_RELAY_SERVICE_KEY"]
                .as_str()
                .is_none_or(str::is_empty)
        {
            return Err("Invalid mail-relay hardening configuration.".to_owned());
        }
    }
    if services["db"]["container_name"].as_str() != Some(&format!("supabase_db_{}", scope.project))
    {
        return Err("Database container_name mismatch.".to_owned());
    }
    Ok(())
}

fn copy_source_filtered(
    source: &Path,
    target: &Path,
    exclude: Option<&Path>,
) -> Result<(), String> {
    let info = fs::symlink_metadata(source)
        .map_err(|e| format!("Failed to stat {}: {e}", source.display()))?;
    if info.file_type().is_symlink() {
        return Err("Candidate source symlinks are refused.".to_owned());
    }
    if info.is_dir() {
        fs::create_dir_all(target)
            .map_err(|e| format!("Failed to create {}: {e}", target.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(target, fs::Permissions::from_mode(0o755))
                .map_err(|e| format!("Failed to set permissions on {}: {e}", target.display()))?;
        }
        for entry in fs::read_dir(source)
            .map_err(|e| format!("Failed to read dir {}: {e}", source.display()))?
        {
            let entry = entry.map_err(|e| e.to_string())?;
            let entry_path = entry.path();
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            if exclude.is_some_and(|ex| ex == entry_path.as_path())
                || name_str.starts_with(".env")
                || matches!(
                    name_str.as_ref(),
                    ".local" | ".git" | "private" | "node_modules"
                )
            {
                continue;
            }
            copy_source_filtered(&entry_path, &target.join(&name), exclude)?;
        }
    } else if info.is_file() {
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        fs::copy(source, target).map_err(|e| {
            format!(
                "Failed to copy {} to {}: {e}",
                source.display(),
                target.display()
            )
        })?;
    } else {
        return Err("Candidate source contains non-regular entry.".to_owned());
    }
    Ok(())
}

/// Create an owned candidate tree from actual source for the native probe.
pub(crate) fn stage_candidate_source(
    source_root: &Path,
    scratch: &Path,
    proof_env: &ProofEnvironment,
) -> Result<super::MigrationInventoryReceipt, String> {
    require_replay_mode()?;
    let exclude = source_root.join("scripts/revamp/migration-history/target");
    for item in [
        "scripts",
        "src",
        "supabase/templates",
        "deploy/hostinger/selfhost",
        "deploy/hostinger/supabase/upstream/volumes",
    ] {
        let dst = scratch.join(item);
        if dst.exists() {
            fs::remove_dir_all(&dst).map_err(|e| e.to_string())?;
        }
        copy_source_filtered(&source_root.join(item), &dst, Some(&exclude))?;
    }
    let functions_dst = scratch.join("supabase/functions");
    if functions_dst.exists() {
        fs::remove_dir_all(&functions_dst).map_err(|e| e.to_string())?;
    }
    let functions_src = source_root.join("supabase/functions");
    match fs::symlink_metadata(&functions_src) {
        Ok(_) => copy_source_filtered(&functions_src, &functions_dst, Some(&exclude))?,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => {
            return Err(format!("Failed to stat {}: {err}", functions_src.display()));
        }
    }
    let contracts = "backend/src/contracts";
    let contracts_dst = scratch.join(contracts);
    if contracts_dst.exists() {
        fs::remove_dir_all(&contracts_dst).map_err(|e| e.to_string())?;
    }
    for name in ["accounts.json", "portal.json"] {
        let src = source_root.join(contracts).join(name);
        if !src.exists() {
            continue;
        }
        let meta = fs::symlink_metadata(&src).map_err(|e| e.to_string())?;
        if !meta.is_file() || meta.file_type().is_symlink() {
            return Err("Invalid API contract source.".to_owned());
        }
        fs::create_dir_all(&contracts_dst).map_err(|e| e.to_string())?;
        fs::copy(&src, contracts_dst.join(name)).map_err(|e| e.to_string())?;
    }

    let mig_dir = scratch.join("supabase/migrations");
    if mig_dir.exists() {
        fs::remove_dir_all(&mig_dir).map_err(|e| e.to_string())?;
    }
    let inventory = maintenance_inventory(source_root, Some(&mig_dir), proof_env)?;

    let data_dst = scratch.join("data");
    if data_dst.exists() {
        fs::remove_dir_all(&data_dst).map_err(|e| e.to_string())?;
    }
    let data_src = source_root.join("data");
    if data_src.exists() {
        copy_source_filtered(&data_src, &data_dst, None)?;
    }
    let hostinger_dst = scratch.join("deploy/hostinger");
    fs::create_dir_all(&hostinger_dst).map_err(|e| e.to_string())?;
    for name in ["compose.yml", "Caddyfile"] {
        fs::copy(
            source_root.join("deploy/hostinger").join(name),
            hostinger_dst.join(name),
        )
        .map_err(|e| e.to_string())?;
    }
    let legacy_scanner = source_root.join("deploy/hostinger/clamd.conf");
    let staged_scanner = hostinger_dst.join("clamd.conf");
    if legacy_scanner.exists() {
        copy_source_filtered(&legacy_scanner, &staged_scanner, None)?;
    } else if staged_scanner.exists() {
        fs::remove_file(&staged_scanner).map_err(|e| e.to_string())?;
    }
    Ok(inventory)
}

/// Discover the candidate's actual API check programs.
pub(crate) fn candidate_api_suites(source_root: &Path) -> Result<Vec<String>, String> {
    let scripts = source_root.join("scripts");
    let mut suites: Vec<String> = fs::read_dir(&scripts)
        .map_err(|e| format!("Failed to read scripts directory: {e}"))?
        .filter_map(|entry| entry.ok())
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| name.ends_with("-api-check.mjs"))
        .collect();
    suites.sort();
    match fs::symlink_metadata(scripts.join("local-invite-check.mjs")) {
        Ok(_) => suites.push("local-invite-check.mjs".to_owned()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => {
            return Err(format!(
                "Missing candidate API suite local-invite-check.mjs: {err}"
            ));
        }
    }
    for name in &suites {
        let meta = fs::symlink_metadata(scripts.join(name))
            .map_err(|e| format!("Missing candidate API suite {name}: {e}"))?;
        if !meta.is_file() || meta.file_type().is_symlink() {
            return Err(format!("Candidate API suite {name} is not a regular file."));
        }
    }
    Ok(suites)
}

fn find_port_guard_span(source: &str) -> Result<(usize, usize, usize, usize), String> {
    let mut matches = Vec::new();
    let lines: Vec<(usize, &str)> = {
        let mut out = Vec::new();
        let mut offset = 0usize;
        for chunk in source.split_inclusive('\n') {
            out.push((offset, chunk));
            offset += chunk.len();
        }
        if !source.is_empty() && !source.ends_with('\n') && offset < source.len() {
            out.push((offset, &source[offset..]));
        }
        out
    };

    let mut idx = 0usize;
    while idx < lines.len() {
        let (line_start, line_text) = lines[idx];
        let trimmed = line_text.trim_start_matches([' ', '\t']);
        if trimmed.starts_with("assert.equal(") {
            let mut joined = String::new();
            let mut j = idx;
            while j < lines.len() && j < idx + 6 {
                joined.push_str(lines[j].1);
                let end_offset = lines[j].0 + lines[j].1.len();
                if let Some(q1) = joined.find("\"55321\"") {
                    let before_q = &joined[..q1];
                    let after_q = &joined[q1 + "\"55321\"".len()..];
                    let compact_before: String = before_q.split_whitespace().collect();
                    let compact_after: String = after_q.split_whitespace().collect();
                    if compact_before == "assert.equal(newURL(url).port,"
                        && (compact_after.starts_with(",\"DedicatedcanonicalAPIportrequired.\");")
                            || compact_after
                                .starts_with(",\"DedicatedcanonicalAPIportrequired.\",);"))
                        && let Some(semi_rel) = joined.find(';')
                    {
                        let semi_pos = line_start + semi_rel + 1;
                        matches.push((
                            line_start + q1,
                            line_start + q1 + "\"55321\"".len(),
                            line_start,
                            semi_pos.min(end_offset),
                        ));
                        break;
                    }
                }
                j += 1;
            }
        }
        idx += 1;
    }

    if matches.len() != 1 {
        return Err("Unknown API fixture port guard.".to_owned());
    }
    Ok(matches[0])
}

fn find_client_boundary(source: &str) -> Result<usize, String> {
    let mut matches = Vec::new();
    let mut offset = 0usize;
    for chunk in source.split_inclusive('\n') {
        let trimmed = chunk.trim_start_matches([' ', '\t']);
        if trimmed.starts_with("const make = (key) =>") {
            matches.push(offset);
        }
        offset += chunk.len();
    }
    if matches.len() != 1 {
        return Err("Unknown API fixture boundary.".to_owned());
    }
    Ok(matches[0])
}

/// Adapt only the fixture's explicit isolated project/port contract.
pub(crate) fn adapt_candidate_api_fixture(
    source: &str,
    project: &str,
    api_port: u16,
    recovery_ports: Option<RecoveryPorts>,
) -> Result<String, String> {
    if !is_candidate_project_name(project) {
        return Err("Invalid candidate fixture project.".to_owned());
    }
    if api_port <= 1024 {
        return Err("Candidate API port must be > 1024.".to_owned());
    }
    let mut bind_recovery = String::new();
    if let Some(rp) = recovery_ports {
        let mut recovery_decl_count = 0usize;
        for line in source.lines() {
            if line
                .trim_start_matches([' ', '\t'])
                .starts_with("const recoveryEndpoints = {")
            {
                recovery_decl_count += 1;
            }
        }
        if recovery_decl_count != 1 {
            return Err("Unknown API fixture recovery endpoint boundary.".to_owned());
        }
        let ports = [api_port, rp.mail, rp.public];
        if ports.iter().any(|&p| p <= 1024) || BTreeSet::from(ports).len() != 3 {
            return Err("Recovery ports must be distinct and > 1024.".to_owned());
        }
        let app_origin = format!("https://127.0.0.1:{}", rp.public);
        let endpoints = json!({
            "appOrigin": app_origin,
            "mailpitOrigin": format!("https://127.0.0.1:{}", rp.mail),
            "confirmationUrl": format!("{app_origin}/backend/auth/v1/verify"),
        });
        bind_recovery = format!("  Object.assign(recoveryEndpoints, {endpoints});\n");
    }

    let (q_start, q_end, _, _) = find_port_guard_span(source)?;
    let replaced_port = format!("{}\"{}\"{}", &source[..q_start], api_port, &source[q_end..]);
    let client_pos = find_client_boundary(&replaced_port)?;
    let project_json = serde_json::to_string(project).unwrap();
    let origin_json = serde_json::to_string(&format!("https://127.0.0.1:{api_port}")).unwrap();
    let label_json = serde_json::to_string(OWNERSHIP_LABEL).unwrap();
    let identity = format!(
        "  assert.equal(project, {project_json}, \"Candidate fixture project mismatch.\");\n\
         assert.equal(process.env.PORTAL_CANDIDATE_OWNER, project);\n\
         assert.equal(new URL(url).origin, {origin_json}, \"Candidate fixture API mismatch.\");\n\
         const {{ execFileSync }} = await import(\"node:child_process\");\n\
         const labels = JSON.parse(execFileSync(\"docker\", [\"inspect\", \"--format\", \"{{{{json .Config.Labels}}}}\", \"supabase_db_\" + project], {{ encoding: \"utf8\", stdio: [\"ignore\", \"pipe\", \"pipe\"], timeout: 10000 }}));\n\
         assert.equal(labels[{label_json}], project, \"Candidate fixture database ownership mismatch.\");\n\
         {bind_recovery}"
    );
    Ok(format!(
        "{}{identity}{}",
        &replaced_port[..client_pos],
        &replaced_port[client_pos..]
    ))
}

/// Adapt an optional staged fixture through pinned directories and its checked inode.
#[cfg(unix)]
pub(crate) fn adapt_staged_candidate_api_fixture(
    scratch: &Path,
    project: &str,
    api_port: u16,
    recovery_ports: Option<RecoveryPorts>,
) -> Result<bool, String> {
    use rustix::fs::{CWD, Mode, OFlags, openat};
    use std::os::unix::fs::{FileExt, MetadataExt};

    let uid = rustix::process::geteuid().as_raw();
    let dir_flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW;

    let scratch_fd = openat(CWD, scratch, dir_flags, Mode::empty())
        .map_err(|e| format!("Failed to open candidate scratch: {e}"))?;
    let scratch_file = File::from(scratch_fd);
    let scratch_meta = scratch_file.metadata().map_err(|e| e.to_string())?;
    if !scratch_meta.is_dir() || scratch_meta.uid() != uid {
        return Err("Candidate fixture directories must be real and owned.".to_owned());
    }
    if (scratch_meta.mode() & 0o7777) != 0o700 {
        return Err("Candidate fixture scratch must remain private 0700.".to_owned());
    }

    let mut parent = scratch_file;
    for name in ["scripts", "testing"] {
        let fd = match openat(&parent, name, dir_flags, Mode::empty()) {
            Ok(fd) => fd,
            Err(err) => {
                let io_err = std::io::Error::from(err);
                if io_err.kind() == std::io::ErrorKind::NotFound {
                    return Ok(false);
                }
                return Err(format!(
                    "Failed to open candidate fixture dir {name}: {io_err}"
                ));
            }
        };
        let dir = File::from(fd);
        let meta = dir.metadata().map_err(|e| e.to_string())?;
        if !meta.is_dir() || meta.uid() != uid {
            return Err("Candidate fixture directories must be real and owned.".to_owned());
        }
        parent = dir;
    }

    let api_fd = match openat(
        &parent,
        "api.mjs",
        OFlags::RDWR | OFlags::NOFOLLOW | OFlags::NONBLOCK,
        Mode::empty(),
    ) {
        Ok(fd) => fd,
        Err(err) => {
            let io_err = std::io::Error::from(err);
            if io_err.kind() == std::io::ErrorKind::NotFound {
                return Ok(false);
            }
            return Err(format!("Failed to open candidate api.mjs: {io_err}"));
        }
    };
    let mut api_file = File::from(api_fd);
    let api_meta = api_file.metadata().map_err(|e| e.to_string())?;
    if !api_meta.is_file() || api_meta.uid() != uid || api_meta.nlink() != 1 {
        return Err(
            "Candidate API fixture must be an owned regular file with one link.".to_owned(),
        );
    }
    let mut source = String::new();
    api_file
        .read_to_string(&mut source)
        .map_err(|e| format!("Failed to read candidate api.mjs: {e}"))?;
    let adapted = adapt_candidate_api_fixture(&source, project, api_port, recovery_ports)?;
    let bytes = adapted.as_bytes();
    api_file
        .write_all_at(bytes, 0)
        .map_err(|e| format!("Failed to write candidate api.mjs: {e}"))?;
    api_file
        .set_len(bytes.len() as u64)
        .map_err(|e| format!("Failed to truncate candidate api.mjs: {e}"))?;
    api_file
        .sync_all()
        .map_err(|e| format!("Failed to sync candidate api.mjs: {e}"))?;
    Ok(true)
}

#[cfg(not(unix))]
pub(crate) fn adapt_staged_candidate_api_fixture(
    scratch: &Path,
    project: &str,
    api_port: u16,
    recovery_ports: Option<RecoveryPorts>,
) -> Result<bool, String> {
    let api_path = scratch.join("scripts/testing/api.mjs");
    let meta = match fs::symlink_metadata(&api_path) {
        Ok(m) => m,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(err) => return Err(err.to_string()),
    };
    if !meta.is_file() || meta.file_type().is_symlink() {
        return Err("Candidate API fixture must be a regular file.".to_owned());
    }
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(&api_path)
        .map_err(|e| e.to_string())?;
    let mut source = String::new();
    file.read_to_string(&mut source)
        .map_err(|e| e.to_string())?;
    let adapted = adapt_candidate_api_fixture(&source, project, api_port, recovery_ports)?;
    let bytes = adapted.as_bytes();
    file.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
    file.write_all(bytes).map_err(|e| e.to_string())?;
    file.set_len(bytes.len() as u64)
        .map_err(|e| e.to_string())?;
    file.sync_all().map_err(|e| e.to_string())?;
    Ok(true)
}

/// Hold all three loopback reservations together so the OS cannot return a released port.
pub(crate) fn allocate_candidate_ports() -> Result<CandidatePorts, String> {
    let mut listeners = Vec::with_capacity(3);
    let mut ports = [0u16; 3];
    for slot in &mut ports {
        let listener = TcpListener::bind("127.0.0.1:0")
            .map_err(|e| format!("Failed to reserve candidate loopback port: {e}"))?;
        let port = listener
            .local_addr()
            .map_err(|e| format!("Failed to read reserved candidate port: {e}"))?
            .port();
        *slot = port;
        listeners.push(listener);
    }
    drop(listeners);
    Ok(CandidatePorts {
        public: ports[0],
        api: ports[1],
        mail: ports[2],
    })
}

/// Accept only a completed candidate-owned probe receipt, never an empty success exit.
#[cfg(test)]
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
        && super::is_sha64_lower(sha);
    if !ok {
        return Err("Incomplete financial probe receipt.".to_owned());
    }
    Ok(result)
}

/// Resolve the baseline schema without mixing file-validation code and migrations from different revisions.
pub(crate) fn accepted_baseline_migrations(migrations: &[String]) -> Vec<String> {
    if migrations.iter().any(|m| m == FILE_VALIDATION_MIGRATION) {
        return migrations.to_vec();
    }
    if migrations
        .iter()
        .any(|m| DEFERRED_LEGACY_MIGRATIONS.contains(&m.as_str()))
    {
        return migrations
            .iter()
            .filter(|m| !DEFERRED_LEGACY_MIGRATIONS.contains(&m.as_str()))
            .cloned()
            .collect();
    }
    migrations.to_vec()
}

/// Provision fictional records before the exact historical trigger that blocked service-role inserts.
pub(crate) fn baseline_fixture_migrations(migrations: &[String]) -> Result<Vec<String>, String> {
    let accepted = accepted_baseline_migrations(migrations);
    if !accepted
        .iter()
        .any(|m| m == ORIGINAL_COURSE_ORIGIN_MIGRATION)
        || accepted
            .iter()
            .any(|m| m == REPAIRED_COURSE_ORIGIN_MIGRATION)
    {
        return Ok(accepted);
    }
    if accepted.last().map(String::as_str) != Some(ORIGINAL_COURSE_ORIGIN_MIGRATION) {
        return Err(
            "The historical course-origin provisioning exception requires the exact final baseline migration."
                .to_owned(),
        );
    }
    Ok(accepted[..accepted.len() - 1].to_vec())
}

fn host_total_memory_bytes() -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        let meminfo = fs::read_to_string("/proc/meminfo").ok()?;
        for line in meminfo.lines() {
            if let Some(rest) = line.strip_prefix("MemTotal:") {
                let kb: u64 = rest.split_whitespace().next()?.parse().ok()?;
                return kb.checked_mul(1024);
            }
        }
        None
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

fn clean_candidate_environment(docker_host: &str) -> BTreeMap<String, String> {
    let mut env_map = BTreeMap::new();
    for (k, v) in env::vars() {
        let strip_prefix = k.starts_with("SUPABASE_")
            || k.starts_with("VITE_")
            || k.starts_with("E2E_")
            || k.starts_with("PORTAL_")
            || k.starts_with("S3_")
            || k.starts_with("AWS_")
            || k.starts_with("SMTP_")
            || k.starts_with("OPENAI_")
            || k.starts_with("RESEND_")
            || k.starts_with("POSTGRES_")
            || k.starts_with("JWT_")
            || k.starts_with("PG")
            || k.starts_with("DATABASE_")
            || k.starts_with("GH_")
            || k.starts_with("ACTIONS_ID_TOKEN");
        let strip_exact = matches!(
            k.as_str(),
            "DATABASE_URL"
                | "PGPASSWORD"
                | "DOCKER_CONTEXT"
                | "ANON_KEY"
                | "SERVICE_ROLE_KEY"
                | "GITHUB_TOKEN"
                | "NPM_TOKEN"
                | "SSH_AUTH_SOCK"
                | "NODE_TLS_REJECT_UNAUTHORIZED"
                | "NODE_EXTRA_CA_CERTS"
        );
        if (k == "SUPABASE_USE_SLIM_IMAGES" && v == "1") || (!strip_prefix && !strip_exact) {
            env_map.insert(k, v);
        }
    }
    env_map.insert("DOCKER_HOST".to_owned(), docker_host.to_owned());
    env_map
}

struct ChildCommand<'a> {
    file: &'a str,
    args: &'a [String],
    cwd: &'a Path,
    env_map: &'a BTreeMap<String, String>,
    input: Option<&'a str>,
    timeout_ms: u64,
    include_stderr: bool,
    journal: bool,
    secrets: &'a [String],
}

async fn run_child(opts: ChildCommand<'_>) -> Result<String, String> {
    let ChildCommand {
        file,
        args,
        cwd,
        env_map,
        input,
        timeout_ms,
        include_stderr,
        journal,
        secrets,
    } = opts;
    let mut cmd = Command::new(file);
    cmd.args(args)
        .current_dir(cwd)
        .env_clear()
        .envs(env_map)
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to spawn {file}: {e}"))?;
    if let Some(inp) = input
        && let Some(mut stdin) = child.stdin.take()
    {
        use tokio::io::AsyncWriteExt;
        stdin
            .write_all(inp.as_bytes())
            .await
            .map_err(|e| format!("Failed to write child stdin: {e}"))?;
        let _ = stdin.shutdown().await;
    }
    let mut stdout = child
        .stdout
        .take()
        .ok_or_else(|| format!("Child stdout was not captured for {file}."))?;
    let mut stderr = child
        .stderr
        .take()
        .ok_or_else(|| format!("Child stderr was not captured for {file}."))?;
    let out_cap = if journal {
        80 * 1024 * 1024
    } else {
        8 * 1024 * 1024
    };

    let fut = async {
        let read_out = async {
            let mut buf = Vec::new();
            let mut limited = (&mut stdout).take((out_cap + 1) as u64);
            limited
                .read_to_end(&mut buf)
                .await
                .map_err(|e| e.to_string())?;
            if journal && buf.len() > out_cap {
                return Err("Oversized migration journal.".to_owned());
            }
            if buf.len() > out_cap {
                buf = buf.split_off(buf.len() - out_cap);
            }
            Ok::<String, String>(String::from_utf8_lossy(&buf).into_owned())
        };
        let read_err = async {
            let mut buf = Vec::new();
            let mut limited = (&mut stderr).take((8 * 1024 * 1024 + 1) as u64);
            limited
                .read_to_end(&mut buf)
                .await
                .map_err(|e| e.to_string())?;
            Ok::<String, String>(String::from_utf8_lossy(&buf).into_owned())
        };
        let (out_res, err_res, status_res) = tokio::join!(read_out, read_err, child.wait());
        let out_str = out_res?;
        let err_str = err_res?;
        let status = status_res.map_err(|e| e.to_string())?;
        if status.success() {
            let combined = if include_stderr {
                format!("{err_str}\n{out_str}")
            } else {
                out_str
            };
            Ok(combined.trim().to_owned())
        } else if journal {
            Err("Migration journal read failed.".to_owned())
        } else {
            Err(candidate_command_failure(file, &err_str, &out_str, secrets))
        }
    };

    timeout(Duration::from_millis(timeout_ms), fut)
        .await
        .map_err(|_| format!("Command timed out: {file}"))?
}

async fn run_compose(
    project: &str,
    scratch: &Path,
    compose_file: &Path,
    environment: &BTreeMap<String, String>,
    secrets: &[String],
    extra: &[&str],
    timeout_ms: u64,
) -> Result<String, String> {
    let mut full = vec![
        "compose".to_owned(),
        "--project-name".to_owned(),
        project.to_owned(),
        "--project-directory".to_owned(),
        scratch.to_string_lossy().into_owned(),
        "-f".to_owned(),
        compose_file.to_string_lossy().into_owned(),
    ];
    full.extend(extra.iter().map(|s| (*s).to_owned()));
    run_child(ChildCommand {
        file: "docker",
        args: &full,
        cwd: scratch,
        env_map: environment,
        input: None,
        timeout_ms,
        include_stderr: false,
        journal: false,
        secrets,
    })
    .await
}

async fn run_sql(
    project: &str,
    scratch: &Path,
    environment: &BTreeMap<String, String>,
    secrets: &[String],
    source: &str,
    timeout_ms: u64,
    journal: bool,
) -> Result<String, String> {
    let args = vec![
        "exec".to_owned(),
        "-i".to_owned(),
        format!("supabase_db_{project}"),
        "psql".to_owned(),
        "-U".to_owned(),
        "postgres".to_owned(),
        "-d".to_owned(),
        "postgres".to_owned(),
        "-X".to_owned(),
        "-qAt".to_owned(),
        "-v".to_owned(),
        "ON_ERROR_STOP=1".to_owned(),
    ];
    run_child(ChildCommand {
        file: "docker",
        args: &args,
        cwd: scratch,
        env_map: environment,
        input: Some(source),
        timeout_ms,
        include_stderr: false,
        journal,
        secrets,
    })
    .await
}

struct CandidateConfigParams<'a> {
    scratch: &'a Path,
    env_file: &'a Path,
    compose_file: &'a Path,
    scope: &'a CandidateScope,
    ports: CandidatePorts,
    generated: &'a Value,
    environment: &'a BTreeMap<String, String>,
    secrets: &'a [String],
    archived: bool,
}

async fn render_candidate_configuration(
    params: CandidateConfigParams<'_>,
) -> Result<Value, String> {
    let CandidateConfigParams {
        scratch,
        env_file,
        compose_file,
        scope,
        ports,
        generated,
        environment,
        secrets,
        archived,
    } = params;
    let templates = scratch.join("deploy/hostinger/mail-templates");
    fs::create_dir_all(&templates).map_err(|e| e.to_string())?;
    for name in ["invite", "recovery"] {
        fs::copy(
            scratch.join(format!("supabase/templates/{name}.html")),
            templates.join(format!("{name}.html")),
        )
        .map_err(|e| e.to_string())?;
    }
    let caddy_path = scratch.join("deploy/hostinger/Caddyfile");
    let caddy = fs::read_to_string(&caddy_path)
        .map_err(|e| e.to_string())?
        .replace("admin off", "admin off\n auto_https off")
        .replace(
            "{$PORTAL_DOMAIN} {",
            "https://:8443 {\n tls /certs/cert.pem /certs/key.pem",
        );
    if caddy.contains("{$PORTAL_DOMAIN} {") {
        return Err("Failed to adapt candidate Caddyfile.".to_owned());
    }
    let full_caddy = format!(
        "{caddy}\nhttps://:8444 {{\n tls /certs/cert.pem /certs/key.pem\n reverse_proxy api:8000\n}}\nhttps://:8445 {{\n tls /certs/cert.pem /certs/key.pem\n reverse_proxy mailpit:8025\n}}\nhttp://:8080 {{\n handle_path /mail-templates/* {{\n root * /mail-templates\n file_server\n }}\n}}\n"
    );
    fs::write(&caddy_path, full_caddy).map_err(|e| e.to_string())?;

    let mut rendered = Vec::new();
    for sub in ["deploy/hostinger/selfhost", "deploy/hostinger"] {
        let loc = scratch.join(sub);
        let out = run_child(ChildCommand {
            file: "docker",
            args: &[
                "compose".to_owned(),
                "--project-directory".to_owned(),
                loc.to_string_lossy().into_owned(),
                "--env-file".to_owned(),
                env_file.to_string_lossy().into_owned(),
                "-f".to_owned(),
                loc.join("compose.yml").to_string_lossy().into_owned(),
                "config".to_owned(),
                "--format".to_owned(),
                "json".to_owned(),
            ],
            cwd: scratch,
            env_map: environment,
            input: None,
            timeout_ms: 60_000,
            include_stderr: false,
            journal: false,
            secrets,
        })
        .await?;
        rendered.push(serde_json::from_str::<Value>(&out).map_err(|e| e.to_string())?);
    }
    let mut merged_services = Map::new();
    for cfg in &rendered {
        if let Some(svcs) = cfg["services"].as_object() {
            for (k, v) in svcs {
                merged_services.insert(k.clone(), v.clone());
            }
        }
    }
    if archived && merged_services.contains_key("clamav") && cfg!(target_arch = "x86_64") {
        merged_services["clamav"]["image"] = json!(LEGACY_CLAMAV_AMD64_IMAGE);
    }
    if merged_services
        .get("mail-relay")
        .and_then(|r| r["network_mode"].as_str())
        == Some("service:auth")
    {
        merged_services["mail-relay"]["environment"]["PORTAL_MAIL_RELAY_CAPTURE_PENDING"] =
            json!("true");
        merged_services["auth"]["environment"]["GOTRUE_SMTP_HOST"] = json!("127.0.0.1");
        merged_services["auth"]["environment"]["GOTRUE_SMTP_PORT"] = json!("2525");
        merged_services["auth"]["environment"]["GOTRUE_SMTP_USER"] =
            generated["server"]["MAIL_RELAY_USERNAME"].clone();
        merged_services["auth"]["environment"]["GOTRUE_SMTP_PASS"] =
            generated["server"]["MAIL_RELAY_PASSWORD"].clone();
    }
    let mut vols = Map::new();
    for cfg in &rendered {
        if let Some(vmap) = cfg["volumes"].as_object() {
            for name in vmap.keys() {
                vols.insert(
                    name.clone(),
                    json!({
                        "name": format!("{}_{name}", scope.project),
                        "labels": { OWNERSHIP_LABEL: scope.project },
                    }),
                );
            }
        }
    }
    for svc in merged_services.values_mut() {
        svc["labels"][OWNERSHIP_LABEL] = json!(scope.project);
        svc["restart"] = json!("no");
        svc["ports"] = json!([]);
    }
    let mut db_opts = candidate_database_options(&merged_services["db"]);
    db_opts["container_name"] = json!(format!("supabase_db_{}", scope.project));
    merged_services.insert("db".to_owned(), db_opts);
    merged_services["web"]["ports"] = json!([
        { "target": 8443, "published": ports.public.to_string(), "host_ip": "127.0.0.1", "protocol": "tcp" },
        { "target": 8444, "published": ports.api.to_string(), "host_ip": "127.0.0.1", "protocol": "tcp" },
        { "target": 8445, "published": ports.mail.to_string(), "host_ip": "127.0.0.1", "protocol": "tcp" },
    ]);
    merged_services["web"]["volumes"]
        .as_array_mut()
        .ok_or_else(|| "Missing web volumes".to_owned())?
        .push(json!({
            "type": "bind",
            "source": scratch.join("certs"),
            "target": "/certs",
            "read_only": true,
        }));
    let config = json!({
        "name": scope.project,
        "services": Value::Object(merged_services),
        "networks": { "backend": { "external": true, "name": scope.network } },
        "volumes": Value::Object(vols),
    });
    assert_candidate_configuration(&config, scope, archived)?;
    fs::write(compose_file, serde_json::to_string(&config).unwrap()).map_err(|e| e.to_string())?;
    Ok(config)
}

/// Start owned Compose resources, verify data before/after upgrading, and clean up owned resources.
pub(crate) async fn check_candidate(options: CandidateCheckOptions) -> Result<(), String> {
    require_replay_mode()?;
    let proof_env = ProofEnvironment::from_process();
    let repo_root = super::runner::repo_root();
    let baseline_root_raw = options
        .baseline_root
        .ok_or_else(|| "An explicit archived baseline checkout is required.".to_owned())?;
    if !baseline_root_raw.is_absolute() {
        return Err("An explicit archived baseline checkout is required.".to_owned());
    }
    let baseline_root = fs::canonicalize(&baseline_root_raw)
        .map_err(|_| "Invalid baseline checkout directory.".to_owned())?;
    let candidate_root = fs::canonicalize(options.candidate_root.as_deref().unwrap_or(&repo_root))
        .map_err(|_| "Invalid candidate checkout directory.".to_owned())?;

    let proof_output = if let Some(out) = options.proof_output {
        let commit = options.baseline_commit.as_deref().unwrap_or("");
        if !is_sha40_lower(commit) || !out.is_absolute() {
            return Err("Invalid baselineCommit or non-absolute proofOutput.".to_owned());
        }
        let mut cursor = out.parent();
        while let Some(p) = cursor {
            if p.exists()
                && fs::symlink_metadata(p)
                    .map_err(|e| e.to_string())?
                    .file_type()
                    .is_symlink()
            {
                return Err("Proof output cannot traverse symlinked directories.".to_owned());
            }
            cursor = p.parent().filter(|parent| *parent != p);
        }
        for checkout in [&repo_root, &candidate_root, &baseline_root] {
            let rel = relative_from(checkout, &out);
            let outside = rel.as_ref().is_some_and(|r| {
                let s = r.to_string_lossy();
                s == ".." || s.starts_with("../") || s.starts_with("..\\")
            });
            if !outside {
                return Err("Proof output must stay outside source checkouts.".to_owned());
            }
        }
        if out.exists() {
            return Err("Refusing to overwrite an existing proof.".to_owned());
        }
        Some(out)
    } else {
        None
    };

    for source in [&baseline_root, &candidate_root] {
        let meta = fs::symlink_metadata(source).map_err(|e| e.to_string())?;
        if meta.file_type().is_symlink() {
            return Err("Checkout root cannot be a symlink.".to_owned());
        }
        for rel in [
            "package.json",
            "deploy/hostinger/compose.yml",
            "deploy/hostinger/selfhost/compose.yml",
        ] {
            let fmeta = fs::symlink_metadata(source.join(rel)).map_err(|e| e.to_string())?;
            if !fmeta.is_file() || fmeta.file_type().is_symlink() {
                return Err(format!("Missing required file {rel} in checkout."));
            }
        }
    }

    if let Some(mem) = host_total_memory_bytes()
        && mem < 6 * 1024 * 1024 * 1024
    {
        return Err(
            "Candidate checks require a separate runner with at least 6 GiB of RAM.".to_owned(),
        );
    }

    let docker_host =
        env::var("DOCKER_HOST").unwrap_or_else(|_| "unix:///var/run/docker.sock".to_owned());
    if !docker_host.starts_with("unix://") && !docker_host.starts_with("npipe://") {
        let parsed = reqwest::Url::parse(&docker_host)
            .map_err(|_| "Docker context is not a supported local endpoint.".to_owned())?;
        if !matches!(parsed.scheme(), "tcp" | "http" | "https")
            || !matches!(parsed.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"))
        {
            return Err("Refusing non-local DOCKER_HOST for candidate check.".to_owned());
        }
    }

    let mut rand_id = [0u8; 12];
    getrandom::fill(&mut rand_id).map_err(|e| e.to_string())?;
    let hex_id: String = rand_id.iter().map(|b| format!("{b:02x}")).collect();
    let project = format!("luminovia-portal-test-{hex_id}");
    let scratch_dir = tempfile::Builder::new()
        .prefix("luminovia-candidate-")
        .tempdir()
        .map_err(|e| format!("Failed to create candidate scratch: {e}"))?;
    let scratch = scratch_dir.path().to_path_buf();
    let scope = CandidateScope {
        project: project.clone(),
        network: format!("{project}-backend"),
        directory: scratch.clone(),
    };
    let environment = clean_candidate_environment(&docker_host);
    let compose_file = scratch.join("candidate-compose.json");
    let mut secrets: Vec<String> = Vec::new();
    let mut network_created = false;
    let mut has_configuration = false;
    let mut web_image_for_cleanup = String::new();

    let run_result: Result<(Value, Option<Value>), String> = async {
        println!("Candidate: preparing fictional isolated self-host topology.");
        let baseline_inventory = stage_candidate_source(&baseline_root, &scratch, &proof_env)?;
        fs::write(scratch.join("package.json"), "{\"type\":\"module\"}\n")
            .map_err(|e| e.to_string())?;
        fs::write(
            scratch.join("supabase/config.toml"),
            format!("project_id = \"{project}\"\n"),
        )
        .map_err(|e| e.to_string())?;
        let ports = allocate_candidate_ports()?;
        let origin = format!("https://127.0.0.1:{}", ports.public);
        let env_file = scratch.join("selfhost.env");
        let data_dir = scratch.join("runtime-data");
        let gen_out = run_child(ChildCommand {
            file: "node",
            args: &[
                "-e".to_owned(),
                "import { createConfiguration } from './scripts/testing/fixtures/native-selfhost-env.mjs'; console.log(JSON.stringify(createConfiguration(process.argv[1], JSON.parse(process.argv[2]))));".to_owned(),
                env_file.to_string_lossy().into_owned(),
                json!({
                    "portalOrigin": origin,
                    "apiOrigin": format!("{origin}/backend"),
                    "dataDirectory": data_dir,
                    "network": scope.network,
                })
                .to_string(),
            ],
            cwd: &repo_root,
            env_map: &environment,
            input: None,
            timeout_ms: 60_000,
            include_stderr: false,
            journal: false,
            secrets: &secrets,
        })
        .await?;
        let mut generated: Value = serde_json::from_str(&gen_out).map_err(|e| e.to_string())?;
        generated["server"]["PORTAL_DOMAIN"] = json!("candidate.invalid");
        generated["server"]["PORTAL_WWW_DIR"] = json!(scratch.join("www"));
        generated["server"]["PORTAL_MAIL_TEMPLATE_ORIGIN"] = json!("http://web:8080");
        generated["server"]["SMTP_HOST"] = json!("mailpit");
        generated["server"]["SMTP_PORT"] = json!("1025");
        generated["server"]["SMTP_USER"] = json!("");
        generated["server"]["SMTP_PASS"] = json!("");
        for section in ["server", "notification"] {
            if let Some(obj) = generated[section].as_object() {
                for (k, v) in obj {
                    if ["KEY", "SECRET", "PASS", "TOKEN", "USERNAME"]
                        .iter()
                        .any(|pat| k.contains(pat))
                        && let Some(s) = v.as_str()
                    {
                        secrets.push(s.to_owned());
                    }
                }
            }
        }
        let mut candidate_text = String::new();
        for (k, v) in generated["server"]
            .as_object()
            .ok_or_else(|| "Invalid server env".to_owned())?
        {
            let s = v.as_str().unwrap_or("");
            if s.contains(['\r', '\n', '\0', '\'']) {
                return Err("invalid candidate setting".to_owned());
            }
            candidate_text.push_str(&format!("{k}='{s}'\n"));
        }
        fs::write(&env_file, candidate_text).map_err(|e| e.to_string())?;
        fs::create_dir_all(scratch.join("certs")).map_err(|e| e.to_string())?;
        let cert_args = candidate_certificate_arguments(&scratch.join("certs"));
        run_child(ChildCommand {
            file: "openssl",
            args: &cert_args,
            cwd: &scratch,
            env_map: &environment,
            input: None,
            timeout_ms: 30_000,
            include_stderr: false,
            journal: false,
            secrets: &secrets,
        })
        .await?;
        fs::create_dir_all(scratch.join("www/releases/candidate")).map_err(|e| e.to_string())?;
        fs::write(
            scratch.join("www/releases/candidate/index.html"),
            "<!doctype html><title>Fictional candidate fixture</title>",
        )
        .map_err(|e| e.to_string())?;

        let mut configuration = render_candidate_configuration(CandidateConfigParams {
            scratch: &scratch,
            env_file: &env_file,
            compose_file: &compose_file,
            scope: &scope,
            ports,
            generated: &generated,
            environment: &environment,
            secrets: &secrets,
            archived: true,
        })
        .await?;
        has_configuration = true;
        web_image_for_cleanup = configuration["services"]["web"]["image"]
            .as_str()
            .unwrap_or("")
            .to_owned();

        run_compose(
            &project,
            &scratch,
            &compose_file,
            &environment,
            &secrets,
            &["config", "--quiet"],
            60_000,
        )
        .await?;
        run_child(ChildCommand {
            file: "docker",
            args: &[
                "network".to_owned(),
                "create".to_owned(),
                "--label".to_owned(),
                format!("{OWNERSHIP_LABEL}={project}"),
                scope.network.clone(),
            ],
            cwd: &scratch,
            env_map: &environment,
            input: None,
            timeout_ms: 30_000,
            include_stderr: false,
            journal: false,
            secrets: &secrets,
        })
        .await?;
        network_created = true;
        run_compose(
            &project,
            &scratch,
            &compose_file,
            &environment,
            &secrets,
            &["pull", "--quiet"],
            600_000,
        )
        .await?;
        for name in ["postgres", "storage", "mailpit"] {
            fs::create_dir_all(scratch.join("runtime-data").join(name)).map_err(|e| e.to_string())?;
        }
        run_compose(
            &project,
            &scratch,
            &compose_file,
            &environment,
            &secrets,
            &["up", "-d", "--remove-orphans", "--wait", "--wait-timeout", "600"],
            660_000,
        )
        .await?;

        let queries = maintenance_queries(&proof_env)?;
        if run_sql(&project, &scratch, &environment, &secrets, &queries.ready, 30_000, false)
            .await?
            != "true"
        {
            return Err("Candidate database is not ready.".to_owned());
        }
        run_sql(
            &project,
            &scratch,
            &environment,
            &secrets,
            &queries.bootstrap,
            30_000,
            false,
        )
        .await?;

        let baseline_map: BTreeMap<String, String> = baseline_inventory
            .migration_inventory
            .iter()
            .map(|e| (e.path["supabase/migrations/".len()..].to_owned(), e.sha256.clone()))
            .collect();
        let baseline_names: Vec<String> = baseline_map.keys().cloned().collect();
        let accepted_baseline = accepted_baseline_migrations(&baseline_names);
        let fixture_migrations = baseline_fixture_migrations(&accepted_baseline)?;
        for name in &fixture_migrations {
            let source = fs::read_to_string(scratch.join("supabase/migrations").join(name))
                .map_err(|e| e.to_string())?;
            let wrapped = migration_with_history(name, &source, MIGRATION_TRANSACTION_TIMEOUT_MS, &proof_env)?;
            run_sql(
                &project,
                &scratch,
                &environment,
                &secrets,
                &wrapped,
                (MIGRATION_TRANSACTION_TIMEOUT_MS + 30_000) as u64,
                false,
            )
            .await?;
        }
        run_sql(
            &project,
            &scratch,
            &environment,
            &secrets,
            "NOTIFY pgrst,'reload schema';",
            30_000,
            false,
        )
        .await?;

        let baseline_db_image = configuration["services"]["db"]["image"]
            .as_str()
            .unwrap_or("")
            .to_owned();
        let baseline_roles_raw =
            run_sql(&project, &scratch, &environment, &secrets, &queries.roles, 30_000, false)
                .await?;
        let baseline_roles: Value = serde_json::from_str(&baseline_roles_raw).map_err(|e| e.to_string())?;

        run_compose(
            &project,
            &scratch,
            &compose_file,
            &environment,
            &secrets,
            &["stop"],
            120_000,
        )
        .await?;
        let candidate_inventory = stage_candidate_source(&candidate_root, &scratch, &proof_env)?;
        configuration = render_candidate_configuration(CandidateConfigParams {
            scratch: &scratch,
            env_file: &env_file,
            compose_file: &compose_file,
            scope: &scope,
            ports,
            generated: &generated,
            environment: &environment,
            secrets: &secrets,
            archived: false,
        })
        .await?;
        let candidate_db_image = configuration["services"]["db"]["image"]
            .as_str()
            .unwrap_or("")
            .to_owned();
        if !baseline_db_image.starts_with("supabase/postgres:17.")
            || !candidate_db_image.starts_with("supabase/postgres:17.")
        {
            return Err("Major PostgreSQL upgrades require a dedicated migration procedure.".to_owned());
        }
        run_compose(
            &project,
            &scratch,
            &compose_file,
            &environment,
            &secrets,
            &["pull", "--quiet"],
            600_000,
        )
        .await?;
        run_compose(
            &project,
            &scratch,
            &compose_file,
            &environment,
            &secrets,
            &[
                "up",
                "-d",
                "--remove-orphans",
                "--wait",
                "--wait-timeout",
                "600",
                "--force-recreate",
            ],
            660_000,
        )
        .await?;

        let candidate_map: BTreeMap<String, String> = candidate_inventory
            .migration_inventory
            .iter()
            .map(|e| (e.path["supabase/migrations/".len()..].to_owned(), e.sha256.clone()))
            .collect();
        let candidate_migrations: Vec<String> = candidate_map.keys().cloned().collect();
        let journal_raw =
            run_sql(&project, &scratch, &environment, &secrets, &queries.journal, 180_000, true)
                .await?;
        let records: Vec<Value> = serde_json::from_str(&journal_raw)
            .map_err(|_| "Invalid migration journal response.".to_owned())?;
        let applied_count = verified_journal_count(
            &candidate_inventory.migration_inventory,
            &records,
            false,
            &proof_env,
        )?;
        let batch_started = std::time::Instant::now();
        for name in candidate_migrations.iter().skip(applied_count) {
            let db_bytes_str =
                run_sql(&project, &scratch, &environment, &secrets, &queries.size, 30_000, false)
                    .await?;
            #[cfg_attr(not(unix), allow(unused_variables))]
            let db_bytes: u128 = db_bytes_str
                .parse()
                .map_err(|_| "Invalid database size response.".to_owned())?;
            #[cfg(unix)]
            {
                let stats = rustix::fs::statvfs(&scratch.join("runtime-data/postgres"))
                    .map_err(|_| "Failed to stat postgres headroom.".to_owned())?;
                let avail = u128::from(stats.f_bavail).saturating_mul(u128::from(stats.f_frsize));
                if avail < db_bytes + MIGRATION_RESERVE_BYTES {
                    return Err("Insufficient candidate database migration headroom.".to_owned());
                }
            }
            let elapsed_ms = batch_started.elapsed().as_millis() as i64;
            let tx_timeout = MIGRATION_TRANSACTION_TIMEOUT_MS.min(MIGRATION_BATCH_TIMEOUT_MS - elapsed_ms);
            if tx_timeout <= 0 {
                return Err("Candidate migration batch deadline exceeded.".to_owned());
            }
            let source = fs::read_to_string(scratch.join("supabase/migrations").join(name))
                .map_err(|e| e.to_string())?;
            let wrapped = migration_with_history(name, &source, tx_timeout, &proof_env)?;
            run_sql(
                &project,
                &scratch,
                &environment,
                &secrets,
                &wrapped,
                (tx_timeout + 30_000) as u64,
                false,
            )
            .await?;
        }
        let after_roles_raw =
            run_sql(&project, &scratch, &environment, &secrets, &queries.roles, 30_000, false)
                .await?;
        let after_roles: Value = serde_json::from_str(&after_roles_raw).map_err(|e| e.to_string())?;
        if after_roles != baseline_roles {
            return Err("Baseline database roles, grantors and membership options changed.".to_owned());
        }
        adapt_staged_candidate_api_fixture(
            &scratch,
            &project,
            ports.api,
            Some(RecoveryPorts {
                mail: ports.mail,
                public: ports.public,
            }),
        )?;
        let suites = candidate_api_suites(&scratch)?;
        let mut pg_proof = None;
        if proof_output.is_some() && baseline_db_image != candidate_db_image {
            pg_proof = Some(json!({
                "schemaVersion": 1,
                "sourceImage": baseline_db_image,
                "targetImage": candidate_db_image,
                "postgresMajor": 17,
                "sourceCommit": options.baseline_commit,
                "migrationInventory": candidate_inventory.migration_inventory,
                "migrationInventorySha256": candidate_inventory.migration_inventory_sha256,
                "validation": {
                    "kind": "isolated-selfhost-upgrade-fixture",
                    "passed": true,
                    "migrationSourcesExact": true,
                    "existingCredentialsAndFileExact": true,
                    "roleAndMembershipExact": true,
                    "acceptedFinancialSnapshotsExact": true,
                },
                "requiresLiveDataPreflight": true,
            }));
        }
        let summary = json!({
            "status": "passed",
            "topology": "actual candidate ten-service selfhost Compose",
            "migrations": candidate_migrations.len(),
            "baselineUpgradePassed": true,
            "suites": suites.len(),
            "checkedAt": Timestamp::now().to_string(),
        });
        Ok((summary, pg_proof))
    }
    .await;

    // Owned cleanup always runs before propagating errors.
    let cleanup_result: Result<(), String> = async {
        let mut ps_err: Option<String> = None;
        let ids_raw = match run_child(ChildCommand {
            file: "docker",
            args: &[
                "ps".to_owned(),
                "-aq".to_owned(),
                "--filter".to_owned(),
                format!("label={OWNERSHIP_LABEL}={project}"),
            ],
            cwd: &scratch,
            env_map: &environment,
            input: None,
            timeout_ms: 30_000,
            include_stderr: false,
            journal: false,
            secrets: &secrets,
        })
        .await
        {
            Ok(out) => out,
            Err(err) => {
                eprintln!("candidate cleanup failed to list containers: {err}");
                ps_err = Some(err);
                String::new()
            }
        };
        for id in ids_raw.split_whitespace() {
            let _ = run_child(ChildCommand {
                file: "docker",
                args: &["rm".to_owned(), "--force".to_owned(), id.to_owned()],
                cwd: &scratch,
                env_map: &environment,
                input: None,
                timeout_ms: 30_000,
                include_stderr: false,
                journal: false,
                secrets: &secrets,
            })
            .await;
        }
        if network_created {
            let _ = run_child(ChildCommand {
                file: "docker",
                args: &["network".to_owned(), "rm".to_owned(), scope.network.clone()],
                cwd: &scratch,
                env_map: &environment,
                input: None,
                timeout_ms: 30_000,
                include_stderr: false,
                journal: false,
                secrets: &secrets,
            })
            .await;
        }
        if has_configuration
            && !web_image_for_cleanup.is_empty()
            && scratch.join("runtime-data").exists()
        {
            let _ = run_child(ChildCommand {
                file: "docker",
                args: &[
                    "run".to_owned(),
                    "--rm".to_owned(),
                    "--network".to_owned(),
                    "none".to_owned(),
                    "--user".to_owned(),
                    "0".to_owned(),
                    "--label".to_owned(),
                    format!("{OWNERSHIP_LABEL}={project}"),
                    "--mount".to_owned(),
                    format!("type=bind,src={},dst=/candidate", scratch.display()),
                    "--entrypoint".to_owned(),
                    "/bin/sh".to_owned(),
                    web_image_for_cleanup,
                    "-c".to_owned(),
                    "rm -rf /candidate/runtime-data".to_owned(),
                ],
                cwd: &scratch,
                env_map: &environment,
                input: None,
                timeout_ms: 60_000,
                include_stderr: false,
                journal: false,
                secrets: &secrets,
            })
            .await;
        }
        if let Some(err) = ps_err {
            return Err(err);
        }
        Ok(())
    }
    .await;

    let (summary, pg_proof) = run_result?;
    cleanup_result?;

    if let (Some(out_path), Some(proof)) = (proof_output, pg_proof) {
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&out_path)
            .map_err(|e| format!("Failed to write proof output: {e}"))?;
        let text = serde_json::to_string_pretty(&proof).unwrap() + "\n";
        f.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
    }
    println!("{summary}");
    Ok(())
}

pub(super) async fn cli(args: &[OsString]) -> Result<(), String> {
    if args.is_empty() || (args.len() == 1 && args[0] == "--help") {
        println!(
            "Read-only by default. --run --baseline-root ABSOLUTE_ARCHIVED_CHECKOUT tests a real retained-data old-to-candidate ten-service upgrade with fictional data and removes only owned resources. Requires Docker, OpenSSL and npm ci; never run on KVM1."
        );
        return Ok(());
    }
    if args.first().and_then(|s| s.to_str()) == Some("--run") {
        let rest = &args[1..];
        if rest.len() < 2 || !rest.len().is_multiple_of(2) {
            return Err(
                "Use --run --baseline-root ABSOLUTE_ARCHIVED_CHECKOUT, or --help.".to_owned(),
            );
        }
        let mut baseline_root = None;
        let mut baseline_commit = None;
        let mut proof_output = None;
        let mut seen = BTreeSet::new();
        for pair in rest.as_chunks::<2>().0 {
            let k = pair[0].to_str().ok_or_else(|| "Invalid flag".to_owned())?;
            let v = pair[1].to_str().ok_or_else(|| "Invalid value".to_owned())?;
            if !seen.insert(k) {
                return Err(format!("Duplicate flag {k}"));
            }
            match k {
                "--baseline-root" => baseline_root = Some(PathBuf::from(v)),
                "--baseline-commit" => baseline_commit = Some(v.to_owned()),
                "--proof-output" => proof_output = Some(PathBuf::from(v)),
                _ => {
                    return Err(
                        "Use --run --baseline-root ABSOLUTE_ARCHIVED_CHECKOUT, or --help."
                            .to_owned(),
                    );
                }
            }
        }
        return check_candidate(CandidateCheckOptions {
            baseline_root,
            candidate_root: None,
            baseline_commit,
            proof_output,
        })
        .await;
    }
    Err("Use --run --baseline-root ABSOLUTE_ARCHIVED_CHECKOUT, or --help.".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deferred_legacy_migrations_match_previous_baseline_rules() {
        let old = "20261124055710_support_chf_currency.sql".to_owned();
        let broken = ORIGINAL_COURSE_ORIGIN_MIGRATION.to_owned();
        let repair = REPAIRED_COURSE_ORIGIN_MIGRATION.to_owned();
        let unknown = "20261124072615_additional_baseline_schema.sql".to_owned();
        let unaccepted = "20261128123600_include_discovery_status_projection.sql".to_owned();

        assert_eq!(
            baseline_fixture_migrations(std::slice::from_ref(&old)).unwrap(),
            vec![old.clone()]
        );
        assert_eq!(
            baseline_fixture_migrations(&[old.clone(), broken.clone()]).unwrap(),
            vec![old.clone()]
        );
        assert_eq!(
            baseline_fixture_migrations(&[
                old.clone(),
                broken.clone(),
                repair.clone(),
                unknown.clone()
            ])
            .unwrap(),
            vec![old.clone(), broken.clone(), repair, unknown.clone()]
        );
        assert_eq!(
            baseline_fixture_migrations(&[old.clone(), unaccepted.clone()]).unwrap(),
            vec![old.clone()]
        );
        assert!(
            baseline_fixture_migrations(&[old, broken, unknown])
                .unwrap_err()
                .contains("requires the exact final baseline migration")
        );

        let scanner_free = vec![
            "20261128123500_bound_job_discovery_authorization.sql".to_owned(),
            FILE_VALIDATION_MIGRATION.to_owned(),
            "20261203143200_preserve_nonbillable_company_request_amounts.sql".to_owned(),
        ];
        assert_eq!(accepted_baseline_migrations(&scanner_free), scanner_free);
        assert_eq!(
            baseline_fixture_migrations(&scanner_free).unwrap(),
            scanner_free
        );
    }

    #[test]
    fn crash_diagnostics_preserve_primary_signal_and_redact_secrets() {
        let secret = "fictional-candidate-password-12345";
        let token = "eyJmaWN0aW9uYWw.eyJmaXh0dXJlLnVzZXI.signature";
        let mut lines = vec![
            format!(
                "2026-11-17 LOG: server process (PID 42) was terminated by signal 11: Segmentation fault {secret}"
            ),
            format!("2026-11-17 LOG: statement: SELECT 'FATAL: private SQL {secret}'"),
        ];
        for i in 0..30 {
            lines.push(format!("FATAL: recovery {i} {secret} {token}"));
        }
        let logs = lines.join("\n");
        let out = candidate_service_diagnostics("db", &logs, &[secret.to_owned()]);
        assert_eq!(out.len(), 20);
        assert_eq!(out[0], "PostgreSQL server process terminated by signal 11");
        assert!(out.last().unwrap().contains("recovery 29"));
        assert!(out.iter().all(|l| l.len() <= 500));
        let serialized = serde_json::to_string(&out).unwrap();
        assert!(!serialized.contains(secret));
        assert!(!serialized.contains(token));
        assert!(!serialized.contains("statement:"));

        let web_logs = format!(
            "WARNING: Service resource pressure for {secret}\nERROR: Service health update failed"
        );
        assert_eq!(
            candidate_service_diagnostics("web", &web_logs, &[secret.to_owned()]),
            vec![
                "WARNING: Service resource pressure for [redacted]".to_owned(),
                "ERROR: Service health update failed".to_owned(),
            ]
        );
    }

    #[test]
    fn database_options_and_memory_health_diagnostics() {
        let cmd = vec![
            "postgres".to_owned(),
            "-c".to_owned(),
            "log_min_messages=fatal".to_owned(),
        ];
        assert_eq!(
            candidate_database_command(Some(&cmd)).unwrap(),
            vec![
                "postgres".to_owned(),
                "-c".to_owned(),
                "log_min_messages=log".to_owned(),
            ]
        );
        let db = json!({ "mem_limit": 384 * 1024 * 1024, "command": cmd });
        let updated = candidate_database_options(&db);
        assert_eq!(updated["mem_limit"].as_u64(), Some(1024 * 1024 * 1024));
        let large = json!({ "mem_limit": 1536 * 1024 * 1024, "command": cmd });
        assert_eq!(
            candidate_database_options(&large)["mem_limit"].as_u64(),
            Some(1536 * 1024 * 1024)
        );

        let mem_diag = candidate_database_memory_diagnostics(
            &json!({ "HostConfig": { "Memory": 402_653_184 }, "State": { "OOMKilled": false } }),
            "low 0\noom 3\noom_kill 1\noom 9999999999999999\n",
        );
        assert_eq!(
            mem_diag,
            json!({ "containerOomKilled": false, "limitBytes": 402_653_184, "oom": 3, "oom_kill": 1 })
        );

        let health = candidate_container_health_diagnostics(
            "storage",
            &json!({
                "State": {
                    "Health": {
                        "Status": "unhealthy",
                        "Log": [
                            { "ExitCode": 0, "Output": "secret" },
                            { "ExitCode": 1 },
                            { "ExitCode": -1 },
                            { "ExitCode": 3 },
                            { "ExitCode": 4 },
                            { "ExitCode": 5 }
                        ]
                    },
                    "OOMKilled": true
                }
            }),
        )
        .unwrap();
        assert_eq!(
            health,
            json!({
                "healthStatus": "unhealthy",
                "probeExitCodes": [1, -1, 3, 4, 5],
                "oomKilled": true
            })
        );
        assert!(candidate_container_health_diagnostics("db", &json!({})).is_err());
    }

    #[test]
    fn candidate_command_failure_bounds_and_redacts_secrets() {
        let secret = "fictional-candidate-password-12345";
        let token = "eyJmaWN0aW9uYWw.eyJmaXh0dXJlLnVzZXI.signature";
        let key = "sb_secret_fictional_fixture_key";
        let stderr = format!(
            "PRIMARY_BUSINESS_ASSERTION {secret} {token} {key}\n{}\nFINAL_OWNED_CLEANUP_ASSERTION {secret}",
            ".".repeat(20_000)
        );
        let msg = candidate_command_failure(
            "fixture-child",
            &stderr,
            "Fictional failed child output",
            &[secret.to_owned()],
        );
        assert!(msg.contains("PRIMARY_BUSINESS_ASSERTION"));
        assert!(msg.contains("FINAL_OWNED_CLEANUP_ASSERTION"));
        assert!(msg.contains("diagnostic middle omitted"));
        assert!(msg.contains("[redacted JWT]"));
        assert!(msg.contains("[redacted key]"));
        assert!(!msg.contains(secret));
        assert!(!msg.contains(token));
        assert!(!msg.contains(key));
        assert!(msg.chars().count() <= "Candidate operation failed: fixture-child ".len() + 12_000);
    }

    fn valid_config_fixture(project: &str, scope: &CandidateScope) -> Value {
        let mut services = Map::new();
        for name in EXPECTED_SERVICES {
            services.insert(
                name.to_owned(),
                json!({
                    "image": format!("official/example:1@sha256:{}", "a".repeat(64)),
                    "labels": { OWNERSHIP_LABEL: project },
                    "networks": { "backend": {} },
                    "ports": [],
                    "environment": {},
                    "volumes": [],
                }),
            );
        }
        services["auth"]["environment"]["GOTRUE_SMTP_HOST"] = json!("mailpit");
        services["mail-relay"]["read_only"] = json!(true);
        services["mail-relay"]["user"] = json!("10001:10001");
        services["mail-relay"]["cap_drop"] = json!(["ALL"]);
        services["mail-relay"]["environment"]["PORTAL_MAIL_RELAY_API_URL"] =
            json!("http://api-gw:8000/rest/v1");
        services["mail-relay"]["environment"]["PORTAL_MAIL_RELAY_SERVICE_KEY"] =
            json!("fictional-service-role-key");
        services["mailpit"]["environment"]["MP_SMTP_AUTH_ACCEPT_ANY"] = json!("true");
        services["db"]["container_name"] = json!(format!("supabase_db_{project}"));
        services["web"]["ports"] = json!([
            { "host_ip": "127.0.0.1", "published": "42001" },
            { "host_ip": "127.0.0.1", "published": "42002" },
            { "host_ip": "127.0.0.1", "published": "42003" },
        ]);
        json!({
            "services": Value::Object(services),
            "networks": { "backend": { "name": scope.network } },
            "volumes": {
                "cache": {
                    "name": format!("{project}_cache"),
                    "labels": { OWNERSHIP_LABEL: project },
                }
            }
        })
    }

    #[test]
    fn candidate_boundary_accepts_only_isolated_topology() {
        let project = format!("luminovia-portal-test-{}", "a".repeat(24));
        let abs_dir = if cfg!(windows) {
            PathBuf::from(r"C:\tmp\fictional-candidate-fixture")
        } else {
            PathBuf::from("/tmp/fictional-candidate-fixture")
        };
        let scope = CandidateScope {
            project: project.clone(),
            network: format!("{project}-backend"),
            directory: abs_dir,
        };
        let cfg = valid_config_fixture(&project, &scope);
        assert!(assert_candidate_configuration(&cfg, &scope, false).is_ok());

        let mut bad_port = cfg.clone();
        bad_port["services"]["web"]["ports"][0]["host_ip"] = json!("0.0.0.0");
        assert!(assert_candidate_configuration(&bad_port, &scope, false).is_err());

        let mut mutable_img = cfg.clone();
        mutable_img["services"]["storage"]["image"] = json!("supabase/storage-api:latest");
        assert!(assert_candidate_configuration(&mutable_img, &scope, false).is_err());

        let mut escaped_bind = cfg.clone();
        escaped_bind["services"]["db"]["volumes"] = json!([{
            "type": "bind",
            "source": "/opt/luminovia-portal/data/postgres",
            "target": "/var/lib/postgresql/data",
        }]);
        assert!(assert_candidate_configuration(&escaped_bind, &scope, false).is_err());

        let mut bad_smtp = cfg.clone();
        bad_smtp["services"]["auth"]["environment"]["GOTRUE_SMTP_HOST"] =
            json!("real-smtp.example.invalid");
        assert!(assert_candidate_configuration(&bad_smtp, &scope, false).is_err());
    }

    #[test]
    fn runtime_change_receipts_and_financial_receipt_validation() {
        let prev = BTreeMap::from([
            ("auth".to_owned(), "auth@sha256:old".to_owned()),
            ("clamav".to_owned(), "clamav@sha256:old".to_owned()),
            ("db".to_owned(), "db@sha256:same".to_owned()),
        ]);
        let next = BTreeMap::from([
            ("auth".to_owned(), "auth@sha256:new".to_owned()),
            ("db".to_owned(), "db@sha256:same".to_owned()),
            ("functions".to_owned(), "functions@sha256:new".to_owned()),
        ]);
        assert_eq!(
            changed_runtime_services(&prev, &next),
            vec!["auth", "clamav", "functions"]
        );

        let valid_receipt = json!({
            "kind": "accepted-financial-witness",
            "phase": "--create",
            "claims": 2,
            "invoices": 1,
            "commissioned": true,
            "snapshotSha256": "a".repeat(64),
            "foreignDenied": true,
        });
        assert!(
            financial_probe_receipt(&format!("PASS scoped\n{valid_receipt}"), "--create").is_ok()
        );
        let mut wrong_phase = valid_receipt.clone();
        wrong_phase["phase"] = json!("--verify");
        assert!(financial_probe_receipt(&wrong_phase.to_string(), "--create").is_err());
        assert!(financial_probe_receipt("PASS legacy witness", "--create").is_err());
    }

    #[test]
    fn allocate_ports_returns_three_distinct_loopback_ports() {
        let ports = allocate_candidate_ports().unwrap();
        let set = BTreeSet::from([ports.public, ports.api, ports.mail]);
        assert_eq!(set.len(), 3);
        assert!(ports.public > 0 && ports.api > 0 && ports.mail > 0);
    }

    #[test]
    fn adapt_candidate_api_fixture_enforces_exact_guards() {
        let project = format!("luminovia-portal-test-{}", "a".repeat(24));
        let source = "\
const recoveryEndpoints = {};
export function withApiFixture() {
  assert.equal(new URL(url).port, \"55321\", \"Dedicated canonical API port required.\");
  const make = (key) => key;
}
";
        let adapted = adapt_candidate_api_fixture(
            source,
            &project,
            44777,
            Some(RecoveryPorts {
                mail: 44778,
                public: 44779,
            }),
        )
        .unwrap();
        assert!(adapted.contains("\"44777\""));
        assert!(adapted.contains("https://127.0.0.1:44777"));
        assert!(adapted.contains("Object.assign(recoveryEndpoints,"));
        assert!(adapt_candidate_api_fixture(source, "luminovia-portal", 44777, None).is_err());
        assert!(adapt_candidate_api_fixture(source, &project, 443, None).is_err());
        assert!(adapt_candidate_api_fixture("", &project, 44777, None).is_err());
    }

    #[tokio::test]
    async fn check_candidate_fails_closed_before_docker_on_missing_or_inside_proof_output() {
        let err = check_candidate(CandidateCheckOptions {
            baseline_root: None,
            candidate_root: None,
            baseline_commit: None,
            proof_output: None,
        })
        .await
        .unwrap_err();
        assert!(err.contains("baseline"));

        let dir = tempfile::tempdir().unwrap();
        let err = check_candidate(CandidateCheckOptions {
            baseline_root: Some(dir.path().to_path_buf()),
            candidate_root: Some(dir.path().to_path_buf()),
            baseline_commit: Some("a".repeat(40)),
            proof_output: Some(dir.path().join("proof.json")),
        })
        .await
        .unwrap_err();
        assert!(err.contains("outside source checkouts"));
    }
}
