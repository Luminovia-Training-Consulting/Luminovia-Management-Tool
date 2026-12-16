//! Shared civil-date and elapsed-time semantics for direct readers.
use super::{MAX_PAYMENTS, ReadError, records::instant};
use jiff::{
    Timestamp,
    civil::Date,
    tz::{TimeZone, TimeZoneDatabase},
};
use sqlx::{Postgres, Row, postgres::PgArguments, query::Query};
use std::{collections::HashSet, sync::LazyLock};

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
    let (sql, args) = super::builder::statement(&starts_dao::starts(source, &ids));
    claim_starts(db, sqlx::query_with(sql, args)).await
}

pub(super) async fn future_session_start(
    db: &mut sqlx::PgConnection,
    query: Query<'_, Postgres, PgArguments>,
) -> Result<Timestamp, ReadError> {
    let start = first_session_start(db, query)
        .await?
        .ok_or(ReadError::BadRequest)?;
    if start <= Timestamp::now() {
        return Err(ReadError::BadRequest);
    }
    Ok(start)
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
        local_context!(db, "validated_zone" => name).await?;
    }
    Ok(())
}

pub(super) fn date(s: &str) -> Option<Date> {
    let d = s.parse::<Date>().ok()?;
    (s == d.to_string() && ("1900-01-01"..="2200-01-01").contains(&s)).then_some(d)
}
/// The final SQL parameter must be LIMIT. Fetch one extra row per source
/// to reject partial reports, without retaining a second copy of the input.
pub(super) async fn bounded_rows(
    db: &mut sqlx::PgConnection,
    query: sqlx::query::Query<'_, sqlx::Postgres, sqlx::postgres::PgArguments>,
    mut visit: impl FnMut(sqlx::postgres::PgRow) -> Result<(), ReadError>,
) -> Result<(), ReadError> {
    visit_limited(db, query.bind(MAX_PAYMENTS as i64 + 1), &mut visit).await
}

pub(super) async fn visit_limited<A: sqlx::IntoArguments<sqlx::Postgres>>(
    db: &mut sqlx::PgConnection,
    query: sqlx::query::Query<'_, sqlx::Postgres, A>,
    mut visit: impl FnMut(sqlx::postgres::PgRow) -> Result<(), ReadError>,
) -> Result<(), ReadError> {
    let mut rows = query.fetch(db);
    let mut count = 0;
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let row = row?;
        if count == MAX_PAYMENTS {
            return Err(ReadError::TooLarge);
        }
        visit(row)?;
        count += 1;
    }
    Ok(())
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
/// Merge bounded ranges from a single snapshot. Each range must supply
/// at least the requested limit when available, newest first with UUID
/// tie breaks. SQL UNION ALL makes no guarantee about result order.
pub(super) fn priority_page(
    rows: Vec<sqlx::postgres::PgRow>,
    limit: usize,
    rank: impl Fn(&sqlx::postgres::PgRow) -> Result<(bool, Timestamp), ReadError>,
) -> Result<Vec<sqlx::postgres::PgRow>, ReadError> {
    use std::cmp::Reverse;
    let mut ranked = Vec::with_capacity(rows.len());
    for row in rows {
        let id = row.try_get::<String, _>("id")?;
        ranked.push(((Reverse(rank(&row)?), id), row));
    }
    ranked.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    Ok(ranked.into_iter().take(limit).map(|(_, row)| row).collect())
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

/// Reduce authorized timestamps without materializing a schedule. The caller
/// decides what an empty schedule means and whether equality closes a window.
async fn session_boundary<A: sqlx::IntoArguments<Postgres>>(
    db: &mut sqlx::PgConnection,
    query: Query<'_, Postgres, A>,
    pick: fn(Timestamp, Timestamp) -> Timestamp,
) -> Result<Option<Timestamp>, ReadError> {
    let mut rows = query.fetch(db);
    let mut boundary = None;
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let at = stamp(row?.try_get(0)?)?;
        boundary = Some(boundary.map_or(at, |prior| pick(prior, at)));
    }
    Ok(boundary)
}

pub(super) async fn first_session_start<A: sqlx::IntoArguments<Postgres>>(
    db: &mut sqlx::PgConnection,
    query: Query<'_, Postgres, A>,
) -> Result<Option<Timestamp>, ReadError> {
    session_boundary(db, query, Timestamp::min).await
}

pub(super) async fn final_end<A: sqlx::IntoArguments<Postgres>>(
    db: &mut sqlx::PgConnection,
    query: Query<'_, Postgres, A>,
) -> Result<Option<Timestamp>, ReadError> {
    session_boundary(db, query, Timestamp::max).await
}

/// Keep a single start per claim, independent of the order and timezone
/// in which PostgreSQL returns scoped session facts.
pub(super) async fn claim_starts<A: sqlx::IntoArguments<Postgres>>(
    db: &mut sqlx::PgConnection,
    query: Query<'_, Postgres, A>,
) -> Result<std::collections::HashMap<String, Timestamp>, ReadError> {
    let mut starts = std::collections::HashMap::<String, Timestamp>::new();
    let mut rows = query.fetch(db);
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let row = row?;
        let Some(raw) = row.try_get::<Option<&str>, _>("starts_at")? else {
            continue;
        };
        let start = stamp(raw)?;
        let claim: &str = row.try_get("claim_id")?;
        if let Some(first) = starts.get_mut(claim) {
            *first = (*first).min(start);
        } else {
            // Bound distinct keys without charging each day of a long
            // assignment against the number of reportable claims.
            if starts.len() == MAX_PAYMENTS {
                return Err(ReadError::TooLarge);
            }
            starts.insert(claim.to_owned(), start);
        }
    }
    Ok(starts)
}
