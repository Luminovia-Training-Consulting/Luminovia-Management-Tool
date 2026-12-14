use super::*;
use md5::{Digest as _, Md5};
use std::fmt::Write;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Batch {
    p_room_id: String,
    p_document: Value,
    p_request_id: String,
    #[serde(default)]
    p_apply: bool,
}
// Preserve the sender's existing per-message idempotency keys.
fn client_id(request: &str, position: usize) -> String {
    let hash = Md5::digest(format!("chat-draft-import:{request}:{position}").as_bytes());
    let mut id = String::with_capacity(36);
    for (i, b) in hash.iter().enumerate() {
        if matches!(i, 4 | 6 | 8 | 10) {
            id.push('-');
        }
        let _ = write!(id, "{b:02x}");
    }
    id
}
pub(super) async fn batch(db: &mut PgConnection, q: Batch) -> Result<Value> {
    let scope = Scope::load(db, &q.p_room_id).await?;
    let request = uuid(&q.p_request_id)?;
    let data = q.p_document;
    if data.as_object().is_none_or(|o| o.len() != 3)
        || data["format"] != "luminovia.chat.message-drafts"
        || data["version"] != 1
    {
        return Err(BAD);
    }
    let messages = data["messages"].as_array().ok_or(BAD)?;
    if !(1..=5).contains(&messages.len()) {
        return Err(BAD);
    }
    let encoded = canonical(&data);
    if encoded.len() > 165000 {
        return Err(BAD);
    }
    let mut bodies = Vec::new();
    for m in messages {
        let body = m["body"].as_str().ok_or(BAD)?;
        if m.as_object().is_none_or(|o| o.len() != 1)
            || body.trim().is_empty()
            || body.chars().count() > 8000
        {
            return Err(BAD);
        }
        bodies.push(body);
    }
    if q.p_apply {
        let scope = scope.lock(db, true).await?;
        let data = format!("chat-draft-import:{}:{}", scope.id, digest(&encoded));
        let previous:Option<String>=sqlx::query_scalar("select request_fingerprint from private.archives_draft_receipts where request_id=$1::text::uuid")
 .bind(&request).fetch_optional(&mut *db).await?;
        if let Some(proof) = previous {
            if chat::fingerprint(db, &scope.actor, &data, Some(version(&proof)?)).await? != proof {
                return Err(CONFLICT);
            }
        } else {
            let client_ids: Vec<_> = (1..=5).map(|pos| client_id(&request, pos)).collect();
            if sqlx::query("select client_id from private.archives_client_ids where client_id=any($1::text[]::uuid[]) limit 1")
 .bind(&client_ids).fetch_optional(&mut *db).await?.is_some(){return Err(CONFLICT)}
            let mut first = None;
            for (body, client) in bodies.into_iter().zip(client_ids) {
                let id = chat_write::send_message(db, &scope.id, body, &client, None).await?;
                first.get_or_insert(id);
            }
            let fingerprint = chat::fingerprint(db, &scope.actor, &data, None).await?;
            sqlx::query("insert into private.archives_write_draft(actor_id,request_id,first_message_id,request_fingerprint)
 values(auth.uid(),$1::text::uuid,$2::text::uuid,$3)").bind(request).bind(first.ok_or(INVALID)?).bind(fingerprint).execute(db).await?;
        }
    }
    Ok(
        json!({"format":"luminovia.chat.message-drafts.receipt","version":1,"applied":q.p_apply,"count":messages.len()}),
    )
}
