//! Conversation bodies are only passed here after checking room and message
//! visibility. Keep key material out of user sessions and clear it per request.
use super::{InvoiceRepository, ReadError};
use serde_json::{Value, json};
use sqlx::{
    PgConnection, PgPool, Row,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use std::{sync::Arc, time::Duration};
use tokio::sync::OnceCell;
use zeroize::ZeroizeOnDrop;
mod envelope;
type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
const UNAVAILABLE: ReadError = ReadError::Unavailable;
#[derive(ZeroizeOnDrop)]
struct Key {
    version: i32,
    active: bool,
    encryption: String,
    authentication: String,
    retry: String,
}
struct Scope {
    pool: Option<PgPool>,
    keys: OnceCell<Arc<Vec<Key>>>,
}
tokio::task_local! {static SCOPE: Scope;}
pub(super) async fn scoped<T>(repo: &InvoiceRepository, f: impl Future<Output = T>) -> T {
    SCOPE
        .scope(
            Scope {
                pool: repo.chat_keys.clone(),
                keys: OnceCell::new(),
            },
            f,
        )
        .await
}
impl InvoiceRepository {
    pub async fn with_chat_keys(mut self, options: PgConnectOptions) -> Result<Self> {
        let pool=PgPoolOptions::new().max_connections(2).acquire_timeout(Duration::from_secs(2)).after_connect(|db,_|Box::pin(async move{
 let row=sqlx::query("select 1 from pg_catalog.pg_roles r where r.rolname=session_user and current_user=session_user and r.rolcanlogin and not(r.rolsuper or r.rolcreatedb or r.rolcreaterole or r.rolreplication or r.rolbypassrls or r.rolinherit)
 and not exists(select from pg_catalog.pg_auth_members m where r.oid in(m.member,m.roleid)) and not has_table_privilege((select c.oid from pg_class c join pg_namespace n on c.relnamespace=n.oid where n.nspname='vault' and c.relname='decrypted_secrets'),'SELECT')
 and has_table_privilege('private.chat_backend_keys','SELECT')").fetch_optional(&mut *db).await?;
 if row.is_none(){return Err(sqlx::Error::Protocol("invalid content key login".into()))}
 sqlx::query("set default_transaction_read_only=on").execute(&mut *db).await?;
 sqlx::query("set statement_timeout='2s'").execute(db).await?;
 Ok(())
 })).connect_with(options).await?;
        self.chat_keys = Some(pool);
        Ok(self)
    }
}
async fn keys() -> Result<Arc<Vec<Key>>> {
    if let Some(keys) = SCOPE
        .try_with(|s| s.keys.get().cloned())
        .map_err(|_| UNAVAILABLE)?
    {
        return Ok(keys);
    }
    let pool = SCOPE
        .try_with(|s| s.pool.clone())
        .map_err(|_| UNAVAILABLE)?
        .ok_or(UNAVAILABLE)?;
    let rows=sqlx::query("select version,active,encryption,authentication,retry from private.chat_backend_keys order by version desc limit 257").fetch_all(&pool).await?;
    if rows.is_empty() || rows.len() > 256 {
        return Err(UNAVAILABLE);
    }
    let mut keys = Vec::with_capacity(rows.len());
    for r in rows {
        let k = Key {
            version: r.try_get("version")?,
            active: r.try_get("active")?,
            encryption: r.try_get("encryption")?,
            authentication: r.try_get("authentication")?,
            retry: r.try_get("retry")?,
        };
        if k.version < 1
            || [&k.encryption, &k.authentication, &k.retry]
                .iter()
                .any(|key| {
                    key.len() != 64
                        || !key
                            .bytes()
                            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
                })
        {
            return Err(INVALID);
        }
        keys.push(k);
    }
    if keys.iter().filter(|k| k.active).count() != 1 {
        return Err(UNAVAILABLE);
    }
    let keys = Arc::new(keys);
    SCOPE
        .try_with(|s| s.keys.set(keys.clone()))
        .map_err(|_| UNAVAILABLE)?
        .map_err(|_| INVALID)?;
    Ok(keys)
}
pub(super) async fn fingerprint(
    _db: &mut PgConnection,
    actor: &str,
    digest: &str,
    version: Option<i32>,
) -> Result<String> {
    let keys = keys().await?;
    let k = keys
        .iter()
        .find(|k| version.map_or(k.active, |v| v == k.version))
        .ok_or(INVALID)?;
    envelope::receipt(k, actor, digest)
}
type Inputs = Vec<(String, String)>;
async fn transform(inputs: Inputs, seal: bool) -> Result<Vec<String>> {
    if inputs.is_empty() {
        return Ok(vec![]);
    }
    let keys = keys().await?;
    tokio::task::spawn_blocking(move || {
        let active = keys.iter().find(|k| k.active).ok_or(INVALID)?;
        inputs
            .into_iter()
            .map(|(context, text)| {
                if seal {
                    envelope::encrypt(active, &context, &text)
                } else {
                    envelope::decrypt(&keys, &context, &text)
                }
            })
            .collect()
    })
    .await
    .map_err(|_| UNAVAILABLE)?
}
pub(super) async fn encrypt_many(_db: &mut PgConnection, inputs: Inputs) -> Result<Vec<String>> {
    transform(inputs, true).await
}
pub(super) async fn decrypt_many(_db: &mut PgConnection, inputs: Inputs) -> Result<Vec<String>> {
    decrypt_batch(inputs).await
}
// Decrypt with the request-local key scope while the reader connection is
// still streaming authorised rows. No user connection is needed for keys.
pub(super) async fn decrypt_batch(inputs: Inputs) -> Result<Vec<String>> {
    transform(inputs, false).await
}
pub(super) async fn encrypt(db: &mut PgConnection, context: &str, text: &str) -> Result<String> {
    encrypt_many(db, vec![(context.into(), text.into())])
        .await?
        .pop()
        .ok_or(INVALID)
}
pub(super) async fn decrypt(db: &mut PgConnection, context: &str, text: &str) -> Result<String> {
    decrypt_many(db, vec![(context.into(), text.into())])
        .await?
        .pop()
        .ok_or(INVALID)
}
pub(super) async fn search_messages(
    db: &mut PgConnection,
    query: &str,
    limit: i64,
) -> Result<Vec<Value>> {
    // Reject oversized searches before fetching bodies or doing any costly
    // OpenPGP work. Both reads use the same actor-bound transaction snapshot.
    let cap = usize::try_from(limit).map_err(|_| INVALID)?;
    if sqlx::query("select 1 from private.chat_search_rows offset $1 limit 1")
        .bind(limit)
        .fetch_optional(&mut *db)
        .await?
        .is_some()
    {
        return Err(ReadError::TooLarge);
    }

    let mut stream = sqlx::query(
        "select id::text,room_id::text,body,course_run_id::text,operational
         from private.chat_search_rows order by created_at desc,id desc limit $1",
    )
    .bind(limit.checked_add(1).ok_or(INVALID)?)
    .fetch(db);
    let mut results = Vec::new();
    let mut seen = 0;
    loop {
        let mut batch = Vec::with_capacity(100);
        let mut inputs = Vec::with_capacity(100);
        while batch.len() < 100 {
            let Some(row) = std::future::poll_fn(|cx| stream.as_mut().poll_next(cx)).await else {
                break;
            };
            let row = row?;
            if seen == cap {
                return Err(ReadError::TooLarge);
            }
            seen += 1;
            let id: String = row.try_get("id")?;
            let room: String = row.try_get("room_id")?;
            inputs.push((format!("message:{id}:{room}:body"), row.try_get("body")?));
            batch.push((
                id,
                room,
                row.try_get::<Option<String>, _>("course_run_id")?,
                row.try_get::<bool, _>("operational")?,
            ));
        }
        let end = batch.len() < 100;
        let clear = decrypt_batch(inputs).await?;
        if batch.len() != clear.len() {
            return Err(INVALID);
        }
        for ((id, room, run, operational), body) in batch.into_iter().zip(clear) {
            let body = zeroize::Zeroizing::new(body);
            if !body.to_lowercase().contains(query) {
                continue;
            }
            let mut item = json!({"id":id,"title":body.chars().take(150).collect::<String>()});
            if operational {
                item["url"] = json!(format!("/chats?room={room}"))
            } else if let Some(run) = run {
                item["url"] = json!(format!("/courses/{run}/workspace#course-chat"))
            }
            results.push(item);
        }
        if end {
            break;
        }
    }
    Ok(results)
}
