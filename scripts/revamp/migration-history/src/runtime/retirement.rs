//! A storage-only host can temporarily retain Edge ingress and optional
//! delivery workers. Account for the exact inputs before declaring ownership.
#[path = "../../../../../backend/src/bin/common/edge_inputs.rs"]
mod edge_inputs;
#[path = "../../../../../backend/src/bin/common/retired_inputs.rs"]
mod retired_inputs;
use serde_json::{Value, json};
use std::{collections::BTreeSet, io};

const PDF_NOTICES: &[&str] = &[
    "supabase/functions/course-documents/vendor/licenses/fontkit-LICENSE.txt",
    "supabase/functions/course-documents/vendor/licenses/pako-LICENSE.txt",
    "supabase/functions/course-documents/vendor/licenses/pdf-lib-LICENSE.txt",
    "supabase/functions/course-documents/vendor/licenses/pdf-lib-standard-fonts-LICENSE.txt",
    "supabase/functions/course-documents/vendor/licenses/pdf-lib-upng-LICENSE.txt",
    "supabase/functions/course-documents/vendor/licenses/tslib-LICENSE.txt",
];

fn invalid() -> io::Error {
    io::Error::other("invalid Edge retirement inventory")
}

// The updater may remove only the same historical modules as the Rust
// package planner. Treat its embedded list as data and never execute it.
fn verify_controller(source: &str, retired: &BTreeSet<&str>) -> io::Result<()> {
    let mut definitions = source.match_indices("RETIRED_EDGE_MODULES = frozenset(");
    let (start, marker) = definitions.next().ok_or_else(invalid)?;
    if definitions.next().is_some() || !source[..start].ends_with('\n') {
        return Err(invalid());
    }
    let (array, _) = source[start + marker.len()..]
        .split_once(")\n")
        .ok_or_else(invalid)?;
    let entries: Vec<&str> = serde_json::from_str(array)?;
    if entries.len() != retired.len() || entries.into_iter().collect::<BTreeSet<_>>() != *retired {
        return Err(invalid());
    }
    Ok(())
}

/// Include adapters already retired from mixed packages, such as the
/// calendar feed and the retired recovery endpoint, exactly once.
pub(super) fn function_names() -> BTreeSet<&'static str> {
    edge_inputs::GROUPS
        .iter()
        .flat_map(|(_, paths)| paths.iter())
        .chain(retired_inputs::HISTORICAL)
        .filter_map(|path| {
            path.strip_prefix("supabase/functions/")?
                .strip_suffix("/index.ts")
        })
        .collect()
}

pub(super) fn packaged_inputs() -> impl Iterator<Item = &'static str> {
    edge_inputs::GROUPS
        .iter()
        .flat_map(|(_, group)| group.iter().copied())
        .chain(retired_inputs::ASSETS.iter().copied())
        .chain(PDF_NOTICES.iter().copied())
}

pub(super) fn historical_inputs() -> &'static [&'static str] {
    retired_inputs::HISTORICAL
}

pub(super) fn plan(input: &Value) -> io::Result<Value> {
    let retired: BTreeSet<_> = historical_inputs().iter().copied().collect();
    if let Some(controller) = input.get("controller") {
        verify_controller(controller.as_str().ok_or_else(invalid)?, &retired)?;
    }
    let delivery = input["deliveryOnly"].as_bool().ok_or_else(invalid)?;
    let mut paths = BTreeSet::new();
    for item in input["paths"].as_array().ok_or_else(invalid)? {
        if !paths.insert(item.as_str().ok_or_else(invalid)?) {
            return Err(invalid());
        }
    }
    let mut omit = Vec::new();
    for &path in &retired {
        if paths.remove(path) {
            omit.push(path);
        }
    }
    // Some historical names remain in the host's conditional cleanup
    // groups for older installations. Never require them in a new package.
    for path in packaged_inputs().chain([
        "scripts/mail-relay.py",
        "deploy/hostinger/selfhost/compose.yml",
    ]) {
        if !retired.contains(path) && !paths.remove(path) {
            return Err(io::Error::other(format!(
                "missing transitional input: {path}"
            )));
        }
    }
    let workers = super::owners::delivery_workers().ok_or_else(invalid)?;
    for &path in workers {
        if paths.remove(path) == delivery {
            return Err(io::Error::other("inconsistent delivery worker inventory"));
        }
    }
    // Only the two transitional Edge profiles retain the standalone monitor.
    paths.remove("deploy/hostinger/maintenance/deployment_monitor.py");
    super::owners::storage_paths(paths.into_iter())?;
    let owners = super::owners::declarations(if delivery { 2 } else { 1 })?;
    Ok(json!({"omit":omit,"owners":owners}))
}

