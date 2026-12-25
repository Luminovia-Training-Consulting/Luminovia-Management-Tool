//! Only attest native ownership after checking the actual non-browser inputs.
//! The compiled executables and rendered Compose file are staged separately.
use serde_json::{Value, json};
use std::io;

// Pin the embedded font and the complete distribution licence independently
// of the release commit. The builder hashes the isolated Cargo inputs.
const FONT: &str = "6038a160b491e121c1f12c7bccb4a9c8730296e3adc1086a059404ed84b7451c";
const LICENSE: &str = "7a083b136e64d064794c3419751e5c7dd10d2f64c108fe5ba161eae5e5958a93";

pub(crate) use super::inputs;
#[path = "../../../../../backend/crates/luminovia-domain/src/native_inputs.rs"]
pub(super) mod native_inputs;
#[path = "../../../../../backend/crates/luminovia-domain/src/release_paths.rs"]
pub(super) mod release_paths;
use native_inputs::{BOOTSTRAP, MIXED_ONLY};
const PLAN_PATH: &str = "deploy/hostinger/backups/database-queries.json";
const CATALOGUE_HASH: &str = "504bfdedcc30464ade763cb6e68768cdb36237bec30ccd08df810b806551f87f";

pub(super) fn retired_bootstrap_pin(path: &str) -> Option<&'static str> {
    let file = path.strip_prefix("deploy/hostinger/supabase/upstream/volumes/db/")?;
    if !MIXED_ONLY.contains(&file) {
        return None;
    }
    BOOTSTRAP
        .iter()
        .find_map(|&(name, pin)| (name == file).then_some(pin))
}

pub(super) fn delivery_workers() -> Option<&'static [&'static str]> {
    native_inputs::DELIVERY_GROUPS
        .iter()
        .find_map(|&(group, paths)| (group == "delivery").then_some(paths))
}

// Use the very same Git inputs as the installed verifier. The surrounding
// packager supplies only the base Compose text and the static path inventory.
const RELAY: &str =
    include_str!("../../../../../backend/crates/luminovia-ops/src/maintenance/native-relay.yml");
const HEALTH: &str =
    include_str!("../../../../../backend/crates/luminovia-ops/src/maintenance/native-health.yml");
const GATEWAY: &str =
    include_str!("../../../../../backend/crates/luminovia-ops/src/maintenance/native-gateway.yml");
const MAIL: &str = include_str!(
    "../../../../../backend/crates/luminovia-ops/src/maintenance/native-mail-admin.yml"
);
const FONT_BYTES: &[u8] = include_bytes!("../../../../../backend/src/assets/DejaVuSans.ttf");
const LICENCE_TEXT: &str = include_str!("../../../../../backend/src/assets/LICENSE-DejaVu.txt");
const NOTICE: &str = include_str!("../../../../../backend/src/assets/README.md");

pub(super) fn render(
    input: &serde_json::Map<String, Value>,
    profile: &std::ffi::OsStr,
) -> io::Result<(String, std::collections::BTreeMap<String, &'static str>)> {
    let invalid = || io::Error::other("unexpected backend input in native package");
    if ["pdfFontSha256", "pdfLicenseSha256", "fragments"]
        .iter()
        .any(|key| input.contains_key(*key))
    {
        return Err(invalid());
    }
    if migration_history::sha256(FONT_BYTES) != FONT
        || migration_history::sha256(LICENCE_TEXT.as_bytes()) != LICENSE
        || NOTICE.trim().is_empty()
    {
        return Err(io::Error::other("unreviewed native PDF font or licence"));
    }
    let source = input
        .get("backend")
        .and_then(Value::as_str)
        .ok_or_else(invalid)?;
    let mut fragments = vec![source.to_owned(), RELAY.to_owned()];
    let standalone = profile == "5";
    let mut files = std::collections::BTreeMap::from([
        (
            format!("{}LICENSE-DejaVu.txt", native_inputs::NOTICES),
            LICENCE_TEXT,
        ),
        (format!("{}README.md", native_inputs::NOTICES), NOTICE),
    ]);
    if standalone {
        fragments.push(HEALTH.to_owned());
        files.insert(
            "deploy/hostinger/selfhost/compose.native.yml".into(),
            GATEWAY,
        );
        files.insert(
            "deploy/hostinger/finance/native-mail-admin.yml".into(),
            MAIL,
        );
    }
    let paths = input
        .get("paths")
        .and_then(Value::as_array)
        .ok_or_else(invalid)?;
    if !paths.iter().any(|value| value.as_str() == Some(PLAN_PATH))
        || paths.iter().any(|value| {
            !value.as_str().is_some_and(|path| {
                release_paths::allowed::<true>(path)
                    && !(standalone
                        && path
                            .rsplit('/')
                            .next()
                            .is_some_and(|file| MIXED_ONLY.contains(&file)))
            })
        })
    {
        return Err(invalid());
    }
    native_inputs::validate(
        paths
            .iter()
            .map(|p| p.as_str().unwrap_or_default())
            .chain(files.keys().map(String::as_str))
            .chain(std::iter::once("deploy/hostinger/selfhost/compose.yml")),
        Some(standalone),
    )
    .map_err(io::Error::other)?;
    Ok((crate::compose::render(profile, &fragments)?, files))
}

