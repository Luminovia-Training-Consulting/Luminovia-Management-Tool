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

    let rows = sqlx::query(
        "select s.session_id::text,s.course_run_id::text,s.course_title,
         s.starts_at::text starts_at,s.ends_at::text ends_at,s.time_zone,s.venue,s.delivery_type,
         greatest((s.starts_at at time zone z.name)::date,$1::text::date)::text local_day
         from private.academy_timetable_slots s join pg_catalog.pg_timezone_names z on z.name=s.time_zone
         where tstzrange(s.starts_at,s.ends_at,'[)') && tstzrange(
             (($1::text::date)::timestamp at time zone 'UTC')-interval '24 hours',
             (($2::text::date+1)::timestamp at time zone 'UTC')+interval '24 hours','[)')
         and tstzrange(s.starts_at,s.ends_at,'[)') && tstzrange(
             ($1::text::date)::timestamp at time zone z.name,
             ($2::text::date+1)::timestamp at time zone z.name,'[)')
         and ($3::text is null or (s.starts_at,s.session_id)>($3::text::timestamptz,$4::text::uuid))
         order by s.starts_at,s.session_id limit 101",
    )
    .bind(&input.p_from)
    .bind(&input.p_until)
    .bind(cursor)
    .bind(cursor_id)
    .fetch_all(db)
    .await?;
    let next = if let Some(row) = rows.get(99).filter(|_| rows.len() > 100) {
        json!({"start":crate::invoice_repository::records::instant(row.try_get::<&str,_>("starts_at")?)?,"id":row.try_get::<&str,_>("session_id")?})
    } else {
        Value::Null
    };
    let items = rows
        .iter()
        .take(100)
        .map(|row| {
            Ok(json!({
                "session_id":row.try_get::<&str,_>("session_id")?,
                "course_run_id":row.try_get::<&str,_>("course_run_id")?,
                "course_title":row.try_get::<&str,_>("course_title")?,
                "starts_at":crate::invoice_repository::records::instant(row.try_get::<&str,_>("starts_at")?)?,
                "ends_at":crate::invoice_repository::records::instant(row.try_get::<&str,_>("ends_at")?)?,
                "time_zone":row.try_get::<&str,_>("time_zone")?,
                "venue":row.try_get::<Option<&str>,_>("venue")?,
                "delivery_type":row.try_get::<&str,_>("delivery_type")?,
                "local_day":row.try_get::<&str,_>("local_day")?,
            }))
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(json!({"rows":items,"next":next}))
}
