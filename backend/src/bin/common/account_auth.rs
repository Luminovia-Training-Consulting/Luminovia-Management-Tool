//! Shared, fixed-origin account verification for finance and private workers.
use reqwest::{Client, Url, header::HeaderValue, redirect::Policy};
use std::{net::IpAddr, time::Duration};

pub(crate) fn endpoint(base: &str) -> Option<Url> {
    let (scheme, suffix) = base.split_once("://")?;
    // Check the raw URL before parsing can normalize path segments.
    let raw = suffix.strip_suffix('/').unwrap_or(suffix);
    let authority = raw.strip_suffix("/backend").unwrap_or(raw);
    if authority.is_empty()
        || authority.contains(['@', '/', '?', '#', '\\'])
        || authority
            .bytes()
            .any(|b| b.is_ascii_control() || b.is_ascii_whitespace())
    {
        return None;
    }
    let mut url = Url::parse(base).ok()?;
    match scheme {
        "https" => {}
        "http" => {
            let host = authority.parse::<axum::http::uri::Authority>().ok()?;
            let ip = host
                .host()
                .trim_matches(['[', ']'])
                .parse::<IpAddr>()
                .ok()?;
            if !ip.is_loopback()
                || url
                    .host_str()?
                    .trim_matches(['[', ']'])
                    .parse::<IpAddr>()
                    .ok()?
                    != ip
            {
                return None;
            }
        }
        _ => return None,
    }
    url.set_path(if raw == authority { "/" } else { "/backend/" });
    Some(url)
}

pub(crate) fn publishable_key(key: &str) -> Option<HeaderValue> {
    let suffix = key.strip_prefix("sb_publishable_")?;
    if suffix.is_empty()
        || !suffix
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
    {
        return None;
    }
    let mut key = HeaderValue::from_str(key).ok()?;
    key.set_sensitive(true);
    Some(key)
}

pub(crate) fn client() -> Option<Client> {
    Client::builder()
        .no_proxy()
        .redirect(Policy::none())
        .timeout(Duration::from_secs(4))
        .pool_max_idle_per_host(16)
        .pool_idle_timeout(Duration::from_secs(90))
        .tcp_keepalive(Duration::from_secs(30))
        .tcp_nodelay(true)
        .build()
        .ok()
}

// Absolute joins would silently discard the fixed reverse proxy prefix.
pub(crate) fn resource(base: &Url, path: &'static str) -> Url {
    let mut url = base.clone();
    url.set_path(&format!("{}{path}", base.path().trim_end_matches('/')));
    url
}

#[cfg(feature = "finance-db")]
pub(crate) mod session {
    use super::*;
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    use luminovia_backend::{
        identifiers::UserId,
        invoice_repository::{Assurance, InvoiceSession},
    };
    use reqwest::{StatusCode, header::AUTHORIZATION};
    use sha2::{Digest, Sha256};
    use std::{
        collections::HashMap,
        sync::{Mutex, MutexGuard, OnceLock},
        time::{Instant, SystemTime, UNIX_EPOCH},
    };
    use tokio::sync::watch;

    const MAX_IDENTITY_BYTES: usize = 8 * 1024 * 1024;
    const MAX_CACHE_ENTRIES: usize = 1024;
    const MAX_CACHE_TTL: Duration = Duration::from_secs(10);
    #[cfg(not(test))]
    const DEFAULT_CACHE_TTL_MS: u64 = 10_000;
    #[cfg(test)]
    const DEFAULT_CACHE_TTL_MS: u64 = 0;

    type CacheKey = [u8; 32];
    type InFlightResult = Result<CachedIdentity, StatusCode>;

    #[derive(Clone)]
    struct CachedIdentity {
        actor: UserId,
        session_id: String,
        assurance: Assurance,
        email: Option<String>,
        expires_at: Instant,
    }

    impl CachedIdentity {
        fn from_verified(
            session: &InvoiceSession,
            email: &Option<String>,
            expires_at: Instant,
        ) -> Self {
            Self {
                actor: session.actor,
                session_id: session.session_id.clone(),
                assurance: session.assurance,
                email: email.clone(),
                expires_at,
            }
        }

