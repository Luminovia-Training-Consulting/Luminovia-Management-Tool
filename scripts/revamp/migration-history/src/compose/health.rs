use std::io;

const LEGACY_HEALTH_SHA256: &str =
    "10a884020e03cb458e89b58088dc3911d4e13ea6480df9894ad8fc4a7d98072e";
fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "Unexpected database scheduler healthcheck boundary.",
    )
}

const WEBHOOK_MOUNT: &str = "      - ../supabase/upstream/volumes/db/webhooks.sql:/docker-entrypoint-initdb.d/init-scripts/98-webhooks.sql:Z\n";

/// Remove the reviewed webhook initializer and scheduler healthcheck. The
/// replacement preserves the Compose readiness intervals supplied by caller.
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
    let (before, after) = source[db..first]
        .split_once(WEBHOOK_MOUNT)
        .ok_or_else(invalid)?;
    if !before.ends_with('\n') {
        return Err(invalid());
    }
    result.push_str(&source[..db]);
    result.push_str(before);
    result.push_str(after);
    result.push_str(health);
    result.push_str(&source[end..]);
    if [
        "private.ensure_",
        "maintenance.schedule",
        "psql",
        "webhooks.sql",
    ]
    .iter()
    .any(|needle| result.contains(needle))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Legacy scheduler healthcheck code remains.",
        ));
    }
    Ok(result)
}
