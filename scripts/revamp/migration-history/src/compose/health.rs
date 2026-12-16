use std::io;

const LEGACY_HEALTH_SHA256: &str =
    "10a884020e03cb458e89b58088dc3911d4e13ea6480df9894ad8fc4a7d98072e";
fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "Unexpected database scheduler healthcheck boundary.",
    )
}

const RETIRED: [&str; 3] = ["webhooks.sql", "logs.sql", "pooler.sql"];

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
            .strip_prefix("      - ../supabase/upstream/volumes/db/")
            .and_then(|mount| mount.split_once(':'))
            .is_some_and(|(file, _)| RETIRED.contains(&file));
        if !retired {
            result.push_str(line);
        }
    }
    result.push_str(health);
    result.push_str(&source[end..]);
    if ["private.ensure_", "maintenance.schedule", "psql"]
        .into_iter()
        .chain(RETIRED)
        .any(|needle| result.contains(needle))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Legacy scheduler or database initializer remains.",
        ));
    }
    Ok(result)
}
