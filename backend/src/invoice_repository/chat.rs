//! Conversation bodies are only passed here after checking room and message
//! visibility. Keep key material out of user sessions and clear it per request.
use super::{InvoiceRepository, ReadError};

use sqlx::{
    PgConnection, PgPool, Row,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::{Mutex, OnceCell};
use zeroize::ZeroizeOnDrop;
mod envelope;
mod login_dao;
mod wire_read_dao;
type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
const UNAVAILABLE: ReadError = ReadError::Unavailable;
const KEY_CACHE_TTL: Duration = Duration::from_secs(30);
#[derive(ZeroizeOnDrop)]
struct Key {
    version: i32,
    active: bool,
    encryption: String,
    authentication: String,
    retry: String,
}
pub(super) struct KeyCache {
    entry: Mutex<Option<(Instant, Arc<Vec<Key>>)>>,
}
impl KeyCache {
    pub(super) fn new() -> Self {
        Self {
            entry: Mutex::new(None),
        }
    }
    pub(super) async fn clear(&self) {
        *self.entry.lock().await = None;
    }
    async fn load_with<F, Fut>(&self, now: Instant, fetch: F) -> Result<Arc<Vec<Key>>>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<Vec<Key>>>,
    {
        let mut guard = self.entry.lock().await;
        if let Some((loaded_at, cached)) = guard.as_ref()
            && now
                .checked_duration_since(*loaded_at)
                .is_some_and(|age| age < KEY_CACHE_TTL)
        {
            return Ok(Arc::clone(cached));
        }
        // Drop stale key material before reloading so it is zeroized once in-flight refs finish.
        *guard = None;
        let keys = Arc::new(fetch().await?);
        *guard = Some((now, Arc::clone(&keys)));
        Ok(keys)
    }
}
struct Scope {
    pool: Option<PgPool>,
    cache: Option<Arc<KeyCache>>,
    keys: OnceCell<Arc<Vec<Key>>>,
}
tokio::task_local! {static SCOPE: Scope;}
pub(super) async fn scoped<T>(repo: &InvoiceRepository, f: impl Future<Output = T>) -> T {
    SCOPE
        .scope(
            Scope {
                pool: repo.chat_keys.clone(),
                cache: repo.chat_key_cache.clone(),
                keys: OnceCell::new(),
            },
            f,
        )
        .await
}
impl InvoiceRepository {
    pub async fn with_chat_keys(mut self, options: PgConnectOptions) -> Result<Self> {
        let pool = PgPoolOptions::new()
            .max_connections(1)
            .acquire_timeout(Duration::from_secs(2))
            .idle_timeout(Some(Duration::from_secs(60)))
            .max_lifetime(Some(Duration::from_secs(900)))
            .test_before_acquire(false)
            .after_connect(|db, _| Box::pin(login_dao::configure(db)))
            .connect_with(options)
            .await?;
        self.chat_keys = Some(pool);
        self.chat_key_cache = Some(Arc::new(KeyCache::new()));
        Ok(self)
    }
}
async fn fetch_keys(pool: &PgPool) -> Result<Vec<Key>> {
    let rows = wire_read_dao::load_keys(pool).await?;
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
    Ok(keys)
}
async fn keys() -> Result<Arc<Vec<Key>>> {
    if let Some(keys) = SCOPE
        .try_with(|s| s.keys.get().cloned())
        .map_err(|_| UNAVAILABLE)?
    {
        return Ok(keys);
    }
    let (pool, cache) = SCOPE
        .try_with(|s| (s.pool.clone(), s.cache.clone()))
        .map_err(|_| UNAVAILABLE)?;
    let pool = pool.ok_or(UNAVAILABLE)?;
    let keys = match cache {
        Some(cache) => {
            cache
                .load_with(Instant::now(), || fetch_keys(&pool))
                .await?
        }
        None => Arc::new(fetch_keys(&pool).await?),
    };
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
    mut matched: impl FnMut(String, String, Option<String>) + Send,
) -> Result<()> {
    // Reject oversized searches before fetching bodies or doing any costly
    // OpenPGP work. Both reads use the same actor-bound transaction snapshot.
    let cap = usize::try_from(limit).map_err(|_| INVALID)?;
    if wire_read_dao::oversized(db, limit as u64).await? {
        return Err(ReadError::TooLarge);
    }

    let mut stream = wire_read_dao::messages(db, limit.checked_add(1).ok_or(INVALID)? as u64);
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
            if !zeroize::Zeroizing::new(body.to_lowercase()).contains(query) {
                continue;
            }
            let url = if operational {
                Some(format!("/chats?room={room}"))
            } else {
                run.map(|id| format!("/courses/{id}/workspace#course-chat"))
            };
            matched(id, body.chars().take(150).collect(), url);
        }
        if end {
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_key(version: i32) -> Key {
        Key {
            version,
            active: true,
            encryption: "a".repeat(64),
            authentication: "b".repeat(64),
            retry: "c".repeat(64),
        }
    }

    #[tokio::test]
    async fn key_cache_reuses_keys_within_ttl_and_reloads_after_expiry_or_clear() {
        let cache = KeyCache::new();
        let start = Instant::now();
        let first = cache
            .load_with(start, || async { Ok(vec![sample_key(1)]) })
            .await
            .unwrap();
        assert_eq!(first[0].version, 1);

        let hit = cache
            .load_with(start + Duration::from_secs(29), || async {
                panic!("cache should serve fresh keys without refetching")
            })
            .await
            .unwrap();
        assert!(Arc::ptr_eq(&first, &hit));

        let reloaded = cache
            .load_with(start + KEY_CACHE_TTL, || async { Ok(vec![sample_key(2)]) })
            .await
            .unwrap();
        assert_eq!(reloaded[0].version, 2);
        assert!(!Arc::ptr_eq(&first, &reloaded));

        cache.clear().await;
        let after_clear = cache
            .load_with(start + KEY_CACHE_TTL, || async { Ok(vec![sample_key(3)]) })
            .await
            .unwrap();
        assert_eq!(after_clear[0].version, 3);
    }
}
