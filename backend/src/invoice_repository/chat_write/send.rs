use super::{
    BAD, DENIED, INVALID, ReadError, Result, active_body, actor_lock, cipher_writer, context, id,
    mentions::{self, Mentions},
};
use crate::invoice_repository::chat::{encrypt, fingerprint};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Plain {
    p_room_id: String,
    p_client_id: String,
    p_body: String,
    p_document_id: Option<String>,
}

pub(super) async fn plain(db: &mut PgConnection, input: Plain) -> Result<Value> {
    let room = id(&input.p_room_id)?;
    let client = id(&input.p_client_id)?;
    let document = input.p_document_id.as_deref().map(id).transpose()?;
    send_message(db, &room, &input.p_body, &client, document.as_deref())
        .await
        .map(Value::String)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct WithMentions {
    p_room_id: Option<String>,
    p_body: Option<String>,
    p_client_id: Option<String>,
    p_document_id: Option<String>,
    #[serde(default = "mentions::empty")]
    p_mention_ids: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Reply {
    p_room_id: Option<String>,
    p_reply_to_id: Option<String>,
    p_body: Option<String>,
    p_client_id: Option<String>,
    p_document_id: Option<String>,
    #[serde(default = "mentions::empty")]
    p_mention_ids: Option<Vec<String>>,
}

struct Send {
    room: String,
    client: String,
    document: Option<String>,
    mentions: Mentions,
}

impl Send {
    async fn lock(&self, db: &mut PgConnection) -> Result<String> {
        selection(db, &self.room, &self.client, self.document.as_deref()).await?;
        let actor = actor(db).await?;
        actor_lock(db).await?;
        self.mentions.lock(db, &actor).await?;
        Ok(actor)
    }

    fn receipt(&self, body: Option<&str>) -> Value {
        json!({"action":"send","room":self.room,"body":body,"document":self.document,"mentions":self.mentions.sorted})
    }
}

fn request(
    room: Option<String>,
    client: Option<String>,
    document: Option<String>,
    mentions: Option<Vec<String>>,
) -> Result<Send> {
    Ok(Send {
        room: id(room.as_deref().ok_or(DENIED)?)?,
        client: id(client.as_deref().ok_or(BAD)?)?,
        document: document.as_deref().map(id).transpose()?,
        mentions: Mentions::new(mentions)?,
    })
}

pub(super) async fn with_mentions(db: &mut PgConnection, input: WithMentions) -> Result<Value> {
    let send = request(
        input.p_room_id,
        input.p_client_id,
        input.p_document_id,
        input.p_mention_ids,
    )?;
    let author = send.lock(db).await?;
    let parameters = send.receipt(input.p_body.as_deref());
    if let Some(prior) = mentions::prior(db, &author, &send.client, &parameters).await? {
        return Ok(json!(prior["id"].as_str().ok_or(INVALID)?));
    }
    let body = active_body(input.p_body.as_deref(), send.document.is_some())?;
    if in_use(db).await? {
        return Err(BAD);
    }
    let created = create_with_mentions(db, &send, &author, body, &parameters).await?;
    Ok(json!(created))
}

pub(super) async fn reply(db: &mut PgConnection, input: Reply) -> Result<Value> {
    let send = request(
        input.p_room_id,
        input.p_client_id,
        input.p_document_id,
        input.p_mention_ids,
    )?;
    let parent = id(input.p_reply_to_id.as_deref().ok_or(BAD)?)?;
    let actor = send.lock(db).await?;
    context(db, "luminovia.chat_write_parent", &parent).await?;
    let proposed = json!({"room":send.room,"reply_to":parent,"body":input.p_body,"document":send.document,"mentions":send.mentions.wire});
    if let Some(previous) = mentions::prior_reply(db, &actor, &send.client, &proposed).await? {
        return Ok(json!(previous));
    }
    let already_recorded: bool =
        sqlx::query_scalar("select exists(select from private.chat_write_mention_receipt)")
            .fetch_one(&mut *db)
            .await?;
    if already_recorded || in_use(db).await? {
        return Err(BAD);
    }
    sqlx::query("select id from private.chat_write_lock_parent for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let body = active_body(input.p_body.as_deref(), send.document.is_some())?;
    let created = create_with_mentions(db, &send, &actor, body, &send.receipt(Some(body))).await?;
    sqlx::query("insert into private.chat_write_reply_links(message_id,reply_to_id) values($1::text::uuid,$2::text::uuid)")
        .bind(&created).bind(&parent).execute(&mut *db).await?;
    mentions::save_reply(db, &actor, &send.client, &proposed, &created).await?;
    Ok(json!(created))
}

async fn create_with_mentions(
    db: &mut PgConnection,
    send: &Send,
    actor: &str,
    body: &str,
    parameters: &Value,
) -> Result<String> {
    let created =
        send_message(db, &send.room, body, &send.client, send.document.as_deref()).await?;
    let version: i32 = sqlx::query_scalar(
        "select content_version from private.chat_write_message_receipt where id=$1::text::uuid",
    )
    .bind(&created)
    .fetch_one(&mut *db)
    .await?;
    send.mentions.record(db, &created, version).await?;
    mentions::save(
        db,
        actor,
        &send.client,
        parameters,
        &json!({"id":created,"version":version}),
    )
    .await?;
    Ok(created)
}

async fn selection(
    db: &mut PgConnection,
    room: &str,
    request: &str,
    document: Option<&str>,
) -> Result<()> {
    sqlx::query("select set_config('luminovia.chat_write_room',$1,true),
        set_config('luminovia.chat_write_request',$2,true),set_config('luminovia.chat_write_document',$3,true)")
        .bind(room).bind(request).bind(document.unwrap_or("")).execute(db).await?;
    Ok(())
}

async fn actor(db: &mut PgConnection) -> Result<String> {
    sqlx::query_scalar("select actor_id::text from private.chat_write_room_scope")
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)
}

async fn in_use(db: &mut PgConnection) -> Result<bool> {
    Ok(
        sqlx::query_scalar("select exists(select from private.chat_write_message_receipt)")
            .fetch_one(db)
            .await?,
    )
}

fn fingerprint_version(value: &str) -> Option<i32> {
    let (version, tag) = value.strip_prefix("chat-hmac-v")?.split_once(':')?;
    if version.starts_with('0')
        || tag.len() != 64
        || !tag.bytes().all(|b| matches!(b,b'0'..=b'9' | b'a'..=b'f'))
    {
        return None;
    }
    version.parse::<i32>().ok().filter(|n| *n > 0)
}

/// The course-chat adapter validates its edition-specific posting and file
/// rules first. The same receipt, membership, rate and ciphertext rules apply.
pub(in crate::invoice_repository) async fn send_message(
    db: &mut PgConnection,
    room: &str,
    body: &str,
    client_id: &str,
    document: Option<&str>,
) -> Result<String> {
    selection(db, room, client_id, document).await?;
    let author = actor(db).await?;
    active_body(Some(body), document.is_some())?;
    actor_lock(db).await?;
    let digest = crate::invoice_repository::training::receipts::fingerprint(&format!(
        "{body}|{}",
        document.unwrap_or("")
    ));
    let old = sqlx::query(
        "select id::text,room_id::text,request_hash from private.chat_write_message_receipt",
    )
    .fetch_optional(&mut *db)
    .await?;
    if let Some(old) = old {
        let old_hash = old.try_get::<&str, _>("request_hash")?;
        let key = fingerprint_version(old_hash).ok_or(BAD)?;
        if old.try_get::<&str, _>("room_id")? != room
            || fingerprint(db, &author, &digest, Some(key)).await? != old_hash
        {
            return Err(BAD);
        }
        let message = old.try_get::<String, _>("id")?;
        context(db, "luminovia.chat_write_message", &message).await?;
        return Ok(message);
    }
    if document.is_some() {
        let allowed: bool =
            sqlx::query_scalar("select exists(select from private.chat_write_attached_document)")
                .fetch_one(&mut *db)
                .await?;
        if !allowed {
            return Err(DENIED);
        }
    }
    // Once 30 messages are in the window the actor limit wins. Otherwise
    // this same batch includes every company message in the minute.
    let events = sqlx::query_as::<_, (String, bool, Option<String>, bool)>(
        "select statement_timestamp()::text,protected,e.created_at::text,same_company
 from private.chat_write_send_times e order by e.created_at desc limit 30",
    )
    .fetch_all(&mut *db)
    .await?;
    let (now, protected, _, _) = events.first().ok_or(DENIED)?;
    let nth = events.get(29).and_then(|r| r.2.as_deref());
    let company = events
        .iter()
        .filter(|r| r.3)
        .nth(7)
        .and_then(|r| r.2.as_deref());
    use crate::invoice_repository::period::reached;
    if reached(now, nth, 60)? || (*protected && reached(now, company, 60)?) {
        return Err(ReadError::RateLimited);
    }
    sqlx::query("select user_id from private.chat_write_lock_members where user_id=auth.uid() and removed_at is null for share")
        .fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let signature = fingerprint(db, &author, &digest, None).await?;
    let message: String = crate::invoice_repository::request_keys::fresh()?;
    context(db, "luminovia.chat_write_message", &message).await?;
    let ciphertext = encrypt(db, &format!("message:{message}:{room}:body"), body).await?;
    cipher_writer(db).await?;
    let effect = crate::invoice_repository::chat_effects::Mutation::Send;
    effect.begin(db, &message).await?;
    sqlx::query("insert into private.chat_write_send_row(id,room_id,sender_id,client_id,request_hash,body,document_id)
        values($1::text::uuid,$2::text::uuid,auth.uid(),$3::text::uuid,$4,$5,$6::text::uuid)")
        .bind(&message).bind(room).bind(client_id).bind(signature).bind(ciphertext).bind(document)
        .execute(&mut *db).await?;
    effect.finish(db).await?;
    crate::invoice_repository::notification_create::Notice::Chat
        .insert(db, &message)
        .await?;
    Ok(message)
}
