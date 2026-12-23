//! Date windows in each course's local time zone, with a stable chronological cursor.
use super::{Actor, BAD, Result, uuid};
use jiff::{Timestamp, civil::Date};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
mod dao;

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "AcademyTimetableInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Window {
    p_from: String,
    p_until: String,
    #[cfg_attr(feature = "ts-bindings", ts(optional))]
    p_after_start: Option<String>,
    #[cfg_attr(feature = "ts-bindings", ts(optional))]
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
        let scanned = dao::visit_page(
            db,
            &low,
            &high,
            last.as_deref()
                .zip(id.as_deref())
                .map(|(at, id)| (at.to_owned(), id.to_owned())),
            |row| {
                // Drain the bounded result batch after finding the lookahead row,
                // so the connection is ready for its next use.
                if page_next.is_some() {
                    return Ok(());
                }
                let session_id = row.try_get::<&str, _>("session_id")?;
                let starts_at =
                    crate::invoice_repository::records::instant(row.try_get("starts_at")?)?;
                let ends_at = crate::invoice_repository::records::instant(row.try_get("ends_at")?)?;
                let start = starts_at.parse::<Timestamp>().map_err(|_| super::INVALID)?;
                let end = ends_at.parse::<Timestamp>().map_err(|_| super::INVALID)?;
                last = Some(utc(start));
                id = Some(session_id.to_owned());
                let name = row.try_get::<&str, _>("time_zone")?;
                if !zones.contains_key(name) {
                    let Ok(zone) = TimeZone::get(name) else {
                        return Ok(());
                    };
                    zones.insert(
                        name.to_owned(),
                        (midnight(from, &zone)?, midnight(after, &zone)?, zone),
                    );
                }
                let (a, b, zone) = &zones[name];
                if end <= *a || start >= *b || start >= end {
                    return Ok(());
                }
                if items.len() == 100 {
                    let prev: &Value = &items[99];
                    page_next = Some(json!({"start":prev["starts_at"],"id":prev["session_id"]}));
                    return Ok(());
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
                Ok(())
            },
        )
        .await?;
        if let Some(next) = page_next {
            return Ok(json!({"rows":items,"next":next}));
        }
        if scanned < 128 {
            break;
        }
    }
    Ok(json!({"rows":items,"next":null}))
}
