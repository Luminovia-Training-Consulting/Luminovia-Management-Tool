use std::collections::BTreeSet;

const INVALID: &str = "installation_state_invalid";

/// Validate persisted deferred Edge hashes and return only the reviewed paths.
/// Hash values are checked but never included in the return value or errors.
fn deferred_paths(state: &serde_json::Map<String, Value>) -> Result<BTreeSet<&str>> {
    let Some(value) = state.get("deferredEdgeHashes") else {
        return Ok(BTreeSet::new());
    };
    let hashes = value.as_object().ok_or(INVALID)?;
    if hashes.len() > 4096 {
        return Err(INVALID);
    }
    let mut paths = BTreeSet::new();
    for (path, hash) in hashes {
        if path.starts_with("site/")
            || !luminovia_domain::release_paths::allowed::<false>(path)
            || !hash
                .as_str()
                .is_some_and(|s| luminovia_domain::hex::is_lower_hex(s, 64))
        {
            return Err(INVALID);
        }
        paths.insert(path.as_str());
    }
    Ok(paths)
}

fn catalogue() -> impl Iterator<Item = &'static (&'static str, &'static [&'static str])> {
    super::edge_inputs::GROUPS
        .iter()
        .chain(super::native_inputs::DELIVERY_GROUPS)
        .chain(&[
            ("historical", super::retired_inputs::HISTORICAL),
            ("assets", super::retired_inputs::ASSETS),
            ("compose", super::retired_inputs::COMPOSE),
        ])
}

// A file on disk does not imply a running service. Compare only catalogued
// paths underneath source, never user-supplied names from the journal.
fn residuals(root: &File, state: &serde_json::Map<String, Value>) -> Result<Value> {
    let inventory = state.get("installedRuntimeFiles").and_then(Value::as_array);
    // profile() has checked ordering, types and the ownership markers.
    let recorded: BTreeSet<_> = inventory
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let mut deferred = deferred_paths(state)?;
    if !deferred.is_disjoint(&recorded) {
        return Err("installation_state_invalid");
    }
    let source = open_dir(root, "source", "installation_source_unavailable")?;
    let mut groups = serde_json::Map::new();
    let mut known = BTreeSet::new();
    for &(group, paths) in catalogue() {
        let (mut installed, mut missing, mut retained, mut leftover, mut cleared) = (0, 0, 0, 0, 0);
        let mut unknown = 0;
        let mut checked = 0;
        for &path in paths {
            // Historical removals can also appear in a later handoff group.
            // Attribute these to their owning feature, once.
            if group == "historical" && known.contains(path) {
                continue;
            }
            checked += 1;
            if !known.insert(path) {
                return Err("installation_catalogue_ambiguous");
            }
            let present = residual_present(&source, path)?;
            match (recorded.contains(path), deferred.remove(path), present) {
                (true, _, true) => installed += 1,
                (true, _, false) => missing += 1,
                (false, true, true) => retained += 1,
                (false, true, false) => cleared += 1,
                (false, false, true) if inventory.is_none() => unknown += 1,
                (false, false, true) => leftover += 1,
                _ => {}
            }
        }
        let counts = serde_json::json!({"checked": checked, "recordedPresent":installed,
            "recordedMissing":missing,"deferredPresent":retained,"deferredAbsent":cleared,
            "inventoryUnknownPresent":unknown, "unrecordedPresent":leftover});
        if groups.insert(group.to_owned(), counts).is_some() {
            return Err("installation_catalogue_ambiguous");
        }
    }
    Ok(serde_json::json!({"format":1,"groups":groups,"unknownDeferred":deferred.len()}))
}

#[cfg(test)]
mod residual_catalogue_tests {
    use super::*;

    #[test]
    fn compose_residuals_are_a_disjoint_four_path_group() {
        let groups: Vec<_> = catalogue().copied().collect();
        let compose = groups
            .iter()
            .find_map(|&(group, paths)| (group == "compose").then_some(paths))
            .unwrap();
        assert_eq!(
            compose,
            [
                "deploy/hostinger/finance/native-compose.yml",
                "deploy/hostinger/supabase/upstream/volumes/db/logs.sql",
                "deploy/hostinger/supabase/upstream/volumes/db/pooler.sql",
                "deploy/hostinger/supabase/upstream/volumes/db/webhooks.sql",
            ]
        );
        let other: BTreeSet<_> = groups
            .iter()
            .filter(|(group, _)| *group != "compose")
            .flat_map(|(_, paths)| paths.iter().copied())
            .collect();
        assert!(compose.iter().all(|path| !other.contains(path)));
    }
}
