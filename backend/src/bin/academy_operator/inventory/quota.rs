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
