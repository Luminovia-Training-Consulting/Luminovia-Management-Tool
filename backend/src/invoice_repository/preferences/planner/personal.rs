#[path = "event_dao.rs"]
mod event_dao;
use super::super::calendar_effects;
use super::*;
use std::collections::BTreeSet;

#[derive(Deserialize, serde::Serialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "PersonalCalendarEventOccurrence")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Occurrence {
    starts_at: String,
    ends_at: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "CreateMyPersonalEventSeriesInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Create {
    p_request_id: String,
    p_title: String,
    p_description: String,
    p_meeting_url: String,
    p_time_zone: String,
    p_occurrences: Vec<Occurrence>,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "CancelMyFuturePersonalEventsInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Cancel {
    p_series_id: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "PersonalCalendarImportEvent"))]
pub(crate) struct ImportEvent {
    uid: String,
    title: String,
    description: Option<String>,
    starts_at: String,
    ends_at: String,
    time_zone: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "ImportMyCalendarInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Import {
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
    let mut checks = calendar_effects::Validation::default();
    checks.preload(db, false, start, end).await?;
    for &(a, b) in intervals {
        checks.available(db, false, a, b).await?;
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
    calendar_effects::check_zone(&c.p_time_zone)?;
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
    crate::invoice_repository::context_dao::Lock::actor(
        "",
        format!(":calendar-series:{}", request),
    )
    .acquire(&mut *db)
    .await?;
    if let Some((id, digest, count)) =
        crate::invoice_repository::projection_dao::planner_write_series_for_request_id(&request)
            .record_optional::<(String, Vec<u8>, i32)>(&mut *db)
            .await?
    {
        if hash != digest {
            return Err(STALE);
        }
        return Ok(json!({"series_id":id,"created":count}));
    }
    reserve(db, &slots).await?;
    let id = super::personal_dao::create(db, &request, hash, slots.len() as i32).await?;
    let (starts, ends): (Vec<_>, Vec<_>) = slots.iter().map(|(a, b)| (utc(*a), utc(*b))).unzip();
    let saved = calendar_dao::create_series(
        db,
        calendar_dao::Series {
            title,
            description: &c.p_description,
            meeting: &c.p_meeting_url,
            zone: &c.p_time_zone,
            id: &id,
            starts,
            ends,
        },
    )
    .await?;
    if saved != slots.len() as u64 {
        return Err(STALE);
    }
    Ok(json!({"series_id":id,"created":slots.len()}))
}
pub(in super::super) async fn cancel(db: &mut PgConnection, c: Cancel) -> Result<Value> {
    let id = key(&c.p_series_id)?;
    if !super::personal_dao::exists(db, &id).await? {
        return Err(DENIED);
    }
    let saved = event_dao::delete_future(db, &id, &utc(Timestamp::now())).await?;
    Ok(json!(saved))
}
pub(in super::super) async fn import(db: &mut PgConnection, batch: Import) -> Result<Value> {
    let count = batch.p_events.len();
    if !(1..=500).contains(&count) {
        return Err(BAD);
    }
    let mut seen = BTreeSet::new();
    let mut pending = Vec::new();
    for item in batch.p_events {
        if !(1..=1024).contains(&item.uid.chars().count()) {
            return Err(BAD);
        }
        let description = item.description.unwrap_or_default();
        validate(&item.title, &description, "")?;
        calendar_effects::check_zone(&item.time_zone)?;
        let slot = span(&item.starts_at, &item.ends_at)?;
        let uid = digest(&item.uid);
        if seen.insert(uid.clone()) {
            pending.push((uid, item.title, description, slot, item.time_zone))
        }
    }
    crate::invoice_repository::context_dao::Lock::actor("", ":calendar-import")
        .acquire(&mut *db)
        .await?;
    let known = super::personal_dao::known(db, seen.into_iter().collect())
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
    let created = calendar_dao::import_events(
        db,
        calendar_dao::Import {
            titles,
            descriptions,
            starts,
            ends,
            zones,
            hashes,
        },
    )
    .await? as usize;
    Ok(json!({"created":created,"skipped":count-created}))
}
