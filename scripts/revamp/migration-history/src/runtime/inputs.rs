//! One inventory for the checkout packager and the isolated release verifier.
//! Only known destinations are emitted. The archive writer rechecks each file.
use super::{
    native_inputs::{BOOTSTRAP, LEGACY_RESET, MIXED_ONLY},
    release_paths,
};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    io::{self, Read},
};

const DATABASE: &str = "deploy/hostinger/supabase/upstream/volumes/db/";
const ENVOY: &str = "deploy/hostinger/supabase/upstream/volumes/api/envoy";
const REQUIRED_FILES: &[&str] = &[
    "deploy/hostinger/Caddyfile",
    "deploy/hostinger/compose.yml",
    "deploy/hostinger/instance.json",
    "deploy/hostinger/selfhost/compose.yml",
    "deploy/hostinger/selfhost/compose.native.yml",
    "deploy/hostinger/selfhost/postgres-upgrade-provenance.json",
    "deploy/hostinger/supabase/images.lock.json",
    "deploy/hostinger/supabase/upstream-provenance.json",
    "deploy/hostinger/supabase/UPSTREAM_LICENSE",
    "deploy/hostinger/updates/updater.py",
    "deploy/hostinger/updates/luminovia-update.service",
    "deploy/hostinger/updates/luminovia-update.timer",
    "deploy/hostinger/maintenance/pg_preflight.py",
    "deploy/hostinger/maintenance/atomic_recovery.py",
    "deploy/hostinger/maintenance/configure-os-daily.sh",
    "deploy/hostinger/backups/complete_backup.py",
    "deploy/hostinger/backups/extension-recovery.json",
];
const OPTIONAL_FILES: &[&str] = &[
    "deploy/hostinger/selfhost/postgres-candidate-proof.json",
    "deploy/hostinger/backups/luminovia-complete-backup.service",
    "deploy/hostinger/backups/luminovia-complete-backup.timer",
    "deploy/hostinger/maintenance/deployment_monitor.py",
    "deploy/hostinger/maintenance/luminovia-deployment-monitor.service",
    "deploy/hostinger/maintenance/luminovia-deployment-monitor.timer",
];
const LEGACY_RUNTIME_INPUTS: &[&str] = &[
    "scripts/mail-relay.py",
    "deploy/hostinger/supabase/upstream/volumes/functions/deno.jsonc",
];

fn invalid() -> io::Error {
    io::Error::other("invalid release input inventory")
}

fn bootstrap(profile: &str, entries: Vec<(String, u64)>) -> io::Result<Vec<String>> {
    let standalone = match profile {
        "5" => true,
        "mixed" => false,
        _ => return Err(invalid()),
    };
    let mut found = BTreeSet::new();
    for (path, size) in &entries {
        let name = path.strip_prefix(DATABASE).ok_or_else(invalid)?;
        if !found.insert(name) || *size > 64 * 1024 * 1024 {
            return Err(invalid());
        }
        // Some old checkouts contain an empty upstream seed. It was never mounted.
        if !(name == "init/data.sql" && *size == 0
            || BOOTSTRAP.iter().any(|(file, _)| *file == name))
        {
            return Err(invalid());
        }
    }
    BOOTSTRAP
        .iter()
        .filter(|(file, _)| !standalone || !MIXED_ONLY.contains(file))
        .map(|(file, _)| {
            if !found.contains(file) {
                return Err(invalid());
            }
            Ok(format!("{DATABASE}{file}"))
        })
        .collect()
}

