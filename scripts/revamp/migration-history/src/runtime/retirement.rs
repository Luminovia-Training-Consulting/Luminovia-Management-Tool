//! A storage-only host can temporarily retain Edge ingress and optional
//! delivery workers. Account for the exact inputs before declaring ownership.
#[path = "../../../../../backend/src/bin/common/delivery_inputs.rs"]
mod delivery_inputs;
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

pub(super) fn plan(input: &Value) -> io::Result<Value> {
    let retired: BTreeSet<_> = retired_inputs::HISTORICAL.iter().copied().collect();
    verify_controller(input["controller"].as_str().ok_or_else(invalid)?, &retired)?;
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
    for path in edge_inputs::GROUPS
        .iter()
        .flat_map(|(_, group)| group.iter().copied())
        .chain(retired_inputs::ASSETS.iter().copied())
        .chain(PDF_NOTICES.iter().copied())
        .chain([
            "scripts/mail-relay.py",
            "deploy/hostinger/selfhost/compose.yml",
        ])
    {
        if !retired.contains(path) && !paths.remove(path) {
            return Err(io::Error::other(format!(
                "missing transitional input: {path}"
            )));
        }
    }
    let workers = delivery_inputs::DELIVERY
        .iter()
        .find(|(name, _)| *name == "delivery")
        .ok_or_else(invalid)?
        .1;
    for &path in workers {
        if paths.remove(path) == delivery {
            return Err(io::Error::other("inconsistent delivery worker inventory"));
        }
    }
    super::owners::storage_paths(paths.into_iter())?;
    let owners = super::owners::declarations(if delivery { 2 } else { 1 })?;
    Ok(json!({"omit":omit,"owners":owners}))
}
