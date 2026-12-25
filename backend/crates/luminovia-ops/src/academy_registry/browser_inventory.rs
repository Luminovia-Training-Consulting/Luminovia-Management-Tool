use serde_json::Value;

pub(super) const FIXED: &[&str] = &[
    "api/openapi.json",
    "api/browser-sbom.cdx.json",
    "api/dependency-licenses.txt",
    "api/workflows.json",
    "api/client.ts",
    "api/client.py",
    "brand/academy-logo.png",
    "brand/space-grotesk-OFL.txt",
    "brand/space-grotesk-latin-wght-normal.woff2",
    "icons/apple-touch-icon.png",
    "icons/icon-192.png",
    "icons/icon-512.png",
    "icons/maskable-512.png",
    "index.html",
    "manifest.webmanifest",
    "push-sw.js",
    "sw.js",
    "theme.js",
];

use super::canonical_sha256;
use serde::{Deserialize, Serialize};

// Field order is part of the reproducible browser package format.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Manifest {
    version: u8,
    kind: String,
    source_revision: String,
    package_lock_sha256: String,
    edition: String,
    installation_id: String,
    customer_ready: bool,
    name: String,
    short_name: String,
    default_language: String,
    theme_color: String,
    backend: String,
    archive: Archive,
    files: Vec<Entry>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Archive {
    name: String,
    sha256: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Entry {
    pub(super) path: String,
    pub(super) sha256: String,
    pub(super) bytes: u64,
}

pub(super) fn plan(input: &Value) -> Option<Value> {
    let m: Manifest = serde_json::from_str(input["wire"].as_str()?).ok()?;
    let colour = m.theme_color.strip_prefix('#')?;
    if m.version != 1
        || m.kind != "customer-academy-browser"
        || m.customer_ready
        || m.source_revision.len() != 40
        || !m
            .source_revision
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        || !canonical_sha256(&m.package_lock_sha256)
        || !matches!(
            m.edition.as_str(),
            "customer-self-hosted" | "customer-managed"
        )
        || !super::installation(&m.installation_id.to_ascii_lowercase())
        || !(1..=72).contains(&m.name.encode_utf16().count())
        || !(1..=20).contains(&m.short_name.encode_utf16().count())
        || !matches!(m.default_language.as_str(), "de" | "en")
        || colour.len() != 6
        || !colour.bytes().all(|b| b.is_ascii_hexdigit())
        || reqwest::Url::parse(&m.backend).is_err()
        || m.archive.name != "academy-browser.zip"
        || !canonical_sha256(&m.archive.sha256)
        || !valid(&m.files)
    {
        return None;
    }
    Some(serde_json::json!({"wire":serde_json::to_string(&m).ok()?}))
}

pub(super) fn valid(rows: &[Entry]) -> bool {
    bounded(rows) && rows.iter().all(|row| approved(&row.path))
}

// Before packaging, the standalone SBOM check can refer to intermediate
// names. It has no archive output and never resolves a path on the host.
pub(super) fn bounded(rows: &[Entry]) -> bool {
    if rows.is_empty() || rows.len() > 1024 {
        return false;
    }
    let mut total = 0u64;
    let mut previous: Option<&str> = None;
    let mut folded = std::collections::HashSet::with_capacity(rows.len());
    for row in rows {
        let path = row.path.as_str();
        if !(1..=16 * 1024 * 1024).contains(&row.bytes)
            || !canonical_sha256(&row.sha256)
            || path.is_empty()
            || path.len() > 1024
            || previous.is_some_and(|p| p >= path)
            || !folded.insert(path.to_ascii_lowercase())
        {
            return false;
        }
        total += row.bytes;
        if total > 64 * 1024 * 1024 {
            return false;
        }
        previous = Some(path);
    }
    true
}

pub(super) fn approved(path: &str) -> bool {
    if FIXED.contains(&path) {
        return true;
    }
    if let Some(name) = path
        .strip_prefix("workbox-")
        .and_then(|s| s.strip_suffix(".js"))
    {
        return name.len() == 8
            && name
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    }
    let Some(rest) = path.strip_prefix("assets/") else {
        return false;
    };
    let Some((stem, ext)) = rest.rsplit_once('.') else {
        return false;
    };
    if !matches!(ext, "js" | "css" | "woff2") || !stem.is_ascii() {
        return false;
    }
    if ext == "js"
        && let Some(hex) = stem.strip_prefix("runtime-config-")
    {
        return hex.len() == 12
            && hex
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    }
    if ext == "js" && stem.len() == 8 {
        return stem
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    }
    if !(10..=128).contains(&stem.len()) {
        return false;
    }
    let (name, tail) = stem.split_at(stem.len() - 9);
    let hash = match (ext, tail.as_bytes().first()) {
        ("js" | "css", Some(b'-')) | ("css" | "woff2", Some(b'.')) => &tail[1..],
        _ => return false,
    };
    !name.is_empty()
        && name.len() <= 119
        && name.as_bytes()[0].is_ascii_alphanumeric()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        && hash.len() == 8
        && hash
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}
