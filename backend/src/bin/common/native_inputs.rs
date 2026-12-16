//! Runtime paths shared by the package builder, activation planner and
//! installed-profile inspector. Browser assets have a separate inventory.
#[path = "delivery_inputs.rs"]
mod delivery_inputs;
use std::collections::BTreeSet;

// The mixed Compose source has seven mounts. Native Compose omits the
// upstream pg_net initializer. Historical inventories may still include it.
// A change to a mount requires review with its upstream source.
const CATALOGUE: &str = "deploy/hostinger/backups/database-summary.sql";
const DB: &str = "deploy/hostinger/supabase/upstream/volumes/db/";
pub(super) const WEBHOOK: &str = "webhooks.sql";
pub(super) const BOOTSTRAP: &[(&str, &str)] = &[
    (
        "_supabase.sql",
        "9dce462adc04137d6afabcf28efa60a6c355270a4b32d7af58891ac4eb964c5f",
    ),
    (
        "jwt.sql",
        "c1d3f5c01e44646c2e533c5a1c111821cc49cb5a4c2534e08cddad61d8fb0339",
    ),
    (
        "logs.sql",
        "f0463ce5030907acef49326d2bffd36002df0718035071be7c99bd7fc897c63d",
    ),
    (
        "pooler.sql",
        "df97ebe148d94cfb92a5e37ebf972dfd496be195f0915ecf14396b2cf50efecb",
    ),
    (
        "realtime.sql",
        "7e9e442e7fc4dae05544c07b67bede37a00d84644304dfce4d937134cb4c8f88",
    ),
    (
        "roles.sql",
        "3ad717b225daa38aa982da26750f35641eb404e1eb5e69a763c22236ab96c1b2",
    ),
    (
        WEBHOOK,
        "05a61316b899374253891cbba66ce073d9273f33983c3f47961eda3aa26c2823",
    ),
];

pub(super) const NOTICES: &str = "deploy/hostinger/licenses/DejaVu/";

// Only a previously installed inventory can still contain these entries.
// The full reset replays historical migrations and is disabled in storage mode.
pub(super) const LEGACY_RESET: &[&str] = &[
    "deploy/hostinger/reset-live.py",
    "deploy/hostinger/luminovia-web-reset.socket",
    "deploy/hostinger/luminovia-web-reset@.service",
];

// Host lifecycle tools are not application workers. A new Python file
// must never silently become part of a native application release.
fn host_tool(path: &str) -> bool {
    matches!(
        path.strip_prefix("deploy/hostinger/"),
        Some(
            "updates/updater.py"
                | "maintenance/pg_preflight.py"
                | "maintenance/atomic_recovery.py"
                | "backups/complete_backup.py"
                | "maintenance/deployment_monitor.py"
        )
    )
}

pub(super) fn validate<'a>(
    paths: impl Iterator<Item = &'a str>,
    standalone: Option<bool>,
) -> Result<(), &'static str> {
    let files = inventory(paths, standalone)?;
    for required in [
        &format!("{NOTICES}LICENSE-DejaVu.txt"),
        &format!("{NOTICES}README.md"),
        "deploy/hostinger/selfhost/compose.native.yml",
        "deploy/hostinger/selfhost/envoy/cds.native.yaml",
        "deploy/hostinger/finance/native-mail-admin.yml",
    ] {
        if !files.contains(required) {
            return Err("incomplete native runtime inputs");
        }
    }
    if Some(files.contains("deploy/hostinger/finance/native-compose.yml")) == standalone {
        return Err("invalid native Compose layout");
    }
    Ok(())
}

// PostgreSQL entrypoints also interpret compressed initialization scripts.
// Check the payload extension so a second suffix cannot bypass the SQL policy.
fn compressed_sql(path: &str, extension: Option<&str>) -> bool {
    matches!(extension, Some("gz" | "xz" | "zst" | "bz2"))
        && path.rsplit('.').nth(1).is_some_and(|ext| {
            ["sql", "psql", "plpgsql"]
                .iter()
                .any(|name| ext.eq_ignore_ascii_case(name))
        })
}