fn runtime(profile: &str) -> io::Result<Value> {
    let native = match profile {
        "native" => true,
        "mixed" | "storage-edge" => false,
        _ => return Err(invalid()),
    };
    let mut files = Vec::new();
    let mut seen = BTreeSet::new();
    let mut add = |file: &str, source: &str, optional: bool| -> io::Result<()> {
        if !release_paths::allowed::<true>(file)
            || !release_paths::allowed::<true>(source)
            || !seen.insert(file.to_owned())
        {
            return Err(invalid());
        }
        files.push(json!([file, source, optional]));
        Ok(())
    };
    if native {
        for name in ["docker-entrypoint.sh", "envoy.yaml"] {
            let path = format!("{ENVOY}/{name}");
            add(&path, &path, false)?;
        }
    }
    for &path in REQUIRED_FILES {
        add(path, path, false)?;
    }
    if !native {
        for &path in LEGACY_RUNTIME_INPUTS {
            add(path, path, false)?;
        }
    }
    for &path in OPTIONAL_FILES {
        // Preserve the installed systemd paths, including the thin launcher
        // used by hosts whose service definition predates the native monitor.
        let source = match (native, path) {
            (true, "deploy/hostinger/maintenance/deployment_monitor.py") => {
                Some("deploy/hostinger/maintenance/native-monitor-launcher.py")
            }
            (true, "deploy/hostinger/maintenance/luminovia-deployment-monitor.service") => {
                Some("deploy/hostinger/maintenance/luminovia-deployment-monitor-native.service")
            }
            (true, "deploy/hostinger/maintenance/luminovia-deployment-monitor.timer") => Some(path),
            _ => None,
        };
        add(path, source.unwrap_or(path), source.is_none())?;
    }
    if profile == "mixed" {
        for &path in LEGACY_RESET {
            add(path, path, true)?;
        }
    }
    Ok(json!({"gateway":(!native).then_some(ENVOY),"files":files}))
}

pub(crate) fn run(profile: &str, database: bool) -> io::Result<()> {
    let result = if database {
        const LIMIT: u64 = 16 * 1024;
        let mut bytes = Vec::new();
        io::stdin().lock().take(LIMIT + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > LIMIT {
            return Err(invalid());
        }
        json!(bootstrap(profile, serde_json::from_slice(&bytes)?)?)
    } else {
        runtime(profile)?
    };
    serde_json::to_writer(io::stdout().lock(), &result)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_standalone_omits_optional_database_services() {
        let all: Vec<_> = BOOTSTRAP
            .iter()
            .map(|(n, _)| (format!("{DATABASE}{n}"), 42))
            .collect();
        for profile in ["mixed", "5"] {
            let expected = bootstrap(profile, all.clone()).unwrap();
            assert_eq!(expected.len(), if profile == "5" { 4 } else { 7 });
            for i in 0..all.len() {
                let mut missing = all.clone();
                let (name, _) = missing.remove(i);
                assert_eq!(
                    bootstrap(profile, missing).is_err(),
                    expected.contains(&name)
                );
            }
            for (name, size, allowed) in [
                ("init/data.sql", 0, true),
                ("init/data.sql", 1, false),
                ("roles.sql", 0, false),
                ("unexpected.sql", 0, false),
                ("../jwt.sql", 0, false),
            ] {
                let mut entries = all.clone();
                entries.push((format!("{DATABASE}{name}"), size));
                let result = bootstrap(profile, entries);
                if allowed {
                    assert_eq!(result.unwrap(), expected)
                } else {
                    assert!(result.is_err())
                }
            }
        }
        assert!(bootstrap("6", all).is_err());
    }
    #[test]
    fn runtime_profiles_separate_edge_reset_and_native_monitor() {
        for profile in ["mixed", "storage-edge", "native"] {
            let plan = runtime(profile).unwrap();
            let files = plan["files"].as_array().unwrap();
            let native = profile == "native";
            assert_eq!(plan["gateway"].is_null(), native);
            for &path in LEGACY_RESET {
                assert_eq!(files.iter().any(|r| r[0] == path), profile == "mixed");
            }
            for &path in LEGACY_RUNTIME_INPUTS {
                assert_eq!(files.iter().any(|r| r[0] == path), !native);
            }
            let monitor = files
                .iter()
                .find(|r| r[0] == "deploy/hostinger/maintenance/deployment_monitor.py")
                .unwrap();
            assert_eq!(monitor[2], !native);
            assert_eq!(
                monitor[1]
                    .as_str()
                    .unwrap()
                    .ends_with("native-monitor-launcher.py"),
                native
            );
        }
        assert!(runtime("unknown").is_err());
    }
}
