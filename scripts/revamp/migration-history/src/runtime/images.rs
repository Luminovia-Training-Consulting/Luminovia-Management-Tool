use std::{
    collections::{BTreeMap, BTreeSet},
    io,
};

const PG_IMAGE: &str = "supabase/postgres:";

pub(super) fn collect(
    backend: &str,
    web: &str,
    native_compose: bool,
) -> io::Result<BTreeMap<String, String>> {
    check_database_mounts(backend, native_compose)?;
    let mut images = BTreeMap::new();
    collect_compose(backend, &mut images)?;
    collect_compose(web, &mut images)?;
    let expected: BTreeSet<&str> = [
        "api-gw",
        "auth",
        "db",
        "mail-relay",
        "mailpit",
        "realtime",
        "rest",
        "storage",
        "web",
    ]
    .into_iter()
    .chain((!native_compose).then_some("functions"))
    .collect();
    if images.keys().map(String::as_str).collect::<BTreeSet<_>>() != expected {
        return Err(invalid("reviewed runtime service set changed"));
    }
    if !postgres_image(&images["db"]) {
        return Err(invalid(
            "PostgreSQL major upgrades require a separate reviewed procedure",
        ));
    }
    Ok(images)
}

// Ownership of the staged scripts does not prove which files Compose mounts.
// Check the complete volume list, including data/configuration mounts, so
// aliases, long form mounts and mount targets assembled from variables cannot
// introduce an additional initializer. Every release plan supplies the full
// deployment Compose file, so an image list cannot establish mount ownership.
const MOUNTS: [&str; 9] = [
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

fn check_database_mounts(text: &str, native: bool) -> io::Result<()> {
    let bad = || invalid("unreviewed database initialization mounts");
    let mut db = false;
    let mut keys = BTreeSet::new();
    let mut volumes = false;
    let mut mounts = MOUNTS
        .into_iter()
        .filter(|mount| !native || !mount.contains("/webhooks.sql:"));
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

fn collect_compose(text: &str, images: &mut BTreeMap<String, String>) -> io::Result<()> {
    let mut in_services = false;
    let mut found = false;
    let mut service = None;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if !line.starts_with(' ') {
            if service.is_some() {
                return Err(invalid("missing service image"));
            }
            if !matches!(
                trimmed,
                "services:"
                    | "volumes:"
                    | "networks:"
                    | "name: luminovia-portal"
                    | "name: luminovia-supabase"
            ) {
                return Err(invalid("unexpected Compose root"));
            }
            in_services = trimmed == "services:";
            if in_services && std::mem::replace(&mut found, true) {
                return Err(invalid("duplicate services section"));
            }
            continue;
        }
        if !in_services {
            continue;
        }
        if line.starts_with("  ") && !line.starts_with("   ") {
            let name = trimmed
                .strip_suffix(':')
                .ok_or_else(|| invalid("invalid service header"))?;
            if service.is_some()
                || name.is_empty()
                || !name
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
            {
                return Err(invalid("unexpected service or missing image"));
            }
            service = Some(name);
        } else if let Some(raw) = line.strip_prefix("    image:") {
            let name = service
                .take()
                .ok_or_else(|| invalid("duplicate or misplaced service image"))?;
            let image = raw.trim();
            if !valid_image(image) || images.insert(name.to_owned(), image.to_owned()).is_some() {
                return Err(invalid("duplicate service or invalid image pin"));
            }
        } else if trimmed.starts_with("image:") {
            return Err(invalid("malformed image declaration"));
        }
    }
    if !found || service.is_some() {
        return Err(invalid("missing services or image"));
    }
    Ok(())
}

pub(super) fn postgres_image(image: &str) -> bool {
    let Some((tag, digest)) = image.strip_prefix(PG_IMAGE).and_then(|v| v.split_once('@')) else {
        return false;
    };
    let mut parts = tag.split('.');
    parts.next() == Some("17")
        && (0..3).all(|_| {
            parts
                .next()
                .is_some_and(|s| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit()))
        })
        && parts.next().is_none()
        && valid_digest(digest)
}

fn valid_image(value: &str) -> bool {
    let Some((name, digest)) = value.split_once('@') else {
        return false;
    };
    name.as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphanumeric)
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._/:+-".contains(&b))
        && valid_digest(digest)
}
fn valid_digest(value: &str) -> bool {
    value.strip_prefix("sha256:").is_some_and(|hex| {
        hex.len() == 64
            && hex
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}
fn invalid(message: &'static str) -> io::Error {
    io::Error::other(message)
}

#[cfg(test)]
mod tests {
    use super::*;
    const BASE: &str = include_str!("../../../../../deploy/hostinger/selfhost/compose.yml");
    const WEB: &str = include_str!("../../../../../deploy/hostinger/compose.yml");

    #[test]
    fn actual_native_and_transitional_mounts_are_accepted() {
        let relay = include_str!("../../../../../backend/src/bin/maintenance/native-relay.yml");
        let health = include_str!("../../../../../backend/src/bin/maintenance/native-health.yml");
        let mut inputs = vec![BASE.to_owned(), relay.to_owned()];
        for profile in ["4", "5"] {
            if profile == "5" {
                inputs.push(health.to_owned());
            }
            let rendered = crate::compose::render(std::ffi::OsStr::new(profile), &inputs).unwrap();
            collect(&rendered, WEB, profile == "5").unwrap();
        }
    }

    #[test]
    fn reject_incomplete_and_extra_initializers() {
        let minimal = "services:\n  db:\n    image: test\n";
        assert!(check_database_mounts(minimal, false).is_err());
        assert!(check_database_mounts(minimal, true).is_err());
        assert!(check_database_mounts(&format!("{minimal}    volumes: [extra]\n"), false).is_err());
        assert!(collect(BASE, WEB, false).is_ok());
        assert!(collect(&format!("{BASE}include: [override.yml]\n"), WEB, false).is_err());
        let standalone = BASE.replace(&format!("      - {}\n", MOUNTS[1]), "");
        assert!(check_database_mounts(BASE, true).is_err());
        assert!(check_database_mounts(&standalone, false).is_err());
        for (text, native) in [(BASE, false), (standalone.as_str(), true)] {
            assert!(check_database_mounts(text, native).is_ok());
            for extra in [
                "      - ./extra:/docker-entrypoint-initdb.d",
                "      - type: bind",
                "    'volumes': [extra]",
                "    volumes: [extra]",
                "    <<: *other",
                "    configs: [extra]",
                "    entrypoint: [extra]",
            ] {
                let changed = text.replace(MOUNTS[8], &format!("{}\n{extra}", MOUNTS[8]));
                assert!(check_database_mounts(&changed, native).is_err(), "{extra}");
            }
            assert!(
                check_database_mounts(&text.replace("99-jwt.sql", "99-new.sql"), native).is_err()
            );
        }
    }
}
