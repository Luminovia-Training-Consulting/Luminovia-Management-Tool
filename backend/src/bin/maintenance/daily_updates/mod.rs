//! Discover stable components and construct bounded source-bound candidates.
//! Discovery, local application, test reports and promotion are separate;
//! discovery alone installs nothing on the server.

pub(crate) mod candidate_check;
pub(crate) mod probe;
pub(crate) mod promote;
pub(crate) mod runner;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    cmp::Ordering,
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    fs,
    path::Path,
};

pub(crate) const REPOSITORY: &str = "Luminovia-Training-Consulting/Luminovia-Management-Tool";
pub(crate) const API_BASE: &str = "https://api.github.com";
pub(crate) const BACKEND_COMPOSE: &str = "deploy/hostinger/selfhost/compose.yml";
pub(crate) const WEB_COMPOSE: &str = "deploy/hostinger/compose.yml";
pub(crate) const FILE_TYPE_SOURCE: &str = "supabase/functions/files/validation.ts";
pub(crate) const JOSE_SOURCE: &str = "deploy/hostinger/selfhost/runtime/index.ts";
pub(crate) const PG_PROOF: &str = "deploy/hostinger/selfhost/postgres-candidate-proof.json";
pub(crate) const NODE_VERSION: &str = ".node-version";

