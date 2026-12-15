//! Read-only historical snapshot. A bounded JSON header is followed by the
//! original psql lines. No credentials, source statements or signed terms.
pub(super) mod ledger;
pub(crate) mod plan;
mod quota;
use super::{OffsetDateTime, Rfc3339, licence};
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::Read;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Header {
    installation_id: String,
    edition: String,
    release_commit: String,
    operational: bool,
}

pub(crate) fn read() -> Option<Value> {
    const LIMIT: u64 = 16 * 1024 * 1024 + 1024;
    let mut text = String::new();
    std::io::stdin()
        .take(LIMIT + 1)
        .read_to_string(&mut text)
        .ok()?;
    if text.len() as u64 > LIMIT {
        return None;
    }
    let (header, body) = text.split_once('\n')?;
    if header.len() > 1023 || body.len() > 16 * 1024 * 1024 {
        return None;
    }
    let h: Header = serde_json::from_str(header).ok()?;
    let mut lines = body.trim().lines();
    let row: Value = serde_json::from_str(lines.next()?).ok()?;
    if row["installation_id"] != h.installation_id
        || row["edition"] != h.edition
        || row["release_commit"] != h.release_commit
    {
        return None;
    }
    let instant = |key: &str| OffsetDateTime::parse(row.get(key)?.as_str()?, &Rfc3339).ok();
    let state = licence::state(
        instant("licence_starts_at")?,
        instant("licence_expires_at")?,
        instant("licence_grace_until")?,
        instant("database_time")?,
    )
    .ok()?;
    let mut result = json!({
        "installation_id":h.installation_id,"edition":h.edition,"release_commit":h.release_commit,
        "licence_status":state,"licence_expires_at":row["licence_expires_at"],"licence_grace_until":row["licence_grace_until"],
        "course_access_status":(row["access_release"]==h.release_commit).then_some(state),
        "migration_ledger":ledger::read(&mut lines,h.operational)?
    });
    if h.operational {
        result["quota_usage"] = quota::read(&mut lines)?;
    }
    (lines.next()? == "inventory-end" && lines.next().is_none()).then_some(result)
}
