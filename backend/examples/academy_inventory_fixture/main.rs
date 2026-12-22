//! Read-only historical snapshot. A bounded JSON header is followed by the
//! original psql lines. No credentials, source statements or signed terms.
#[path = "../../src/bin/academy_operator/contract.rs"]
mod contract;
#[path = "../../src/bin/academy_operator/ledger.rs"]
mod ledger;
#[path = "../../src/bin/academy_operator/ledger_dao.rs"]
mod ledger_dao;
pub(crate) mod plan;
mod quota {
    use serde_json::{Value, json};
    use std::collections::HashMap;
    use time::{OffsetDateTime, format_description::well_known::Rfc3339};

    /// Parse the anonymous quota fact stream emitted by the historical inventory plan.
    pub(super) fn read<'a>(lines: &mut impl Iterator<Item = &'a str>) -> Option<Value> {
        let mut seats = 0u64;
        let mut bytes = 0u128;
        let mut requests = HashMap::<String, bool>::new();
        loop {
            let line = lines.next()?;
            if line == "capacity-end" {
                break;
            }
            if line == "h" {
                seats = seats.checked_add(1)?;
                continue;
            }
            if let Some(size) = line.strip_prefix('s') {
                if size.is_empty() || size.len() > 19 || !size.bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
                bytes = bytes.checked_add(size.parse::<u128>().ok()?)?;
                continue;
            }
            let row: Value = serde_json::from_str(line).ok()?;
            let fields = row.as_array()?;
            if !matches!(fields.len(), 6 | 7) || fields[0].as_str()? != "r" {
                return None;
            }
            let key = fields[1].as_str()?;
            if key.len() != 36
                || !key
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b) || b == b'-')
            {
                return None;
            }
            let bound = fields[2].as_bool()?;
            let id = fields[3].as_bool()?;
            let email = fields[4].as_bool()?;
            let new_enough = match fields.get(6) {
                // Previous read-only snapshots contained the equality witness.
                None if fields[5].is_null() => false,
                None => fields[5].as_bool()?,
                Some(requested) => {
                    let timestamp = |v: &Value| OffsetDateTime::parse(v.as_str()?, &Rfc3339).ok();
                    let requested = timestamp(requested)?;
                    if fields[5].is_null() {
                        if email {
                            return None;
                        }
                        false
                    } else {
                        if !email {
                            return None;
                        }
                        timestamp(&fields[5])? >= requested
                    }
                }
            };
            let covered = if bound { id } else { email && new_enough };
            requests
                .entry(key.to_owned())
                .and_modify(|previous| *previous |= covered)
                .or_insert(covered);
        }
        for covered in requests.values() {
            if !covered {
                seats = seats.checked_add(1)?;
            }
        }
        if bytes > 9_007_199_254_740_991 {
            return None;
        }
        Some(json!({
            "occupied_seats": seats,
            "used_storage_bytes": bytes as u64,
        }))
    }
}
mod snapshot {
    use super::ledger::Ledger;
    use serde_json::Value;
    pub(super) fn read<'a>(
        lines: &mut impl Iterator<Item = &'a str>,
        operational: bool,
    ) -> Option<Value> {
        match lines.next()? {
            "absent" => return Some(Value::Null),
            "ledger" => {}
            _ => return None,
        }
        let mut ledger = Ledger::default();
        for line in lines {
            if line == "ledger-end" {
                return Some(ledger.receipt(operational));
            }
            let entry: Value = serde_json::from_str(line).ok()?;
            let fields = entry.as_array()?;
            if fields.len() != 1 + usize::from(operational) {
                return None;
            }
            let hash = match fields.get(1) {
                None | Some(Value::Null) => None,
                Some(value) => Some(value.as_str()?),
            };
            ledger.push(fields[0].as_str()?, hash)?;
        }
        None
    }
}
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::Read;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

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
    let state = contract::state(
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
        "migration_ledger":snapshot::read(&mut lines,h.operational)?
    });
    if h.operational {
        result["quota_usage"] = quota::read(&mut lines)?;
    }
    (lines.next()? == "inventory-end" && lines.next().is_none()).then_some(result)
}

fn main() {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let result = match args.as_slice() {
        [mode] if mode == "--inventory-plan" => plan::build(),
        [mode] if mode == "--read-inventory" => read(),
        _ => None,
    };
    let Some(value) = result else {
        std::process::exit(1)
    };
    println!("{value}");
}
