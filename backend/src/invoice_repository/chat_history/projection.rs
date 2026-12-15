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