// Transitional builds validate their explicit Edge and delivery exceptions
// separately. The rest of the package must meet the native storage policy.
pub(super) fn inventory<'a>(
    paths: impl Iterator<Item = &'a str>,
    standalone: Option<bool>,
) -> Result<BTreeSet<&'a str>, &'static str> {
    let mut files = BTreeSet::new();
    for path in paths {
        let extension = path
            .rsplit_once('.')
            .map(|(_, ext)| ext.to_ascii_lowercase());
        if !path.starts_with("deploy/hostinger/")
            || LEGACY_RESET.contains(&path)
            || !files.insert(path)
            || path.split('/').any(|p| matches!(p, "" | "." | ".."))
            || path.contains(['\\', '\0'])
            || (extension.as_deref() == Some("py") && !host_tool(path))
            || compressed_sql(path, extension.as_deref())
            || path.starts_with("deploy/hostinger/supabase/upstream/dev/")
            || path.starts_with("deploy/hostinger/selfhost/runtime/")
            || path.starts_with("deploy/hostinger/supabase/upstream/volumes/functions/")
            || delivery_inputs::DELIVERY
                .iter()
                .any(|(_, names)| names.contains(&path))
            || match path.strip_prefix(DB) {
                Some(file) => !BOOTSTRAP.iter().any(|(name, _)| *name == file),
                None => {
                    path != CATALOGUE
                        && matches!(
                            extension.as_deref(),
                            Some(
                                "pyc"
                                    | "pyo"
                                    | "pyz"
                                    | "pyw"
                                    | "js"
                                    | "cjs"
                                    | "mjs"
                                    | "jsx"
                                    | "ts"
                                    | "cts"
                                    | "mts"
                                    | "tsx"
                                    | "sql"
                                    | "psql"
                                    | "plpgsql"
                            )
                        )
                }
            }
        {
            return Err("unexpected backend input in native package");
        }
    }
    if BOOTSTRAP.iter().any(|(file, _)| {
        let present = files.contains(format!("{DB}{file}").as_str());
        if *file == WEBHOOK {
            // Older standalone manifests are still valid upgrade sources.
            // New build inputs are checked against the exact hash set.
            !present
                && (standalone == Some(false)
                    || files.contains("deploy/hostinger/finance/native-compose.yml"))
        } else {
            !present
        }
    }) {
        return Err("missing Supabase initialization script");
    }
    for required in [
        CATALOGUE,
        "deploy/hostinger/Caddyfile",
        "deploy/hostinger/compose.yml",
    ] {
        if !files.contains(required) {
            return Err("incomplete native runtime inputs");
        }
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_profiles_reject_dev_overlays_and_compressed_initializers() {
        for standalone in [true, false] {
            let scripts: Vec<_> = BOOTSTRAP
                .iter()
                .filter(|(file, _)| !standalone || *file != WEBHOOK)
                .map(|(file, _)| format!("{DB}{file}"))
                .collect();
            let paths = scripts.iter().map(String::as_str).chain([
                CATALOGUE,
                "deploy/hostinger/Caddyfile",
                "deploy/hostinger/compose.yml",
                "deploy/hostinger/supabase/upstream/volumes/api/envoy/docker-entrypoint.sh",
                "deploy/hostinger/supabase/upstream/volumes/api/envoy/envoy.yaml",
            ]);
            assert!(inventory(paths.clone(), Some(standalone)).is_ok());
            for unexpected in [
                "deploy/hostinger/supabase/upstream/dev/docker-compose.dev.yml",
                "deploy/hostinger/supabase/upstream/dev/init.sh",
                "deploy/hostinger/supabase/upstream/volumes/db/init/seed.sql",
                "deploy/hostinger/other/seed.sql.gz",
                "deploy/hostinger/other/seed.SQL.XZ",
                "deploy/hostinger/other/seed.sql.zst",
                "deploy/hostinger/other/seed.psql.bz2",
            ] {
                assert!(
                    inventory(paths.clone().chain([unexpected]), Some(standalone)).is_err(),
                    "{unexpected}"
                );
            }
        }
    }
}
