//! Offline activation decision. The host checks paths and hashes under its
//! maintenance lock. This process gets no file descriptors for the installation.
#[path = "../common/native_inputs.rs"]
mod native_inputs;
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    io::{self, Read},
};

const LIMIT: usize = 4096;
const MAX_INPUT: u64 = 10 * 1024 * 1024;
const CONTROLLER: &str = "deploy/hostinger/updates/updater.py";
const WEB: &str = "deploy/hostinger/Caddyfile";
const INVALID: &str = "invalid release activation facts";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Facts {
    // Includes the controller, excludes the website and retired adapters.
    files: Vec<(String, bool)>,
    previous: Vec<String>,
    recovering: bool,
    images_changed: bool,
    site_installed: bool,
}

fn path_ok(path: &str) -> bool {
    (path == "scripts/mail-relay.py"
        || [
            "supabase/functions/",
            "supabase/migrations/",
            "deploy/hostinger/",
        ]
        .iter()
        .any(|prefix| path.starts_with(prefix)))
        && path.encode_utf16().count() <= 250
        && !path.contains(['\\', '\0'])
        && path.split('/').all(|part| {
            !matches!(
                part,
                "" | "." | ".." | "private" | ".local" | ".git" | "node_modules"
            ) && (!part.starts_with(".env") || part == ".env.example")
        })
}

pub(crate) fn run() -> Result<(), &'static str> {
    let mut input = Vec::new();
    io::stdin()
        .lock()
        .take(MAX_INPUT + 1)
        .read_to_end(&mut input)
        .map_err(|_| INVALID)?;
    if input.len() as u64 > MAX_INPUT {
        return Err(INVALID);
    }
    let facts: Facts = serde_json::from_slice(&input).map_err(|_| INVALID)?;
    if facts.files.is_empty() || facts.files.len() > LIMIT || facts.previous.len() > LIMIT {
        return Err(INVALID);
    }
    let mut files = BTreeMap::new();
    for (name, matches) in facts.files {
        if !path_ok(&name) || files.insert(name, matches).is_some() {
            return Err(INVALID);
        }
    }
    // Current native bundles carry the distribution notices outside the
    // Edge tree. Never impose the new layout on a previous inventory.
    if files
        .keys()
        .any(|name| name.starts_with(native_inputs::NOTICES))
    {
        native_inputs::validate(files.keys().map(String::as_str), None)?;
    }
    let controller = files.remove(CONTROLLER) == Some(false);
    if files.is_empty() {
        return Err(INVALID);
    }
    let mut full = facts.recovering
        || facts.images_changed
        || !facts.site_installed
        || files.values().any(|same| !same);
    let mut recreate = files.get(WEB) == Some(&false);
    // A removal requires full reconciliation even when all remaining bytes match.
    for name in facts.previous {
        if name == CONTROLLER || !path_ok(&name) {
            return Err(INVALID);
        }
        if !files.contains_key(&name) {
            full = true;
            recreate |= name == WEB;
        }
    }
    let mode = if full { "full" } else { "site_controller" };
    println!(
        "activation-v1 {mode} {} {}",
        u8::from(controller),
        u8::from(recreate)
    );
    Ok(())
}
