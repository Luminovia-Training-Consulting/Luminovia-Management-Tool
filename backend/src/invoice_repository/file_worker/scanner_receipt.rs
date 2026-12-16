use serde::Deserialize;
use serde_json::Value;
use time::{Date, Month};

const MAX_AGE_SECONDS: i64 = 14 * 24 * 60 * 60;
const MAX_FUTURE_SECONDS: i64 = 24 * 60 * 60;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    version: String,
}

/// Accept a fresh ClamAV ctime signature receipt and reject every extra field.
pub fn scanner_receipt(body: &[u8]) -> Value {
    let valid = serde_json::from_slice::<Input>(body)
        .ok()
        .is_some_and(|input| scanner_version_valid(&input.version));
    Value::Bool(valid)
}

/// Shared typed policy for the worker and the existing JSON wire adapter.
pub fn scanner_version_valid(value: &str) -> bool {
    valid_at(value, jiff::Timestamp::now().as_second())
}

fn valid_at(value: &str, now: i64) -> bool {
    let mut parts = value.split('/');
    let (Some(engine), Some(revision), Some(date), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    if !valid_engine(engine) || !valid_revision(revision) {
        return false;
    }
    let Some(signature) = signature_seconds(date) else {
        return false;
    };
    let age = now.saturating_sub(signature);
    (-MAX_FUTURE_SECONDS..=MAX_AGE_SECONDS).contains(&age)
}

fn valid_engine(value: &str) -> bool {
    let Some(version) = value.strip_prefix(crate::file_verification::SCANNER_PREFIX) else {
        return false;
    };
    let core = match version.split_once(['-', '+']) {
        Some((core, suffix))
            if !suffix.is_empty()
                && suffix
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-')) =>
        {
            core
        }
        Some(_) => return false,
        None => version,
    };
    let mut parts = core.split('.');
    (0..3).all(|_| {
        parts
            .next()
            .is_some_and(|part| !part.is_empty() && part.bytes().all(|c| c.is_ascii_digit()))
    }) && parts.next().is_none()
}

fn valid_revision(value: &str) -> bool {
    !value.is_empty()
        && value.as_bytes()[0] != b'0'
        && value.bytes().all(|byte| byte.is_ascii_digit())
}

fn signature_seconds(value: &str) -> Option<i64> {
    if value.len() != 24
        || !value.is_ascii()
        || !matches!(
            &value[..3],
            "Mon" | "Tue" | "Wed" | "Thu" | "Fri" | "Sat" | "Sun"
        )
    {
        return None;
    }
    for (pos, byte) in value.bytes().enumerate().skip(3) {
        let valid = match pos {
            3 | 7 | 10 | 19 => byte == b' ',
            4..=6 => true, // month checked below
            8 => byte == b' ' || byte.is_ascii_digit(),
            13 | 16 => byte == b':',
            _ => byte.is_ascii_digit(),
        };
        if !valid {
            return None;
        }
    }
    let month = match &value[4..7] {
        "Jan" => Month::January,
        "Feb" => Month::February,
        "Mar" => Month::March,
        "Apr" => Month::April,
        "May" => Month::May,
        "Jun" => Month::June,
        "Jul" => Month::July,
        "Aug" => Month::August,
        "Sep" => Month::September,
        "Oct" => Month::October,
        "Nov" => Month::November,
        "Dec" => Month::December,
        _ => return None,
    };
    let date = Date::from_calendar_date(
        value[20..24].parse().ok()?,
        month,
        value[8..10].trim_start().parse().ok()?,
    )
    .ok()?;
    let time = date
        .with_hms(
            value[11..13].parse().ok()?,
            value[14..16].parse().ok()?,
            value[17..19].parse().ok()?,
        )
        .ok()?;
    Some(time.assume_utc().unix_timestamp())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signature_freshness_is_bounded_in_both_directions() {
        let version = "ClamAV 1.4.3/12345/Thu Jan  1 00:00:00 1970";
        assert!(valid_at(version, 0));
        assert!(valid_at(version, MAX_AGE_SECONDS));
        assert!(!valid_at(version, MAX_AGE_SECONDS + 1));
        assert!(valid_at(version, -MAX_FUTURE_SECONDS));
        assert!(!valid_at(version, -MAX_FUTURE_SECONDS - 1));
        for invalid in [
            version.replace("Jan  1", "Feb 31"),
            version.replace("12345", "0"),
            version.replace("00:00:00", "24:00:00"),
            format!("{version}/extra"),
        ] {
            assert!(!valid_at(&invalid, 0));
        }
    }
}
