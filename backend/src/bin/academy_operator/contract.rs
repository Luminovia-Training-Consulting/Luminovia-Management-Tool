//! Shared signed term validation and licence window rules.
use serde::Deserialize;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
pub(super) type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub(super) fn require(ok: bool) -> Result<()> {
    if !ok {
        return Err("academy_operator_rejected".into());
    }
    Ok(())
}

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Terms {
    pub(super) installation_id: String,
    pub(super) edition: String,
    pub(super) release_commit: String,
    pub(super) issued_at: String,
    pub(super) starts_at: String,
    pub(super) expires_at: String,
    pub(super) grace_until: String,
    pub(super) modules: [String; 1],
    pub(super) limits: Limits,
}
#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Limits {
    pub(super) seat_count: i64,
    pub(super) storage_bytes: i64,
    pub(super) api_requests_per_minute: i64,
}

fn moment(s: &str) -> Result<OffsetDateTime> {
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
    Ok(OffsetDateTime::parse(s, &Rfc3339)?)
}
pub(super) fn validate_terms(t: &Terms) -> Result<[i64; 3]> {
    let id = t
        .installation_id
        .parse::<luminovia_backend::identifiers::UserId>()?;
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
            && grace - expires <= time::Duration::days(30),
    )?;
    Ok([starts, expires, grace].map(|date| (date.unix_timestamp_nanos() / 1_000_000) as i64))
}
pub(super) fn state(
    starts: OffsetDateTime,
    expires: OffsetDateTime,
    until: OffsetDateTime,
    observed: OffsetDateTime,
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
