//! Own availability includes private notes. Shared windows deliberately
//! expose only the lecturer, type and interval.
mod wire_read_dao;
use super::calendar_effects;
use super::{
    super::{
        parse_uuid_bytes,
        period::{calendar_precision, stamp},
        records::instant,
    },
    *,
};
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "AvailabilityWindowInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Window {
    p_from: String,
    p_to: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "RemoveLecturerAvailabilityInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Delete {
    p_id: String,
    p_version: i32,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SaveLecturerAvailabilityInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Input {
    p_id: String,
    p_payload: Entry,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<i32>", optional))]
    p_version: i32,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "LecturerAvailabilityEntry"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Entry {
    kind: String,
    starts_at: String,
    ends_at: String,
    time_zone: String,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<String>", optional))]
    notes: String,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<bool>", optional))]
    share_with_management: bool,
}
pub(super) fn moment(raw: &str) -> Result<Timestamp> {
    let s = raw.as_bytes();
    if !(s.last() == Some(&b'Z')
        || (s.len() >= 6 && matches!(s[s.len() - 6], b'+' | b'-') && s[s.len() - 3] == b':'))
    {
        return Err(BAD);
    }
    raw.parse().map_err(|_| BAD)
}
pub(super) async fn mine(db: &mut PgConnection, w: Window) -> Result<Value> {
    list(db, w, false).await
}
pub(super) async fn shared(db: &mut PgConnection, w: Window) -> Result<Value> {
    list(db, w, true).await
}
async fn list(db: &mut PgConnection, w: Window, shared: bool) -> Result<Value> {
    let start = calendar_precision(moment(&w.p_from)?)?;
    let end = calendar_precision(moment(&w.p_to)?)?;
    let days = if shared { 93_i64 } else { 366 };
    if start >= end
        || end.as_microsecond() - start.as_microsecond() > (days * 24 + 2) * 3_600_000_000
    {
        return Err(BAD);
    }
    if shared && !wire_read_dao::shared_capability(db).await? {
        return Err(ReadError::Denied);
    }
    let rows = wire_read_dao::windows(db, shared, utc(start), utc(end)).await?;
    let mut list = Vec::with_capacity(rows.len());
    for r in rows {
        let text = |key: &str| r.try_get::<&str, _>(key);
        let mut item = json!({"id":text("id")?,"user_id":text("user_id")?,"kind":text("kind")?,
            "starts_at":instant(text("starts_at")?)?,"ends_at":instant(text("ends_at")?)?,"time_zone":text("time_zone")?});
        if shared {
            item["display_name"] = json!(text("display_name")?)
        } else {
            item["notes"] = json!(text("notes")?);
            item["share_with_management"] = json!(r.try_get::<bool, _>("share_with_management")?);
            item["version"] = json!(r.try_get::<i32, _>("version")?);
            for name in ["created_at", "updated_at"] {
                item[name] = json!(instant(text(name)?)?)
            }
        }
        list.push(item)
    }
    Ok(Value::Array(list))
}
async fn audit(db: &mut PgConnection, action: &str, id: &str, details: Value) -> Result<()> {
    crate::invoice_repository::journal_dao::PERSONAL_WRITE_EVENTS
        .record(db, action, id, &details)
        .await?;
    Ok(())
}
pub(super) async fn save(db: &mut PgConnection, input: Input) -> Result<Value> {
    calendar_effects::profile(db).await?;
    calendar_effects::actor_mutex(db).await?;
    save_locked(db, input, &mut calendar_effects::Validation::default()).await
}

pub(super) async fn save_locked(
    db: &mut PgConnection,
    input: Input,
    calendar: &mut calendar_effects::Validation,
) -> Result<Value> {
    let id = input.p_id.to_ascii_lowercase();
    parse_uuid_bytes(&id).map_err(|_| BAD)?;
    let expected = input.p_version;
    let entry = input.p_payload;
    let start = calendar_precision(moment(&entry.starts_at)?)?;
    let end = calendar_precision(moment(&entry.ends_at)?)?;
    if expected < 0
        || !matches!(entry.kind.as_str(), "available" | "unavailable")
        || start >= end
        || entry.notes.chars().count() > 2000
    {
        return Err(BAD);
    }
    if !wire_read_dao::staff_capability(db).await? {
        return Err(ReadError::Denied);
    }
    calendar_effects::check_zone(&entry.time_zone)?;
    let before = crate::invoice_repository::projection_dao::personal_write_availability_for_id(&id)
        .row_optional(&mut *db)
        .await?;
    let event = if let Some(row) = before {
        let actual: i32 = row.try_get("version")?;
        if expected == 0
            && actual == 1
            && row.try_get::<&str, _>("kind")? == entry.kind
            && stamp(row.try_get("starts_at")?)? == start
            && stamp(row.try_get("ends_at")?)? == end
            && row.try_get::<&str, _>("time_zone")? == entry.time_zone
            && row.try_get::<&str, _>("notes")? == entry.notes
            && row.try_get::<bool, _>("share_with_management")? == entry.share_with_management
        {
            return Ok(Value::String(id));
        }
        if expected != actual {
            return Err(STALE);
        }
        "availability.updated"
    } else {
        if expected != 0 {
            return Err(ReadError::Denied);
        }
        "availability.created"
    };
    if entry.kind == "unavailable" {
        calendar.available(db, true, start, end).await?;
    }
    let now = utc(Timestamp::now());
    let edit = if expected == 0 {
        None
    } else {
        Some((expected, expected.checked_add(1).ok_or(BAD)?, now.as_str()))
    };
    if calendar_dao::save_availability(
        db,
        calendar_dao::Availability {
            id: &id,
            kind: &entry.kind,
            start: utc(start),
            end: utc(end),
            zone: &entry.time_zone,
            notes: &entry.notes,
            share: entry.share_with_management,
        },
        edit,
    )
    .await?
        != 1
    {
        return Err(STALE);
    }
    audit(db,event,&id,json!({"kind":entry.kind,"shared_with_management":entry.share_with_management,"previous_version":expected})).await?;
    Ok(Value::String(id))
}
pub(super) async fn remove(db: &mut PgConnection, input: Delete) -> Result<Value> {
    calendar_effects::profile(db).await?;
    calendar_effects::actor_mutex(db).await?;
    remove_locked(db, input).await
}
pub(super) async fn remove_locked(db: &mut PgConnection, input: Delete) -> Result<Value> {
    let id = input.p_id;
    parse_uuid_bytes(&id).map_err(|_| BAD)?;
    let version: i32 =
        crate::invoice_repository::projection_dao::personal_write_availability_for_id_locked(&id)
            .scalar_optional(&mut *db)
            .await?
            .ok_or(ReadError::Denied)?;
    if version != input.p_version {
        return Err(STALE);
    }
    let result = crate::invoice_repository::mutation_dao::delete_personal_write_availability(
        &mut *db, &id, version,
    )
    .await?;
    if result.rows_affected() != 1 {
        return Err(STALE);
    }
    audit(db, "availability.removed", &id, json!({})).await?;
    Ok(Value::Null)
}
