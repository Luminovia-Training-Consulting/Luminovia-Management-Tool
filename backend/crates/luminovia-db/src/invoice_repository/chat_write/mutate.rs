use super::{
    BAD, DENIED, ReadError, Result, STALE, active_body, actor_lock, cipher_writer, context, id,
    mentions::{self, Mentions},
};
use crate::invoice_repository::chat::{decrypt, encrypt};
use crate::invoice_repository::chat_effects::{self, Mutation};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "DeleteMessageInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Message {
    p_message_id: Option<String>,
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "EditMessageWithMentionsInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct WithMentions {
    p_message_id: Option<String>,
    p_body: Option<String>,
    p_expected_version: Option<i32>,
    p_client_id: Option<String>,
    #[serde(default = "mentions::empty")]
    #[cfg_attr(feature = "ts-bindings", ts(optional))]
    p_mention_ids: Option<Vec<String>>,
}

async fn selected(db: &mut PgConnection, message: &str) -> Result<()> {
    context(db, "luminovia.chat_write_message", message).await
}

pub(super) async fn with_mentions(db: &mut PgConnection, input: WithMentions) -> Result<Value> {
    let message = id(input.p_message_id.as_deref().ok_or(DENIED)?)?;
    selected(db, &message).await?;
    let actor: String = crate::invoice_repository::projection_dao::chat_write_edit_row()
        .scalar_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let request = id(input.p_client_id.as_deref().ok_or(BAD)?)?;
    let expected = input.p_expected_version.ok_or(BAD)?;
    context(db, "luminovia.chat_write_request", &request).await?;
    let mentions = Mentions::new(input.p_mention_ids)?;
    actor_lock(db).await?;
    mentions.lock(db, &actor).await?;
    let parameters = json!({"action":"edit","id":message,"body":input.p_body,"version":expected,"mentions":mentions.sorted});
    if let Some(result) = mentions::prior(db, &actor, &request, &parameters).await? {
        return Ok(result);
    }

    let version = edit(db, &message, input.p_body.as_deref(), Some(expected)).await?;
    mentions.record(db, &message, version).await?;
    let result = json!({"id":message,"version":version});
    mentions::save(db, &actor, &request, &parameters, &result).await?;
    Ok(result)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Plain {
    p_message_id: String,
    p_body: String,
}

// The original API has no request ID or expected version. Read the version
// under the same row lock as the update. Never issue or consume mention
// receipts for an edit that did not supply a mention list.
pub(super) async fn plain(db: &mut PgConnection, input: Plain) -> Result<Value> {
    let message = id(&input.p_message_id)?;
    selected(db, &message).await?;
    actor_lock(db).await?;
    edit(db, &message, Some(&input.p_body), None).await?;
    Ok(Value::Null)
}

async fn edit(
    db: &mut PgConnection,
    message: &str,
    proposed: Option<&str>,
    requested: Option<i32>,
) -> Result<i32> {
    let current = crate::invoice_repository::projection_dao::chat_write_edit_row_by_room_id()
        .row_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let expected = current.try_get::<i32, _>("content_version")?;
    if requested.is_some_and(|v| v != expected) {
        return Err(STALE);
    }
    let times = crate::invoice_repository::projection_dao::chat_write_edit_times()
        .scalar_all::<Option<String>>(&mut *db)
        .await?;
    if times.is_empty() {
        return Err(DENIED);
    }
    let observed = jiff::Timestamp::now();
    if crate::invoice_repository::period::reached(
        observed,
        times.get(29).and_then(Option::as_deref),
        60,
    )? {
        return Err(ReadError::RateLimited);
    }
    if current.try_get::<bool, _>("deleted")? {
        return Err(DENIED);
    }
    use crate::invoice_repository::period::{elapsed, stamp};
    if elapsed(stamp(current.try_get("created_at")?)?, observed) > 15 * 60 * 1_000_000 {
        return Err(BAD);
    }
    let body = active_body(proposed, current.try_get("attached")?)?;
    let room = current.try_get::<&str, _>("room_id")?;
    save_revision(db, message, room, &current, "edited").await?;
    let encrypted = encrypt(db, &format!("message:{message}:{room}:body"), body).await?;
    let edited = observed.to_string();
    let changed = current.try_get::<&str, _>("body")? != encrypted
        || current.try_get::<Option<&str>, _>("edited_at")? != Some(edited.as_str());
    let version = chat_effects::version(expected, changed)?;
    let effect = Mutation::Edit(version);
    effect.begin(db, message).await?;
    let row = crate::invoice_repository::mutation_dao::update_chat_write_edit_row(
        &mut *db, encrypted, edited, version, expected,
    )
    .await?;
    if row.rows_affected() != 1 {
        return Err(STALE);
    }
    effect.finish(db).await?;
    if changed && let Ok(room_id) = luminovia_domain::identifiers::uuid_lower(room) {
        let payload = json!({"kind":"chat_message","room_id":room_id}).to_string();
        crate::storage::emit_pg_notify(&mut *db, "luminovia_portal_events", &payload).await?;
    }
    Ok(version)
}

pub(super) async fn delete(db: &mut PgConnection, input: Message) -> Result<Value> {
    let message = id(input.p_message_id.as_deref().ok_or(DENIED)?)?;
    selected(db, &message).await?;
    let current = crate::invoice_repository::projection_dao::chat_write_delete_row()
        .row_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if current.try_get::<bool, _>("deleted")? {
        return Ok(Value::Null);
    }
    let room = current.try_get::<&str, _>("room_id")?;
    save_revision(db, &message, room, &current, "deleted").await?;
    let expected: i32 = current.try_get("content_version")?;
    let action_time = jiff::Timestamp::now().to_string();
    let version = chat_effects::version(expected, true)?;
    let effect = Mutation::Delete(version);
    effect.begin(db, &message).await?;
    if super::dao::delete(db, &action_time, version, expected).await? != 1 {
        return Err(STALE);
    }
    effect.finish(db).await?;
    crate::invoice_repository::mutation_dao::update_chat_write_deleted_reactions(db, &action_time)
        .await?;
    if let Ok(room_id) = luminovia_domain::identifiers::uuid_lower(room) {
        let payload = json!({"kind":"chat_message","room_id":room_id}).to_string();
        crate::storage::emit_pg_notify(&mut *db, "luminovia_portal_events", &payload).await?;
    }
    Ok(Value::Null)
}

async fn save_revision(
    db: &mut PgConnection,
    message: &str,
    room: &str,
    current: &PgRow,
    action: &str,
) -> Result<()> {
    let previous = decrypt(
        db,
        &format!("message:{message}:{room}:body"),
        current.try_get("body")?,
    )
    .await?;
    let revision: String = crate::invoice_repository::request_keys::fresh()?;
    let ciphertext = encrypt(
        db,
        &format!("revision:{revision}:{message}:previous_body"),
        &previous,
    )
    .await?;
    cipher_writer(db).await?;
    crate::invoice_repository::insert_dao::chat_write_revisions(
        db, &revision, message, action, ciphertext,
    )
    .await?;
    Ok(())
}