pub(crate) fn declarations(schema: u64) -> io::Result<Value> {
    if !matches!(schema, 1 | 2 | 4 | 5) {
        return Err(io::Error::other("unknown release schema"));
    }
    let mut expected = json!({"schemaVersion":schema});
    if schema >= 2 {
        expected["deliveryOwner"] = json!("native-delivery-v1");
    }
    if schema >= 4 {
        expected["functionOwner"] = json!("native-functions-v1");
        expected["relayOwner"] = json!("native-relay-v1");
    }
    if schema == 5 {
        expected["composeOwner"] = json!("native-compose-v1");
    }
    Ok(expected)
}

pub(super) fn database(input: &serde_json::Map<String, Value>, standalone: bool) -> io::Result<()> {
    let invalid = || io::Error::other("missing database file inventory");
    let bootstrap = input
        .get("bootstrap")
        .and_then(Value::as_object)
        .ok_or_else(invalid)?;
    if input.get("catalogueSha256").and_then(Value::as_str) != Some(CATALOGUE_HASH)
        || bootstrap.len() != BOOTSTRAP.len() - if standalone { MIXED_ONLY.len() } else { 0 }
        || BOOTSTRAP
            .iter()
            .filter(|(file, _)| !standalone || !MIXED_ONLY.contains(file))
            .any(|(file, pin)| bootstrap.get(*file).and_then(Value::as_str) != Some(*pin))
    {
        return Err(io::Error::other(
            "unreviewed Supabase initialization scripts",
        ));
    }
    Ok(())
}
pub(super) fn storage_paths<'a>(paths: impl Iterator<Item = &'a str>) -> io::Result<()> {
    let files = native_inputs::inventory(paths, Some(false)).map_err(io::Error::other)?;
    if !files.contains(PLAN_PATH)
        || files
            .into_iter()
            .any(|path| !release_paths::allowed::<true>(path))
    {
        return Err(io::Error::other("unsafe native package path"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn capture_plan_matches_deployment_pin() {
        assert_eq!(
            migration_history::sha256(format!("{}\n", crate::capture_dao::plan()).as_bytes()),
            CATALOGUE_HASH
        );
    }

    #[test]
    fn new_standalone_inventory_requires_exactly_four_pinned_inputs() {
        let pins: serde_json::Map<_, _> = BOOTSTRAP
            .iter()
            .map(|(name, hash)| (name.to_string(), json!(hash)))
            .collect();
        let mut input = json!({"bootstrap":pins,"catalogueSha256":CATALOGUE_HASH});
        let valid =
            |input: &Value, standalone| database(input.as_object().unwrap(), standalone).is_ok();
        assert!(valid(&input, false));
        assert!(!valid(&input, true));
        for name in MIXED_ONLY {
            assert!(!valid(&input, true));
            input["bootstrap"].as_object_mut().unwrap().remove(name);
        }
        assert!(valid(&input, true));
        assert!(!valid(&input, false));
        for file in ["roles.sql", "jwt.sql", "_supabase.sql", "realtime.sql"] {
            let mut changed = input.clone();
            changed["bootstrap"][file] = json!("changed");
            assert!(!valid(&changed, true));
        }
        for file in MIXED_ONLY {
            let mut changed = input.clone();
            changed["bootstrap"][file] = json!("extra");
            assert!(!valid(&changed, true));
        }
    }

    #[test]
    fn native_bundle_accepts_host_tools_but_not_legacy_application_workers() {
        let mut files: Vec<_> = BOOTSTRAP
            .iter()
            .map(|(name, _)| format!("deploy/hostinger/supabase/upstream/volumes/db/{name}"))
            .collect();
        files.extend(
            [
                "deploy/hostinger/backups/database-queries.json",
                "deploy/hostinger/Caddyfile",
                "deploy/hostinger/compose.yml",
                "deploy/hostinger/updates/updater.py",
            ]
            .map(String::from),
        );
        let paths = files.iter().map(String::as_str);
        assert!(storage_paths(paths.clone()).is_ok());
        let six = paths
            .clone()
            .filter(|name| !name.ends_with("/webhooks.sql"));
        assert!(storage_paths(six.clone()).is_err());
        assert!(native_inputs::inventory(six.clone(), Some(true)).is_ok());
        assert!(native_inputs::inventory(six.clone(), None).is_ok());
        assert!(
            native_inputs::inventory(
                six.clone()
                    .chain(["deploy/hostinger/finance/native-compose.yml"]),
                None
            )
            .is_err()
        );
        assert!(
            native_inputs::inventory(six.filter(|name| !name.ends_with("/jwt.sql")), Some(true))
                .is_err()
        );
        for retired in native_inputs::LEGACY_RESET {
            assert!(storage_paths(paths.clone().chain([*retired])).is_err());
        }
        for retired in [
            "supabase/functions/files/index.ts",
            "deploy/hostinger/selfhost/runtime/index.ts",
            "deploy/hostinger/legacy/worker.py",
            "deploy/hostinger/maintenance/deployment_monitor.py",
            "deploy/hostinger/maintenance/pg_preflight.py",
            "deploy/hostinger/legacy/worker.PYC",
            "deploy/hostinger/legacy/worker.mjs",
            "deploy/hostinger/legacy/worker.sql",
            "deploy/hostinger/legacy/.env.example",
            "deploy/hostinger/private/token",
            "deploy/hostinger/build logs",
            "deploy/hostinger/.git/config",
            "deploy/hostinger/supabase/upstream/volumes/functions/deno.jsonc",
        ] {
            assert!(
                storage_paths(paths.clone().chain([retired])).is_err(),
                "{retired}"
            );
        }
    }
}
