use crate::runtime::images::OPTIONAL_SERVICE_MOUNTS;
use std::io;

const LEGACY_HEALTH_SHA256: &str =
    "10a884020e03cb458e89b58088dc3911d4e13ea6480df9894ad8fc4a7d98072e";
fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "Unexpected database scheduler healthcheck boundary.",
    )
}

/// The caller checks the complete ordered database mounts before removal and
/// again after rendering. Only strip reviewed database initializers.
pub(super) fn render(source: &str, health: &str) -> io::Result<String> {
    let db = source.find("\n  db:\n").ok_or_else(invalid)?;
    let first = source[db..]
        .find("    healthcheck:\n")
        .map(|i| db + i)
        .ok_or_else(invalid)?;
    let end = source[first..]
        .find("      interval:")
        .map(|i| first + i)
        .ok_or_else(invalid)?;
    let command = &source[first..end];
    if crate::sha256(command.as_bytes()) != LEGACY_HEALTH_SHA256
        || !health.starts_with("    healthcheck:\n")
        || !health.ends_with('\n')
        || !health.contains("pg_isready -U postgres -h localhost\n")
        || !health.contains("PORTAL_RUST_STORAGE_ONLY")
        || health.lines().any(|line| {
            line.as_bytes().get(..2) == Some(b"  ")
                && line.as_bytes().get(2).is_some_and(|b| *b != b' ')
        })
    {
        return Err(invalid());
    }
    let mut result = String::with_capacity(source.len() - command.len() + health.len());
    result.push_str(&source[..db]);
    for line in source[db..first].split_inclusive('\n') {
        let retired = line
            .strip_prefix("      - ")
            .and_then(|mount| mount.strip_suffix('\n'))
            .is_some_and(|mount| OPTIONAL_SERVICE_MOUNTS.contains(&mount));
        if !retired {
            result.push_str(line);
        }
    }
    result.push_str(health);
    result.push_str(&source[end..]);
    if ["private.ensure_", "maintenance.schedule", "psql"]
        .into_iter()
        .any(|needle| result.contains(needle))
        || crate::runtime::images::mentions_optional_initializer(&result)
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Legacy scheduler or database initializer remains.",
        ));
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;

    use super::*;

    const BASE: &str = include_str!("../../../../../deploy/hostinger/selfhost/compose.yml");
    const RELAY: &str = include_str!(
        "../../../../../backend/crates/luminovia-ops/src/maintenance/native-relay.yml"
    );
    const HEALTH: &str = include_str!(
        "../../../../../backend/crates/luminovia-ops/src/maintenance/native-health.yml"
    );

    #[test]
    fn native_profile_rejects_an_aliased_mount_and_a_changed_source() {
        for &mount in OPTIONAL_SERVICE_MOUNTS {
            let (source, target) = mount.split_once(':').unwrap();
            let original = format!("      - {mount}\n");
            let alias = "      - *optional_initializer\n";
            let anchored = BASE.replace(
                &original,
                &format!("      - &optional_initializer {mount}\n"),
            );
            let altered_source = format!(
                "      - ./elsewhere/{}:{target}\n",
                source.rsplit('/').next().unwrap()
            );
            for changed in [
                BASE.replace(&original, alias),
                anchored,
                BASE.replace(&original, &altered_source),
            ] {
                assert!(
                    crate::compose::render(
                        OsStr::new("5"),
                        &[changed, RELAY.into(), HEALTH.into()]
                    )
                    .is_err()
                );
            }
        }
    }

    #[test]
    fn renderer_strips_only_the_exact_mount_and_still_rejects_its_filename_elsewhere() {
        let rendered = render(BASE, HEALTH).unwrap();
        for &mount in OPTIONAL_SERVICE_MOUNTS {
            let (source, target) = mount.split_once(':').unwrap();
            let original = format!("      - {mount}\n");
            assert!(!rendered.contains(&original));
            let changed = BASE.replace(&original, &format!("      - {source}:{target}-changed\n"));
            assert!(render(&changed, HEALTH).is_err());
        }
    }
}