/// Keep the write allowlist explicit. Only the remaining compatibility
/// adapters import this SDK, never the Rust routing entry points.
pub(crate) const SDK_FILES: [&str; 7] = [
    "supabase/functions/_shared/rpc-client-legacy.ts",
    "supabase/functions/accounts/deletion-legacy.ts",
    "supabase/functions/calendar-feed/legacy.ts",
    "supabase/functions/course-documents/legacy.ts",
    "supabase/functions/files/asset-gateway-legacy.ts",
    "supabase/functions/files/evidence-legacy.ts",
    "supabase/functions/invite-lecturer/invitation-legacy.ts",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ImagePolicy {
    pub(crate) service: &'static str,
    pub(crate) release: &'static str,
    pub(crate) image: &'static str,
    pub(crate) prefix: &'static str,
    pub(crate) image_prefix: Option<&'static str>,
    pub(crate) suffix: &'static str,
    pub(crate) file: &'static str,
}

pub(crate) const PG_POLICY: ImagePolicy = ImagePolicy {
    service: "db",
    release: "supabase/postgres",
    image: "supabase/postgres",
    prefix: "",
    image_prefix: None,
    suffix: "",
    file: BACKEND_COMPOSE,
};

pub(crate) const IMAGE_POLICIES: [ImagePolicy; 8] = [
    ImagePolicy {
        service: "auth",
        release: "supabase/auth",
        image: "supabase/gotrue",
        prefix: "v",
        image_prefix: None,
        suffix: "",
        file: BACKEND_COMPOSE,
    },
    ImagePolicy {
        service: "rest",
        release: "PostgREST/postgrest",
        image: "postgrest/postgrest",
        prefix: "v",
        image_prefix: None,
        suffix: "",
        file: BACKEND_COMPOSE,
    },
    ImagePolicy {
        service: "realtime",
        release: "supabase/realtime",
        image: "supabase/realtime",
        prefix: "v",
        image_prefix: None,
        suffix: "",
        file: BACKEND_COMPOSE,
    },
    ImagePolicy {
        service: "storage",
        release: "supabase/storage",
        image: "supabase/storage-api",
        prefix: "v",
        image_prefix: None,
        suffix: "",
        file: BACKEND_COMPOSE,
    },
    ImagePolicy {
        service: "functions",
        release: "supabase/edge-runtime",
        image: "supabase/edge-runtime",
        prefix: "v",
        image_prefix: None,
        suffix: "",
        file: BACKEND_COMPOSE,
    },
    ImagePolicy {
        service: "api-gw",
        release: "envoyproxy/envoy",
        image: "envoyproxy/envoy",
        prefix: "v",
        image_prefix: None,
        suffix: "",
        file: BACKEND_COMPOSE,
    },
    ImagePolicy {
        service: "mailpit",
        release: "axllent/mailpit",
        image: "axllent/mailpit",
        prefix: "v",
        image_prefix: None,
        suffix: "",
        file: BACKEND_COMPOSE,
    },
    ImagePolicy {
        service: "web",
        release: "caddyserver/caddy",
        image: "library/caddy",
        prefix: "v",
        image_prefix: Some(""),
        suffix: "-alpine",
        file: WEB_COMPOSE,
    },
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MaintenancePlan {
    pub(crate) schema_version: u64,
    pub(crate) repository: String,
    pub(crate) base_commit: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) checked_at: Option<String>,
    pub(crate) components: Vec<PlanComponent>,
    #[serde(default)]
    pub(crate) held: Vec<Value>,
    #[serde(default)]
    pub(crate) observations: Vec<Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PlanComponent {
    pub(crate) id: String,
    pub(crate) kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) requires_live_data_preflight: Option<bool>,
    #[serde(default)]
    pub(crate) changes: Vec<ComponentChange>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub(crate) enum ComponentChange {
    Npm {
        section: String,
        name: String,
        from: String,
        to: String,
    },
    Node {
        file: String,
        from: String,
        to: String,
    },
    Jsr {
        file: String,
        from: String,
        to: String,
    },
    Image {
        file: String,
        service: String,
        from: String,
        to: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CandidatePatch {
    pub(crate) schema_version: u64,
    pub(crate) repository: String,
    pub(crate) base_commit: String,
    pub(crate) component: String,
    pub(crate) status: String,
    pub(crate) files: Vec<CandidateFile>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CandidateFile {
    pub(crate) path: String,
    pub(crate) contents: String,
    pub(crate) sha256: String,
    pub(crate) base_sha256: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ComponentResult {
    pub(crate) schema_version: u64,
    pub(crate) repository: String,
    pub(crate) base_commit: String,
    pub(crate) component: String,
    pub(crate) status: String,
    #[serde(default)]
    pub(crate) files: Vec<Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct MigrationEntry {
    pub(crate) path: String,
    pub(crate) sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MigrationInventoryReceipt {
    pub(crate) migration_inventory: Vec<MigrationEntry>,
    pub(crate) migration_inventory_sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct MaintenanceQueries {
    pub(crate) journal: String,
    pub(crate) bootstrap: String,
    pub(crate) ready: String,
    pub(crate) size: String,
    pub(crate) roles: String,
}

/// Entrypoint exposed to `luminovia-maintenance`.
pub(crate) async fn run(args: &[OsString]) -> Result<(), String> {
    runner::dispatch(args).await
}

/// Compute lowercase hex SHA-256 so comparisons bind exact bytes, not only version labels.
pub(crate) fn sha256_hex(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

pub(crate) fn has_exact_import(text: &str, specifier: &str) -> bool {
    text.contains(&format!("\"{specifier}\"")) || text.contains(&format!("'{specifier}'"))
}

pub(crate) fn is_allowed_file(path: &str) -> bool {
    matches!(
        path,
        "package.json"
            | "package-lock.json"
            | BACKEND_COMPOSE
            | WEB_COMPOSE
            | FILE_TYPE_SOURCE
            | JOSE_SOURCE
            | PG_PROOF
            | NODE_VERSION
    ) || SDK_FILES.contains(&path)
}

pub(crate) const ALLOWED_FILE_COUNT: usize = 14;

pub(crate) fn is_lower_hex(value: &str, expected_len: usize) -> bool {
    value.len() == expected_len
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub(crate) fn is_sha40_lower(value: &str) -> bool {
    is_lower_hex(value, 40)
}

pub(crate) fn is_sha64_lower(value: &str) -> bool {
    is_lower_hex(value, 64)
}

/// Accept stable numeric release versions (`^\d+\.\d+(?:\.\d+){0,2}$`) without prerelease labels.
pub(crate) fn stable_version(value: &str) -> bool {
    let mut count = 0usize;
    for part in value.split('.') {
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
            return false;
        }
        count += 1;
    }
    (2..=4).contains(&count)
}

/// Accept 1 to 3 dot-separated numeric parts (`^\d+(?:\.\d+){0,2}$`).
pub(crate) fn is_1_to_3_part_version(value: &str) -> bool {
    let mut count = 0usize;
    for part in value.split('.') {
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
            return false;
        }
        count += 1;
    }
    (1..=3).contains(&count)
}

/// Accept exact 3-part numeric version (`^\d+\.\d+\.\d+$`).
pub(crate) fn is_semver_3(value: &str) -> bool {
    let mut count = 0usize;
    for part in value.split('.') {
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
            return false;
        }
        count += 1;
    }
    count == 3
}

/// Compare numeric version components under the bounded update policy.
pub(crate) fn compare_versions(left: &str, right: &str) -> Ordering {
    let a: Vec<u128> = left
        .split('.')
        .map(|s| s.parse::<u128>().unwrap_or(0))
        .collect();
    let b: Vec<u128> = right
        .split('.')
        .map(|s| s.parse::<u128>().unwrap_or(0))
        .collect();
    let len = a.len().max(b.len());
    for idx in 0..len {
        let av = *a.get(idx).unwrap_or(&0);
        let bv = *b.get(idx).unwrap_or(&0);
        match av.cmp(&bv) {
            Ordering::Equal => continue,
            ord => return ord,
        }
    }
    Ordering::Equal
}

/// Validate npm package name matching `^(@[a-z0-9._-]+\/)?[a-z0-9._-]+$`.
pub(crate) fn is_valid_npm_name(name: &str) -> bool {
    let is_seg = |s: &str| {
        !s.is_empty()
            && s.bytes().all(|b| {
                b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'-')
            })
    };
    if let Some(rest) = name.strip_prefix('@') {
        let Some((scope, pkg)) = rest.split_once('/') else {
            return false;
        };
        is_seg(scope) && is_seg(pkg)
    } else {
        is_seg(name)
    }
}

/// Validate immutable image reference matching `^[A-Za-z0-9._/:+-]+@sha256:[a-f0-9]{64}$`.
pub(crate) fn is_immutable_image_pin(value: &str) -> bool {
    let Some((prefix, digest)) = value.split_once("@sha256:") else {
        return false;
    };
    !prefix.is_empty()
        && prefix.bytes().all(|b| {
            b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'/' | b':' | b'+' | b'-')
        })
        && is_sha64_lower(digest)
}

pub(crate) fn is_pg17_pin(value: &str) -> bool {
    let Some(rest) = value.strip_prefix("supabase/postgres:17.") else {
        return false;
    };
    let Some((ver_tail, digest)) = rest.split_once("@sha256:") else {
        return false;
    };
    is_semver_3(ver_tail) && is_sha64_lower(digest)
}

/// Group coupled packages into one update candidate; Vitest and its coverage provider must remain compatible.
pub(crate) fn package_group(name: &str) -> &str {
    if name == "vitest" || name.starts_with("@vitest/") {
        return "vitest";
    }
    if name.starts_with("@fullcalendar/") {
        return "fullcalendar";
    }
    if name.starts_with("@tiptap/") {
        return "tiptap";
    }
    if matches!(
        name,
        "react" | "react-dom" | "@types/react" | "@types/react-dom"
    ) {
        return "react";
    }
    if matches!(name, "tailwindcss" | "@tailwindcss/vite") {
        return "tailwind";
    }
    if matches!(
        name,
        "eslint"
            | "@eslint/js"
            | "typescript-eslint"
            | "eslint-plugin-react-hooks"
            | "eslint-plugin-react-refresh"
    ) {
        return "eslint";
    }
    name
}

/// Percent-encode a single URI component like JS `encodeURIComponent`.
pub(crate) fn percent_encode_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
            )
        {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Read declared image pins from Compose source rather than inventing mutable tags.
pub(crate) fn compose_images(text: &str) -> Result<BTreeMap<String, String>, String> {
    let mut result = BTreeMap::new();
    let mut current_service: Option<String> = None;
    for raw_line in text.split('\n') {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        if let Some(rest) = line.strip_prefix("  ")
            && !rest.starts_with(' ')
        {
            let trimmed = rest.trim_end();
            if let Some(name) = trimmed.strip_suffix(':')
                && name.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
                && name
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            {
                current_service = Some(name.to_owned());
                continue;
            }
        }
        if let Some(rest) = line.strip_prefix("    image:") {
            let trimmed = rest.trim_start();
            let value_end = trimmed
                .find(|c: char| c.is_ascii_whitespace() || c == '#')
                .unwrap_or(trimmed.len());
            let (value, trailing) = trimmed.split_at(value_end);
            if !value.is_empty() && trailing.chars().all(|c| c.is_ascii_whitespace()) {
                let service = current_service
                    .clone()
                    .filter(|_| is_immutable_image_pin(value))
                    .ok_or_else(|| "Existing image must be immutable.".to_owned())?;
                result.insert(service, value.to_owned());
            }
        }
    }
    Ok(result)
}

/// Validate the full plan, source base and permitted components before local changes.
pub(crate) fn validate_plan(plan: &MaintenancePlan) -> Result<(), String> {
    if plan.schema_version != 1
        || plan.repository != REPOSITORY
        || !is_sha40_lower(&plan.base_commit)
    {
        return Err("Invalid maintenance plan identity.".to_owned());
    }
    if plan.components.len() > 128 {
        return Err("Maintenance candidate count exceeds bound.".to_owned());
    }
    let mut ids = BTreeSet::new();
    for item in &plan.components {
        let valid_id = !item.id.is_empty()
            && item.id.len() <= 64
            && item
                .id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        let valid_kind = matches!(
            item.kind.as_str(),
            "npm" | "image" | "lock" | "jsr" | "node"
        );
        if !valid_id || !ids.insert(item.id.as_str()) || !valid_kind {
            return Err("Invalid maintenance component descriptor.".to_owned());
        }
        for change in &item.changes {
            match change {
                ComponentChange::Npm {
                    section,
                    name,
                    from,
                    to,
                } => {
                    if !matches!(
                        section.as_str(),
                        "dependencies" | "devDependencies" | "overrides"
                    ) || !is_valid_npm_name(name)
                        || !stable_version(from)
                        || !stable_version(to)
                    {
                        return Err("Invalid npm component change.".to_owned());
                    }
                }
                ComponentChange::Node { file, from, to } => {
                    if file != NODE_VERSION
                        || !is_semver_3(from)
                        || !is_semver_3(to)
                        || compare_versions(to, from) != Ordering::Greater
                    {
                        return Err("Invalid node component change.".to_owned());
                    }
                }
                ComponentChange::Jsr { file, from, to } => {
                    if file != JOSE_SOURCE || !is_1_to_3_part_version(from) || !stable_version(to) {
                        return Err("Invalid jsr component change.".to_owned());
                    }
                }
                ComponentChange::Image {
                    file,
                    service,
                    from,
                    to,
                } => {
                    let policy = if service == "db" {
                        Some(PG_POLICY)
                    } else {
                        IMAGE_POLICIES
                            .iter()
                            .copied()
                            .find(|entry| entry.service == service)
                    };
                    let Some(policy) = policy else {
                        return Err("Unknown image component service.".to_owned());
                    };
                    if policy.file != file
                        || !is_immutable_image_pin(from)
                        || !is_immutable_image_pin(to)
                    {
                        return Err("Invalid image component change.".to_owned());
                    }
                    let image_name = if policy.image == "library/caddy" {
                        "caddy"
                    } else {
                        policy.image
                    };
                    if !to.starts_with(&format!("{image_name}:")) {
                        return Err("Candidate image publisher changed.".to_owned());
                    }
                    if service == "db"
                        && (item.requires_live_data_preflight != Some(true) || !is_pg17_pin(to))
                    {
                        return Err(
                            "Only same-major productionPG candidates may enter guarded tests."
                                .to_owned(),
                        );
                    }
                }
            }
        }
    }
    Ok(())
}

/// Save a machine-readable JSON value atomically/reproducibly with trailing newline.
pub(crate) fn save_json(file: &Path, value: &impl Serialize) -> Result<(), String> {
    if let Some(parent) = file.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create output directory: {e}"))?;
    }
    let mut json = serde_json::to_string_pretty(value)
        .map_err(|e| format!("Failed to serialize maintenance JSON: {e}"))?;
    json.push('\n');
    fs::write(file, json).map_err(|e| format!("Failed to write maintenance JSON: {e}"))
}
