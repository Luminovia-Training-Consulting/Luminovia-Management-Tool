//! Offline activation decision. The host checks paths and hashes under its
//! maintenance lock. This process gets no file descriptors for the installation.
use super::{edge_inputs, native_inputs};
#[path = "../common/release_paths.rs"]
mod release_paths;
#[path = "../common/retired_inputs.rs"]
mod retired_inputs;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, Read},
};

const LIMIT: usize = 4096;
const MAX_INPUT: u64 = 10 * 1024 * 1024;
const CONTROLLER: &str = "deploy/hostinger/rust/luminovia-updater";
const WEB: &str = "deploy/hostinger/Caddyfile";
const INVALID: &str = "invalid release activation facts";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Facts {
    // Includes the controller, excludes the website and retired adapters.
    files: Vec<(String, bool)>,
    previous: Vec<String>,
    // The host checks real bytes against its own trusted journal. A pending
    // file is never part of the installed inventory or a new release input.
    #[serde(default)]
    deferred: Vec<(String, bool)>,
    recovering: bool,
    images_changed: bool,
    site_installed: bool,
}

fn path_ok(path: &str) -> bool {
    !path.starts_with("site/") && release_paths::allowed::<false>(path)
}

fn read() -> Result<Facts, &'static str> {
    let mut input = Vec::new();
    io::stdin()
        .lock()
        .take(MAX_INPUT + 1)
        .read_to_end(&mut input)
        .map_err(|_| INVALID)?;
    if input.len() as u64 > MAX_INPUT {
        return Err(INVALID);
    }
    serde_json::from_slice(&input).map_err(|_| INVALID)
}

fn plan(facts: Facts, inventory: bool) -> Result<(String, BTreeMap<String, bool>), &'static str> {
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
    let mut previous = BTreeSet::new();
    for name in &facts.previous {
        if name == CONTROLLER || !path_ok(name) || (inventory && !previous.insert(name)) {
            return Err(INVALID);
        }
        if !files.contains_key(name) {
            full = true;
            recreate |= name == WEB;
        }
    }
    if facts.deferred.len() > LIMIT || (!inventory && !facts.deferred.is_empty()) {
        return Err(INVALID);
    }
    if !facts.deferred.is_empty() {
        let eligible: BTreeSet<&str> = edge_inputs::GROUPS
            .iter()
            .chain(native_inputs::DELIVERY_GROUPS)
            .flat_map(|(_, paths)| paths.iter().copied())
            .chain(retired_inputs::HISTORICAL.iter().copied())
            .chain(retired_inputs::COMPOSE.iter().copied())
            .collect();
        for (path, matches) in &facts.deferred {
            if !eligible.contains(path.as_str())
                || retired_inputs::ASSETS.contains(&path.as_str())
                || files.contains_key(path)
                || !previous.insert(path)
            {
                return Err(INVALID);
            }
            // Only a restored original warrants downtime for deferred cleanup.
            full |= matches;
        }
    }
    let mode = if full { "full" } else { "site_controller" };
    let plan = format!(
        "activation-v1 {mode} {} {}",
        u8::from(controller),
        u8::from(recreate)
    );
    Ok((plan, files))
}

#[derive(Serialize)]
struct Inventory<'a> {
    delivery: Vec<&'a str>,
    edge: Vec<&'a str>,
    plan: String,
}

fn inventory(plan: String, files: &BTreeMap<String, bool>) -> Inventory<'_> {
    let edge_runtime = edge_inputs::GROUPS
        .iter()
        .find_map(|&(group, paths)| (group == "no_edge").then_some(paths))
        .unwrap_or_default();
    let mut delivery = Vec::new();
    let mut edge = Vec::new();
    for path in files.keys().map(String::as_str) {
        if edge_runtime.contains(&path)
            || (path.starts_with("supabase/functions/")
                && (path.ends_with(".ts")
                    || path == "supabase/functions/course-documents/vendor/pdf-runtime.js"))
        {
            edge.push(path);
        }
        if native_inputs::DELIVERY_GROUPS
            .iter()
            .any(|(_, members)| members.contains(&path))
        {
            delivery.push(path);
        }
    }
    Inventory {
        delivery,
        edge,
        plan,
    }
}

