//! Internal chat transcript. The visibility views apply room, membership,
//! version and personal deletion filters before decryption.
use super::{
    InvoiceRepository, InvoiceSession, ReadError, arguments, chat, parse_uuid_bytes, period::Cursor,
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
fn fields(v: &mut Value, keys: &str) -> Value {
    Value::Object(
        keys.split_whitespace()
            .map(|k| (k.into(), v[k].take()))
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
    // Consume encrypted room previews in small batches. The decryptor uses
    // its own restricted key pool, never this streaming connection.
    let mut ranked = Vec::new();
    {
        // A rolling update may still have the previous (already ordered) reader.
        // Check the view shape before the stream, never retry a failed transaction.
        let native: bool = sqlx::query_scalar(
            "select exists(select from pg_catalog.pg_attribute
            where attrelid='private.history_room_list'::regclass
            and attname='empty_room_created_at' and not attisdropped)",
        )
        .fetch_one(&mut *db)
        .await?;
        macro_rules! rooms {
            ($created:literal) => {concat!(
              "select room_id::text,kind,job_id::text,owner_id::text,title,last_message_at::text,
               muted,marked,personal_history_cleared,id::text,ciphertext,job_title,peer_title,",
              $created," from private.history_room_list limit 50001"
            )};
        }
        let mut stream = sqlx::query(if native {
            rooms!("empty_room_created_at::text")
        } else {
            rooms!("null::text as empty_room_created_at")
        })
        .fetch(&mut *db);
        loop {
            let mut batch = Vec::with_capacity(100);
            while batch.len() < 100 {
                let Some(row) = std::future::poll_fn(|cx| stream.as_mut().poll_next(cx)).await
                else {
                    break;
                };
                if ranked.len() + batch.len() >= super::MAX_PAYMENTS {
                    return Err(ReadError::TooLarge);
                }
                batch.push(row?);
            }
            let end = batch.len() < 100;
            // The reader masks physical activity after a personal clear. Only
            // rooms without a visible message receive the creation fallback.
            // Keep the sort key private, separate from the public timestamp.
            let mut keys = Vec::with_capacity(batch.len());
            for row in &batch {
                if !native {
                    keys.push((std::cmp::Reverse(0i128), [0; 16]));
                    continue;
                }
                let activity = row
                    .try_get::<Option<&str>, _>("last_message_at")?
                    .or(row.try_get("empty_room_created_at")?)
                    .ok_or(INVALID)?;
                let instant = match activity {
                    "infinity" => i128::MAX,
                    "-infinity" => i128::MIN,
                    value => super::period::stamp(value)?.as_nanosecond(),
                };
                let id = parse_uuid_bytes(row.try_get("room_id")?).map_err(|_| INVALID)?;
                keys.push((std::cmp::Reverse(instant), id));
            }
            let rooms = if previews {
                projection::reveal(batch, projection::room).await?
            } else {
                batch
                    .iter()
                    .map(projection::room)
                    .collect::<Result<Vec<_>>>()?
            };
            for (key, mut row) in keys.into_iter().zip(rooms) {
                let mut room = fields(&mut row, "kind title job_id owner_id last_message_at muted");
                room["id"] = row["room_id"].take();
                if previews {
                    let deleted = row["personal_history_cleared"] == true && row["id"].is_null();
                    room["personal_deleted"] = json!(deleted);
                    room["manual_unread"] = json!(!deleted && row["marked"] == true);
                    room["last_message_preview"] = json!(row["body"].as_str().map(preview));
                }
                ranked.push((key, room));
            }
            if end {
                break;
            }
        }
        if native {
            ranked.sort_unstable_by_key(|(key, _)| *key);
        }
    }
    let mut data: Vec<_> = ranked.into_iter().map(|(_, room)| room).collect();
    if !data.is_empty() {
        // Allocate one counter per room, never one String per unread message.
        let room_ids = data
            .iter()
            .map(|room| text(&room["id"]).map(str::to_owned))
            .collect::<Result<Vec<_>>>()?;
        let mut positions = std::collections::HashMap::with_capacity(room_ids.len());
        for (index, room_id) in room_ids.iter().enumerate() {
            if positions.insert(room_id.as_str(), index).is_some() {
                return Err(INVALID);
            }
        }
        let mut totals = vec![0i64; data.len()];
        let mut stream = sqlx::query(
            "select room_id::text from private.history_unread_facts
             where room_id=any($1::text[]::uuid[])",
        )
        .bind(&room_ids)
        .fetch(db);
        while let Some(row) = std::future::poll_fn(|cx| stream.as_mut().poll_next(cx)).await {
            let row = row?;
            if let Some(&index) = positions.get(row.try_get::<&str, _>(0)?) {
                totals[index] += 1;
            }
        }
        drop(positions);
        for (room, total) in data.iter_mut().zip(totals) {
            room["unread_count"] = json!(total);
        }
    }
    Ok(Value::Array(data))
}
