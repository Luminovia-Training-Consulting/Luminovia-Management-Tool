//! Own availability includes private notes. Shared windows deliberately
//! expose only the lecturer, type and interval.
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
#[serde(deny_unknown_fields)]
pub(super) struct Window {
    p_from: String,
    p_to: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Delete {
    p_id: String,
    p_version: i32,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Input {
    p_id: String,
    p_payload: Entry,
    #[serde(default)]
    p_version: i32,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    kind: String,
    starts_at: String,
    ends_at: String,
    time_zone: String,
    #[serde(default)]
    notes: String,
    #[serde(default)]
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
    let query = if shared {
        sqlx::query("select id from private.personal_capabilities where shared")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(ReadError::Denied)?;
        "select id::text,user_id::text,display_name,kind,starts_at::text,ends_at::text,time_zone
         from private.personal_shared a where a.starts_at<$2::text::timestamptz and a.ends_at>$1::text::timestamptz
         order by a.starts_at,a.user_id,a.id limit 1000"
    } else {
        "select id::text,user_id::text,kind,starts_at::text,ends_at::text,time_zone,notes,share_with_management,
          version,created_at::text,updated_at::text from private.personal_availability a
          where a.starts_at<$2::text::timestamptz and a.ends_at>$1::text::timestamptz order by a.starts_at,a.id limit 500"
    };
    let rows = sqlx::query(query)
        .bind(utc(start))
        .bind(utc(end))
        .fetch_all(db)
        .await?;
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
    sqlx::query(
        "insert into private.personal_write_events(actor_id,action,resource_id,details)
        values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
    )
    .bind(action)
    .bind(id)
    .bind(details.to_string())
    .execute(db)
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
    zones: &mut calendar_effects::Validation,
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
    sqlx::query("select id from private.personal_capabilities where staff")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(ReadError::Denied)?;
    zones.check(db, &entry.time_zone).await?;
    let before = sqlx::query(
        "select version,kind,starts_at::text,ends_at::text,time_zone,notes,share_with_management
        from private.personal_write_availability where id=$1::text::uuid for update",
    )
    .bind(&id)
    .fetch_optional(&mut *db)
    .await?;
    let (query, event) = if let Some(row) = before {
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
        (
            crate::calendar_effects_sql::AVAILABLE_EDIT,
            "availability.updated",
        )
    } else {
        if expected != 0 {
            return Err(ReadError::Denied);
        }
        (
            crate::calendar_effects_sql::AVAILABLE_CREATE,
            "availability.created",
        )
    };
    if entry.kind == "unavailable" {
        zones.available(db, true, start, end).await?;
    }
    let mut cmd = sqlx::query(query)
        .bind(&id)
        .bind(&entry.kind)
        .bind(utc(start))
        .bind(utc(end))
        .bind(entry.time_zone)
        .bind(entry.notes)
        .bind(entry.share_with_management);
    if expected != 0 {
        cmd = cmd
            .bind(expected.checked_add(1).ok_or(BAD)?)
            .bind(utc(Timestamp::now()))
            .bind(expected)
    }
    if cmd.execute(&mut *db).await?.rows_affected() != 1 {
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
    let version:i32=sqlx::query_scalar("select version from private.personal_write_availability where id=$1::text::uuid for update")
        .bind(&id).fetch_optional(&mut *db).await?.ok_or(ReadError::Denied)?;
    if version != input.p_version {
        return Err(STALE);
    }
    let result = sqlx::query(
        "delete from private.personal_write_availability where id=$1::text::uuid and version=$2",
    )
    .bind(&id)
    .bind(version)
    .execute(&mut *db)
    .await?;
    if result.rows_affected() != 1 {
        return Err(STALE);
    }
    audit(db, "availability.removed", &id, json!({})).await?;
    Ok(Value::Null)
}
