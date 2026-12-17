//! Render only reviewed service boundaries. No YAML evaluation or variable
//! expansion. The caller supplies verified fragments through bounded stdin.
use crate::runtime::images::check_database_mounts;
use std::{
    ffi::OsStr,
    io::{self, Read, Write},
};

mod edge;
mod health;
#[path = "../../../../backend/src/bin/common/native_compose.rs"]
mod native_compose;
mod relay;

pub(super) fn run(profile: &OsStr) -> io::Result<()> {
    const MAX: u64 = 1024 * 1024;
    let mut raw = Vec::new();
    io::stdin().lock().take(MAX + 1).read_to_end(&mut raw)?;
    if raw.len() as u64 > MAX {
        return Err(io::Error::other("oversized compose input"));
    }
    let input: Vec<String> = serde_json::from_slice(&raw)?;
    io::stdout()
        .lock()
        .write_all(render(profile, &input)?.as_bytes())
}

pub(super) fn render(profile: &OsStr, input: &[String]) -> io::Result<String> {
    if input
        .iter()
        .any(|item| item.contains(['\0', '\r']) || !item.ends_with('\n'))
    {
        return Err(io::Error::other("invalid compose text"));
    }
    let plan = match (profile.to_str(), input) {
        (Some("4"), [source, service]) => relay::render(source, service)?,
        (Some("5"), [source, service, check]) => {
            // Check before replacing services so a duplicate initializer on
            // a retired service cannot disappear from the evidence.
            check_database_mounts(source, false)?;
            let rendered = relay::render(source, service)?;
            let native = health::render(&edge::remove(&rendered)?, check)?;
            check_database_mounts(&native, true)?;
            if !native_compose::reviewed_layout(&native) {
                return Err(io::Error::other("unexpected native Compose layout"));
            }
            // Inspect the final plan as well as the removed service blocks.
            // A stray mount or command on another service can reintroduce
            // an adapter despite a correct native service inventory.
            if native
                .lines()
                .filter(|line| !line.trim_start().starts_with('#'))
                .any(|line| {
                    let lower = line.to_ascii_lowercase();
                    [
                        "python",
                        "node_modules",
                        "/home/deno",
                        "/supabase/functions/",
                        "deno.json",
                        "mail-relay.py",
                    ]
                    .iter()
                    .any(|needle| lower.contains(needle))
                        || lower
                            .split(|c: char| c.is_whitespace() || "'\",[]:".contains(c))
                            .any(|token| {
                                matches!(
                                    token.rsplit_once('.'),
                                    Some((_, "py" | "js" | "mjs" | "cjs" | "ts" | "mts" | "cts"))
                                )
                            })
                })
            {
                return Err(io::Error::other("legacy runtime in native Compose"));
            }
            native
        }
        _ => return Err(io::Error::other("unexpected compose profile or inputs")),
    };
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    const BASE: &str = include_str!("../../../../deploy/hostinger/selfhost/compose.yml");
    const RELAY: &str = include_str!("../../../../backend/src/bin/maintenance/native-relay.yml");
    const HEALTH: &str = include_str!("../../../../backend/src/bin/maintenance/native-health.yml");

    #[test]
    fn native_profile_renders_real_supabase_services_without_edge_or_scheduler() {
        let inputs = [BASE.to_owned(), RELAY.to_owned(), HEALTH.to_owned()];
        let native = render(OsStr::new("5"), &inputs).unwrap();
        for service in [
            "mail-relay",
            "auth",
            "db",
            "storage",
            "realtime",
            "api-gw",
            "rest",
        ] {
            assert!(native.contains(&format!("\n  {service}:\n")), "{service}");
        }
        assert!(native.contains("/app/luminovia-worker"));
        assert!(native.contains("pg_isready"));
        for legacy in [
            "webhooks.sql",
            "logs.sql",
            "pooler.sql",
            "  functions:",
            "supabase/edge-runtime",
            "psql",
            "maintenance.schedule",
            "deno-cache",
            "mail-relay.py",
        ] {
            assert!(!native.contains(legacy), "{legacy}");
        }
        for retained in [
            "/db/roles.sql:",
            "/db/realtime.sql:",
            "/db/jwt.sql:",
            "/db/_supabase.sql:",
            "/postgres:/var/lib/postgresql/data",
            "db-config:/etc/postgresql-custom",
        ] {
            assert_eq!(native.matches(retained).count(), 1, "{retained}");
        }
        for changed in [
            BASE.replace("98-webhooks.sql", "other.sql"),
            BASE.replace(
                "\n  storage:\n",
                "\n  hidden: {image: auxiliary}\n  storage:\n",
            ),
            BASE.replace("\n  storage:\n", "\n  'hidden':\n  storage:\n"),
            BASE.replace("  api-gw:\n", "  api-gw:\n    command: webhooks.sql\n"),
        ] {
            assert!(render(OsStr::new("5"), &[changed, RELAY.into(), HEALTH.into()]).is_err());
        }
        for command in [
            "node /app/worker.mjs",
            "python3 /app/relay.py",
            "deno run /app/index.ts",
        ] {
            let mut altered = inputs.clone();
            altered[0] = BASE.replace(
                "\n  api-gw:\n",
                &format!("\n  api-gw:\n    command: {command}\n"),
            );
            assert!(render(OsStr::new("5"), &altered).is_err(), "{command}");
        }
    }

    #[test]
    fn only_schema_five_filters_optional_database_initializers() {
        let old = render(OsStr::new("4"), &[BASE.into(), RELAY.into()]).unwrap();
        assert_eq!(
            old.split_once("\n  db:\n").unwrap().1,
            BASE.split_once("\n  db:\n").unwrap().1
        );
    }

    #[test]
    fn native_profile_rejects_changed_or_misplaced_initializers_before_filtering() {
        let reject = |source: String| {
            assert!(render(OsStr::new("5"), &[source, RELAY.into(), HEALTH.into()]).is_err());
        };
        for file in [
            "webhooks.sql",
            "logs.sql",
            "pooler.sql",
            "_supabase.sql",
            "roles.sql",
            "jwt.sql",
            "realtime.sql",
        ] {
            let mount = BASE
                .split_inclusive('\n')
                .find(|line| line.contains(&format!("/db/{file}:")))
                .unwrap();
            reject(BASE.replace(mount, ""));
            reject(BASE.replace(mount, &mount.repeat(2)));
            reject(BASE.replace(mount, &mount.replace(":Z", ":ro")));
            reject(BASE.replace(mount, &mount.replace(file, "unknown.sql")));
            if BASE.contains("  functions:\n") {
                reject(BASE.replace(
                    "  functions:\n",
                    &format!("  functions:\n    volumes:\n{mount}"),
                ));
            }
            let removed = BASE.replace(mount, "");
            reject(removed.replace(
                "  storage:\n",
                &format!("  storage:\n    volumes:\n{mount}"),
            ));
        }
        reject(BASE.replace(
            "      - db-config:",
            "      - ./other.sql:/docker-entrypoint-initdb.d/new.sql:Z\n      - db-config:",
        ));
    }
}
