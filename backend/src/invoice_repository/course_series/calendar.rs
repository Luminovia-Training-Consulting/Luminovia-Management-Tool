use super::*;
pub(super) type Slot = (Timestamp, Timestamp);
pub(super) fn day(s: &str) -> Result<Date> {
    let date: Date = s.parse().map_err(|_| BAD)?;
    if date.to_string() != s || s.len() != 10 || date.year() < 1 {
        return Err(BAD);
    }
    Ok(date)
}
fn clock(s: &str) -> Result<Time> {
    if s.len() != 5 || s.as_bytes()[2] != b':' {
        return Err(BAD);
    }
    format!("{s}:00").parse().map_err(|_| BAD)
}
fn moment(s: &str) -> Result<Timestamp> {
    let local = s
        .strip_suffix('Z')
        .or_else(|| {
            s.len()
                .checked_sub(6)
                .and_then(|i| s.split_at_checked(i))
                .filter(|(_, end)| end.starts_with(['+', '-']) && end.as_bytes()[3] == b':')
                .map(|(v, _)| v)
        })
        .ok_or(BAD)?;
    if !matches!(local.len(), 19 | 21..=26)
        || local.as_bytes().iter().enumerate().any(|(i, b)| match i {
            4 | 7 => *b != b'-',
            10 => *b != b'T',
            13 | 16 => *b != b':',
            19 => *b != b'.',
            _ => !b.is_ascii_digit(),
        })
        || &local[17..19] >= "60"
    {
        return Err(BAD);
    }
    s.parse().map_err(|_| BAD)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pattern {
    first_day: String,
    days: usize,
    start: String,
    end: String,
    weekdays: Vec<i8>,
    excluded_dates: String,
}
pub(super) fn sessions(input: &Value, zone: &TimeZone, required: bool) -> Result<Vec<Slot>> {
    let rows = input["sessions"]
        .as_array()
        .filter(|v| (1..=60).contains(&v.len()))
        .ok_or(BAD)?;
    let now = Timestamp::now();
    let mut slots = vec![];
    for row in rows {
        if row.as_object().is_none_or(|o| o.len() != 2) {
            return Err(BAD);
        }
        let (start, end) = (
            moment(text(&row["starts_at"])?)?,
            moment(text(&row["ends_at"])?)?,
        );
        if start <= now || start >= end {
            return Err(BAD);
        }
        slots.push((start, end));
    }
    if !required && input.get("pattern").is_none() {
        return Ok(slots);
    }
    let p: Pattern = parse(input["pattern"].clone())?;
    let mut date = day(&p.first_day)?;
    let (start, end) = (clock(&p.start)?, clock(&p.end)?);
    if p.days != slots.len()
        || start >= end
        || p.excluded_dates.chars().count() > 1000
        || p.weekdays.is_empty()
        || p.weekdays
            .iter()
            .enumerate()
            .any(|(i, d)| !(1..=7).contains(d) || p.weekdays[..i].contains(d))
    {
        return Err(BAD);
    }
    let excluded = p
        .excluded_dates
        .split(|c: char| c.is_whitespace() || matches!(c, ';' | ','))
        .filter(|s| !s.is_empty())
        .map(day)
        .collect::<Result<std::collections::BTreeSet<_>>>()?;
    if excluded.len() > 60 {
        return Err(BAD);
    }
    let mut i = 0;
    for _ in 0..3660 {
        if p.weekdays.contains(&date.weekday().to_monday_one_offset()) && !excluded.contains(&date)
        {
            let at = |time| {
                zone.to_ambiguous_timestamp(date.to_datetime(time))
                    .unambiguous()
                    .map_err(|_| BAD)
            };
            if (at(start)?, at(end)?) != slots[i] {
                return Err(BAD);
            }
            i += 1;
            if i == slots.len() {
                return Ok(slots);
            }
        }
        date = date.tomorrow().map_err(|_| BAD)?;
    }
    Err(BAD)
}
pub(super) struct Run {
    pub class: Option<String>,
    room: Option<String>,
    location: Option<String>,
    pub slots: Vec<Slot>,
}
impl Run {
    pub fn new(
        class: Option<String>,
        mode: &str,
        venue: &str,
        config: &Value,
        slots: Vec<Slot>,
    ) -> Self {
        let room = (mode == "onsite" && !venue.trim_matches(' ').is_empty())
            .then(|| venue.trim_matches(' ').to_lowercase());
        let location = match config["mode"].as_str() {
            Some("onsite" | "hybrid") => config["venue_id"].as_str().map(str::to_owned),
            _ => None,
        };
        Self {
            class,
            room,
            location,
            slots,
        }
    }
}

#[derive(Hash, Eq, PartialEq)]
enum Resource {
    Class(String),
    Room(String),
    Location(String),
}
fn resources(
    class: Option<String>,
    room: Option<String>,
    location: Option<String>,
) -> impl Iterator<Item = Resource> {
    class
        .map(Resource::Class)
        .into_iter()
        .chain(room.map(Resource::Room))
        .chain(location.map(Resource::Location))
}

type Booking = (Slot, Option<(usize, usize)>);

// In start order, an earlier interval overlaps iff the furthest end is
// strictly later. Any shorter still-active interval already met the longest
// one when it started. Keep the original indices for stable error reporting.
fn mark_conflicts(bookings: &mut [Booking], level: u8, priorities: &mut [Vec<u8>]) {
    bookings.sort_unstable_by_key(|b| b.0.0);
    let mut longest: Option<Booking> = None;
    for &current in bookings.iter() {
        if let Some(previous) = longest
            && overlap(previous.0, current.0)
        {
            for (i, j) in [previous.1, current.1].into_iter().flatten() {
                priorities[i][j] = priorities[i][j].max(level);
            }
        }
        if longest.is_none_or(|b| b.0.1 < current.0.1) {
            longest = Some(current);
        }
    }
}
pub(super) fn overlap(a: Slot, b: Slot) -> bool {
    a.0 < b.1 && b.0 < a.1
}
pub(super) async fn conflicts(
    db: &mut PgConnection,
    runs: &[Run],
    replaced: &[String],
) -> Result<Vec<Value>> {
    let mut groups = std::collections::HashMap::<Resource, Vec<Booking>>::new();
    let mut priorities: Vec<_> = runs.iter().map(|r| vec![0; r.slots.len()]).collect();
    for (i, run) in runs.iter().enumerate() {
        let mut bookings: Vec<_> = run
            .slots
            .iter()
            .enumerate()
            .map(|(j, &slot)| (slot, Some((i, j))))
            .collect();
        mark_conflicts(&mut bookings, 3, &mut priorities);
        for key in resources(run.class.clone(), run.room.clone(), run.location.clone()) {
            groups.entry(key).or_default().extend_from_slice(&bookings);
        }
    }
    // A series can wait for an organisation lock. Recheck the earliest
    // slot after that wait, before accepting even a resource-free series.
    let mut windows: Vec<Slot> = runs
        .iter()
        .flat_map(|run| run.slots.iter().copied())
        .collect();
    windows.sort_unstable();
    let first = windows.first().ok_or(BAD)?.0;
    if first <= Timestamp::now() {
        return Err(BAD);
    }
    if !groups.is_empty() {
        // Merge [start,end) windows once. A long series can have months of
        // gaps. Skip unrelated sessions before decoding delivery settings.
        let mut merged: Vec<Slot> = Vec::with_capacity(windows.len());
        for slot in windows {
            if let Some(previous) = merged.last_mut()
                && slot.0 <= previous.1
            {
                previous.1 = previous.1.max(slot.1);
            } else {
                merged.push(slot);
            }
        }
        let last = merged.last().ok_or(BAD)?.1;
        let mut rows = sqlx::query(
            "select class_id::text,delivery_type,venue,defaults::text,config::text,starts_at::text,ends_at::text
             from private.calendar_recorded where not(id=any($1::text[]::uuid[]))
             and starts_at<$2::text::timestamptz and ends_at>$3::text::timestamptz limit $4")
            .bind(replaced).bind(utc(last)).bind(utc(first)).bind(LIMIT).fetch(db);
        let mut count = 0usize;
        while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
            let row = row?;
            count += 1;
            if count > MAX_PAYMENTS {
                return Err(ReadError::TooLarge);
            }
            let slot = (stamp(row.try_get(5)?)?, stamp(row.try_get(6)?)?);
            if slot.1 <= slot.0 {
                return Err(INVALID);
            }
            let index = merged.partition_point(|window| window.1 <= slot.0);
            if merged
                .get(index)
                .is_none_or(|&window| !overlap(window, slot))
            {
                continue;
            }
            let mut config = row
                .try_get::<Option<String>, _>(3)?
                .map(decode)
                .transpose()?
                .unwrap_or(Value::Null);
            if let Some(data) = row.try_get::<Option<String>, _>(4)?
                && let Value::Object(add) = decode(data)?
            {
                if let Some(base) = config.as_object_mut() {
                    base.extend(add);
                } else if config.is_null() {
                    config = Value::Object(add);
                }
            }
            let other = Run::new(
                row.try_get(0)?,
                row.try_get(1)?,
                row.try_get(2)?,
                &config,
                Vec::new(),
            );
            for key in resources(other.class, other.room, other.location) {
                if let Some(bookings) = groups.get_mut(&key) {
                    bookings.push((slot, None));
                }
            }
        }
    }
    for (key, mut bookings) in groups {
        let level = if matches!(key, Resource::Class(_)) {
            2
        } else {
            1
        };
        mark_conflicts(&mut bookings, level, &mut priorities);
    }
    let mut problems = vec![];
    for (i, sessions) in priorities.into_iter().enumerate() {
        for (j, priority) in sessions.into_iter().enumerate() {
            if priority != 0 {
                problems.push(json!({"run_no":i+1,"session_no":j+1,"reason":(["","room","class","session"][priority as usize])}))
            }
        }
    }
    Ok(problems)
}
