//! Exact Compose database volume policy for release planning and activation.
use std::{collections::BTreeSet, io};

// Ownership of the staged scripts does not prove which files Compose mounts.
// Check the complete volume list, including data/configuration mounts, so
// aliases, long form mounts and mount targets assembled from variables cannot
// introduce an additional initializer. Every release plan supplies the full
// deployment Compose file, so an image list cannot establish mount ownership.
pub(super) const MOUNTS: [&str; 9] = [
    "../supabase/upstream/volumes/db/realtime.sql:/docker-entrypoint-initdb.d/migrations/99-realtime.sql:Z",
    "../supabase/upstream/volumes/db/webhooks.sql:/docker-entrypoint-initdb.d/init-scripts/98-webhooks.sql:Z",
    "../supabase/upstream/volumes/db/roles.sql:/docker-entrypoint-initdb.d/init-scripts/99-roles.sql:Z",
    "../supabase/upstream/volumes/db/jwt.sql:/docker-entrypoint-initdb.d/init-scripts/99-jwt.sql:Z",
    "${PORTAL_DATA_DIR:?Set PORTAL_DATA_DIR}/postgres:/var/lib/postgresql/data",
    "../supabase/upstream/volumes/db/_supabase.sql:/docker-entrypoint-initdb.d/migrations/97-_supabase.sql:Z",
    "../supabase/upstream/volumes/db/logs.sql:/docker-entrypoint-initdb.d/migrations/99-logs.sql:Z",
    "../supabase/upstream/volumes/db/pooler.sql:/docker-entrypoint-initdb.d/migrations/99-pooler.sql:Z",
    "db-config:/etc/postgresql-custom",
];

// pg_net, Logflare and Supavisor belong only to the mixed source profile.
pub(super) const OPTIONAL_SERVICE_MOUNTS: [&str; 3] = [MOUNTS[1], MOUNTS[6], MOUNTS[7]];

// Even outside the volumes list (e.g. an entrypoint or a second
// service), a retired initializer must never enter a standalone release.
pub(crate) fn mentions_optional_initializer(text: &str) -> bool {
    OPTIONAL_SERVICE_MOUNTS.iter().any(|mount| {
        let Some((source, _)) = mount.split_once(':') else {
            return false;
        };
        source
            .rsplit('/')
            .next()
            .is_some_and(|file| text.contains(file))
    })
}

pub(crate) fn check_database_mounts(text: &str, native: bool) -> io::Result<()> {
    let bad = || io::Error::other("unreviewed database initialization mounts");
    if native && mentions_optional_initializer(text) {
        return Err(bad());
    }
    let mut db = false;
    let mut keys = BTreeSet::new();
    let mut volumes = false;
    let mut mounts = MOUNTS
        .into_iter()
        .filter(|mount| !native || !OPTIONAL_SERVICE_MOUNTS.contains(mount));
    for line in text.lines() {
        let trimmed = line.trim_start_matches(' ');
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = line.len() - trimmed.len();
        if indent <= 2 {
            db = line == "  db:";
        }
        if db && indent == 4 {
            let key = trimmed.split_once(':').ok_or_else(bad)?.0;
            if !matches!(
                key,
                "image"
                    | "restart"
                    | "volumes"
                    | "healthcheck"
                    | "environment"
                    | "command"
                    | "networks"
                    | "mem_limit"
                    | "shm_size"
                    | "cpu_shares"
                    | "pids_limit"
                    | "logging"
                    | "security_opt"
            ) || !keys.insert(key)
            {
                return Err(bad());
            }
            volumes = key == "volumes";
            if volumes && trimmed != "volumes:" {
                return Err(bad());
            }
        } else if db && indent > 4 && volumes {
            let value = line.strip_prefix("      - ").ok_or_else(bad)?;
            if mounts.next() != Some(value) {
                return Err(bad());
            }
            continue;
        } else if db && indent == 3 {
            return Err(bad());
        }
        if line.contains("docker-entrypoint-initdb.d") || line.contains("/upstream/volumes/db/") {
            return Err(bad());
        }
    }
    if !keys.contains("volumes") || mounts.next().is_some() {
        return Err(bad());
    }
    Ok(())
}