/// Check the exact updater bytes that enter the standalone archive. Only
/// recognize the fixed data block, without loading or executing Python.
pub(super) fn verify_native(controller: &str) -> io::Result<()> {
    verify_controller(
        controller,
        &retired_inputs::HISTORICAL.iter().copied().collect(),
    )?;
    let marker = "NATIVE_COMPOSE_RETIREMENTS = {";
    let mut definitions = controller.match_indices(marker);
    let (position, _) = definitions.next().ok_or_else(invalid)?;
    if definitions.next().is_some() || !controller[..position].ends_with('\n') {
        return Err(invalid());
    }
    let (entries, _) = controller[position + marker.len()..]
        .split_once("\n}\n")
        .ok_or_else(invalid)?;
    let mut pending = retired_inputs::COMPOSE
        .iter()
        .copied()
        .collect::<BTreeSet<_>>();
    for line in entries
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with('#'))
    {
        let (path, hash) = line
            .strip_suffix(',')
            .and_then(|s| s.split_once(": "))
            .ok_or_else(invalid)?;
        let path: &str = serde_json::from_str(path)?;
        let hash: &str = serde_json::from_str(hash)?;
        let expected = match path {
            "deploy/hostinger/finance/native-compose.yml" => {
                "c733fa40d88cbfa56b33d2d847d592ac08d57f2ead098750a418bf05e3bcbd9e"
            }
            _ => super::owners::retired_bootstrap_pin(path).ok_or_else(invalid)?,
        };
        if !pending.remove(path) || hash != expected {
            return Err(invalid());
        }
    }
    if !pending.is_empty() {
        return Err(invalid());
    }
    Ok(())
}

#[test]
fn standalone_controller_matches_exact_retirement_inventory() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(3)
        .unwrap();
    let retired_json = serde_json::to_string(&retired_inputs::HISTORICAL).unwrap();
    let mut compose_entries = String::new();
    for path in retired_inputs::COMPOSE {
        let pin = migration_history::sha256(&std::fs::read(root.join(path)).unwrap());
        compose_entries.push_str(&format!("    \"{path}\": \"{pin}\",\n"));
    }
    let controller = format!(
        "# inline controller fixture\n\
         RETIRED_EDGE_MODULES = frozenset({retired_json})\n\
         NATIVE_COMPOSE_RETIREMENTS = {{\n\
         {compose_entries}}}\n"
    );
    verify_native(&controller).unwrap();
    for path in retired_inputs::COMPOSE {
        let pin = migration_history::sha256(&std::fs::read(root.join(path)).unwrap());
        let line = format!("    \"{path}\": \"{pin}\",\n");
        assert!(controller.contains(&line));
        for replacement in [
            String::new(),
            line.repeat(2),
            line.replace(&pin, &"0".repeat(64)),
            line.replace(path, "deploy/hostinger/unknown"),
        ] {
            assert!(verify_native(&controller.replacen(&line, &replacement, 1)).is_err());
        }
    }
    assert!(verify_native(&controller.replace("RETIRED_EDGE_MODULES =", "OTHER =")).is_err());
    assert!(verify_native(&controller.repeat(2)).is_err());
}
