//! Date windows in each course's local time zone, with a stable chronological cursor.
use super::{Actor, BAD, Result, uuid};
use jiff::{Timestamp, civil::Date};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Window {
    p_from: String,
    p_until: String,
    p_after_start: Option<String>,
    p_after_id: Option<String>,
}

fn date(value: &str) -> Result<Date> {
    let day = value.parse::<Date>().map_err(|_| BAD)?;
    (day.year() >= 1 && day.to_string() == value)
        .then_some(day)
        .ok_or(BAD)
}

pub(super) async fn read(db: &mut PgConnection, input: Window) -> Result<Value> {
    Actor::read(db)
        .await?
        .require(|a| a.operational || a.participant)?;
    let from = date(&input.p_from)?;
    let until = date(&input.p_until)?;
    if until < from
        || from.duration_until(until).as_secs() >= 31 * 86400
        || input.p_after_start.is_some() != input.p_after_id.is_some()
    {
        return Err(BAD);
    }
    let cursor = input
        .p_after_start
        .as_deref()
        .map(|value| value.parse::<Timestamp>().map_err(|_| BAD))
        .transpose()?
        .map(|stamp| stamp.to_string());
    let cursor_id = input.p_after_id.as_deref().map(uuid).transpose()?;

    use crate::invoice_repository::period::{midnight, utc};
    use jiff::tz::TimeZone;
    use std::collections::HashMap;
    // Offset-independent bounds retain use of the timestamp index. Continue
    // keyset scanning until we have the first visible row of the next page.
    let after = until.tomorrow().map_err(|_| BAD)?;
    let low = utc(midnight(
        from.yesterday().map_err(|_| BAD)?,
        &TimeZone::UTC,
    )?);
    let high = utc(midnight(
        after.tomorrow().map_err(|_| BAD)?,
        &TimeZone::UTC,
    )?);
    let mut zones = HashMap::new();
    let mut items = Vec::with_capacity(100);
    let mut last = cursor;
    let mut id = cursor_id;
    let mut page_next = None;
    loop {
        let mut rows = sqlx::query(
            "select s.session_id::text,s.course_run_id::text,s.course_title,
         s.starts_at::text starts_at,s.ends_at::text ends_at,s.time_zone,s.venue,s.delivery_type
         from private.academy_timetable_slots s
         where s.ends_at>$1::text::timestamptz and s.starts_at<$2::text::timestamptz
         and ($3::text is null or (s.starts_at,s.session_id)>($3::text::timestamptz,$4::text::uuid))
         order by s.starts_at,s.session_id limit 128",
        )
        .bind(&low)
        .bind(&high)
        .bind(&last)
        .bind(&id)
        .fetch(&mut *db);
        let mut scanned = 0;
        while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
            let row = row?;
            scanned += 1;
            // Drain the bounded result batch after finding the lookahead row,
            // so the connection is ready for its next use.
            if page_next.is_some() {
                continue;
            }
            let session_id = row.try_get::<&str, _>("session_id")?;
            let starts_at = crate::invoice_repository::records::instant(row.try_get("starts_at")?)?;
            let ends_at = crate::invoice_repository::records::instant(row.try_get("ends_at")?)?;
            let start = starts_at.parse::<Timestamp>().map_err(|_| super::INVALID)?;
            let end = ends_at.parse::<Timestamp>().map_err(|_| super::INVALID)?;
            last = Some(utc(start));
            id = Some(session_id.to_owned());
            let name = row.try_get::<&str, _>("time_zone")?;
            if !zones.contains_key(name) {
                let Ok(zone) = TimeZone::get(name) else {
                    continue;
                };
                zones.insert(
                    name.to_owned(),
                    (midnight(from, &zone)?, midnight(after, &zone)?, zone),
                );
            }
            let (a, b, zone) = &zones[name];
            if end <= *a || start >= *b || start >= end {
                continue;
            }
            if items.len() == 100 {
                let prev: &Value = &items[99];
                page_next = Some(json!({"start":prev["starts_at"],"id":prev["session_id"]}));
                continue;
            }
            let day = zone.to_datetime(start).date().max(from);
            items.push(json!({
                "session_id":session_id,
                "course_run_id":row.try_get::<&str,_>("course_run_id")?,
                "course_title":row.try_get::<&str,_>("course_title")?,
                "starts_at":starts_at,
                "ends_at":ends_at,
                "time_zone":name,
                "venue":row.try_get::<Option<&str>,_>("venue")?,
                "delivery_type":row.try_get::<&str,_>("delivery_type")?,
                "local_day":day.to_string(),
            }));
        }
        if let Some(next) = page_next {
            return Ok(json!({"rows":items,"next":next}));
        }
        if scanned < 128 {
            break;
        }
    }
    Ok(json!({"rows":items,"next":null}))
}
