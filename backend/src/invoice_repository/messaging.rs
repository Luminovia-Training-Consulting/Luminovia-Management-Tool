//! All reads and writes share the same room visibility boundary. Read markers
//! need only message IDs and timestamps, never plaintext or encryption keys.
use super::{
    InvoiceRepository, InvoiceSession, MAX_PAYMENTS, ReadError, arguments, parse_uuid_bytes,
    period::bounded, records::instant,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};

mod changes;
mod directory;
mod markers;
mod pins;

type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
const LIMIT: i64 = MAX_PAYMENTS as i64 + 1;

super::api_routes::api_routes! {
    MESSAGING_ROUTES,MessagingRequest,messaging;
    Filters(Empty),"chat_directory_filters",false,directory::filters;
    Direct(changes::Direct),"create_dm",true,changes::direct;
    General(Empty),"ensure_general_chat",true,changes::general;
    EditSettings(changes::Settings),"update_chat_group_settings",true,changes::settings;
    React(changes::Reaction),"react_to_message",true,changes::react;
    Hide(changes::Hide),"hide_chat_message",true,changes::hide;
    ClearHistory(Room),"clear_personal_chat",true,changes::clear;
    Retention(changes::Retention),"set_chat_retention_policy",true,changes::retention;
    Contacts(Empty),"chat_contacts",false,contacts;
    Members(Room),"chat_room_members",false,members;
    Mentions(Room),"chat_mention_candidates",false,mentions;
    Settings(Room),"chat_group_settings",false,settings;
    Policy(Policy),"chat_retention_policy",false,policy;
    Archives(Empty),"chat_personal_archives",false,archives;
    Archive(Archive),"set_chat_personal_archive",true,archive;
    Pins(Empty),"chat_pinned_rooms",false,pins::list;
    Pin(pins::Pin),"set_chat_pin",true,pins::set;
    Move(pins::Move),"move_chat_pin",true,pins::reorder;
    Unread(Room),"mark_chat_unread",true,markers::unread;
    Clear(Room),"clear_chat_manual_unread",true,markers::clear;
    Read(markers::Read),"mark_chat_read",true,markers::read;
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Room {
    p_room_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Policy {
    #[serde(deserialize_with = "Option::deserialize")]
    p_room_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Archive {
    p_room_id: String,
    p_archived: bool,
}

fn id(value: &str) -> Result<String> {
    parse_uuid_bytes(value).map_err(|_| BAD)?;
    Ok(value.to_ascii_lowercase())
}

async fn kind(db: &mut PgConnection, room: &str) -> Result<String> {
    sqlx::query_scalar("select kind from private.messaging_rooms where id=$1::text::uuid")
        .bind(room)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)
}

async fn contacts(db: &mut PgConnection, _: Empty) -> Result<Value> {
    // Stream one role per row in the database's display order. The
    // response limit counts people, so a row LIMIT could truncate the
    // final contact's roles or reject a valid multi-role directory.
    let mut rows = sqlx::query_as::<_, (String, String, String)>(
        "select c.id::text,c.display_name,c.role::text from private.messaging_contacts c
         order by c.display_name,c.id,c.role",
    )
    .fetch(db);
    let mut result = Vec::new();
    let mut current: Option<(String, String, Vec<String>)> = None;
    let contact = |(id, name, roles): (String, String, Vec<String>)| json!({"id":id,"display_name":name,"roles":roles});
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let (id, name, role) = row?;
        if let Some((previous, _, roles)) = current.as_mut()
            && *previous == id
        {
            if roles.last() != Some(&role) {
                roles.push(role);
            }
            continue;
        }
        if let Some(previous) = current.take() {
            result.push(contact(previous));
            if result.len() == MAX_PAYMENTS {
                return Err(ReadError::TooLarge);
            }
        }
        current = Some((id, name, vec![role]));
    }
    if let Some(last) = current {
        result.push(contact(last));
    }
    Ok(Value::Array(result))
}

async fn members(db: &mut PgConnection, p: Room) -> Result<Value> {
    let room = id(&p.p_room_id)?;
    kind(db, &room).await?;
    let rows: Vec<(String, String, String)> = sqlx::query_as(
        "select user_id::text,display_name,joined_at::text from private.messaging_members
         where room_id=$1::text::uuid order by display_name,user_id limit $2",
    )
    .bind(room)
    .bind(LIMIT)
    .fetch_all(db)
    .await?;
    let mut result = Vec::new();
    for (user, name, joined_at) in bounded(rows)? {
        result.push(json!({"user_id":user,"display_name":name,"joined_at":instant(&joined_at)?}));
    }
    Ok(Value::Array(result))
}

async fn mentions(db: &mut PgConnection, p: Room) -> Result<Value> {
    let room = id(&p.p_room_id)?;
    let room_kind = kind(db, &room).await?;
    let rows: Vec<(String, String, bool, bool)> = sqlx::query_as(
        "select user_id::text,display_name,general_staff,management from private.messaging_members
         where room_id=$1::text::uuid and active and not own order by display_name,user_id limit $2",
    )
    .bind(room)
    .bind(LIMIT)
    .fetch_all(db)
    .await?;
    let mut result = Vec::new();
    for (user, name, staff, management) in bounded(rows)? {
        let eligible = match room_kind.as_str() {
            "general" => staff,
            "topic" | "lecturer_course" => staff || management,
            _ => true,
        };
        if eligible {
            result.push(json!({"user_id":user,"display_name":name}));
        }
    }
    Ok(Value::Array(result))
}

async fn settings(db: &mut PgConnection, p: Room) -> Result<Value> {
    let (kind, title, description, version): (String, Option<String>, Option<String>, i64) =
        sqlx::query_as(
            "select kind,title,description,settings_version::bigint from private.messaging_rooms
             where id=$1::text::uuid",
        )
        .bind(id(&p.p_room_id)?)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    if !matches!(
        kind.as_str(),
        "topic" | "participant_course" | "lecturer_course"
    ) {
        return Err(DENIED);
    }
    Ok(json!({"title":title,"description":description,"version":version}))
}

async fn policy(db: &mut PgConnection, p: Policy) -> Result<Value> {
    let (default, version, admin, moderator): (i32, i32, bool, bool) = sqlx::query_as(
        "select hours::int,version::int,administrator,moderator from private.messaging_retention",
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    let (hours, version, edit) = if let Some(room) = p.p_room_id {
        let row = sqlx::query(
            "select kind,owned,retention_hours::int,retention_version::int
             from private.messaging_rooms where id=$1::text::uuid",
        )
        .bind(id(&room)?)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
        let owned = row.try_get::<Option<bool>, _>("owned")?.unwrap_or(false);
        let group = row.try_get::<&str, _>("kind")? != "dm";
        (
            row.try_get::<Option<i32>, _>("retention_hours")?,
            row.try_get::<i32, _>("retention_version")?,
            admin || (group && (owned || moderator)),
        )
    } else if admin {
        (Some(default), version, true)
    } else {
        return Err(DENIED);
    };
    Ok(json!({"hours":hours,"default_hours":default,"version":version,"can_edit":edit}))
}

async fn archives(db: &mut PgConnection, _: Empty) -> Result<Value> {
    let rows: Vec<String> = sqlx::query_scalar(
        "select id::text from private.messaging_rooms where personal_archived
         and kind in ('dm','topic') order by id limit $1",
    )
    .bind(LIMIT)
    .fetch_all(db)
    .await?;
    Ok(json!(bounded(rows)?))
}

async fn archive(db: &mut PgConnection, p: Archive) -> Result<Value> {
    let room = id(&p.p_room_id)?;
    sqlx::query("select id from private.messaging_write_profile for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query(
        "select room_id from private.messaging_write_archives where room_id=$1::text::uuid for update",
    )
    .bind(&room)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    if !matches!(kind(db, &room).await?.as_str(), "dm" | "topic") {
        return Err(BAD);
    }
    sqlx::query(
        "update private.messaging_write_archives set personal_archived=$2
         where room_id=$1::text::uuid returning room_id",
    )
    .bind(room)
    .bind(p.p_archived)
    .fetch_optional(db)
    .await?
    .ok_or(DENIED)?;
    Ok(Value::Null)
}
