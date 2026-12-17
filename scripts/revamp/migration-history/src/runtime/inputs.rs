//! One inventory for the checkout packager and the isolated release verifier.
//! Only known destinations are emitted. The archive writer rechecks each file.
use super::{
    native_inputs::{BOOTSTRAP, LEGACY_RESET, MIXED_ONLY},
    release_paths,
};
use serde_json::{Value, json};
use std::{collections::BTreeSet, io, path::Path};

const MAIL_DESTINATION: &str = "deploy/hostinger/notification-mail/worker.py";
const MAIL_SOURCE: &str = "scripts/notification-mail-worker.py";
const DATABASE: &str = "deploy/hostinger/supabase/upstream/volumes/db/";
const ENVOY: &str = "deploy/hostinger/supabase/upstream/volumes/api/envoy";
const AUTH_TEMPLATES: &[&str] = &[
    "invite.html",
    "recovery.html",
    "authenticator-enrolled.html",
    "authenticator-unenrolled.html",
];
const TEMPLATE_DEST: &str = "deploy/hostinger/mail-templates/";
const TEMPLATE_SOURCE: &str = "supabase/templates/";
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
    "deploy/hostinger/updates/luminovia-update.service",
    "deploy/hostinger/updates/luminovia-update.timer",
    "deploy/hostinger/maintenance/configure-os-daily.sh",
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
    "deploy/hostinger/updates/updater.py",
    "deploy/hostinger/maintenance/atomic_recovery.py",
    "deploy/hostinger/backups/complete_backup.py",
    "scripts/mail-relay.py",
    "deploy/hostinger/supabase/upstream/volumes/functions/deno.jsonc",
];

fn invalid() -> io::Error {
    io::Error::other("invalid release input inventory")
}

#[path = "bootstrap_files.rs"]
mod bootstrap_files;
#[path = "checkout_dir.rs"]
mod checkout_dir;
#[path = "rust_sources.rs"]
mod rust_sources;
pub(crate) use rust_sources::run as stage_rust;
#[path = "edge_files.rs"]
mod edge_files;

/// The caller receives the bytes whose hashes matched the pinned inventory.
/// No manifest supplied on stdin can substitute for the actual checkout.
pub(crate) fn bootstrap(root: &Path, profile: &str) -> io::Result<()> {
    let standalone = match profile {
        "5" => true,
        "mixed" => false,
        _ => return Err(invalid()),
    };
    let files = bootstrap_files::load(root, standalone)?;
    serde_json::to_writer(io::stdout().lock(), &files)?;
    Ok(())
}

