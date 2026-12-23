//! Internal chat transcript. The visibility views apply room, membership,
//! version and personal deletion filters before decryption.
use super::{
    InvoiceRepository, InvoiceSession, ReadError, arguments, chat, parse_uuid_bytes, period::Cursor,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};

mod dao;
pub(super) use dao::seek;
pub(crate) mod messages;
pub(crate) mod pins;
mod projection {
    //! Build the response only from fields admitted by the route's visibility
    //! view. Ciphertext stays outside the JSON even before public field filtering.
    use super::*;
    use crate::invoice_repository::records::instant;
    use sqlx::postgres::PgRow;

    fn time(row: &PgRow, key: &str) -> Result<Option<String>> {
        row.try_get::<Option<&str>, _>(key)?
            .map(instant)
            .transpose()
    }

    pub(super) fn room(r: &PgRow) -> Result<Value> {
        Ok(json!({
            "id":r.try_get::<Option<&str>,_>("id")?,
            "room_id":r.try_get::<&str,_>("room_id")?,
            "kind":r.try_get::<&str,_>("kind")?,
            "title":room_title(r)?,
            "job_id":r.try_get::<Option<&str>,_>("job_id")?,
            "owner_id":r.try_get::<Option<&str>,_>("owner_id")?,
            "last_message_at":last_activity(r)?.map(instant).transpose()?,
            "muted":r.try_get::<bool,_>("muted")?,
            "marked":r.try_get::<bool,_>("marked")?,
            "personal_history_cleared":r.try_get::<bool,_>("personal_history_cleared")?
        }))
    }

    pub(super) fn message(r: &PgRow) -> Result<Value> {
        Ok(json!({
            "id":r.try_get::<&str,_>("id")?,
            "room_id":r.try_get::<&str,_>("room_id")?,
            "sender_id":r.try_get::<&str,_>("sender_id")?,
            "sender_name":r.try_get::<&str,_>("sender_name")?,
            "document_id":r.try_get::<Option<&str>,_>("document_id")?,
            "created_at":instant(r.try_get("created_at")?)?,
            "edited_at":time(r,"edited_at")?,
            "deleted_at":time(r,"deleted_at")?,
            "content_version":r.try_get::<i32,_>("content_version")?
        }))
    }

    pub(super) fn pin(r: &PgRow) -> Result<Value> {
        Ok(json!({
            "id":r.try_get::<&str,_>("id")?,
            "sender_name":r.try_get::<&str,_>("sender_name")?,
            "created_at":instant(r.try_get("created_at")?)?
        }))
    }

    pub(super) fn parent(r: &PgRow) -> Result<Value> {
        Ok(json!({
            "id":r.try_get::<Option<&str>,_>("id")?,
            "child_id":r.try_get::<&str,_>("child_id")?,
            "room_id":r.try_get::<&str,_>("room_id")?,
            "sender_name":r.try_get::<Option<&str>,_>("sender_name")?
        }))
    }

    pub(super) async fn reveal(
        rows: Vec<PgRow>,
        fields: fn(&PgRow) -> Result<Value>,
    ) -> Result<Vec<Value>> {
        let mut output = Vec::with_capacity(rows.len());
        let mut rows = rows.into_iter();
        while !rows.as_slice().is_empty() {
            let mut inputs = Vec::new();
            let mut selected = Vec::new();
            for row in rows.by_ref().take(100) {
                // Bind the ciphertext to its real message and room, never to
                // request IDs or to the child of a quoted parent.
                if let Some(cipher) = row.try_get::<Option<String>, _>("ciphertext")? {
                    let key = row.try_get::<&str, _>("id")?;
                    let room = row.try_get::<&str, _>("room_id")?;
                    inputs.push((format!("message:{key}:{room}:body"), cipher));
                    selected.push(output.len());
                }
                output.push(fields(&row)?);
            }
            if inputs.is_empty() {
                continue;
            }
            let clear = chat::decrypt_batch(inputs).await?;
            if clear.len() != selected.len() {
                return Err(INVALID);
            }
            for (index, body) in selected.into_iter().zip(clear) {
                output[index]["body"] = Value::String(body);
            }
        }
        Ok(output)
    }
}
pub(crate) mod replies;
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
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "ChatHistoryEmptyInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Empty {}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "ChatHistoryRoomInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Room {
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
    local_context!(&mut *db, "history_room" => id(room)?).await?;
    let (kind, owner, moderator): (String, bool, bool) =
        crate::invoice_repository::projection_dao::history_room()
            .record_optional(db)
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

// A personal clear makes physical history unavailable. Never fall back to
// hidden activity, even when there are no remaining visible messages.
fn last_activity(row: &sqlx::postgres::PgRow) -> Result<Option<&str>> {
    let key = if row.try_get::<bool, _>("personal_history_cleared")? {
        "visible_at"
    } else {
        "physical_at"
    };
    Ok(row.try_get(key)?)
}

async fn list(db: &mut PgConnection, previews: bool) -> Result<Value> {
    // Consume encrypted room previews in small batches. The decryptor uses
    // its own restricted key pool, never this streaming connection.
    let mut ranked = Vec::new();
    {
        // Release activation installs the reader before starting the API.
        // Consume its private ordering facts directly without a catalog probe.
        let mut stream = dao::rooms(db, previews);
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
                let activity = last_activity(row)?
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
        ranked.sort_unstable_by_key(|(key, _)| *key);
    }
    let mut data: Vec<_> = ranked.into_iter().map(|(_, room)| room).collect();
    if !data.is_empty() {
        // Allocate one counter per room, never one String per unread message.
        let room_ids = data
            .iter()
            .map(|room| text(&room["id"]))
            .collect::<Result<Vec<_>>>()?;
        let mut positions = std::collections::HashMap::with_capacity(room_ids.len());
        for (index, room_id) in room_ids.iter().enumerate() {
            if positions.insert(*room_id, index).is_some() {
                return Err(INVALID);
            }
        }
        let mut totals = vec![0i64; data.len()];
        let mut stream = dao::unread(db, &room_ids);
        while let Some(row) = std::future::poll_fn(|cx| stream.as_mut().poll_next(cx)).await {
            let row = row?;
            if let Some(&index) = positions.get(row.try_get::<&str, _>(0)?) {
                totals[index] += 1;
            }
        }
        drop(stream);
        drop(positions);
        for (room, total) in data.iter_mut().zip(totals) {
            room["unread_count"] = json!(total);
        }
    }
    Ok(Value::Array(data))
}