pub(crate) fn run() -> Result<(), &'static str> {
    let (plan, _) = plan(read()?, false)?;
    println!("{plan}");
    Ok(())
}

pub(crate) fn run_with_inventory() -> Result<(), &'static str> {
    let (plan, files) = plan(read()?, true)?;
    serde_json::to_writer(io::stdout().lock(), &inventory(plan, &files)).map_err(|_| INVALID)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(files: &[(&str, bool)], previous: &[&str]) -> Facts {
        Facts {
            files: files
                .iter()
                .map(|(name, same)| ((*name).to_owned(), *same))
                .collect(),
            deferred: Vec::new(),
            previous: previous.iter().map(|name| (*name).to_owned()).collect(),
            recovering: false,
            images_changed: false,
            site_installed: true,
        }
    }

    #[test]
    fn inventory_wire_is_compact_sorted_and_independent_of_match_status() {
        let files = [
            (
                "supabase/functions/course-documents/vendor/pdf-runtime.js",
                true,
            ),
            ("scripts/mail-relay.py", false),
            ("deploy/hostinger/selfhost/runtime/index.ts", true),
            ("supabase/functions/_shared/deno.lock", true),
            ("deploy/hostinger/notification-mail/worker.py", true),
            (
                "supabase/functions/course-documents/vendor/pdf-runtime.d.ts",
                false,
            ),
            (CONTROLLER, false),
            (WEB, true),
        ];
        let (decision, files) = plan(facts(&files, &[WEB]), true).unwrap();
        assert_eq!(
            serde_json::to_string(&inventory(decision, &files)).unwrap(),
            concat!(
                r#"{"delivery":["deploy/hostinger/notification-mail/worker.py","scripts/mail-relay.py"],"#,
                r#""edge":["deploy/hostinger/selfhost/runtime/index.ts","supabase/functions/_shared/deno.lock","supabase/functions/course-documents/vendor/pdf-runtime.d.ts","supabase/functions/course-documents/vendor/pdf-runtime.js"],"#,
                r#""plan":"activation-v1 full 1 0"}"#,
            )
        );
    }

    #[test]
    fn inventory_rejects_duplicate_previous_without_changing_v1() {
        let files = &[(WEB, true)];
        let previous = &[WEB, WEB];
        assert_eq!(plan(facts(files, previous), true).unwrap_err(), INVALID);
        assert_eq!(
            plan(facts(files, previous), false).unwrap().0,
            "activation-v1 site_controller 0 0"
        );
        assert_eq!(
            plan(facts(&[("scripts/mail-relay.py", true)], &[WEB]), true)
                .unwrap()
                .0,
            "activation-v1 full 0 1"
        );
    }
    #[test]
    fn only_restored_reviewed_files_force_reconciliation() {
        let mut state = facts(&[(WEB, true)], &[]);
        let name = retired_inputs::COMPOSE[0];
        state.deferred.push((name.into(), false));
        assert_eq!(
            plan(state, true).unwrap().0,
            "activation-v1 site_controller 0 0"
        );
        for name in [name, retired_inputs::HISTORICAL[0], "scripts/mail-relay.py"] {
            let mut state = facts(&[(WEB, true)], &[]);
            state.deferred.push((name.into(), true));
            assert_eq!(plan(state, true).unwrap().0, "activation-v1 full 0 0");
        }
    }

    #[test]
    fn deferred_files_require_unique_and_separate_ownership() {
        let worker = "scripts/mail-relay.py";
        for names in [
            vec![WEB],
            vec![worker, worker],
            vec!["../secret"],
            vec![retired_inputs::ASSETS[0]],
        ] {
            let mut state = facts(&[(WEB, true)], &[]);
            state.deferred = names.into_iter().map(|name| (name.into(), false)).collect();
            assert!(plan(state, true).is_err());
        }
        let mut state = facts(&[(WEB, true)], &[worker]);
        state.deferred.push((worker.into(), true));
        assert!(plan(state, true).is_err());
        let mut state = facts(&[(worker, true)], &[]);
        state.deferred.push((worker.into(), true));
        assert!(plan(state, true).is_err());
    }
}