        fn into_tuple(self) -> (InvoiceSession, Option<String>) {
            (
                InvoiceSession {
                    actor: self.actor,
                    session_id: self.session_id,
                    assurance: self.assurance,
                },
                self.email,
            )
        }
    }

    #[derive(Default)]
    struct CacheState {
        entries: HashMap<CacheKey, CachedIdentity>,
        in_flight: HashMap<CacheKey, watch::Receiver<Option<InFlightResult>>>,
    }

    #[derive(Default)]
    struct SessionCache {
        state: Mutex<CacheState>,
    }

    impl SessionCache {
        fn lock(&self) -> MutexGuard<'_, CacheState> {
            self.state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
        }

        fn insert_entry(&self, state: &mut CacheState, key: CacheKey, entry: CachedIdentity) {
            let now = Instant::now();
            if state.entries.len() >= MAX_CACHE_ENTRIES && !state.entries.contains_key(&key) {
                state
                    .entries
                    .retain(|_, existing| existing.expires_at > now);
                if state.entries.len() >= MAX_CACHE_ENTRIES
                    && let Some(evict_key) = state
                        .entries
                        .iter()
                        .min_by_key(|(_, existing)| existing.expires_at)
                        .map(|(existing_key, _)| *existing_key)
                {
                    state.entries.remove(&evict_key);
                }
            }
            state.entries.insert(key, entry);
        }
    }

    struct InFlightGuard<'a> {
        cache: &'a SessionCache,
        key: CacheKey,
        sender: Option<watch::Sender<Option<InFlightResult>>>,
    }

    impl<'a> InFlightGuard<'a> {
        fn complete(
            mut self,
            result: &Result<(InvoiceSession, Option<String>), StatusCode>,
            max_ttl: Duration,
            exp: u64,
        ) {
            let Some(sender) = self.sender.take() else {
                return;
            };
            let outcome = match result {
                Ok((session, email)) => {
                    let now_secs = SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .ok()
                        .map(|d| d.as_secs())
                        .unwrap_or(u64::MAX);
                    let ttl = max_ttl.min(Duration::from_secs(exp.saturating_sub(now_secs)));
                    let now = Instant::now();
                    let expires_at = now.checked_add(ttl).unwrap_or(now);
                    let cached = CachedIdentity::from_verified(session, email, expires_at);
                    let mut state = self.cache.lock();
                    state.in_flight.remove(&self.key);
                    if !ttl.is_zero() {
                        self.cache
                            .insert_entry(&mut state, self.key, cached.clone());
                    }
                    drop(state);
                    Ok(cached)
                }
                Err(status) => {
                    let mut state = self.cache.lock();
                    state.in_flight.remove(&self.key);
                    drop(state);
                    Err(*status)
                }
            };
            if sender.receiver_count() > 0 {
                let _ = sender.send(Some(outcome));
            }
        }
    }

    impl Drop for InFlightGuard<'_> {
        fn drop(&mut self) {
            if self.sender.take().is_some() {
                let mut state = self.cache.lock();
                state.in_flight.remove(&self.key);
            }
        }
    }

    fn parse_cache_ttl_ms(raw: Option<&str>) -> Duration {
        let ms = raw
            .and_then(|value| value.trim().parse::<u64>().ok())
            .unwrap_or(DEFAULT_CACHE_TTL_MS);
        Duration::from_millis(ms).min(MAX_CACHE_TTL)
    }

    fn configured_cache_ttl() -> Duration {
        static TTL: OnceLock<Duration> = OnceLock::new();
        *TTL.get_or_init(|| {
            let raw = std::env::var("LUMINOVIA_AUTH_CACHE_MS").ok();
            parse_cache_ttl_ms(raw.as_deref())
        })
    }

    fn global_cache() -> &'static SessionCache {
        static CACHE: OnceLock<SessionCache> = OnceLock::new();
        CACHE.get_or_init(SessionCache::default)
    }

    fn cache_key(base: &Url, key: &HeaderValue, authorization: &HeaderValue) -> CacheKey {
        let mut hasher = Sha256::new();
        for part in [
            base.as_str().as_bytes(),
            key.as_bytes(),
            authorization.as_bytes(),
        ] {
            hasher.update((part.len() as u64).to_le_bytes());
            hasher.update(part);
        }
        let digest = hasher.finalize();
        let mut out = [0u8; 32];
        out.copy_from_slice(digest.as_slice());
        out
    }

    #[derive(serde::Deserialize)]
    struct Identity {
        id: String,
        role: String,
        aud: String,
        is_anonymous: bool,
        email: Option<String>,
        email_confirmed_at: Option<String>,
    }

    #[derive(serde::Deserialize)]
    struct Claims {
        sub: String,
        role: String,
        aud: String,
        aal: Assurance,
        session_id: String,
        iss: String,
        exp: u64,
    }

    fn claims(header: &HeaderValue, issuer: &str) -> Option<Claims> {
        let (scheme, token) = header.to_str().ok()?.split_once(' ')?;
        if !scheme.eq_ignore_ascii_case("bearer") {
            return None;
        }
        let mut parts = token.split('.');
        let head = parts.next()?;
        let payload = parts.next()?;
        let sig = parts.next()?;
        if parts.next().is_some() || head.is_empty() || sig.is_empty() {
            return None;
        }
        let claims: Claims = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(payload).ok()?).ok()?;
        if claims.iss != issuer
            || claims.role != "authenticated"
            || claims.aud != "authenticated"
            || claims.exp <= SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs()
        {
            return None;
        }
        Some(claims)
    }

    // Only the response to the exact caller token is allowed to supply the
    // account. Local JWT decoding has no authority without this comparison.
    fn verified_session_with_email(
        claims: Claims,
        body: &[u8],
    ) -> Option<(InvoiceSession, Option<String>)> {
        let user: Identity = serde_json::from_slice(body).ok()?;
        if user.is_anonymous || user.role != claims.role || user.aud != claims.aud {
            return None;
        }
        let actor = user.id.parse::<UserId>().ok()?;
        if claims.sub.parse::<UserId>().ok()? != actor {
            return None;
        }
        let email = user
            .email_confirmed_at
            .filter(|at| !at.is_empty())
            .and(user.email);
        Some((
            InvoiceSession {
                actor,
                session_id: claims.session_id,
                assurance: claims.aal,
            },
            email,
        ))
    }

    #[cfg(test)]
    fn verified_session(claims: Claims, body: &[u8]) -> Option<InvoiceSession> {
        verified_session_with_email(claims, body).map(|(session, _)| session)
    }

    async fn verify_remote(
        client: &Client,
        base: &Url,
        key: &HeaderValue,
        authorization: HeaderValue,
        claims: Claims,
    ) -> Result<(InvoiceSession, Option<String>), StatusCode> {
        let mut response = client
            .get(resource(base, "/auth/v1/user"))
            .header("apikey", key.clone())
            .header(AUTHORIZATION, authorization)
            .send()
            .await
            .map_err(|_| StatusCode::BAD_GATEWAY)?;
        match response.status() {
            StatusCode::OK => {}
            status @ (StatusCode::UNAUTHORIZED
            | StatusCode::FORBIDDEN
            | StatusCode::TOO_MANY_REQUESTS) => return Err(status),
            _ => return Err(StatusCode::BAD_GATEWAY),
        }
        let mut body = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| StatusCode::BAD_GATEWAY)?
        {
            if chunk.len() > MAX_IDENTITY_BYTES - body.len() {
                return Err(StatusCode::BAD_GATEWAY);
            }
            body.extend_from_slice(&chunk);
        }
        verified_session_with_email(claims, &body).ok_or(StatusCode::UNAUTHORIZED)
    }

    async fn authenticate_with_email_inner(
        cache: &SessionCache,
        max_ttl: Duration,
        client: &Client,
        base: &Url,
        key: &HeaderValue,
        mut authorization: HeaderValue,
    ) -> Result<(InvoiceSession, Option<String>), StatusCode> {
        let issuer = resource(base, "/auth/v1");
        let claims = claims(&authorization, issuer.as_str()).ok_or(StatusCode::UNAUTHORIZED)?;
        authorization.set_sensitive(true);
        if max_ttl.is_zero() {
            return verify_remote(client, base, key, authorization, claims).await;
        }
        let digest = cache_key(base, key, &authorization);
        let exp = claims.exp;
        let guard = loop {
            let receiver = {
                let mut state = cache.lock();
                if let Some(entry) = state.entries.get(&digest) {
                    if entry.expires_at > Instant::now() {
                        return Ok(entry.clone().into_tuple());
                    }
                    state.entries.remove(&digest);
                }
                if let Some(existing) = state.in_flight.get(&digest) {
                    Some(existing.clone())
                } else {
                    let (sender, rx) = watch::channel(None);
                    state.in_flight.insert(digest, rx);
                    break InFlightGuard {
                        cache,
                        key: digest,
                        sender: Some(sender),
                    };
                }
            };
            if let Some(mut rx) = receiver
                && rx.changed().await.is_ok()
            {
                let outcome = rx.borrow().clone();
                if let Some(outcome) = outcome {
                    return outcome.map(CachedIdentity::into_tuple);
                }
            }
        };
        let result = verify_remote(client, base, key, authorization, claims).await;
        guard.complete(&result, max_ttl, exp);
        result
    }

    pub(crate) async fn authenticate(
        client: &Client,
        base: &Url,
        key: &HeaderValue,
        authorization: HeaderValue,
    ) -> Result<InvoiceSession, StatusCode> {
        authenticate_with_email(client, base, key, authorization)
            .await
            .map(|(session, _)| session)
    }

    pub(crate) async fn authenticate_with_email(
        client: &Client,
        base: &Url,
        key: &HeaderValue,
        authorization: HeaderValue,
    ) -> Result<(InvoiceSession, Option<String>), StatusCode> {
        authenticate_with_email_inner(
            global_cache(),
            configured_cache_ttl(),
            client,
            base,
            key,
            authorization,
        )
        .await
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use serde_json::{Value, json};
        use std::sync::{
            Arc,
            atomic::{AtomicU16, AtomicUsize, Ordering},
        };
        use tokio::{
            io::{AsyncReadExt, AsyncWriteExt},
            net::TcpListener,
            sync::oneshot,
        };

        const ID: &str = "00000000-0000-4000-8000-000000000001";
        const ISSUER: &str = "https://cms.example.invalid/backend/auth/v1";
        fn session(change: Value, user_change: Value) -> Option<InvoiceSession> {
            let mut payload = json!({"sub":ID,"iss":ISSUER,"aud":"authenticated","role":"authenticated","session_id":ID,"exp":4102444800u64,"aal":"aal2"});
            let mut user =
                json!({"id":ID,"aud":"authenticated","role":"authenticated","is_anonymous":false});
            payload.as_object_mut()?.extend(change.as_object()?.clone());
            user.as_object_mut()?
                .extend(user_change.as_object()?.clone());
            let payload = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&payload).ok()?);
            let token =
                HeaderValue::from_str(&format!("Bearer fixture.{payload}.signature")).ok()?;
            verified_session(claims(&token, ISSUER)?, &serde_json::to_vec(&user).ok()?)
        }

        fn make_token(issuer: &str, exp: u64) -> HeaderValue {
            let payload = json!({
                "sub": ID,
                "iss": issuer,
                "aud": "authenticated",
                "role": "authenticated",
                "session_id": ID,
                "exp": exp,
                "aal": "aal2"
            });
            let encoded = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&payload).unwrap());
            HeaderValue::from_str(&format!("Bearer fixture.{encoded}.signature")).unwrap()
        }

        async fn spawn_auth_mock(
            status: Arc<AtomicU16>,
            delay_ms: u64,
        ) -> (Url, Arc<AtomicUsize>, oneshot::Sender<()>) {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let hits = Arc::new(AtomicUsize::new(0));
            let hits_task = Arc::clone(&hits);
            let (stop_tx, mut stop_rx) = oneshot::channel::<()>();
            tokio::spawn(async move {
                loop {
                    tokio::select! {
                        _ = &mut stop_rx => break,
                        accepted = listener.accept() => {
                            let Ok((mut stream, _)) = accepted else { break; };
                            let status = Arc::clone(&status);
                            let hits_conn = Arc::clone(&hits_task);
                            tokio::spawn(async move {
                                let mut buf = [0u8; 4096];
                                let _ = stream.read(&mut buf).await;
                                hits_conn.fetch_add(1, Ordering::SeqCst);
                                if delay_ms > 0 {
                                    tokio::time::sleep(Duration::from_millis(delay_ms)).await;
                                }
                                let code = status.load(Ordering::SeqCst);
                                let response = if code == 200 {
                                    let body = json!({
                                        "id": ID,
                                        "role": "authenticated",
                                        "aud": "authenticated",
                                        "is_anonymous": false,
                                        "email": "user@example.invalid",
                                        "email_confirmed_at": "2026-01-01T00:00:00Z"
                                    })
                                    .to_string();
                                    format!(
                                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                                        body.len()
                                    )
                                } else {
                                    "HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned()
                                };
                                let _ = stream.write_all(response.as_bytes()).await;
                            });
                        }
                    }
                }
            });
            let base = endpoint(&format!("http://{addr}")).unwrap();
            (base, hits, stop_tx)
        }

        #[test]
        fn binds_verified_account_to_session_and_assurance() {
            for aal in ["aal1", "aal2"] {
                let result = session(json!({"aal":aal}), json!({})).unwrap();
                assert_eq!(result.actor.to_string(), ID);
                assert_eq!(result.session_id, ID);
                assert_eq!(json!(result.assurance), aal);
            }
            for change in [
                json!({"sub":"00000000-0000-4000-8000-000000000002"}),
                json!({"iss":"https://other.invalid"}),
                json!({"aud":"another"}),
                json!({"role":"service_role"}),
                json!({"aal":"other"}),
                json!({"exp":1}),
                json!({"session_id":null}),
            ] {
                assert!(session(change, json!({})).is_none());
            }
            for change in [
                json!({"is_anonymous":true}),
                json!({"role":"anon"}),
                json!({"aud":"another"}),
            ] {
                assert!(session(json!({}), change).is_none());
            }
        }

        #[test]
        fn cache_ttl_parsing_and_key_boundaries() {
            assert_eq!(parse_cache_ttl_ms(None), Duration::ZERO);
            assert_eq!(parse_cache_ttl_ms(Some("invalid")), Duration::ZERO);
            assert_eq!(parse_cache_ttl_ms(Some("0")), Duration::ZERO);
            assert_eq!(parse_cache_ttl_ms(Some("250")), Duration::from_millis(250));
            assert_eq!(parse_cache_ttl_ms(Some("99999")), MAX_CACHE_TTL);

            let base_a = endpoint("https://a.example.invalid").unwrap();
            let base_b = endpoint("https://b.example.invalid").unwrap();
            let key = publishable_key("sb_publishable_abc").unwrap();
            let auth_1 = HeaderValue::from_static("Bearer tok_one");
            let auth_2 = HeaderValue::from_static("Bearer tok_two");
            assert_ne!(
                cache_key(&base_a, &key, &auth_1),
                cache_key(&base_b, &key, &auth_1)
            );
            assert_ne!(
                cache_key(&base_a, &key, &auth_1),
                cache_key(&base_a, &key, &auth_2)
            );
            let boundary_a = publishable_key("sb_publishable_a").unwrap();
            let boundary_b = publishable_key("sb_publishable_ab").unwrap();
            let tok_bc = HeaderValue::from_static("bc");
            let tok_c = HeaderValue::from_static("c");
            assert_ne!(
                cache_key(&base_a, &boundary_a, &tok_bc),
                cache_key(&base_a, &boundary_b, &tok_c)
            );
        }

        #[test]
        fn cache_stays_bounded_at_max_entries() {
            let cache = SessionCache::default();
            let actor = ID.parse::<UserId>().unwrap();
            let base_expiry = Instant::now() + Duration::from_secs(10);
            let mut state = cache.lock();
            for i in 0..(MAX_CACHE_ENTRIES + 32) {
                let mut key = [0u8; 32];
                key[..8].copy_from_slice(&(i as u64).to_le_bytes());
                cache.insert_entry(
                    &mut state,
                    key,
                    CachedIdentity {
                        actor,
                        session_id: ID.to_owned(),
                        assurance: Assurance::Aal2,
                        email: None,
                        expires_at: base_expiry + Duration::from_millis(i as u64),
                    },
                );
            }
            assert_eq!(state.entries.len(), MAX_CACHE_ENTRIES);
        }

        #[tokio::test]
        async fn cache_hits_and_expires_by_ttl() {
            let status = Arc::new(AtomicU16::new(200));
            let (base, hits, stop) = spawn_auth_mock(status, 0).await;
            let client = client().unwrap();
            let key = publishable_key("sb_publishable_test").unwrap();
            let issuer = resource(&base, "/auth/v1");
            let token = make_token(issuer.as_str(), 4_102_444_800);
            let cache = SessionCache::default();

            let (first, first_email) = authenticate_with_email_inner(
                &cache,
                Duration::from_millis(60),
                &client,
                &base,
                &key,
                token.clone(),
            )
            .await
            .unwrap();
            let (second, second_email) = authenticate_with_email_inner(
                &cache,
                Duration::from_millis(60),
                &client,
                &base,
                &key,
                token.clone(),
            )
            .await
            .unwrap();
            assert_eq!(hits.load(Ordering::SeqCst), 1);
            assert_eq!(first.actor.to_string(), ID);
            assert_eq!(second.actor.to_string(), ID);
            assert_eq!(first.session_id, second.session_id);
            assert_eq!(first_email.as_deref(), Some("user@example.invalid"));
            assert_eq!(second_email, first_email);

            tokio::time::sleep(Duration::from_millis(90)).await;
            let _ = authenticate_with_email_inner(
                &cache,
                Duration::from_millis(60),
                &client,
                &base,
                &key,
                token,
            )
            .await
            .unwrap();
            assert_eq!(hits.load(Ordering::SeqCst), 2);
            let _ = stop.send(());
        }

        #[tokio::test]
        async fn cache_never_stores_401_and_deduplicates_in_flight() {
            let status = Arc::new(AtomicU16::new(401));
            let (base, hits, stop) = spawn_auth_mock(Arc::clone(&status), 0).await;
            let client = client().unwrap();
            let key = publishable_key("sb_publishable_test").unwrap();
            let issuer = resource(&base, "/auth/v1");
            let token = make_token(issuer.as_str(), 4_102_444_800);
            let cache = SessionCache::default();

            assert_eq!(
                authenticate_with_email_inner(
                    &cache,
                    Duration::from_secs(5),
                    &client,
                    &base,
                    &key,
                    token.clone(),
                )
                .await
                .err(),
                Some(StatusCode::UNAUTHORIZED)
            );
            assert_eq!(
                authenticate_with_email_inner(
                    &cache,
                    Duration::from_secs(5),
                    &client,
                    &base,
                    &key,
                    token,
                )
                .await
                .err(),
                Some(StatusCode::UNAUTHORIZED)
            );
            assert_eq!(hits.load(Ordering::SeqCst), 2);
            let _ = stop.send(());

            let (slow_base, slow_hits, slow_stop) =
                spawn_auth_mock(Arc::new(AtomicU16::new(200)), 60).await;
            let slow_issuer = resource(&slow_base, "/auth/v1");
            let slow_token = make_token(slow_issuer.as_str(), 4_102_444_800);
            let slow_cache = SessionCache::default();
            let (r1, r2) = tokio::join!(
                authenticate_with_email_inner(
                    &slow_cache,
                    Duration::from_secs(5),
                    &client,
                    &slow_base,
                    &key,
                    slow_token.clone(),
                ),
                authenticate_with_email_inner(
                    &slow_cache,
                    Duration::from_secs(5),
                    &client,
                    &slow_base,
                    &key,
                    slow_token,
                ),
            );
            assert!(r1.is_ok() && r2.is_ok());
            assert_eq!(slow_hits.load(Ordering::SeqCst), 1);
            let _ = slow_stop.send(());
        }
    }
}

#[cfg(feature = "finance-db")]
pub(crate) use session::authenticate;
