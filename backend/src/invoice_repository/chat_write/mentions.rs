use super::{BAD, DENIED, INVALID, Result, context, id};
use crate::invoice_repository::chat::{decrypt, encrypt};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};

pub(super) fn empty() -> Option<Vec<String>> {
    Some(Vec::new())
}

pub(super) struct Mentions {
    pub(super) wire: Vec<String>,
    pub(super) sorted: Vec<String>,
}

impl Mentions {
    pub(super) fn new(input: Option<Vec<String>>) -> Result<Self> {
        let wire = input
            .ok_or(BAD)?
            .iter()
            .map(|value| id(value))
            .collect::<Result<Vec<_>>>()?;
        let mut sorted = wire.clone();
        sorted.sort_unstable();
        if sorted.len() > 20 || sorted.windows(2).any(|p| p[0] == p[1]) {
            return Err(BAD);
        }
        Ok(Self { wire, sorted })
    }

    pub(super) async fn lock(&self, db: &mut PgConnection, actor: &str) -> Result<()> {
        if self.sorted.iter().any(|target| target == actor) {
            return Err(BAD);
        }
        context(
            db,
            "luminovia.chat_write_mentions",
            &format!("{{{}}}", self.sorted.join(",")),
        )
        .await?;
        sqlx::query("select id from private.chat_write_lock_profiles order by id for share")
            .fetch_all(&mut *db)
            .await?;
        sqlx::query("select user_id,role from private.chat_write_lock_roles order by user_id,role for share")
            .fetch_all(&mut *db).await?;
        sqlx::query("select id from private.chat_write_lock_room for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        sqlx::query(
            "select user_id from private.chat_write_lock_members order by user_id for share",
        )
        .fetch_all(&mut *db)
        .await?;
        // A single false row is an authorized room with no mentions.
        // An empty result means the room or route is no longer authorized.
        let targets = sqlx::query_scalar::<_, bool>(
            "select eligible from private.chat_write_mention_facts limit 21",
        )
        .fetch_all(db)
        .await?;
        if targets.is_empty() || targets.into_iter().filter(|v| *v).count() != self.sorted.len() {
            return Err(DENIED);
        }
        Ok(())
    }

    pub(super) async fn record(
        &self,
        db: &mut PgConnection,
        message: &str,
        version: i32,
    ) -> Result<()> {
        if self.sorted.is_empty() {
            return Ok(());
        }
        let previous = sqlx::query_scalar::<_, String>(
            "select distinct user_id::text from private.chat_write_mention_versions",
        )
        .fetch_all(&mut *db)
        .await?
        .into_iter()
        .collect::<std::collections::HashSet<_>>();
        let first = self
            .sorted
            .iter()
            .map(String::as_str)
            .filter(|target| !previous.contains(*target))
            .collect::<Vec<_>>();
        sqlx::query(
            "insert into private.chat_write_mention_versions(message_id,version,user_id)
            select $1::text::uuid,$2,target::uuid from unnest($3::text[]) target",
        )
        .bind(message)
        .bind(version)
        .bind(&self.sorted)
        .execute(&mut *db)
        .await?;
        if !first.is_empty() {
            sqlx::query("insert into private.chat_write_notices(user_id,kind,resource_id)
                select target::uuid,'chat_message',$1::text::uuid from unnest($2::text[]) target
                on conflict(user_id,kind,resource_id) do update set read_at=null,created_at=clock_timestamp()")
                .bind(message)
                .bind(first)
                .execute(db)
                .await?;
        }
        Ok(())
    }
}

fn envelope(payload: &str) -> Result<String> {
    let value: Value = serde_json::from_str(payload).map_err(|_| INVALID)?;
    value
        .as_object()
        .filter(|v| v.len() == 1)
        .and_then(|v| v.get("ciphertext"))
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or(INVALID)
}

pub(super) async fn prior(
    db: &mut PgConnection,
    actor: &str,
    request: &str,
    parameters: &Value,
) -> Result<Option<Value>> {
    let row =
        sqlx::query("select payload::text,result::text from private.chat_write_mention_receipt")
            .fetch_optional(&mut *db)
            .await?;
    if let Some(row) = row {
        let ciphertext = envelope(row.try_get("payload")?)?;
        check_receipt(
            db,
            &format!("mention-request:{actor}:{request}"),
            &ciphertext,
            parameters,
        )
        .await?;
        return Ok(Some(
            serde_json::from_str(row.try_get("result")?).map_err(|_| INVALID)?,
        ));
    }
    Ok(None)
}

pub(super) async fn save(
    db: &mut PgConnection,
    actor: &str,
    request: &str,
    parameters: &Value,
    result: &Value,
) -> Result<()> {
    let ciphertext = encrypt(
        db,
        &format!("mention-request:{actor}:{request}"),
        &parameters.to_string(),
    )
    .await?;
    sqlx::query(
        "insert into private.chat_write_mention_receipt(actor_id,request_id,payload,result)
        values(auth.uid(),$1::text::uuid,$2::text::jsonb,$3::text::jsonb)",
    )
    .bind(request)
    .bind(json!({"ciphertext":ciphertext}).to_string())
    .bind(result.to_string())
    .execute(db)
    .await?;
    Ok(())
}

pub(super) async fn prior_reply(
    db: &mut PgConnection,
    actor: &str,
    request: &str,
    parameters: &Value,
) -> Result<Option<String>> {
    let row =
        sqlx::query("select payload::text,reply_id::text from private.chat_write_reply_receipt")
            .fetch_optional(&mut *db)
            .await?;
    if let Some(row) = row {
        let ciphertext = envelope(row.try_get("payload")?)?;
        check_receipt(
            db,
            &format!("reply-request:{actor}:{request}"),
            &ciphertext,
            parameters,
        )
        .await?;
        return Ok(Some(row.try_get("reply_id")?));
    }
    Ok(None)
}

pub(super) async fn save_reply(
    db: &mut PgConnection,
    actor: &str,
    request: &str,
    parameters: &Value,
    created: &str,
) -> Result<()> {
    let ciphertext = encrypt(
        db,
        &format!("reply-request:{actor}:{request}"),
        &parameters.to_string(),
    )
    .await?;
    sqlx::query(
        "insert into private.chat_write_reply_receipt(actor_id,request_id,payload,reply_id)
        values(auth.uid(),$1::text::uuid,$2::text::jsonb,$3::text::uuid)",
    )
    .bind(request)
    .bind(json!({"ciphertext":ciphertext}).to_string())
    .bind(created)
    .execute(db)
    .await?;
    Ok(())
}

async fn check_receipt(
    db: &mut PgConnection,
    context: &str,
    ciphertext: &str,
    expected: &Value,
) -> Result<()> {
    let text = decrypt(db, context, ciphertext).await?;
    let value = serde_json::from_str::<Value>(&text).map_err(|_| INVALID)?;
    if value != *expected {
        return Err(BAD);
    }
    Ok(())
}
