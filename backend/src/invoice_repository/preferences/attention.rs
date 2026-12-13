//! Quiet hours are local wall-clock intervals, including both occurrences
//! of the repeated hour when daylight saving ends.
use super::*;
use jiff::tz::TimeZone;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Quiet {
    enabled: bool,
    start_time: String,
    end_time: String,
    time_zone: String,
}
pub(super) fn minute(s: &str) -> Result<i32> {
    let [a, b, b':', c, d] = *s.as_bytes() else {
        return Err(BAD);
    };
    if ![a, b, c, d].iter().all(u8::is_ascii_digit) {
        return Err(BAD);
    }
    let h = (a - b'0') * 10 + b - b'0';
    let m = (c - b'0') * 10 + d - b'0';
    if h > 23 || m > 59 {
        return Err(BAD);
    }
    Ok(i32::from(h) * 60 + i32::from(m))
}
fn clock(m: i32) -> String {
    format!("{:02}:{:02}", m / 60, m % 60)
}
pub(super) async fn read(db: &mut PgConnection, _: Empty) -> Result<Value> {
    let r=sqlx::query("select enabled,starts_minute,ends_minute,time_zone,version,default_zone from private.personal_attention")
 .fetch_optional(db).await?.ok_or(ReadError::Denied)?;
    let enabled = r.try_get::<Option<bool>, _>("enabled")?.unwrap_or(false);
    let start = r
        .try_get::<Option<i32>, _>("starts_minute")?
        .unwrap_or(22 * 60);
    let end = r
        .try_get::<Option<i32>, _>("ends_minute")?
        .unwrap_or(7 * 60);
    let version = r.try_get::<Option<i32>, _>("version")?.unwrap_or(0);
    let zone = r
        .try_get::<Option<&str>, _>("time_zone")?
        .unwrap_or(r.try_get("default_zone")?);
    Ok(
        json!({"enabled":enabled,"start_time":clock(start),"end_time":clock(end),"time_zone":zone,"version":version}),
    )
}
pub(super) async fn save(db: &mut PgConnection, req: Update<Quiet>) -> Result<Value> {
    let Quiet {
        enabled,
        start_time,
        end_time,
        time_zone,
    } = req.p_payload;
    let version = req.p_expected_version;
    let start = minute(&start_time)?;
    let end = minute(&end_time)?;
    if start == end || version < 0 || TimeZone::get(&time_zone).is_err() {
        return Err(BAD);
    }
    let changed = if version == 0 {
        sqlx::query("insert into private.personal_write_attention(user_id,enabled,starts_minute,ends_minute,time_zone)
 values(auth.uid(),$1,$2,$3,$4)").bind(enabled).bind(start).bind(end).bind(time_zone).execute(&mut *db).await?
    } else {
        sqlx::query(
            "update private.personal_write_attention set enabled=$1,starts_minute=$2,
 ends_minute=$3,time_zone=$4,version=$5,updated_at=$6::text::timestamptz where version=$7",
        )
        .bind(enabled)
        .bind(start)
        .bind(end)
        .bind(time_zone)
        .bind(version.checked_add(1).ok_or(BAD)?)
        .bind(utc(Timestamp::now()))
        .bind(version)
        .execute(&mut *db)
        .await?
    };
    if changed.rows_affected() != 1 {
        return Err(STALE);
    }
    read(db, Empty {}).await
}

pub(super) async fn active(db: &mut PgConnection, now: Timestamp) -> Result<bool> {
    let Some((start, end, zone)) = sqlx::query_as::<_, (i32, i32, String)>(
        "select starts_minute,ends_minute,time_zone from private.personal_attention where enabled",
    )
    .fetch_optional(db)
    .await?
    else {
        return Ok(false);
    };
    let local = TimeZone::get(&zone).map_err(|_| INVALID)?.to_datetime(now);
    let clock = i32::from(local.hour()) * 60 + i32::from(local.minute());
    Ok(if start < end {
        (start..end).contains(&clock)
    } else {
        clock >= start || clock < end
    })
}
