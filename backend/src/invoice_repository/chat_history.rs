//! Internal chat transcript. The visibility views apply room, membership,
//! version and personal deletion filters before decryption.
use super::{
    InvoiceRepository, InvoiceSession, ReadError, arguments, chat, parse_uuid_bytes,
    period::{Cursor, bounded},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};

mod messages;
mod pins;
mod projection;
mod replies;
type Result<T> = std::result::Result<T, ReadError>;
const BAD: ReadError = ReadError::BadRequest;
const INVALID: ReadError = ReadError::Invalid;
const DENIED: ReadError = ReadError::Denied;
super::api_routes::api_routes! {
 CHAT_HISTORY_ROUTES,ChatHistoryRequest,chat_history;
 Context(messages::Context),"chat_history_context",false,messages::context;
 Page(messages::Page),"chat_history_page",false,messages::page;
 Messages(messages::List),"chat_messages",false,messages::plain;
 Mentions(messages::List),"chat_messages_with_mentions",false,messages::mentions;
 Replies(replies::Selection),"chat_reply_previews",false,replies::previews;
 RoomList(Empty),"chat_rooms_list",false,room_list;
 Rooms(Empty),"chat_rooms_with_manual_unread",false,rooms;
 Pins(Room),"chat_topic_pinned_messages",false,pins::list;
 Pin(pins::Change),"set_chat_topic_message_pin",true,pins::set;
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Room {
    p_room_id: String,
}
struct Scope {
    topic: bool,
    moderate: bool,
}
fn id(s: &str) -> Result<String> {
    parse_uuid_bytes(s).map_err(|_| BAD)?;
    Ok(s.to_ascii_lowercase())
}
fn text(v: &Value) -> Result<&str> {
    v.as_str().ok_or(INVALID)
}
fn fields(v: &Value, keys: &str) -> Value {
    Value::Object(
        keys.split_whitespace()
            .map(|k| (k.into(), v[k].clone()))
            .collect(),
    )
}
async fn scope(db: &mut PgConnection, room: &str) -> Result<Scope> {
    sqlx::query("select set_config('luminovia.history_room',$1,true)")
        .bind(id(room)?)
        .execute(&mut *db)
        .await?;
    let (kind, owner, moderator): (String, bool, bool) =
        sqlx::query_as("select kind::text,owned,moderator from private.history_room")
            .fetch_optional(db)
            .await?
            .ok_or(DENIED)?;
    Ok(Scope {
        topic: kind == "topic",
        moderate: kind != "dm" && (owner || moderator),
    })
}
fn preview(s: &str) -> String {
    let mut space = false;
    s.chars()
        .filter_map(|c| {
            if c.is_whitespace() {
                let emit = !space;
                space = true;
                emit.then_some(' ')
            } else {
                space = false;
                Some(c)
            }
        })
        .take(160)
        .collect()
}
async fn rooms(db: &mut PgConnection, _: Empty) -> Result<Value> {
    list(db, true).await
}

async fn room_list(db: &mut PgConnection, _: Empty) -> Result<Value> {
    list(db, false).await
}

pub(super) fn room_title(row: &sqlx::postgres::PgRow) -> Result<&str> {
    let title = if row.try_get::<&str, _>("kind")? == "dm" {
        row.try_get::<Option<&str>, _>("peer_title")?
    } else {
        row.try_get::<Option<&str>, _>("title")?
            .filter(|v| !v.is_empty())
            .or(row.try_get::<Option<&str>, _>("job_title")?)
    };
    Ok(title.unwrap_or_default())
}

async fn list(db: &mut PgConnection, previews: bool) -> Result<Value> {
    let rows = bounded(
        sqlx::query(
            "select room_id::text,kind,job_id::text,owner_id::text,title,last_message_at::text,
         muted,marked,personal_history_cleared,id::text,ciphertext,job_title,peer_title
         from private.history_room_list limit 50001",
        )
        .fetch_all(&mut *db)
        .await?,
    )?;
    // The watermark, hidden-message filter and membership stay in the
    // projection. Stream one room key per unread message without a row cap.
    let mut unread = std::collections::HashMap::<String, i64>::new();
    if !rows.is_empty() {
        let mut stream = sqlx::query_scalar::<_, String>(
            "select room_id::text from private.history_unread_facts",
        )
        .fetch(&mut *db);
        while let Some(key) = std::future::poll_fn(|cx| stream.as_mut().poll_next(cx)).await {
            *unread.entry(key?).or_default() += 1;
        }
    }
    let rows = if previews {
        projection::reveal(rows, projection::room).await?
    } else {
        rows.iter()
            .map(projection::room)
            .collect::<Result<Vec<_>>>()?
    };
    let mut data = Vec::with_capacity(rows.len());
    for r in rows {
        let deleted = r["personal_history_cleared"] == true && r["id"].is_null();
        let mut room = fields(&r, "kind title job_id owner_id last_message_at muted");
        room["unread_count"] = json!(
            unread
                .get(text(&r["room_id"])?)
                .copied()
                .unwrap_or_default()
        );
        room["id"] = r["room_id"].clone();
        if previews {
            room["personal_deleted"] = json!(deleted);
            room["manual_unread"] = json!(!deleted && r["marked"] == true);
            room["last_message_preview"] = json!(r["body"].as_str().map(preview));
        }
        data.push(room);
    }
    Ok(Value::Array(data))
}
