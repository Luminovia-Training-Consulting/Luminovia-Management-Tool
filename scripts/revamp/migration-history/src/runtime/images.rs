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

#[path = "../../../../../backend/src/bin/common/database_mounts.rs"]
mod database_mounts;
pub(crate) use database_mounts::{check_database_mounts, mentions_optional_initializer};
pub(crate) const OPTIONAL_SERVICE_MOUNTS: &[&str] = &database_mounts::OPTIONAL_SERVICE_MOUNTS;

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
    use super::database_mounts::MOUNTS;
    use super::*;
    const BASE: &str = include_str!("../../../../../deploy/hostinger/selfhost/compose.yml");
    const WEB: &str = include_str!("../../../../../deploy/hostinger/compose.yml");

    fn transitional_base() -> String {
        let mut base = BASE.to_owned();
        if !base.contains("\n  functions:\n") {
            let functions_block = concat!(
                "  # Portal Edge handlers use user JWTs for business permissions and separate server-only keys.\n",
                "  functions:\n",
                "    image: supabase/edge-runtime:v1.79.1@sha256:185b4039d8e8ffe0a3a41b425bd299a51100a590d04e05aa4c2be1d66d09cb5d\n",
                "    volumes:\n",
                "      - /home/deno/functions/main\n",
                "      - deno-cache:/root/.cache/deno\n",
            );
            base = base.replacen(
                "  # Private API-key/routing boundary forwards only approved application services.\n  api-gw:\n",
                &format!("{functions_block}  # Private API-key/routing boundary forwards only approved application services.\n  api-gw:\n"),
                1,
            );
            if !base.contains("  deno-cache: null\n") {
                base.push_str("  deno-cache: null\n");
            }
        }
        if !base.contains("\n  mail-relay:\n") {
            base = base.replacen(
                "  # Transactional source",
                "  mail-relay:\n    image: python:3.13.18-alpine3.25@sha256:db8e2df4e2c2fda5756b27db844d5e68876ea07635c67f0a38b42db3a8c396b8\n  # Transactional source",
                1,
            );
        }
        base
    }

    #[test]
    fn actual_native_and_transitional_mounts_are_accepted() {
        let relay = include_str!("../../../../../backend/src/bin/maintenance/native-relay.yml");
        let health = include_str!("../../../../../backend/src/bin/maintenance/native-health.yml");
        let legacy = transitional_base();
        let rendered_4 =
            crate::compose::render(std::ffi::OsStr::new("4"), &[legacy, relay.to_owned()]).unwrap();
        collect(&rendered_4, WEB, false).unwrap();
        let rendered_5 = crate::compose::render(
            std::ffi::OsStr::new("5"),
            &[BASE.to_owned(), relay.to_owned(), health.to_owned()],
        )
        .unwrap();
        collect(&rendered_5, WEB, true).unwrap();
    }

    #[test]
    fn reject_incomplete_and_extra_initializers() {
        let legacy = transitional_base();
        let minimal = "services:\n  db:\n    image: test\n";
        assert!(check_database_mounts(minimal, false).is_err());
        assert!(check_database_mounts(minimal, true).is_err());
        assert!(check_database_mounts(&format!("{minimal}    volumes: [extra]\n"), false).is_err());
        assert!(collect(&legacy, WEB, false).is_ok());
        assert!(collect(&format!("{legacy}include: [override.yml]\n"), WEB, false).is_err());
        let standalone = OPTIONAL_SERVICE_MOUNTS
            .iter()
            .fold(BASE.to_owned(), |body, mount| {
                body.replace(&format!("      - {mount}\n"), "")
            });
        for &mount in OPTIONAL_SERVICE_MOUNTS {
            let removed = BASE.replace(&format!("      - {mount}\n"), "");
            assert!(check_database_mounts(&removed, false).is_err());
            let restored =
                standalone.replace(MOUNTS[8], &format!("{mount}\n      - {}", MOUNTS[8]));
            assert!(check_database_mounts(&restored, true).is_err());
        }
        let no_supabase = standalone.replace(&format!("      - {}\n", MOUNTS[5]), "");
        assert!(check_database_mounts(&no_supabase, true).is_err());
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
