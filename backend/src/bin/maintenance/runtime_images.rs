//! Offline comparison of three image inventories. No Compose environment,
//! file descriptors for the staged tree, or access to the Docker socket.
#[path = "../common/release_image.rs"]
mod release_image;

use serde::Deserialize;
use std::{
    collections::BTreeMap,
    io::{self, Read},
};

type Inventory = Vec<(String, String)>;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Facts {
    declared: Inventory,
    candidate: Inventory,
    installed: Inventory,
    reviewed: bool,
    removal_accounts: bool,
}

pub(crate) fn run() -> Result<(), &'static str> {
    const MAX: u64 = 1024 * 1024;
    const INVALID: &str = "invalid_runtime_image_inventory";
    let mut bytes = Vec::new();
    io::stdin()
        .lock()
        .take(MAX + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| INVALID)?;
    if bytes.len() as u64 > MAX {
        return Err(INVALID);
    }
    let facts: Facts = serde_json::from_slice(&bytes).map_err(|_| INVALID)?;
    let (changed, database, services) = plan(facts)?;
    println!(
        "runtime-images-v1 {} {} {}",
        u8::from(changed),
        u8::from(database),
        services.join(",")
    );
    Ok(())
}

fn map(rows: Inventory) -> Result<BTreeMap<String, String>, &'static str> {
    if rows.is_empty() || rows.len() > 4096 {
        return Err("invalid_image_inventory");
    }
    let mut result = BTreeMap::new();
    for (service, image) in rows {
        if !service
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_lowercase)
            || !service
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        {
            return Err("invalid_image_inventory");
        }
        if !release_image::is_image(&image) || result.insert(service, image).is_some() {
            return Err("runtime_images_must_be_immutable");
        }
    }
    Ok(result)
}

fn plan(facts: Facts) -> Result<(bool, bool, Vec<String>), &'static str> {
    let Facts {
        declared,
        candidate,
        installed,
        reviewed,
        removal_accounts,
    } = facts;
    let mut declared = map(declared)?;
    let candidate = map(candidate)?;
    let installed = map(installed)?;
    if removal_accounts {
        if declared.contains_key("removal-auth") {
            return Err("runtime_image_manifest_mismatch");
        }
        let runtime = declared
            .get("mail-relay")
            .or_else(|| declared.get("api-gw"))
            .cloned()
            .ok_or("runtime_image_manifest_mismatch")?;
        declared.insert("removal-auth".to_owned(), runtime);
    }
    if candidate.contains_key("clamav") {
        return Err("retired_runtime_service");
    }
    if candidate != declared {
        return Err("runtime_image_manifest_mismatch");
    }
    let database = candidate.get("db").map(String::as_str).unwrap_or("");
    // map() has already verified the full digest and tag syntax.
    let valid_database = database
        .strip_prefix("supabase/postgres:17.")
        .and_then(|rest| rest.split_once("@sha256:"))
        .is_some_and(|(tag, _)| !tag.is_empty());
    if !valid_database {
        return Err("postgres_major_requires_manual_migration");
    }
    let changed = candidate != installed;
    let mut changed_services = candidate
        .iter()
        .filter_map(|(service, image)| {
            (installed.get(service) != Some(image)).then_some(service.clone())
        })
        .collect::<Vec<_>>();
    // Removed services also require full reconciliation, including a
    // handoff from the functions container to the native gateway.
    changed_services.extend(
        installed
            .keys()
            .filter(|k| !candidate.contains_key(*k))
            .cloned(),
    );
    changed_services.sort_unstable();
    if changed && !reviewed {
        return Err("runtime_change_requires_reviewed_bundle");
    }
    Ok((
        changed,
        candidate.get("db") != installed.get("db"),
        changed_services,
    ))
}
