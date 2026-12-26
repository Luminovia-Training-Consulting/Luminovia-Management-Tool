//! Runtime paths shared by the package builder, activation planner and
//! installed-profile inspector. Browser assets have a separate inventory.
mod delivery_inputs {
    // Delivery ownership is independent of the Edge ingress flags. Schema 2
    // retires only the workers. The Python relay may still be required.
    pub(super) const DELIVERY: &[(&str, &[&str])] = &[
        (
            "delivery",
            &[
                "deploy/hostinger/company-course-webhook/worker.mjs",
                "deploy/hostinger/notification-mail/luminovia-notification-mail.service",
                "deploy/hostinger/notification-mail/luminovia-notification-mail.timer",
                "deploy/hostinger/notification-mail/worker.env.example",
                "deploy/hostinger/notification-mail/worker.py",
                "deploy/hostinger/notification-push/luminovia-notification-push.service",
                "deploy/hostinger/notification-push/luminovia-notification-push.timer",
                "deploy/hostinger/notification-push/provenance.json",
                "deploy/hostinger/notification-push/worker.env.example",
                "deploy/hostinger/notification-push/worker.mjs",
            ],
        ),
        (
            "relay",
            &[
                "deploy/hostinger/selfhost/migrate-mail-relay-env.mjs",
                "scripts/mail-relay.py",
            ],
        ),
    ];
}
pub const DELIVERY_GROUPS: &[(&str, &[&str])] = delivery_inputs::DELIVERY;
use std::collections::BTreeSet;

