//! Shared signed term validation and licence window rules.
use jiff::{SignedDuration, Timestamp};
use serde::Deserialize;
pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub(super) fn require(ok: bool) -> Result<()> {
    if !ok {
        return Err("academy_operator_rejected".into());
    }
    Ok(())
}

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct Terms {
    pub installation_id: String,
    pub edition: String,
    pub release_commit: String,
    pub issued_at: String,
    pub starts_at: String,
    pub expires_at: String,
    pub grace_until: String,
    pub modules: [String; 1],
    pub limits: Limits,
}
#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    pub seat_count: i64,
    pub storage_bytes: i64,
    pub api_requests_per_minute: i64,
}

/// Parse a strict RFC 3339 instant (no annotations, omitted seconds, non-`±HH:MM` offsets, `>= 24h` offsets, or `:60`).
pub fn parse_rfc3339(s: &str) -> Option<Timestamp> {
    let b = s.as_bytes();
    if b.len() < 20
        || !b[..4].iter().all(u8::is_ascii_digit)
        || b[4] != b'-'
        || !b[5..7].iter().all(u8::is_ascii_digit)
        || b[7] != b'-'
        || !b[8..10].iter().all(u8::is_ascii_digit)
        || !matches!(b[10], b'T' | b't' | b' ')
        || !b[11..13].iter().all(u8::is_ascii_digit)
        || b[13] != b':'
        || !b[14..16].iter().all(u8::is_ascii_digit)
        || b[16] != b':'
        || !b[17..19].iter().all(u8::is_ascii_digit)
        || b[17] >= b'6'
    {
        return None;
    }
    let mut i = 19;
    if b.get(i) == Some(&b'.') {
        i += 1;
        let frac_start = i;
        while b.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        if i == frac_start {
            return None;
        }
    }
    let offset_ok = match &b[i..] {
        [b'Z' | b'z'] => true,
        [b'+' | b'-', h1, h2, b':', m1, m2] => {
            h1.is_ascii_digit()
                && h2.is_ascii_digit()
                && m1.is_ascii_digit()
                && m2.is_ascii_digit()
                && (*h1 - b'0') * 10 + (*h2 - b'0') < 24
                && (*m1 - b'0') * 10 + (*m2 - b'0') < 60
        }
        _ => false,
    };
    if !offset_ok {
        return None;
    }
    s.parse::<Timestamp>().ok()
}

fn moment(s: &str) -> Result<Timestamp> {
    let bytes = s.as_bytes();
    require(
        bytes.len() == 24
            && [0, 1, 2, 3, 5, 6, 8, 9, 11, 12, 14, 15, 17, 18, 20, 21, 22]
                .into_iter()
                .all(|index| bytes[index].is_ascii_digit())
            && bytes[4] == b'-'
            && bytes[7] == b'-'
            && bytes[10] == b'T'
            && bytes[13] == b':'
            && bytes[16] == b':'
            && bytes[17] < b'6'
            && bytes[19] == b'.'
            && bytes[23] == b'Z'
            && !s.starts_with("0000"),
    )?;
    Ok(s.parse::<Timestamp>()?)
}
pub fn validate_terms(t: &Terms) -> Result<[i64; 3]> {
    let id = t
        .installation_id
        .parse::<luminovia_domain::identifiers::UserId>()?;
    require(t.installation_id == id.to_string())?;
    require(
        matches!(
            t.edition.as_str(),
            "customer-managed" | "customer-self-hosted"
        ) && matches!(t.modules[0].as_str(), "lms" | "lms-standard"),
    )?;
    require(
        t.release_commit.len() == 40
            && t.release_commit
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
    )?;
    for limit in [
        t.limits.seat_count,
        t.limits.storage_bytes,
        t.limits.api_requests_per_minute,
    ] {
        require((1..=9_007_199_254_740_991).contains(&limit))?;
    }
    let issued = moment(&t.issued_at)?;
    let starts = moment(&t.starts_at)?;
    let expires = moment(&t.expires_at)?;
    let grace = moment(&t.grace_until)?;
    require(
        issued <= starts
            && starts < expires
            && expires <= grace
            && grace.duration_since(expires) <= SignedDuration::from_hours(30 * 24),
    )?;
    Ok([starts, expires, grace].map(|date| (date.as_nanosecond() / 1_000_000) as i64))
}
pub fn state(
    starts: Timestamp,
    expires: Timestamp,
    until: Timestamp,
    observed: Timestamp,
) -> Result<&'static str> {
    require(starts < expires && expires <= until)?;
    Ok(if observed < starts {
        "scheduled"
    } else if observed < expires {
        "active"
    } else if observed < until {
        "grace"
    } else {
        "expired"
    })
}
