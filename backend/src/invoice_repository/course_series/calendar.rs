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
    fn priority(&self, other: &Run) -> u8 {
        if self.class.is_some() && self.class == other.class {
            2
        } else if self.room.is_some() && self.room == other.room
            || self.location.is_some() && self.location == other.location
        {
            1
        } else {
            0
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
    let mut recorded = Vec::new();
    let first = runs
        .iter()
        .flat_map(|r| &r.slots)
        .map(|s| s.0)
        .min()
        .ok_or(BAD)?;
    let last = runs
        .iter()
        .flat_map(|r| &r.slots)
        .map(|s| s.1)
        .max()
        .ok_or(BAD)?;
    for row in bounded(sqlx::query("select class_id::text,delivery_type,venue,defaults::text,config::text,starts_at::text,ends_at::text from private.calendar_recorded where not(id=any($1::text::uuid[])) and starts_at<$2::text::timestamptz and ends_at>$3::text::timestamptz limit $4")
 .bind(format!("{{{}}}",replaced.join(","))).bind(utc(last)).bind(utc(first)).bind(LIMIT).fetch_all(db).await?)?{
 let mut config=decode(row.try_get::<Option<String>,_>(3)?.unwrap_or_else(||"null".into()))?;
 if let Some(override_data)=row.try_get::<Option<String>,_>(4)?{
 if let (Some(base),Some(add))=(config.as_object_mut(),decode(override_data)?.as_object()){base.extend(add.clone());}
 }
 recorded.push(Run::new(row.try_get(0)?,row.try_get(1)?,row.try_get(2)?,&config,vec![(stamp(row.try_get(5)?)?,stamp(row.try_get(6)?)?)]));
 }
    let mut problems = vec![];
    for (i, r) in runs.iter().enumerate() {
        for (j, &slot) in r.slots.iter().enumerate() {
            let mut priority = 0;
            for (k, other) in runs.iter().chain(&recorded).enumerate() {
                let level = if k == i { 3 } else { r.priority(other) };
                if level > priority
                    && other
                        .slots
                        .iter()
                        .enumerate()
                        .any(|(l, &s)| (k != i || l != j) && overlap(slot, s))
                {
                    priority = level
                }
            }
            if priority != 0 {
                problems.push(json!({"run_no":i+1,"session_no":j+1,"reason":(["","room","class","session"][priority as usize])}))
            }
        }
    }
    Ok(problems)
}
