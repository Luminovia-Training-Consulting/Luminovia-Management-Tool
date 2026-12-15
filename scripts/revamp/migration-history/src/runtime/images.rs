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