// New standalone releases have no pg_net, Logflare or Supavisor service.
// Installed inventories can still carry either complete historical set.
// Keep the system database itself for backups and PostgreSQL upgrades.
const CATALOGUE: &str = "deploy/hostinger/backups/database-queries.json";
const HISTORICAL_CATALOGUE: &str = "deploy/hostinger/backups/database-summary.sql";
const DB: &str = "deploy/hostinger/supabase/upstream/volumes/db/";
const WEBHOOK: &str = "webhooks.sql";
const ANALYTICS: &str = "logs.sql";
const POOLER: &str = "pooler.sql";
pub const MIXED_ONLY: [&str; 3] = [WEBHOOK, ANALYTICS, POOLER];
pub const BOOTSTRAP: &[(&str, &str)] = &[
    (
        "_supabase.sql",
        "9dce462adc04137d6afabcf28efa60a6c355270a4b32d7af58891ac4eb964c5f",
    ),
    (
        "jwt.sql",
        "c1d3f5c01e44646c2e533c5a1c111821cc49cb5a4c2534e08cddad61d8fb0339",
    ),
    (
        ANALYTICS,
        "f0463ce5030907acef49326d2bffd36002df0718035071be7c99bd7fc897c63d",
    ),
    (
        POOLER,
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

pub const NOTICES: &str = "deploy/hostinger/licenses/DejaVu/";

// Only a previously installed inventory can still contain these entries.
// The full reset replays historical migrations and is disabled in storage mode.
pub const LEGACY_RESET: &[&str] = &[
    "deploy/hostinger/reset-live.py",
    "deploy/hostinger/luminovia-web-reset.socket",
    "deploy/hostinger/luminovia-web-reset@.service",
];

// Host lifecycle tools are not application workers. A new Python or shell
// script must never silently become part of a native application release.
fn host_tool(path: &str) -> bool {
    matches!(
        path.strip_prefix("deploy/hostinger/"),
        Some(
            "updates/updater.py"
                | "maintenance/atomic_recovery.py"
                | "maintenance/configure-os-daily.sh"
                | "maintenance/apply-kvm2-network-tuning.sh"
                | "maintenance/luminovia-backup-ping.sh"
                | "maintenance/luminovia-health-canary.sh"
                | "backups/complete_backup.py"
        )
    )
}

pub fn validate<'a>(
    paths: impl Iterator<Item = &'a str>,
    standalone: Option<bool>,
) -> Result<(), &'static str> {
    let files = inventory(paths, standalone)?;
    for required in [
        &format!("{NOTICES}LICENSE-DejaVu.txt"),
        &format!("{NOTICES}README.md"),
        "deploy/hostinger/selfhost/compose.native.yml",
        "deploy/hostinger/finance/native-mail-admin.yml",
    ] {
        if !files.contains(required) {
            return Err("incomplete native runtime inputs");
        }
    }
    let gateway_ok = files.contains("deploy/hostinger/selfhost/caddy/Caddyfile")
        || (standalone != Some(true)
            && files.contains("deploy/hostinger/selfhost/envoy/cds.native.yaml"));
    if !gateway_ok {
        return Err("incomplete native runtime inputs");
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
pub fn inventory<'a>(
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
            || path == "deploy/hostinger/reset-queries.json"
            || !files.insert(path)
            || path.split('/').any(|p| matches!(p, "" | "." | ".."))
            || path.contains(['\\', '\0'])
            || (extension.as_deref() == Some("py") && !host_tool(path))
            || (extension.as_deref() == Some("sh")
                && !host_tool(path)
                && !path.starts_with("deploy/hostinger/supabase/upstream/"))
            || compressed_sql(path, extension.as_deref())
            || path.starts_with("deploy/hostinger/supabase/upstream/dev/")
            || path.starts_with("deploy/hostinger/selfhost/runtime/")
            || path.starts_with("deploy/hostinger/supabase/upstream/volumes/functions/")
            || DELIVERY_GROUPS
                .iter()
                .any(|(_, names)| names.contains(&path))
            || match path.strip_prefix(DB) {
                Some(file) => !BOOTSTRAP.iter().any(|(name, _)| *name == file),
                None => {
                    path != HISTORICAL_CATALOGUE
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
    let has = |file: &str| files.contains(format!("{DB}{file}").as_str());
    if BOOTSTRAP
        .iter()
        .any(|(file, _)| !MIXED_ONLY.contains(file) && !has(file))
    {
        return Err("missing Supabase initialization script");
    }
    // A previous standalone release mounted six scripts, and its predecessor
    // mounted all seven. A partial pair is never a valid upgrade source.
    let mixed =
        standalone == Some(false) || files.contains("deploy/hostinger/finance/native-compose.yml");
    match MIXED_ONLY.map(has) {
        [true, true, true] => {}
        [false, true, true] | [false, false, false] if !mixed => {}
        _ => return Err("inconsistent Supabase initialization scripts"),
    }
    if files.contains(CATALOGUE) && files.contains(HISTORICAL_CATALOGUE) {
        return Err("invalid database backup query inventory");
    }
    if !files.contains(CATALOGUE) && !files.contains(HISTORICAL_CATALOGUE) {
        return Err("incomplete native runtime inputs");
    }
    for required in ["deploy/hostinger/Caddyfile", "deploy/hostinger/compose.yml"] {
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
    fn backup_query_catalogue_is_exclusive_and_the_sql_exception_is_exact() {
        let bootstrap: Vec<_> = BOOTSTRAP
            .iter()
            .map(|(file, _)| format!("{DB}{file}"))
            .collect();
        let base = bootstrap
            .iter()
            .map(String::as_str)
            .chain(["deploy/hostinger/Caddyfile", "deploy/hostinger/compose.yml"]);
        assert!(inventory(base.clone().chain([CATALOGUE]), None).is_ok());
        assert!(inventory(base.clone().chain([HISTORICAL_CATALOGUE]), None).is_ok());
        assert!(inventory(base.clone().chain([CATALOGUE, HISTORICAL_CATALOGUE]), None).is_err());
        assert!(inventory(base.clone(), None).is_err());
        for path in [
            "deploy/hostinger/reset-queries.json",
            "deploy/hostinger/backups/other.sql",
            "deploy/hostinger/backups/database-summary.sql.gz",
            "deploy/hostinger/backups/database-summary.SQL",
        ] {
            assert!(inventory(base.clone().chain([CATALOGUE, path]), None).is_err());
        }
    }

    #[test]
    fn only_complete_historical_and_current_bootstraps_are_installable() {
        for mask in 0..8 {
            let scripts: Vec<_> = BOOTSTRAP
                .iter()
                .filter(|(file, _)| {
                    MIXED_ONLY
                        .iter()
                        .position(|f| f == file)
                        .is_none_or(|i| mask & (1 << i) != 0)
                })
                .map(|(file, _)| format!("{DB}{file}"))
                .collect();
            let paths = scripts.iter().map(String::as_str).chain([
                CATALOGUE,
                "deploy/hostinger/Caddyfile",
                "deploy/hostinger/compose.yml",
            ]);
            for profile in [None, Some(true), Some(false)] {
                let allowed = mask == 7 || (profile != Some(false) && matches!(mask, 0 | 6));
                assert_eq!(
                    inventory(paths.clone(), profile).is_ok(),
                    allowed,
                    "{mask} {profile:?}"
                );
                assert!(
                    inventory(
                        paths
                            .clone()
                            .filter(|name| !name.ends_with("/_supabase.sql")),
                        profile
                    )
                    .is_err()
                );
            }
        }
    }

    #[test]
    fn native_profiles_reject_dev_overlays_and_compressed_initializers() {
        for standalone in [true, false] {
            let scripts: Vec<_> = BOOTSTRAP
                .iter()
                .filter(|(file, _)| !standalone || !MIXED_ONLY.contains(file))
                .map(|(file, _)| format!("{DB}{file}"))
                .collect();
            let paths = scripts.iter().map(String::as_str).chain([
                CATALOGUE,
                "deploy/hostinger/Caddyfile",
                "deploy/hostinger/compose.yml",
                "deploy/hostinger/supabase/upstream/volumes/api/envoy/docker-entrypoint.sh",
                "deploy/hostinger/supabase/upstream/volumes/api/envoy/envoy.yaml",
                "deploy/hostinger/updates/updater.py",
                "deploy/hostinger/maintenance/atomic_recovery.py",
                "deploy/hostinger/maintenance/configure-os-daily.sh",
                "deploy/hostinger/backups/complete_backup.py",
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
                "deploy/hostinger/other/unexpected.py",
                "deploy/hostinger/other/unexpected.mjs",
                "deploy/hostinger/other/unexpected.js",
                "deploy/hostinger/other/unexpected.ts",
                "deploy/hostinger/other/unexpected.sh",
                "deploy/hostinger/maintenance/extra.sh",
                "deploy/hostinger/selfhost/custom.sh",
            ] {
                assert!(
                    inventory(paths.clone().chain([unexpected]), Some(standalone)).is_err(),
                    "{unexpected}"
                );
            }
        }
    }

    #[test]
    fn validate_accepts_standalone_native_layout_by_default() {
        let scripts: Vec<_> = BOOTSTRAP
            .iter()
            .filter(|(file, _)| !MIXED_ONLY.contains(file))
            .map(|(file, _)| format!("{DB}{file}"))
            .collect();
        let notices = [
            format!("{NOTICES}LICENSE-DejaVu.txt"),
            format!("{NOTICES}README.md"),
        ];
        let base = scripts.iter().chain(&notices).map(String::as_str).chain([
            CATALOGUE,
            "deploy/hostinger/Caddyfile",
            "deploy/hostinger/compose.yml",
            "deploy/hostinger/selfhost/compose.native.yml",
            "deploy/hostinger/finance/native-mail-admin.yml",
            "deploy/hostinger/maintenance/configure-os-daily.sh",
            "deploy/hostinger/supabase/upstream/volumes/api/envoy/docker-entrypoint.sh",
        ]);
        let paths = base
            .clone()
            .chain(["deploy/hostinger/selfhost/caddy/Caddyfile"]);
        assert!(validate(paths.clone(), None).is_ok());
        assert!(validate(paths.clone(), Some(true)).is_ok());
        assert!(validate(paths, Some(false)).is_err());

        let legacy = base.chain(["deploy/hostinger/selfhost/envoy/cds.native.yaml"]);
        assert!(validate(legacy.clone(), None).is_ok());
        assert!(validate(legacy.clone(), Some(true)).is_err());
        assert!(validate(legacy, Some(false)).is_err());
    }
}
