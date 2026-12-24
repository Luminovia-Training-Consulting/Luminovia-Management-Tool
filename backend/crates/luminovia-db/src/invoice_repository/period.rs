//! Shared civil-date and elapsed-time semantics for direct readers.
use super::{MAX_PAYMENTS, ReadError, records::instant};
use jiff::{
    Timestamp,
    civil::Date,
    tz::{TimeZone, TimeZoneDatabase},
};

use std::{collections::HashSet, sync::LazyLock};

mod stream_dao;
pub(super) use stream_dao::{
    claim_starts, final_end, first_session_start, future_session_start, priority_page,
    visit_limited,
};
pub(super) mod starts_dao;
pub(super) use starts_dao::Source as Starts;

/// Stream one scoped batch and retain only the earliest start per key.
pub(super) async fn earliest(
    db: &mut sqlx::PgConnection,
    source: Starts,
    mut ids: Vec<&str>,
) -> Result<std::collections::HashMap<String, Timestamp>, ReadError> {
    if ids.is_empty() {
        return Ok(Default::default());
    }
    ids.sort_unstable();
    ids.dedup();
    starts_dao::earliest(db, source, &ids).await
}

/// Keep IANA link names (e.g. US/Eastern) and UTC exactly as supplied.
/// Jiff's lookup ignores case and also accepts the special Etc/Unknown.
/// Index the bundled identifiers once instead of normalizing user input.
pub(super) fn known_zone(name: &str) -> bool {
    static NAMES: LazyLock<HashSet<String>> = LazyLock::new(|| {
        TimeZoneDatabase::bundled()
            .available()
            .map(|zone| zone.to_string())
            .collect()
    });
    name.len() <= 100 && NAMES.contains(name)
}

/// A command may write the validated identifier verbatim. The trigger checks
/// both the signed statement and that exact value, including on INSERT SELECT.
/// Berlin is the fixed default in several commands and needs no round trip.
pub(super) async fn arm_zone(db: &mut sqlx::PgConnection, name: &str) -> Result<(), ReadError> {
    if !known_zone(name) {
        return Err(ReadError::BadRequest);
    }
    arm_stored_zone(db, name).await
}

/// An older installation may have stored a valid server alias that does
/// not occur in the bundled database. Do not attest such a copy in Rust.
pub(super) async fn arm_stored_zone(
    db: &mut sqlx::PgConnection,
    name: &str,
) -> Result<(), ReadError> {
    if name != "Europe/Berlin" && known_zone(name) {
        starts_dao::set_validated_zone(db, name).await?;
    }
    Ok(())
}

pub(super) fn date(s: &str) -> Option<Date> {
    let d = s.parse::<Date>().ok()?;
    (s == d.to_string() && ("1900-01-01"..="2200-01-01").contains(&s)).then_some(d)
}
pub(super) fn bounded<T>(v: Vec<T>) -> Result<Vec<T>, ReadError> {
    if v.len() > MAX_PAYMENTS {
        Err(ReadError::TooLarge)
    } else {
        Ok(v)
    }
}
pub(super) fn stamp(value: &str) -> Result<Timestamp, ReadError> {
    instant(value)?.parse().map_err(|_| ReadError::Invalid)
}
pub(super) fn midnight(d: Date, zone: &TimeZone) -> Result<Timestamp, ReadError> {
    zone.to_ambiguous_timestamp(d.at(0, 0, 0, 0))
        .later()
        .map_err(|_| ReadError::Invalid)
}
/// Inclusive local teaching dates for a stored [start, end) interval.
/// Subtract one persisted microsecond *before* mapping the UTC instant to
/// local time. This excludes a midnight finish, including on DST boundaries.
pub(super) fn teaching_dates(
    zone: &TimeZone,
    start: Timestamp,
    end: Timestamp,
) -> Result<(Date, Date), ReadError> {
    if end <= start {
        return Err(ReadError::Invalid);
    }
    let last =
        Timestamp::from_microsecond(end.as_microsecond() - 1).map_err(|_| ReadError::Invalid)?;
    Ok((
        zone.to_datetime(start).date(),
        zone.to_datetime(last).date(),
    ))
}
pub(super) fn minutes(micros: i64) -> f64 {
    ((micros + 3000) / 6000) as f64 / 10000.0
}
pub(super) fn elapsed(a: Timestamp, b: Timestamp) -> i64 {
    b.as_microsecond() - a.as_microsecond()
}
// PostgreSQL retains microseconds. Normalize at the calendar boundary so
// the conflict check, range limits and retry comparison see persisted times.
pub(super) fn calendar_precision(value: Timestamp) -> Result<Timestamp, ReadError> {
    value
        .round(
            jiff::TimestampRound::new()
                .smallest(jiff::Unit::Microsecond)
                .mode(jiff::RoundMode::HalfEven),
        )
        .map_err(|_| ReadError::BadRequest)
}
/// UTC timestamp supplied by the backend for a business state change.
pub(super) fn write_time() -> String {
    utc(Timestamp::now())
}
pub(super) fn utc(stamp: Timestamp) -> String {
    stamp.to_string().replace('Z', "+00:00")
}
pub(super) struct Cursor {
    pub(super) at: Option<String>,
    pub(super) key: Option<String>,
    pub(super) limit: i64,
}
impl Cursor {
    pub(super) fn new(
        at: Option<String>,
        key: Option<String>,
        limit: i64,
        max: i64,
    ) -> Result<Self, ReadError> {
        if at.is_some() != key.is_some() || !(1..=max).contains(&limit) {
            return Err(ReadError::BadRequest);
        }
        let at = at
            .map(|s| {
                s.parse::<jiff::Timestamp>()
                    .map(utc)
                    .map_err(|_| ReadError::BadRequest)
            })
            .transpose()?;
        Ok(Self {
            at,
            key: key
                .as_deref()
                .map(|value| {
                    super::parse_uuid_bytes(value)
                        .map(|_| value.to_ascii_lowercase())
                        .map_err(|_| ReadError::BadRequest)
                })
                .transpose()?,
            limit,
        })
    }
}
pub(super) fn reached(now: Timestamp, nth: Option<&str>, seconds: i64) -> Result<bool, ReadError> {
    let Some(nth) = nth else { return Ok(false) };
    Ok(elapsed(stamp(nth)?, now) < seconds.checked_mul(1_000_000).ok_or(ReadError::Invalid)?)
}

pub(super) fn shift(at: Timestamp, seconds: i64) -> Result<Timestamp, ReadError> {
    at.checked_add(jiff::SignedDuration::from_secs(seconds))
        .map_err(|_| ReadError::Invalid)
}
pub(super) fn deadline(at: Timestamp, seconds: i64) -> Result<String, ReadError> {
    shift(at, seconds).map(utc)
}
