use super::super::calendar_effects;
use super::*;
use std::collections::BTreeSet;

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Occurrence {
    starts_at: String,
    ends_at: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in super::super) struct Create {
    p_request_id: String,
    p_title: String,
    p_description: String,
    p_meeting_url: String,
    p_time_zone: String,
    p_occurrences: Vec<Occurrence>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in super::super) struct Cancel {
    p_series_id: String,
}
#[derive(Deserialize)]
struct ImportEvent {
    uid: String,
    title: String,
    description: Option<String>,
    starts_at: String,
    ends_at: String,
    time_zone: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in super::super) struct Import {
    p_events: Vec<ImportEvent>,
}

pub(super) fn validate(title: &str, description: &str, meeting: &str) -> Result<()> {
    if !(1..=200).contains(&title.trim_matches(' ').chars().count())
        || description.chars().count() > 10_000
        || (!meeting.is_empty() && !secure_url(meeting))
    {
        return Err(BAD);
    }
    Ok(())
}
pub(super) async fn reserve(
    db: &mut PgConnection,
    intervals: &[(Timestamp, Timestamp)],
) -> Result<()> {
    let Some(start) = intervals.iter().map(|(a, _)| *a).min() else {
        return Ok(());
    };
    let end = intervals.iter().map(|(_, b)| *b).max().ok_or(INVALID)?;
    // Take the same actor lock as the assignment writer for the duration of
    // the transition. Bookings touching at a boundary are allowed.
    calendar_effects::actor_mutex(db).await?;
    let blocked = sqlx::query_as::<_, (String, String)>(
        "select starts_at::text,ends_at::text from private.planner_reserved r
 where ends_at>$1::text::timestamptz and starts_at<$2::text::timestamptz order by r.starts_at",
    )
    .bind(utc(start))
    .bind(utc(end))
    .fetch_all(db)
    .await?;
    let mut requested = intervals.to_vec();
    requested.sort_unstable();
    let mut cursor = 0;
    for (a, b) in blocked {
        let (a, b) = (stamp(&a)?, stamp(&b)?);
        while cursor < requested.len() && requested[cursor].1 <= a {
            cursor += 1
        }
        if requested.get(cursor).is_some_and(|(first, _)| *first < b) {
            return Err(STALE);
        }
    }
    Ok(())
}
fn precise(s: &str) -> bool {
    let raw = s.as_bytes();
    let end = if s.ends_with('Z') {
        s.len().saturating_sub(1)
    } else {
        s.len().saturating_sub(6)
    };
    s.is_ascii()
        && raw.get(10) == Some(&b'T')
        && raw.get(16) == Some(&b':')
        && (end == 19
            || ((21..=26).contains(&end)
                && raw.get(19) == Some(&b'.')
                && raw[20..end].iter().all(u8::is_ascii_digit)))
}
pub(in super::super) async fn create(db: &mut PgConnection, c: Create) -> Result<Value> {
    let request = key(&c.p_request_id)?;
    let title = c.p_title.trim_matches(' ');
    validate(title, &c.p_description, &c.p_meeting_url)?;
    if !(1..=52).contains(&c.p_occurrences.len()) {
        return Err(BAD);
    }
    calendar_effects::Zones::default()
        .check(db, &c.p_time_zone)
        .await?;
    let mut slots = vec![];
    for item in &c.p_occurrences {
        if !precise(&item.starts_at) || !precise(&item.ends_at) {
            return Err(BAD);
        }
        slots.push(span(&item.starts_at, &item.ends_at)?);
    }
    slots.sort_unstable();
    if slots.windows(2).any(|p| p[0].1 > p[1].0) {
        return Err(BAD);
    }
    let hash = Sha256::digest(canonical(&json!([
        title,
        c.p_description,
        c.p_meeting_url,
        c.p_time_zone,
        c.p_occurrences
    ])))
    .to_vec();
    sqlx::query("select pg_advisory_xact_lock(hashtextextended(auth.uid()::text || ':calendar-series:' || $1,0))")
       .bind(&request).execute(&mut *db).await?;
    if let Some((id,digest,count))=sqlx::query_as::<_,(String,Vec<u8>,i32)>(
 "select id::text,payload_digest,created_count from private.planner_write_series where request_id=$1::text::uuid")
 .bind(&request).fetch_optional(&mut *db).await?{
 if hash!=digest{return Err(STALE)}
 return Ok(json!({"series_id":id,"created":count}))
 }
    reserve(db, &slots).await?;
    let id: String = sqlx::query_scalar(
        "insert into private.planner_write_series(user_id,request_id,payload_digest,created_count)
 values(auth.uid(),$1::text::uuid,$2,$3) returning id::text",
    )
    .bind(request)
    .bind(hash)
    .bind(slots.len() as i32)
    .fetch_one(&mut *db)
    .await?;
    let (starts, ends): (Vec<_>, Vec<_>) = slots.iter().map(|(a, b)| (utc(*a), utc(*b))).unzip();
    let saved = sqlx::query(crate::calendar_effects_sql::SERIES)
        .bind(title)
        .bind(c.p_description)
        .bind(c.p_meeting_url)
        .bind(c.p_time_zone)
        .bind(&id)
        .bind(starts)
        .bind(ends)
        .execute(db)
        .await?;
    if saved.rows_affected() != slots.len() as u64 {
        return Err(STALE);
    }
    Ok(json!({"series_id":id,"created":slots.len()}))
}
pub(in super::super) async fn cancel(db: &mut PgConnection, c: Cancel) -> Result<Value> {
    let id = key(&c.p_series_id)?;
    if !sqlx::query_scalar::<_, bool>(
        "select exists(select from private.planner_write_series where id=$1::text::uuid)",
    )
    .bind(&id)
    .fetch_one(&mut *db)
    .await?
    {
        return Err(DENIED);
    }
    let saved=sqlx::query("delete from private.planner_write_events where recurrence_series_id=$1::text::uuid and starts_at>$2::text::timestamptz")
 .bind(id).bind(utc(Timestamp::now())).execute(db).await?;
    Ok(json!(saved.rows_affected()))
}
pub(in super::super) async fn import(db: &mut PgConnection, batch: Import) -> Result<Value> {
    let count = batch.p_events.len();
    if !(1..=500).contains(&count) {
        return Err(BAD);
    }
    let mut seen = BTreeSet::new();
    let mut pending = Vec::new();
    let mut zones = calendar_effects::Zones::default();
    for item in batch.p_events {
        if !(1..=1024).contains(&item.uid.chars().count()) {
            return Err(BAD);
        }
        let description = item.description.unwrap_or_default();
        validate(&item.title, &description, "")?;
        zones.check(db, &item.time_zone).await?;
        let slot = span(&item.starts_at, &item.ends_at)?;
        let uid = digest(&item.uid);
        if seen.insert(uid.clone()) {
            pending.push((uid, item.title, description, slot, item.time_zone))
        }
    }
    sqlx::query(
        "select pg_advisory_xact_lock(hashtextextended(auth.uid()::text || ':calendar-import',0))",
    )
    .execute(&mut *db)
    .await?;
    let known = sqlx::query_scalar::<_, String>(
        "select import_key from private.planner_write_events where import_key=any($1::text[])",
    )
    .bind(seen.into_iter().collect::<Vec<_>>())
    .fetch_all(&mut *db)
    .await?
    .into_iter()
    .collect::<BTreeSet<_>>();
    pending.retain(|(uid, ..)| !known.contains(uid));
    if pending.is_empty() {
        return Ok(json!({"created":0,"skipped":count}));
    }
    reserve(db, &pending.iter().map(|e| e.3).collect::<Vec<_>>()).await?;
    let (mut hashes, mut titles, mut descriptions, mut starts, mut ends, mut zones) =
        (vec![], vec![], vec![], vec![], vec![], vec![]);
    for (hash, title, body, (a, b), zone) in pending {
        hashes.push(hash);
        titles.push(title);
        descriptions.push(body);
        starts.push(utc(a));
        ends.push(utc(b));
        zones.push(zone);
    }
    let created = sqlx::query(crate::calendar_effects_sql::IMPORT)
        .bind(titles)
        .bind(descriptions)
        .bind(starts)
        .bind(ends)
        .bind(zones)
        .bind(hashes)
        .execute(db)
        .await?
        .rows_affected() as usize;
    Ok(json!({"created":created,"skipped":count-created}))
}
