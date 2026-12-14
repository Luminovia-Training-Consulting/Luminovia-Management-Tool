//! Markers advance monotonically by (timestamp, UUID). Capture the statement
//! time before waiting for a row lock so newer manual flags survive a clear.
use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Read {
    p_room_id: String,
    p_message_id: Option<String>,
    p_muted: Option<bool>,
}

async fn lock(db: &mut PgConnection, room: &str) -> Result<String> {
    // Capture before waiting for the row lock so newer manual flags survive a clear.
    let started = jiff::Timestamp::now().to_string();
    sqlx::query(
        "select room_id from private.messaging_write_markers
         where room_id=$1::text::uuid for update",
    )
    .bind(room)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    kind(db, room).await?;
    Ok(started)
}

async fn clear_before(db: &mut PgConnection, room: &str, started: &str) -> Result<Value> {
    sqlx::query(
        "update private.messaging_write_markers set manual_unread_at=null
         where room_id=$1::text::uuid and manual_unread_at<=$2::text::timestamptz",
    )
    .bind(room)
    .bind(started)
    .execute(db)
    .await?;
    Ok(Value::Null)
}

pub(super) async fn clear(db: &mut PgConnection, p: Room) -> Result<Value> {
    let room = id(&p.p_room_id)?;
    let started = lock(db, &room).await?;
    clear_before(db, &room, &started).await
}

pub(super) async fn unread(db: &mut PgConnection, p: Room) -> Result<Value> {
    let room = id(&p.p_room_id)?;
    lock(db, &room).await?;
    sqlx::query(
        "update private.messaging_write_markers set manual_unread_at=$2::text::timestamptz
         where room_id=$1::text::uuid returning room_id",
    )
    .bind(room)
    .bind(jiff::Timestamp::now().to_string())
    .fetch_optional(db)
    .await?
    .ok_or(DENIED)?;
    Ok(Value::Null)
}

pub(super) async fn read(db: &mut PgConnection, p: Read) -> Result<Value> {
    let room = id(&p.p_room_id)?;
    let message = p.p_message_id.as_deref().map(id).transpose()?;
    let started = lock(db, &room).await?;
    if let Some(muted) = p.p_muted {
        sqlx::query(
            "update private.messaging_write_positions set muted=$2
             where room_id=$1::text::uuid returning room_id",
        )
        .bind(&room)
        .bind(muted)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
        if message.is_none() {
            return Ok(Value::Null);
        }
    }
    let position: Option<(String, String)> = sqlx::query_as(
        "select created_at::text,id::text from private.messaging_positions m
         where m.room_id=$1::text::uuid and ($2::text is null or m.id=$2::text::uuid)
         order by m.created_at desc,m.id desc limit 1",
    )
    .bind(&room)
    .bind(&message)
    .fetch_optional(&mut *db)
    .await?;
    if let Some((stamp, key)) = position {
        sqlx::query(
            "update private.messaging_write_positions
             set last_read_at=$2::text::timestamptz,last_read_message_id=$3::text::uuid
             where room_id=$1::text::uuid
             and (last_read_at,last_read_message_id)<($2::text::timestamptz,$3::text::uuid)",
        )
        .bind(&room)
        .bind(stamp)
        .bind(key)
        .execute(&mut *db)
        .await?;
    } else if message.is_some() {
        return Err(BAD);
    }
    clear_before(db, &room, &started).await
}