fn runtime(profile: &str) -> io::Result<Value> {
    // Edge ingress and background delivery can be retired independently.
    let (native, bundle_delivery) = match profile {
        "native" => (true, false),
        "storage-edge-native-delivery" => (false, false),
        "mixed" | "storage-edge" => (false, true),
        _ => return Err(invalid()),
    };
    let mut files = Vec::new();
    let mut seen = BTreeSet::new();
    let path_allowed = |p: &str| {
        if native {
            release_paths::allowed::<true>(p)
        } else {
            release_paths::allowed::<false>(p)
        }
    };
    let mut add = |file: &str, source: &str, optional: bool| -> io::Result<()> {
        if !path_allowed(file)
            || !(path_allowed(source)
                || file.strip_prefix(TEMPLATE_DEST).is_some_and(|name| {
                    AUTH_TEMPLATES.contains(&name)
                        && source.strip_prefix(TEMPLATE_SOURCE) == Some(name)
                })
                || (file == MAIL_DESTINATION && source == MAIL_SOURCE))
            || !seen.insert(file.to_owned())
        {
            return Err(invalid());
        }
        files.push(json!([file, source, optional]));
        Ok(())
    };
    for name in ["docker-entrypoint.sh", "envoy.yaml"] {
        let path = format!("{ENVOY}/{name}");
        add(&path, &path, false)?;
    }
    if !native {
        for name in ["cds.yaml", "lds.template.yaml"] {
            let path = format!("{ENVOY}/{name}");
            add(&path, &path, true)?;
        }
    }
    for name in ["cds.yaml", "cds.native.yaml", "lds.template.yaml"] {
        let path = format!("deploy/hostinger/selfhost/envoy/{name}");
        add(&path, &path, false)?;
    }
    for name in AUTH_TEMPLATES {
        add(
            &format!("{TEMPLATE_DEST}{name}"),
            &format!("{TEMPLATE_SOURCE}{name}"),
            false,
        )?;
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
        // Native packages replace the Python unit with the native unit. Keep
        // the Python monitor only in non-native packages; installed historical
        // inventories are checked independently by the runtime owner code.
        if native && path == "deploy/hostinger/maintenance/deployment_monitor.py" {
            continue;
        }
        let source = match (native, path) {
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
    if bundle_delivery {
        // Use the same inventory the verifier checks after packaging. The
        // bundler produces JS and provenance, never copy them from disk.
        for &path in super::delivery_workers().ok_or_else(invalid)? {
            match path {
                MAIL_DESTINATION => add(path, MAIL_SOURCE, false)?,
                p if p.ends_with(".service")
                    || p.ends_with(".timer")
                    || p.ends_with("/worker.env.example") =>
                {
                    add(p, p, false)?
                }
                p if p.ends_with("/worker.mjs") || p.ends_with("/provenance.json") => (),
                _ => return Err(invalid()),
            }
        }
    }
    Ok(json!({"files":files,"bundleDelivery":bundle_delivery}))
}

pub(crate) fn run(profile: &str, root: Option<&Path>) -> io::Result<()> {
    let mut plan = runtime(profile)?;
    if let Some(root) = root {
        let files = plan["files"].as_array_mut().ok_or_else(invalid)?;
        edge_files::append(root, profile, files)?;
    }
    serde_json::to_writer(io::stdout().lock(), &plan)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_standalone_omits_optional_database_services() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../..")
            .canonicalize()
            .unwrap();
        let mixed = bootstrap_files::load(&root, false).unwrap();
        let native = bootstrap_files::load(&root, true).unwrap();
        assert_eq!((mixed.len(), native.len()), (7, 4));
        for &(name, digest) in BOOTSTRAP {
            let path = format!("{DATABASE}{name}");
            assert_eq!(migration_history::sha256(mixed[&path].as_bytes()), digest);
            if MIXED_ONLY.contains(&name) {
                assert!(!native.contains_key(&path));
            } else {
                assert_eq!(native[&path], mixed[&path]);
            }
        }
        assert!(bootstrap(&root, "6").is_err());
    }
    #[test]
    fn runtime_profiles_separate_edge_reset_and_native_monitor() {
        for profile in [
            "mixed",
            "storage-edge",
            "storage-edge-native-delivery",
            "native",
        ] {
            let plan = runtime(profile).unwrap();
            let files = plan["files"].as_array().unwrap();
            let native = profile == "native";
            let legacy_delivery = matches!(profile, "mixed" | "storage-edge");
            assert_eq!(plan["bundleDelivery"], legacy_delivery);
            let worker_files: Vec<_> = files
                .iter()
                .filter(|row| {
                    super::super::delivery_workers()
                        .unwrap()
                        .contains(&row[0].as_str().unwrap())
                })
                .collect();
            assert_eq!(worker_files.len(), if legacy_delivery { 7 } else { 0 });
            for row in worker_files {
                assert_eq!(row[2], false);
                if row[0] == MAIL_DESTINATION {
                    assert_eq!(row[1], MAIL_SOURCE);
                } else {
                    assert_eq!(row[0], row[1]);
                    assert!(!row[0].as_str().unwrap().ends_with(".mjs"));
                }
            }
            for name in ["cds.yaml", "lds.template.yaml"] {
                let path = format!("{ENVOY}/{name}");
                assert_eq!(files.contains(&json!([path, path, true])), !native);
            }
            for name in AUTH_TEMPLATES {
                assert!(files.contains(&json!([
                    format!("{TEMPLATE_DEST}{name}"),
                    format!("{TEMPLATE_SOURCE}{name}"),
                    false
                ])));
            }
            for &path in LEGACY_RESET {
                assert_eq!(files.iter().any(|r| r[0] == path), profile == "mixed");
            }
            for &path in LEGACY_RUNTIME_INPUTS {
                assert_eq!(files.iter().any(|r| r[0] == path), !native);
            }
            let monitor = files
                .iter()
                .find(|r| r[0] == "deploy/hostinger/maintenance/deployment_monitor.py");
            if native {
                assert!(monitor.is_none());
                assert!(files.contains(&json!([
                    "deploy/hostinger/maintenance/luminovia-deployment-monitor.service",
                    "deploy/hostinger/maintenance/luminovia-deployment-monitor-native.service",
                    false
                ])));
                assert!(files.contains(&json!([
                    "deploy/hostinger/maintenance/luminovia-deployment-monitor.timer",
                    "deploy/hostinger/maintenance/luminovia-deployment-monitor.timer",
                    false
                ])));
            } else {
                let monitor = monitor.unwrap();
                assert_eq!(
                    monitor,
                    &json!([
                        "deploy/hostinger/maintenance/deployment_monitor.py",
                        "deploy/hostinger/maintenance/deployment_monitor.py",
                        true
                    ])
                );
                for path in [
                    "deploy/hostinger/maintenance/luminovia-deployment-monitor.service",
                    "deploy/hostinger/maintenance/luminovia-deployment-monitor.timer",
                ] {
                    assert!(files.contains(&json!([path, path, true])));
                }
            }
        }
        assert!(runtime("unknown").is_err());
    }
}
