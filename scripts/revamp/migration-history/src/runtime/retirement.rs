//! Read the standalone controller's embedded inventory as data, never Python.
//! Only archive paths present in this build are returned. The installed
//! controller retains historical names for digest-checked cleanup.
use serde_json::{Value, json};
use std::{collections::BTreeSet, io};

fn valid_component(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || matches!(b, b'_' | b'-'))
}

fn allowed(path: &str) -> bool {
    let Some(relative) = path.strip_prefix("supabase/functions/") else {
        return false;
    };
    if matches!(
        relative,
        "course-documents/vendor/pdf-runtime.js" | "course-documents/vendor/pdf-runtime.d.ts"
    ) {
        return true;
    }
    relative.split_once('/').is_some_and(|(family, name)| {
        valid_component(family) && name.strip_suffix(".ts").is_some_and(valid_component)
    })
}

pub(super) fn plan(input: &Value) -> io::Result<Value> {
    let invalid = || io::Error::other("invalid Edge retirement inventory");
    let source = input["controller"].as_str().ok_or_else(invalid)?;
    let mut definitions = source.match_indices("RETIRED_EDGE_MODULES = frozenset(");
    let (start, marker) = definitions.next().ok_or_else(invalid)?;
    if definitions.next().is_some() || !source[..start].ends_with('\n') {
        return Err(invalid());
    }
    let (array, _) = source[start + marker.len()..]
        .split_once(")\n")
        .ok_or_else(invalid)?;
    let entries: Vec<&str> = serde_json::from_str(array)?;
    let mut retired = BTreeSet::new();
    for path in entries {
        if !allowed(path) || !retired.insert(path) {
            return Err(invalid());
        }
    }
    let mut present = BTreeSet::new();
    for item in input["paths"].as_array().ok_or_else(invalid)? {
        let path = item.as_str().ok_or_else(invalid)?;
        if !path.starts_with("supabase/functions/") || !present.insert(path) {
            return Err(invalid());
        }
    }
    // Calendar and recovery are always routed directly. Other entrypoints
    // are still required until the installed gateway switches them over.
    for family in [
        "calendar-feed",
        "human-recovery",
        "accounts",
        "company-integration",
        "course-documents",
        "files",
        "human-login",
        "invite-lecturer",
        "learning-lti",
        "mail-admin",
        "portal-api",
        "website-enquiries",
    ] {
        let name = format!("supabase/functions/{family}/index.ts");
        let direct = matches!(family, "calendar-feed" | "human-recovery");
        if retired.contains(name.as_str()) != direct
            || (!direct && !present.contains(name.as_str()))
        {
            return Err(invalid());
        }
    }
    let omit: Vec<_> = retired.intersection(&present).copied().collect();
    Ok(json!({"omit":omit}))
}
