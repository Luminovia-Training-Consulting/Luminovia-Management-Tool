//! Shared, fixed-origin account verification for finance and private workers.
use reqwest::{Client, Url, header::HeaderValue, redirect::Policy};
use std::{net::IpAddr, time::Duration};

pub fn endpoint(base: &str) -> Option<Url> {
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

pub fn publishable_key(key: &str) -> Option<HeaderValue> {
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

pub fn client() -> Option<Client> {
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
pub fn resource(base: &Url, path: &'static str) -> Url {
    let mut url = base.clone();
    url.set_path(&format!("{}{path}", base.path().trim_end_matches('/')));
    url
}

pub mod session {
    use super::*;
    use aws_lc_rs::signature::{
        ParsedPublicKey, RSA_PKCS1_2048_8192_SHA256, RsaPublicKeyComponents,
    };
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    use ed25519_dalek::{Signature as Ed25519Signature, VerifyingKey as Ed25519VerifyingKey};
    use luminovia_domain::{Assurance, InvoiceSession, identifiers::UserId};
    use moka::{Expiry, future::Cache};
    use p256::ecdsa::{
        Signature as P256Signature, VerifyingKey as P256VerifyingKey,
        signature::hazmat::PrehashVerifier,
    };
    use reqwest::{StatusCode, header::AUTHORIZATION};
    use serde_json::{Map, Value};
    use sha2::{Digest, Sha256};
    use std::{
        collections::HashMap,
        sync::{Arc, Mutex as StdMutex, MutexGuard as StdMutexGuard, OnceLock},
        time::{Instant, SystemTime, UNIX_EPOCH},
    };
    use tokio::sync::Mutex;

    const MAX_IDENTITY_BYTES: usize = 8 * 1024 * 1024;
    const MAX_JWKS_BYTES: usize = 256 * 1024;
    const MAX_JWKS_KEYS: usize = 32;
    const MAX_JWT_BYTES: usize = 16 * 1024;
    const MAX_KID_BYTES: usize = 256;
    const MAX_FUTURE_IAT_SKEW_SECS: u64 = 60;
    const MAX_NBF_SKEW_SECS: u64 = MAX_FUTURE_IAT_SKEW_SECS;
    const MAX_CACHE_ENTRIES: u64 = 1024;
    const MAX_REVOCATION_ENTRIES: u64 = 16_384;
    const MAX_WATERMARK_ENTRIES: u64 = 16_384;
    const WATERMARK_TTL: Duration = Duration::from_secs(3600);
    const MAX_REVOKED_SESSIONS_PER_USER: usize = 64;
    const MAX_CACHED_SESSIONS_PER_USER: usize = 64;
    const MAX_USER_SESSION_INDEX_USERS: usize = 1024;
    const MAX_JWKS_CACHE_ENTRIES: u64 = 64;
    const JWKS_TTL: Duration = Duration::from_secs(600);
    const JWKS_REFRESH_COOLDOWN: Duration = Duration::from_secs(30);
    const MAX_CACHE_TTL: Duration = Duration::from_secs(30);
    #[cfg(not(test))]
    const DEFAULT_CACHE_TTL_MS: u64 = 20_000;
    #[cfg(test)]
    const DEFAULT_CACHE_TTL_MS: u64 = 0;
    const PRIVATE_JWK_FIELDS: [&str; 8] = ["d", "p", "q", "dp", "dq", "qi", "oth", "k"];

    type CacheKey = [u8; 32];

    /// Cached per-account revocation state enforced across both local JWKS
    /// verification and cached session lookups.
    #[derive(Clone, Debug)]
    pub struct AccountRevocationState {
        pub active: bool,
        pub banned: bool,
        pub deleted: bool,
        pub min_valid_iat: Option<u64>,
        pub revoked_sessions: Vec<String>,
        pub roles_epoch: u64,
    }

    impl AccountRevocationState {
        fn default_active() -> Self {
            Self {
                active: true,
                banned: false,
                deleted: false,
                min_valid_iat: None,
                revoked_sessions: Vec::new(),
                roles_epoch: 0,
            }
        }
    }

    #[derive(Clone, Debug)]
    struct WatermarkEntry {
        state: AccountRevocationState,
        force_refresh_before: Option<u64>,
    }

    struct RevocationCache {
        cache: Cache<String, AccountRevocationState>,
        watermarks: Cache<String, WatermarkEntry>,
        max_ttl: Duration,
    }

    struct EffectiveRevocation {
        state: Option<AccountRevocationState>,
        force_refresh_before: Option<u64>,
        cache_hit: bool,
    }

    impl RevocationCache {
        fn new(max_ttl: Duration) -> Self {
            let capped = max_ttl.min(MAX_CACHE_TTL);
            let mut builder = Cache::builder().max_capacity(MAX_REVOCATION_ENTRIES);
            if !capped.is_zero() {
                builder = builder.time_to_live(capped);
            }
            let watermarks = Cache::builder()
                .max_capacity(MAX_WATERMARK_ENTRIES)
                .time_to_live(WATERMARK_TTL)
                .build();
            Self {
                cache: builder.build(),
                watermarks,
                max_ttl: capped,
            }
        }

        async fn effective(&self, user_id: &str) -> EffectiveRevocation {
            let cached = if self.max_ttl.is_zero() {
                None
            } else {
                self.cache.get(user_id).await
            };
            let cache_hit = cached.is_some();
            let watermark = self.watermarks.get(user_id).await;
            let (state, force_refresh_before) = match (cached, watermark) {
                (Some(rev), Some(wm)) => {
                    let state = if wm.state.roles_epoch > rev.roles_epoch {
                        wm.state
                    } else if rev.roles_epoch > wm.state.roles_epoch {
                        rev
                    } else {
                        // Same epoch: preserve a cached GoTrue ban/inactivity observation
                        // alongside any watermark fields (e.g. deleted or revoked_sessions).
                        AccountRevocationState {
                            active: wm.state.active && rev.active,
                            banned: wm.state.banned || rev.banned,
                            deleted: wm.state.deleted || rev.deleted,
                            min_valid_iat: match (wm.state.min_valid_iat, rev.min_valid_iat) {
                                (Some(a), Some(b)) => Some(a.max(b)),
                                (a, b) => a.or(b),
                            },
                            revoked_sessions: wm.state.revoked_sessions,
                            roles_epoch: wm.state.roles_epoch,
                        }
                    };
                    (Some(state), wm.force_refresh_before)
                }
                (None, Some(wm)) => (Some(wm.state), wm.force_refresh_before),
                (Some(rev), None) => (Some(rev), None),
                (None, None) => (None, None),
            };
            EffectiveRevocation {
                state,
                force_refresh_before,
                cache_hit,
            }
        }
    }

    #[derive(Clone)]
    struct CachedIdentity {
        actor: UserId,
        session_id: String,
        assurance: Assurance,
        email: Option<String>,
        ttl: Duration,
        roles_epoch: u64,
    }

    impl CachedIdentity {
        fn from_verified(
            session: &InvoiceSession,
            email: &Option<String>,
            ttl: Duration,
            roles_epoch: u64,
        ) -> Self {
            Self {
                actor: session.actor,
                session_id: session.session_id.clone(),
                assurance: session.assurance,
                email: email.clone(),
                ttl,
                roles_epoch,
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

    struct SessionExpiry;

    impl Expiry<CacheKey, CachedIdentity> for SessionExpiry {
        fn expire_after_create(
            &self,
            _key: &CacheKey,
            value: &CachedIdentity,
            _created_at: Instant,
        ) -> Option<Duration> {
            Some(value.ttl)
        }

        fn expire_after_update(
            &self,
            _key: &CacheKey,
            value: &CachedIdentity,
            _updated_at: Instant,
            _duration_until_expiry: Option<Duration>,
        ) -> Option<Duration> {
            Some(value.ttl)
        }
    }

    struct SessionCache {
        cache: Cache<CacheKey, CachedIdentity>,
        max_ttl: Duration,
    }

    impl SessionCache {
        fn new(max_ttl: Duration) -> Self {
            let capped = max_ttl.min(MAX_CACHE_TTL);
            let mut builder = Cache::builder()
                .max_capacity(MAX_CACHE_ENTRIES)
                .expire_after(SessionExpiry);
            if !capped.is_zero() {
                builder = builder.time_to_live(capped);
            }
            Self {
                cache: builder.build(),
                max_ttl: capped,
            }
        }
    }

    #[derive(Clone, Copy, Eq, PartialEq)]
    enum JwtAlg {
        Es256,
        EdDsa,
        Rs256,
    }

    enum HeaderParse {
        Asymmetric { alg: JwtAlg, kid: Option<String> },
        Hs256,
        Unparsed,
        Rejected,
    }

    #[derive(Clone)]
    enum JwkMaterial {
        Es256(P256VerifyingKey),
        Ed25519(Ed25519VerifyingKey),
        Rs256(ParsedPublicKey),
    }

    impl JwkMaterial {
        fn alg(&self) -> JwtAlg {
            match self {
                Self::Es256(_) => JwtAlg::Es256,
                Self::Ed25519(_) => JwtAlg::EdDsa,
                Self::Rs256(_) => JwtAlg::Rs256,
            }
        }

        fn verify(&self, signing_input: &[u8], signature: &[u8]) -> bool {
            match self {
                Self::Es256(key) => {
                    // JWT ES256 encodes raw IEEE P1363 r||s (64 bytes), never ASN.1 DER.
                    if signature.len() != 64 {
                        return false;
                    }
                    let Ok(sig) = P256Signature::from_slice(signature) else {
                        return false;
                    };
                    let digest = Sha256::digest(signing_input);
                    key.verify_prehash(&digest, &sig).is_ok()
                }
                Self::Ed25519(key) => {
                    let Ok(raw) = <[u8; 64]>::try_from(signature) else {
                        return false;
                    };
                    let sig = Ed25519Signature::from_bytes(&raw);
                    key.verify_strict(signing_input, &sig).is_ok()
                }
                Self::Rs256(key) => key.verify_sig(signing_input, signature).is_ok(),
            }
        }
    }

    struct JwkKey {
        kid: Option<String>,
        material: JwkMaterial,
    }

    struct JwksSet {
        keys: Vec<JwkKey>,
        fetched_at: Instant,
    }

    enum LookupOutcome {
        Verified,
        InvalidSignature,
        AlgorithmMismatch,
        Missing,
    }

    impl JwksSet {
        fn verify(&self, parts: &AsymmetricParts) -> LookupOutcome {
            let mut saw_alg_match = false;
            let mut saw_kid_match = false;
            for entry in &self.keys {
                let kid_matches = match parts.kid.as_deref() {
                    Some(target) => entry.kid.as_deref() == Some(target),
                    None => true,
                };
                if !kid_matches {
                    continue;
                }
                saw_kid_match = true;
                if entry.material.alg() != parts.alg {
                    continue;
                }
                saw_alg_match = true;
                if entry
                    .material
                    .verify(&parts.signing_input, &parts.signature)
                {
                    return LookupOutcome::Verified;
                }
            }
            if saw_alg_match {
                LookupOutcome::InvalidSignature
            } else if parts.kid.is_some() && saw_kid_match {
                LookupOutcome::AlgorithmMismatch
            } else {
                LookupOutcome::Missing
            }
        }
    }

    struct JwksCache {
        cache: Cache<String, Arc<JwksSet>>,
        refresh_lock: Mutex<()>,
        refresh_cooldown: Duration,
    }

    impl JwksCache {
        fn new(ttl: Duration, refresh_cooldown: Duration) -> Self {
            let mut builder = Cache::builder().max_capacity(MAX_JWKS_CACHE_ENTRIES);
            if !ttl.is_zero() {
                builder = builder.time_to_live(ttl);
            }
            Self {
                cache: builder.build(),
                refresh_lock: Mutex::new(()),
                refresh_cooldown,
            }
        }

        async fn get_or_fetch(
            &self,
            key: &str,
            client: &Client,
            jwks_url: &Url,
        ) -> Result<Arc<JwksSet>, StatusCode> {
            self.cache
                .try_get_with(key.to_owned(), fetch_jwks(client, jwks_url))
                .await
                .map_err(|status| *status)
        }

        async fn refresh_once(
            &self,
            key: &str,
            client: &Client,
            jwks_url: &Url,
        ) -> Result<Arc<JwksSet>, StatusCode> {
            let _guard = self.refresh_lock.lock().await;
            if let Some(latest) = self.cache.get(key).await
                && latest.fetched_at.elapsed() < self.refresh_cooldown
            {
                return Ok(latest);
            }
            let fresh = fetch_jwks(client, jwks_url).await?;
            self.cache.insert(key.to_owned(), Arc::clone(&fresh)).await;
            Ok(fresh)
        }
    }

    struct AuthCaches {
        sessions: SessionCache,
        revocations: RevocationCache,
        user_sessions: StdMutex<HashMap<String, Vec<CacheKey>>>,
        revocation_lock: Mutex<()>,
        jwks: JwksCache,
    }

    impl AuthCaches {
        fn new(
            session_ttl: Duration,
            revocation_ttl: Duration,
            jwks_ttl: Duration,
            jwks_refresh_cooldown: Duration,
        ) -> Self {
            Self {
                sessions: SessionCache::new(session_ttl),
                revocations: RevocationCache::new(revocation_ttl),
                user_sessions: StdMutex::new(HashMap::new()),
                revocation_lock: Mutex::new(()),
                jwks: JwksCache::new(jwks_ttl, jwks_refresh_cooldown),
            }
        }
    }

    fn parse_cache_ttl_ms(raw: Option<&str>) -> Duration {
        let ms = raw
            .and_then(|value| value.trim().parse::<u64>().ok())
            .unwrap_or(DEFAULT_CACHE_TTL_MS);
        Duration::from_millis(ms).min(MAX_CACHE_TTL)
    }

    fn parse_revocation_cache_ttl_ms(
        revocation_raw: Option<&str>,
        fallback_raw: Option<&str>,
    ) -> Duration {
        let raw = revocation_raw
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .or_else(|| {
                fallback_raw
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
            });
        parse_cache_ttl_ms(raw)
    }

    fn configured_cache_ttl() -> Duration {
        static TTL: OnceLock<Duration> = OnceLock::new();
        *TTL.get_or_init(|| {
            let raw = std::env::var("LUMINOVIA_AUTH_CACHE_MS").ok();
            parse_cache_ttl_ms(raw.as_deref())
        })
    }

    fn configured_revocation_cache_ttl() -> Duration {
        static TTL: OnceLock<Duration> = OnceLock::new();
        *TTL.get_or_init(|| {
            let revocation_raw = std::env::var("LUMINOVIA_AUTH_REVOCATION_CACHE_MS").ok();
            let fallback_raw = std::env::var("LUMINOVIA_AUTH_CACHE_MS").ok();
            parse_revocation_cache_ttl_ms(revocation_raw.as_deref(), fallback_raw.as_deref())
        })
    }

    fn global_caches() -> &'static AuthCaches {
        static CACHES: OnceLock<AuthCaches> = OnceLock::new();
        CACHES.get_or_init(|| {
            AuthCaches::new(
                configured_cache_ttl(),
                configured_revocation_cache_ttl(),
                JWKS_TTL,
                JWKS_REFRESH_COOLDOWN,
            )
        })
    }

    fn canonical_user_id(user_id: &str) -> Option<String> {
        user_id.parse::<UserId>().ok().map(|id| id.to_string())
    }

    fn lock_user_sessions(
        index: &StdMutex<HashMap<String, Vec<CacheKey>>>,
    ) -> StdMutexGuard<'_, HashMap<String, Vec<CacheKey>>> {
        match index.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }

    fn record_user_session(caches: &AuthCaches, user_id: &str, key: CacheKey) {
        let mut map = lock_user_sessions(&caches.user_sessions);
        if !map.contains_key(user_id)
            && map.len() >= MAX_USER_SESSION_INDEX_USERS
            && let Some(evict_user) = map.keys().next().cloned()
        {
            map.remove(&evict_user);
        }
        let keys = map.entry(user_id.to_owned()).or_default();
        if !keys.contains(&key) {
            if keys.len() >= MAX_CACHED_SESSIONS_PER_USER {
                keys.remove(0);
            }
            keys.push(key);
        }
    }

    async fn evict_user_sessions(caches: &AuthCaches, user_id: &str) {
        let keys = {
            let mut map = lock_user_sessions(&caches.user_sessions);
            map.remove(user_id).unwrap_or_default()
        };
        for key in keys {
            caches.sessions.cache.invalidate(&key).await;
        }
    }

    fn revocation_blocks_token(
        state: &AccountRevocationState,
        session_id: &str,
        iat: Option<u64>,
    ) -> bool {
        if !state.active || state.banned || state.deleted {
            return true;
        }
        if state
            .revoked_sessions
            .iter()
            .any(|revoked| revoked == session_id)
        {
            return true;
        }
        if let Some(min_valid_iat) = state.min_valid_iat {
            return iat.is_none_or(|issued| issued < min_valid_iat);
        }
        false
    }

    fn needs_force_refresh(force_refresh_before: Option<u64>, iat: Option<u64>) -> bool {
        force_refresh_before.is_some_and(|cutoff| iat.is_none_or(|issued| issued <= cutoff))
    }

    fn force_refresh_cutoff(now_secs: u64, existing: Option<&WatermarkEntry>) -> Option<u64> {
        // Cover the full future `iat` skew window accepted by `validate_claims`
        // so tokens minted before or at invalidation with a skewed clock cannot
        // bypass the watermark and take the JWKS fast path.
        let cutoff = now_secs.saturating_add(MAX_FUTURE_IAT_SKEW_SECS);
        Some(
            existing
                .and_then(|entry| entry.force_refresh_before)
                .map_or(cutoff, |prev| prev.max(cutoff)),
        )
    }

    fn now_unix_secs() -> Option<u64> {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .ok()
            .map(|d| d.as_secs())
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

    fn jwks_endpoint(base: &Url) -> Option<Url> {
        let validated = endpoint(base.as_str())?;
        let url = resource(&validated, "/auth/v1/.well-known/jwks.json");
        if url.scheme() != validated.scheme()
            || url.host_str() != validated.host_str()
            || url.port_or_known_default() != validated.port_or_known_default()
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return None;
        }
        Some(url)
    }

    fn decode_jwk_field(obj: &Map<String, Value>, name: &str, max_len: usize) -> Option<Vec<u8>> {
        let raw = obj.get(name)?.as_str()?;
        if raw.is_empty() || raw.len() > max_len.saturating_mul(2) {
            return None;
        }
        let bytes = URL_SAFE_NO_PAD.decode(raw).ok()?;
        if bytes.is_empty() || bytes.len() > max_len {
            return None;
        }
        Some(bytes)
    }

    fn parse_jwk(fields: &Map<String, Value>) -> Option<JwkKey> {
        if fields.get("use").is_some_and(|u| u != "sig") {
            return None;
        }
        if fields.get("key_ops").is_some_and(|ops| {
            !ops.as_array()
                .is_some_and(|arr| arr.iter().any(|op| op == "verify"))
        }) {
            return None;
        }
        let kid = match fields.get("kid") {
            None | Some(Value::Null) => None,
            Some(Value::String(s))
                if !s.is_empty()
                    && s.len() <= MAX_KID_BYTES
                    && !s.bytes().any(|b| b.is_ascii_control()) =>
            {
                Some(s.clone())
            }
            Some(_) => return None,
        };
        let kty = fields.get("kty")?.as_str()?;
        let alg = fields.get("alg");
        let material = match kty {
            "EC" => {
                if fields.get("crv").and_then(Value::as_str) != Some("P-256")
                    || alg.is_some_and(|a| a != "ES256")
                {
                    return None;
                }
                let x = decode_jwk_field(fields, "x", 32)?;
                let y = decode_jwk_field(fields, "y", 32)?;
                if x.len() != 32 || y.len() != 32 {
                    return None;
                }
                let mut sec1 = [0u8; 65];
                sec1[0] = 0x04;
                sec1[1..33].copy_from_slice(&x);
                sec1[33..65].copy_from_slice(&y);
                JwkMaterial::Es256(P256VerifyingKey::from_sec1_bytes(&sec1).ok()?)
            }
            "OKP" => {
                if fields.get("crv").and_then(Value::as_str) != Some("Ed25519")
                    || alg.is_some_and(|a| a != "EdDSA")
                {
                    return None;
                }
                let x = decode_jwk_field(fields, "x", 32)?;
                let raw: [u8; 32] = x.as_slice().try_into().ok()?;
                let key = Ed25519VerifyingKey::from_bytes(&raw).ok()?;
                if key.is_weak() {
                    return None;
                }
                JwkMaterial::Ed25519(key)
            }
            "RSA" => {
                if alg.is_some_and(|a| a != "RS256") {
                    return None;
                }
                let modulus = decode_jwk_field(fields, "n", 512)?;
                let exponent = decode_jwk_field(fields, "e", 8)?;
                if modulus[0] == 0 || exponent[0] == 0 {
                    return None;
                }
                let n_bits = modulus
                    .len()
                    .checked_mul(8)?
                    .checked_sub(modulus[0].leading_zeros() as usize)?;
                if !(2048..=4096).contains(&n_bits) {
                    return None;
                }
                let key = RsaPublicKeyComponents {
                    n: modulus.as_slice(),
                    e: exponent.as_slice(),
                }
                .to_parsed_public_key(&RSA_PKCS1_2048_8192_SHA256)
                .ok()?;
                JwkMaterial::Rs256(key)
            }
            _ => return None,
        };
        Some(JwkKey { kid, material })
    }

    fn parse_jwks(body: &[u8], fetched_at: Instant) -> Result<JwksSet, StatusCode> {
        let document: Value = serde_json::from_slice(body).map_err(|_| StatusCode::BAD_GATEWAY)?;
        let raw_keys = document
            .as_object()
            .and_then(|obj| obj.get("keys"))
            .and_then(Value::as_array)
            .ok_or(StatusCode::BAD_GATEWAY)?;
        if raw_keys.is_empty() || raw_keys.len() > MAX_JWKS_KEYS {
            return Err(StatusCode::BAD_GATEWAY);
        }
        let mut keys = Vec::new();
        for raw_key in raw_keys {
            let fields = raw_key.as_object().ok_or(StatusCode::BAD_GATEWAY)?;
            if PRIVATE_JWK_FIELDS
                .iter()
                .any(|field| fields.contains_key(*field))
            {
                return Err(StatusCode::BAD_GATEWAY);
            }
            if let Some(parsed) = parse_jwk(fields) {
                keys.push(parsed);
            }
        }
        if keys.is_empty() {
            return Err(StatusCode::BAD_GATEWAY);
        }
        Ok(JwksSet { keys, fetched_at })
    }

    async fn fetch_jwks(client: &Client, jwks_url: &Url) -> Result<Arc<JwksSet>, StatusCode> {
        let mut response = client
            .get(jwks_url.clone())
            .send()
            .await
            .map_err(|_| StatusCode::BAD_GATEWAY)?;
        if response.status() != StatusCode::OK {
            return Err(StatusCode::BAD_GATEWAY);
        }
        let mut body = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| StatusCode::BAD_GATEWAY)?
        {
            if chunk.len() > MAX_JWKS_BYTES.saturating_sub(body.len()) {
                return Err(StatusCode::BAD_GATEWAY);
            }
            body.extend_from_slice(&chunk);
        }
        parse_jwks(&body, Instant::now()).map(Arc::new)
    }

    async fn verify_asymmetric_local(
        jwks_cache: &JwksCache,
        client: &Client,
        base: &Url,
        parts: &AsymmetricParts,
    ) -> LookupOutcome {
        let Some(jwks_url) = jwks_endpoint(base) else {
            return LookupOutcome::Missing;
        };
        let key = jwks_url.as_str();
        let Ok(initial) = jwks_cache.get_or_fetch(key, client, &jwks_url).await else {
            return LookupOutcome::Missing;
        };
        match initial.verify(parts) {
            LookupOutcome::Missing
                if parts.kid.is_some()
                    && initial.fetched_at.elapsed() >= jwks_cache.refresh_cooldown =>
            {
                let Ok(refreshed) = jwks_cache.refresh_once(key, client, &jwks_url).await else {
                    return LookupOutcome::Missing;
                };
                refreshed.verify(parts)
            }
            outcome => outcome,
        }
    }

    #[derive(serde::Deserialize)]
    struct Identity {
        id: String,
        role: String,
        aud: String,
        is_anonymous: bool,
        email: Option<String>,
        email_confirmed_at: Option<String>,
        #[serde(default)]
        banned_until: Option<String>,
        #[serde(default)]
        deleted_at: Option<String>,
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
        #[serde(default)]
        iat: Option<u64>,
        #[serde(default)]
        nbf: Option<u64>,
        #[serde(default)]
        is_anonymous: Option<bool>,
        #[serde(default)]
        email: Option<String>,
    }

    struct AsymmetricParts {
        alg: JwtAlg,
        kid: Option<String>,
        signing_input: Vec<u8>,
        signature: Vec<u8>,
    }

    struct ParsedToken {
        claims: Claims,
        asymmetric: Option<AsymmetricParts>,
    }

    fn parse_jwt_header(head_b64: &str) -> HeaderParse {
        let Ok(bytes) = URL_SAFE_NO_PAD.decode(head_b64) else {
            return HeaderParse::Unparsed;
        };
        let Ok(value) = serde_json::from_slice::<Value>(&bytes) else {
            return HeaderParse::Unparsed;
        };
        let Some(obj) = value.as_object() else {
            return HeaderParse::Unparsed;
        };
        if obj.contains_key("crit")
            || obj.contains_key("jwk")
            || obj.contains_key("jku")
            || obj.contains_key("x5u")
            || obj.contains_key("x5c")
        {
            return HeaderParse::Rejected;
        }
        if obj
            .get("typ")
            .is_some_and(|v| !v.as_str().is_some_and(|t| t.eq_ignore_ascii_case("jwt")))
        {
            return HeaderParse::Rejected;
        }
        let kid = match obj.get("kid") {
            None | Some(Value::Null) => None,
            Some(Value::String(s))
                if !s.is_empty()
                    && s.len() <= MAX_KID_BYTES
                    && !s.bytes().any(|b| b.is_ascii_control()) =>
            {
                Some(s.clone())
            }
            Some(_) => return HeaderParse::Rejected,
        };
        let Some(alg) = obj.get("alg").and_then(Value::as_str) else {
            return HeaderParse::Rejected;
        };
        if alg.eq_ignore_ascii_case("none") {
            return HeaderParse::Rejected;
        }
        match alg {
            "ES256" => HeaderParse::Asymmetric {
                alg: JwtAlg::Es256,
                kid,
            },
            "EdDSA" => HeaderParse::Asymmetric {
                alg: JwtAlg::EdDsa,
                kid,
            },
            "RS256" => HeaderParse::Asymmetric {
                alg: JwtAlg::Rs256,
                kid,
            },
            "HS256" => HeaderParse::Hs256,
            _ => HeaderParse::Rejected,
        }
    }

    fn validate_claims(claims: &Claims, issuer: &str, now_secs: u64) -> bool {
        !claims.sub.trim().is_empty()
            && claims.sub.parse::<UserId>().is_ok()
            && !claims.session_id.trim().is_empty()
            && claims.is_anonymous != Some(true)
            && claims.iss == issuer
            && claims.role == "authenticated"
            && claims.aud == "authenticated"
            && claims.exp > now_secs
            && claims
                .nbf
                .is_none_or(|nbf| nbf <= now_secs.saturating_add(MAX_NBF_SKEW_SECS))
            && claims
                .iat
                .is_none_or(|iat| iat <= now_secs.saturating_add(MAX_FUTURE_IAT_SKEW_SECS))
    }

    fn parse_bearer(header: &HeaderValue, issuer: &str) -> Option<ParsedToken> {
        let (scheme, token) = header.to_str().ok()?.split_once(' ')?;
        if !scheme.eq_ignore_ascii_case("bearer")
            || token.is_empty()
            || token.len() > MAX_JWT_BYTES
            || token
                .bytes()
                .any(|b| b.is_ascii_control() || b.is_ascii_whitespace())
        {
            return None;
        }
        let mut parts = token.split('.');
        let head = parts.next()?;
        let payload = parts.next()?;
        let sig = parts.next()?;
        if parts.next().is_some() || head.is_empty() || payload.is_empty() || sig.is_empty() {
            return None;
        }
        let header_parse = parse_jwt_header(head);
        let asymmetric = match header_parse {
            HeaderParse::Rejected => return None,
            HeaderParse::Asymmetric { alg, kid } => {
                let signature = URL_SAFE_NO_PAD.decode(sig).ok()?;
                if signature.is_empty() {
                    return None;
                }
                let signed_len = head.len().checked_add(1)?.checked_add(payload.len())?;
                Some(AsymmetricParts {
                    alg,
                    kid,
                    signing_input: token.as_bytes()[..signed_len].to_vec(),
                    signature,
                })
            }
            HeaderParse::Hs256 | HeaderParse::Unparsed => None,
        };
        let claims: Claims = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(payload).ok()?).ok()?;
        let now_secs = now_unix_secs()?;
        if !validate_claims(&claims, issuer, now_secs) {
            return None;
        }
        Some(ParsedToken { claims, asymmetric })
    }

    #[cfg(test)]
    fn claims(header: &HeaderValue, issuer: &str) -> Option<Claims> {
        parse_bearer(header, issuer).map(|parsed| parsed.claims)
    }

    enum RemoteAuthError {
        Status(StatusCode),
        Banned,
        Deleted,
    }

    fn is_banned_now(banned_until: Option<&str>, now: jiff::Timestamp) -> bool {
        let Some(raw) = banned_until
            .map(str::trim)
            .filter(|value| !value.is_empty())
        else {
            return false;
        };
        match raw.parse::<jiff::Timestamp>() {
            Ok(until) => until >= now,
            // Fail closed when GoTrue returns an unparseable non-empty ban timestamp.
            Err(_) => true,
        }
    }

    fn verify_identity(
        claims: Claims,
        body: &[u8],
        now: jiff::Timestamp,
    ) -> Result<(InvoiceSession, Option<String>), RemoteAuthError> {
        let user: Identity = serde_json::from_slice(body)
            .map_err(|_| RemoteAuthError::Status(StatusCode::UNAUTHORIZED))?;
        if user.is_anonymous || user.role != claims.role || user.aud != claims.aud {
            return Err(RemoteAuthError::Status(StatusCode::UNAUTHORIZED));
        }
        let actor = user
            .id
            .parse::<UserId>()
            .map_err(|_| RemoteAuthError::Status(StatusCode::UNAUTHORIZED))?;
        if claims
            .sub
            .parse::<UserId>()
            .map_err(|_| RemoteAuthError::Status(StatusCode::UNAUTHORIZED))?
            != actor
        {
            return Err(RemoteAuthError::Status(StatusCode::UNAUTHORIZED));
        }
        if user
            .deleted_at
            .as_deref()
            .is_some_and(|at| !at.trim().is_empty())
        {
            return Err(RemoteAuthError::Deleted);
        }
        if is_banned_now(user.banned_until.as_deref(), now) {
            return Err(RemoteAuthError::Banned);
        }
        let email = user
            .email_confirmed_at
            .filter(|at| !at.is_empty())
            .and(user.email);
        Ok((
            InvoiceSession {
                actor,
                session_id: claims.session_id,
                assurance: claims.aal,
            },
            email,
        ))
    }

    // Only the response to the exact caller token is allowed to supply the
    // account. Unverified local JWT decoding has no authority without this comparison.
    #[cfg(test)]
    fn verified_session_with_email(
        claims: Claims,
        body: &[u8],
    ) -> Option<(InvoiceSession, Option<String>)> {
        verify_identity(claims, body, jiff::Timestamp::now()).ok()
    }

    #[cfg(test)]
    fn verified_session(claims: Claims, body: &[u8]) -> Option<InvoiceSession> {
        verified_session_with_email(claims, body).map(|(session, _)| session)
    }

    async fn record_verified_active(caches: &AuthCaches, user_id: &str, observed_epoch: u64) {
        if caches.revocations.max_ttl.is_zero() {
            return;
        }
        let _guard = caches.revocation_lock.lock().await;
        match caches.revocations.watermarks.get(user_id).await {
            Some(entry) => {
                if entry.state.roles_epoch != observed_epoch
                    || !entry.state.active
                    || entry.state.banned
                    || entry.state.deleted
                {
                    return;
                }
                caches
                    .revocations
                    .cache
                    .insert(user_id.to_owned(), entry.state)
                    .await;
            }
            None if observed_epoch == 0 => {
                caches
                    .revocations
                    .cache
                    .insert(user_id.to_owned(), AccountRevocationState::default_active())
                    .await;
            }
            None => {}
        }
    }

    async fn record_verified_banned(caches: &AuthCaches, user_id: &str, observed_epoch: u64) {
        if caches.revocations.max_ttl.is_zero() {
            return;
        }
        let _guard = caches.revocation_lock.lock().await;
        let mut state = match caches.revocations.watermarks.get(user_id).await {
            Some(entry) if entry.state.roles_epoch == observed_epoch => entry.state,
            Some(_) => return,
            None if observed_epoch == 0 => AccountRevocationState::default_active(),
            None => return,
        };
        if state.deleted {
            return;
        }
        state.active = false;
        state.banned = true;
        caches
            .revocations
            .cache
            .insert(user_id.to_owned(), state)
            .await;
    }

    async fn verify_remote(
        client: &Client,
        base: &Url,
        key: &HeaderValue,
        authorization: HeaderValue,
        claims: Claims,
    ) -> Result<(InvoiceSession, Option<String>), RemoteAuthError> {
        let mut response = client
            .get(resource(base, "/auth/v1/user"))
            .header("apikey", key.clone())
            .header(AUTHORIZATION, authorization)
            .send()
            .await
            .map_err(|_| RemoteAuthError::Status(StatusCode::BAD_GATEWAY))?;
        match response.status() {
            StatusCode::OK => {}
            status @ (StatusCode::UNAUTHORIZED
            | StatusCode::FORBIDDEN
            | StatusCode::TOO_MANY_REQUESTS) => return Err(RemoteAuthError::Status(status)),
            _ => return Err(RemoteAuthError::Status(StatusCode::BAD_GATEWAY)),
        }
        let mut body = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| RemoteAuthError::Status(StatusCode::BAD_GATEWAY))?
        {
            if chunk.len() > MAX_IDENTITY_BYTES.saturating_sub(body.len()) {
                return Err(RemoteAuthError::Status(StatusCode::BAD_GATEWAY));
            }
            body.extend_from_slice(&chunk);
        }
        verify_identity(claims, &body, jiff::Timestamp::now())
    }

    #[derive(Clone, Copy)]
    struct RemoteAuthTarget<'a> {
        client: &'a Client,
        base: &'a Url,
        key: &'a HeaderValue,
    }

    async fn verify_remote_checked(
        caches: &AuthCaches,
        target: RemoteAuthTarget<'_>,
        authorization: HeaderValue,
        claims: Claims,
        user_key: &str,
        observed_epoch: u64,
    ) -> Result<(InvoiceSession, Option<String>), StatusCode> {
        match verify_remote(
            target.client,
            target.base,
            target.key,
            authorization,
            claims,
        )
        .await
        {
            Ok(verified) => {
                record_verified_active(caches, user_key, observed_epoch).await;
                Ok(verified)
            }
            Err(RemoteAuthError::Banned) => {
                record_verified_banned(caches, user_key, observed_epoch).await;
                evict_user_sessions(caches, user_key).await;
                Err(StatusCode::UNAUTHORIZED)
            }
            Err(RemoteAuthError::Deleted) => {
                revoke_user_in(caches, user_key, false, true).await;
                Err(StatusCode::UNAUTHORIZED)
            }
            Err(RemoteAuthError::Status(status)) => Err(status),
        }
    }

    async fn authenticate_with_email_inner(
        caches: &AuthCaches,
        client: &Client,
        base: &Url,
        key: &HeaderValue,
        mut authorization: HeaderValue,
        require_email: bool,
    ) -> Result<(InvoiceSession, Option<String>), StatusCode> {
        let validated_base = endpoint(base.as_str()).ok_or(StatusCode::BAD_GATEWAY)?;
        let issuer = resource(&validated_base, "/auth/v1");
        let parsed =
            parse_bearer(&authorization, issuer.as_str()).ok_or(StatusCode::UNAUTHORIZED)?;
        authorization.set_sensitive(true);
        let actor = parsed
            .claims
            .sub
            .parse::<UserId>()
            .map_err(|_| StatusCode::UNAUTHORIZED)?;
        let user_key = actor.to_string();
        let session_id = parsed.claims.session_id.clone();
        let iat = parsed.claims.iat;
        let EffectiveRevocation {
            state: revocation_state,
            force_refresh_before,
            cache_hit,
        } = caches.revocations.effective(&user_key).await;
        if revocation_state
            .as_ref()
            .is_some_and(|state| revocation_blocks_token(state, &session_id, iat))
        {
            return Err(StatusCode::UNAUTHORIZED);
        }
        let mut current_epoch = revocation_state
            .as_ref()
            .map_or(0, |state| state.roles_epoch);
        let mut need_revocation_check = !cache_hit && !caches.revocations.max_ttl.is_zero();
        let mut force_refresh = needs_force_refresh(force_refresh_before, iat);
        if !force_refresh && let Some(parts) = parsed.asymmetric.as_ref() {
            match verify_asymmetric_local(&caches.jwks, client, &validated_base, parts).await {
                LookupOutcome::Verified => {
                    let now_secs = now_unix_secs().unwrap_or(u64::MAX);
                    if parsed.claims.exp <= now_secs
                        || parsed
                            .claims
                            .nbf
                            .is_some_and(|nbf| nbf > now_secs.saturating_add(MAX_NBF_SKEW_SECS))
                        || iat.is_some_and(|issued| {
                            issued > now_secs.saturating_add(MAX_FUTURE_IAT_SKEW_SECS)
                        })
                    {
                        return Err(StatusCode::UNAUTHORIZED);
                    }
                    let EffectiveRevocation {
                        state: post_state,
                        force_refresh_before: post_refresh_before,
                        cache_hit: post_cache_hit,
                    } = caches.revocations.effective(&user_key).await;
                    if post_state
                        .as_ref()
                        .is_some_and(|state| revocation_blocks_token(state, &session_id, iat))
                    {
                        return Err(StatusCode::UNAUTHORIZED);
                    }
                    if let Some(state) = post_state.as_ref() {
                        current_epoch = state.roles_epoch;
                    }
                    if post_cache_hit {
                        need_revocation_check = false;
                    } else if !caches.revocations.max_ttl.is_zero() {
                        need_revocation_check = true;
                    }
                    if needs_force_refresh(post_refresh_before, iat) {
                        force_refresh = true;
                    } else if !need_revocation_check {
                        let session = InvoiceSession {
                            actor,
                            session_id: session_id.clone(),
                            assurance: parsed.claims.aal,
                        };
                        if !require_email {
                            return Ok((session, None));
                        }
                        if let Some(email) = parsed
                            .claims
                            .email
                            .as_deref()
                            .filter(|value| !value.trim().is_empty())
                        {
                            return Ok((session, Some(email.to_owned())));
                        }
                    }
                }
                LookupOutcome::InvalidSignature | LookupOutcome::AlgorithmMismatch => {
                    return Err(StatusCode::UNAUTHORIZED);
                }
                LookupOutcome::Missing => {}
            }
        }
        let target = RemoteAuthTarget {
            client,
            base: &validated_base,
            key,
        };
        if caches.sessions.max_ttl.is_zero() || force_refresh {
            let result = verify_remote_checked(
                caches,
                target,
                authorization,
                parsed.claims,
                &user_key,
                current_epoch,
            )
            .await?;
            let post_state = caches.revocations.effective(&user_key).await.state;
            if post_state
                .as_ref()
                .is_some_and(|state| revocation_blocks_token(state, &session_id, iat))
            {
                return Err(StatusCode::UNAUTHORIZED);
            }
            return Ok(result);
        }
        let digest = cache_key(&validated_base, key, &authorization);
        if need_revocation_check {
            caches.sessions.cache.invalidate(&digest).await;
        } else if let Some(existing) = caches.sessions.cache.get(&digest).await {
            if existing.roles_epoch == current_epoch {
                return Ok(existing.into_tuple());
            }
            caches.sessions.cache.invalidate(&digest).await;
        }
        let exp = parsed.claims.exp;
        let cached = caches
            .sessions
            .cache
            .try_get_with(digest, async {
                let (session, email) = verify_remote_checked(
                    caches,
                    target,
                    authorization,
                    parsed.claims,
                    &user_key,
                    current_epoch,
                )
                .await?;
                let post_state = caches.revocations.effective(&user_key).await.state;
                if post_state
                    .as_ref()
                    .is_some_and(|state| revocation_blocks_token(state, &session_id, iat))
                {
                    return Err(StatusCode::UNAUTHORIZED);
                }
                record_user_session(caches, &user_key, digest);
                let now_secs = now_unix_secs().unwrap_or(u64::MAX);
                let ttl = caches
                    .sessions
                    .max_ttl
                    .min(Duration::from_secs(exp.saturating_sub(now_secs)));
                Ok::<CachedIdentity, StatusCode>(CachedIdentity::from_verified(
                    &session,
                    &email,
                    ttl,
                    current_epoch,
                ))
            })
            .await
            .map_err(|status| *status)?;
        let post_state = caches.revocations.effective(&user_key).await.state;
        if post_state
            .as_ref()
            .is_some_and(|state| revocation_blocks_token(state, &session_id, iat))
        {
            return Err(StatusCode::UNAUTHORIZED);
        }
        Ok(cached.into_tuple())
    }

    async fn authenticate_fresh_inner(
        caches: &AuthCaches,
        client: &Client,
        base: &Url,
        key: &HeaderValue,
        mut authorization: HeaderValue,
    ) -> Result<(InvoiceSession, Option<String>), StatusCode> {
        let validated_base = endpoint(base.as_str()).ok_or(StatusCode::BAD_GATEWAY)?;
        let issuer = resource(&validated_base, "/auth/v1");
        let parsed =
            parse_bearer(&authorization, issuer.as_str()).ok_or(StatusCode::UNAUTHORIZED)?;
        authorization.set_sensitive(true);
        let actor = parsed
            .claims
            .sub
            .parse::<UserId>()
            .map_err(|_| StatusCode::UNAUTHORIZED)?;
        let user_key = actor.to_string();
        let session_id = parsed.claims.session_id.clone();
        let iat = parsed.claims.iat;
        let revocation_state = caches.revocations.effective(&user_key).await.state;
        if revocation_state
            .as_ref()
            .is_some_and(|state| revocation_blocks_token(state, &session_id, iat))
        {
            return Err(StatusCode::UNAUTHORIZED);
        }
        let observed_epoch = revocation_state
            .as_ref()
            .map_or(0, |state| state.roles_epoch);
        let digest = cache_key(&validated_base, key, &authorization);
        let result = verify_remote_checked(
            caches,
            RemoteAuthTarget {
                client,
                base: &validated_base,
                key,
            },
            authorization,
            parsed.claims,
            &user_key,
            observed_epoch,
        )
        .await;
        if !caches.sessions.max_ttl.is_zero()
            && matches!(
                result,
                Err(StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN)
            )
        {
            caches.sessions.cache.invalidate(&digest).await;
        }
        if result.is_ok() {
            let post_state = caches.revocations.effective(&user_key).await.state;
            if post_state
                .as_ref()
                .is_some_and(|state| revocation_blocks_token(state, &session_id, iat))
            {
                return Err(StatusCode::UNAUTHORIZED);
            }
        }
        result
    }

    async fn invalidate_user_in(caches: &AuthCaches, user_id: &str) {
        let Some(canonical) = canonical_user_id(user_id) else {
            return;
        };
        let now_secs = now_unix_secs().unwrap_or(u64::MAX);
        {
            let _guard = caches.revocation_lock.lock().await;
            let existing = caches.revocations.watermarks.get(&canonical).await;
            let deleted = existing.as_ref().is_some_and(|entry| entry.state.deleted);
            let banned = existing.as_ref().is_some_and(|entry| entry.state.banned);
            let min_valid_iat = if deleted || banned {
                existing
                    .as_ref()
                    .and_then(|entry| entry.state.min_valid_iat)
            } else {
                None
            };
            let revoked_sessions = existing
                .as_ref()
                .map(|entry| entry.state.revoked_sessions.clone())
                .unwrap_or_default();
            let roles_epoch = existing
                .as_ref()
                .map_or(1, |entry| entry.state.roles_epoch.saturating_add(1));
            let force_refresh_before = force_refresh_cutoff(now_secs, existing.as_ref());
            let state = AccountRevocationState {
                active: !deleted && !banned,
                banned,
                deleted,
                min_valid_iat,
                revoked_sessions,
                roles_epoch,
            };
            caches
                .revocations
                .watermarks
                .insert(
                    canonical.clone(),
                    WatermarkEntry {
                        state,
                        force_refresh_before,
                    },
                )
                .await;
            caches.revocations.cache.invalidate(&canonical).await;
        }
        evict_user_sessions(caches, &canonical).await;
    }

    async fn clear_ban_in(caches: &AuthCaches, user_id: &str) {
        let Some(canonical) = canonical_user_id(user_id) else {
            return;
        };
        let now_secs = now_unix_secs().unwrap_or(u64::MAX);
        {
            let _guard = caches.revocation_lock.lock().await;
            let existing = caches.revocations.watermarks.get(&canonical).await;
            let deleted = existing.as_ref().is_some_and(|entry| entry.state.deleted);
            let min_valid_iat = if deleted {
                existing
                    .as_ref()
                    .and_then(|entry| entry.state.min_valid_iat)
            } else {
                None
            };
            let revoked_sessions = existing
                .as_ref()
                .map(|entry| entry.state.revoked_sessions.clone())
                .unwrap_or_default();
            let roles_epoch = existing
                .as_ref()
                .map_or(1, |entry| entry.state.roles_epoch.saturating_add(1));
            let force_refresh_before = force_refresh_cutoff(now_secs, existing.as_ref());
            let state = AccountRevocationState {
                active: !deleted,
                banned: false,
                deleted,
                min_valid_iat,
                revoked_sessions,
                roles_epoch,
            };
            caches
                .revocations
                .watermarks
                .insert(
                    canonical.clone(),
                    WatermarkEntry {
                        state,
                        force_refresh_before,
                    },
                )
                .await;
            caches.revocations.cache.invalidate(&canonical).await;
        }
        evict_user_sessions(caches, &canonical).await;
    }

    async fn seed_revoked_users_in<I, S>(
        caches: &AuthCaches,
        user_ids: I,
        banned: bool,
        deleted: bool,
    ) -> usize
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        if !banned && !deleted {
            return 0;
        }
        let mut seen = std::collections::HashSet::new();
        let max_entries = MAX_WATERMARK_ENTRIES as usize;
        for raw in user_ids {
            if seen.len() >= max_entries {
                break;
            }
            let Some(canonical) = canonical_user_id(raw.as_ref()) else {
                continue;
            };
            if seen.insert(canonical.clone()) {
                revoke_user_in(caches, &canonical, banned, deleted).await;
            }
        }
        seen.len()
    }

    async fn revoke_user_in(caches: &AuthCaches, user_id: &str, banned: bool, deleted: bool) {
        let Some(canonical) = canonical_user_id(user_id) else {
            return;
        };
        let now_secs = now_unix_secs().unwrap_or(0);
        {
            let _guard = caches.revocation_lock.lock().await;
            let existing = caches.revocations.watermarks.get(&canonical).await;
            let revoked_sessions = existing
                .as_ref()
                .map(|entry| entry.state.revoked_sessions.clone())
                .unwrap_or_default();
            let merged_deleted =
                deleted || existing.as_ref().is_some_and(|entry| entry.state.deleted);
            let merged_banned = banned || existing.as_ref().is_some_and(|entry| entry.state.banned);
            let min_valid_iat = Some(
                existing
                    .as_ref()
                    .and_then(|entry| entry.state.min_valid_iat)
                    .map_or(now_secs, |prev| prev.max(now_secs)),
            );
            let roles_epoch = existing
                .as_ref()
                .map_or(1, |entry| entry.state.roles_epoch.saturating_add(1));
            let force_refresh_before = existing
                .as_ref()
                .and_then(|entry| entry.force_refresh_before);
            let state = AccountRevocationState {
                active: false,
                banned: merged_banned,
                deleted: merged_deleted,
                min_valid_iat,
                revoked_sessions,
                roles_epoch,
            };
            caches
                .revocations
                .watermarks
                .insert(
                    canonical.clone(),
                    WatermarkEntry {
                        state: state.clone(),
                        force_refresh_before,
                    },
                )
                .await;
            if !caches.revocations.max_ttl.is_zero() {
                caches
                    .revocations
                    .cache
                    .insert(canonical.clone(), state)
                    .await;
            } else {
                caches.revocations.cache.invalidate(&canonical).await;
            }
        }
        evict_user_sessions(caches, &canonical).await;
    }

    async fn revoke_session_in(caches: &AuthCaches, user_id: &str, session_id: &str) {
        let Some(canonical) = canonical_user_id(user_id) else {
            return;
        };
        if session_id.trim().is_empty() {
            return;
        }
        {
            let _guard = caches.revocation_lock.lock().await;
            let existing = caches.revocations.watermarks.get(&canonical).await;
            let (mut state, force_refresh_before) = match existing {
                Some(entry) => (entry.state, entry.force_refresh_before),
                None => (AccountRevocationState::default_active(), None),
            };
            if !state
                .revoked_sessions
                .iter()
                .any(|revoked| revoked == session_id)
            {
                if state.revoked_sessions.len() >= MAX_REVOKED_SESSIONS_PER_USER {
                    state.revoked_sessions.remove(0);
                }
                state.revoked_sessions.push(session_id.to_owned());
            }
            state.roles_epoch = state.roles_epoch.saturating_add(1);
            caches
                .revocations
                .watermarks
                .insert(
                    canonical.clone(),
                    WatermarkEntry {
                        state: state.clone(),
                        force_refresh_before,
                    },
                )
                .await;
            if !caches.revocations.max_ttl.is_zero() {
                caches
                    .revocations
                    .cache
                    .insert(canonical.clone(), state)
                    .await;
            } else {
                caches.revocations.cache.invalidate(&canonical).await;
            }
        }
        evict_user_sessions(caches, &canonical).await;
    }

    /// Evict cached sessions and revocation entries for `user_id`, preserve any
    /// existing `banned` or `deleted` watermark, bump `roles_epoch`, and force
    /// tokens within the future `iat` skew window (`iat <= now + 60s`) to
    /// verify freshly against GoTrue.
    pub async fn invalidate_user(user_id: &str) {
        invalidate_user_in(global_caches(), user_id).await;
    }

    /// Explicitly clear a temporary ban watermark for `user_id` while
    /// preserving permanent deletion, bump `roles_epoch`, and force tokens
    /// within the future `iat` skew window (`iat <= now + 60s`) to verify
    /// freshly against GoTrue.
    pub async fn clear_ban(user_id: &str) {
        clear_ban_in(global_caches(), user_id).await;
    }

    /// Immediately revoke all tokens for `user_id` across both local JWKS and
    /// cached session paths and evict the user's cached sessions.
    pub async fn revoke_user(user_id: &str, banned: bool, deleted: bool) {
        revoke_user_in(global_caches(), user_id, banned, deleted).await;
    }

    /// Pre-seed banned and/or deleted user IDs into the revocation watermark
    /// cache (bounded by `MAX_WATERMARK_ENTRIES`) during service startup so
    /// cold restarts reject revoked accounts immediately across JWKS and
    /// cached session paths. Returns the count of unique valid IDs seeded.
    pub async fn seed_revoked_users<I, S>(user_ids: I, banned: bool, deleted: bool) -> usize
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        seed_revoked_users_in(global_caches(), user_ids, banned, deleted).await
    }

    /// Immediately revoke a single `session_id` for `user_id` and evict the
    /// user's cached sessions.
    pub async fn revoke_session(user_id: &str, session_id: &str) {
        revoke_session_in(global_caches(), user_id, session_id).await;
    }

    pub async fn authenticate(
        client: &Client,
        base: &Url,
        key: &HeaderValue,
        authorization: HeaderValue,
        require_email: bool,
        fresh: bool,
    ) -> Result<(InvoiceSession, Option<String>), StatusCode> {
        if fresh {
            authenticate_fresh_inner(global_caches(), client, base, key, authorization).await
        } else {
            authenticate_with_email_inner(
                global_caches(),
                client,
                base,
                key,
                authorization,
                require_email,
            )
            .await
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use aws_lc_rs::{
            rand::SystemRandom,
            rsa::{KeyPair as RsaKeyPair, KeySize as RsaKeySize},
            signature::{KeyPair as _, RSA_PKCS1_SHA256},
        };
        use ed25519_dalek::{Signer as _, SigningKey as Ed25519SigningKey};
        use p256::ecdsa::{SigningKey as P256SigningKey, signature::hazmat::PrehashSigner};
        use serde_json::json;
        use std::sync::{
            RwLock,
            atomic::{AtomicU16, AtomicUsize, Ordering},
        };
        use tokio::{
            io::{AsyncReadExt, AsyncWriteExt},
            net::TcpListener,
            sync::oneshot,
        };

        const ID: &str = "00000000-0000-4000-8000-000000000001";
        const ISSUER: &str = "https://cms.example.invalid/backend/auth/v1";

        struct MockAuthState {
            user_status: AtomicU16,
            user_hits: AtomicUsize,
            jwks_hits: AtomicUsize,
            jwks_body: RwLock<String>,
            user_body: RwLock<Option<String>>,
            delay_ms: u64,
        }

        impl MockAuthState {
            fn new(status: u16, delay_ms: u64, jwks_body: Value) -> Arc<Self> {
                Arc::new(Self {
                    user_status: AtomicU16::new(status),
                    user_hits: AtomicUsize::new(0),
                    jwks_hits: AtomicUsize::new(0),
                    jwks_body: RwLock::new(jwks_body.to_string()),
                    user_body: RwLock::new(None),
                    delay_ms,
                })
            }
        }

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

        fn make_payload(issuer: &str, overrides: Value) -> Value {
            let mut payload = json!({
                "sub": ID,
                "iss": issuer,
                "aud": "authenticated",
                "role": "authenticated",
                "session_id": ID,
                "exp": 4_102_444_800u64,
                "aal": "aal2"
            });
            payload
                .as_object_mut()
                .unwrap()
                .extend(overrides.as_object().unwrap().clone());
            payload
        }

        fn make_signing_input(header: Value, payload: Value) -> String {
            let h = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&header).unwrap());
            let p = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&payload).unwrap());
            format!("{h}.{p}")
        }

        fn bearer_token(signing_input: &str, sig: &[u8]) -> HeaderValue {
            let s = URL_SAFE_NO_PAD.encode(sig);
            HeaderValue::from_str(&format!("Bearer {signing_input}.{s}")).unwrap()
        }

        fn p256_fixture(kid: &str, seed: u8) -> (P256SigningKey, Value) {
            let signing = P256SigningKey::from_slice(&[seed; 32]).unwrap();
            let point = signing.verifying_key().to_sec1_point(false);
            let jwk = json!({
                "kty": "EC",
                "crv": "P-256",
                "alg": "ES256",
                "use": "sig",
                "key_ops": ["verify"],
                "kid": kid,
                "x": URL_SAFE_NO_PAD.encode(point.x().unwrap()),
                "y": URL_SAFE_NO_PAD.encode(point.y().unwrap()),
            });
            (signing, jwk)
        }

        fn ed25519_fixture(kid: &str, seed: u8) -> (Ed25519SigningKey, Value) {
            let signing = Ed25519SigningKey::from_bytes(&[seed; 32]);
            let jwk = json!({
                "kty": "OKP",
                "crv": "Ed25519",
                "alg": "EdDSA",
                "use": "sig",
                "key_ops": ["verify"],
                "kid": kid,
                "x": URL_SAFE_NO_PAD.encode(signing.verifying_key().as_bytes()),
            });
            (signing, jwk)
        }

        fn rsa_fixture(kid: &str) -> (RsaKeyPair, Value) {
            let signing = RsaKeyPair::generate(RsaKeySize::Rsa2048).unwrap();
            let public_key = signing.public_key();
            let n = URL_SAFE_NO_PAD.encode(public_key.modulus().big_endian_without_leading_zero());
            let e = URL_SAFE_NO_PAD.encode(public_key.exponent().big_endian_without_leading_zero());
            let jwk = json!({
                "kty": "RSA",
                "alg": "RS256",
                "use": "sig",
                "key_ops": ["verify"],
                "kid": kid,
                "n": n,
                "e": e,
            });
            (signing, jwk)
        }

        async fn spawn_auth_mock(state: Arc<MockAuthState>) -> (Url, oneshot::Sender<()>) {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let (stop_tx, mut stop_rx) = oneshot::channel::<()>();
            tokio::spawn(async move {
                loop {
                    tokio::select! {
                        _ = &mut stop_rx => break,
                        accepted = listener.accept() => {
                            let Ok((mut stream, _)) = accepted else { break; };
                            let state = Arc::clone(&state);
                            tokio::spawn(async move {
                                let mut buf = [0u8; 4096];
                                let n = stream.read(&mut buf).await.unwrap_or(0);
                                let req = std::str::from_utf8(&buf[..n]).unwrap_or("");
                                let path = req
                                    .lines()
                                    .next()
                                    .and_then(|line| line.split_whitespace().nth(1))
                                    .unwrap_or("");
                                if state.delay_ms > 0 {
                                    tokio::time::sleep(Duration::from_millis(state.delay_ms)).await;
                                }
                                let response = if path == "/auth/v1/.well-known/jwks.json" {
                                    state.jwks_hits.fetch_add(1, Ordering::SeqCst);
                                    let body = state.jwks_body.read().unwrap().clone();
                                    format!(
                                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                                        body.len()
                                    )
                                } else {
                                    state.user_hits.fetch_add(1, Ordering::SeqCst);
                                    let code = state.user_status.load(Ordering::SeqCst);
                                    if code == 200 {
                                        let body = state
                                            .user_body
                                            .read()
                                            .unwrap()
                                            .clone()
                                            .unwrap_or_else(|| {
                                                json!({
                                                    "id": ID,
                                                    "role": "authenticated",
                                                    "aud": "authenticated",
                                                    "is_anonymous": false,
                                                    "email": "user@example.invalid",
                                                    "email_confirmed_at": "2026-01-01T00:00:00Z"
                                                })
                                                .to_string()
                                            });
                                        format!(
                                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                                            body.len()
                                        )
                                    } else {
                                        "HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned()
                                    }
                                };
                                let _ = stream.write_all(response.as_bytes()).await;
                            });
                        }
                    }
                }
            });
            let base = endpoint(&format!("http://{addr}")).unwrap();
            (base, stop_tx)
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
                json!({"sub":""}),
                json!({"iss":"https://other.invalid"}),
                json!({"aud":"another"}),
                json!({"role":"service_role"}),
                json!({"aal":"other"}),
                json!({"exp":1}),
                json!({"nbf":4_102_444_800u64}),
                json!({"is_anonymous":true}),
                json!({"session_id":""}),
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
        fn rejects_alg_none_unknown_alg_and_header_injection() {
            for header in [
                json!({"alg":"none","typ":"JWT"}),
                json!({"alg":"None","typ":"JWT"}),
                json!({"alg":"HS512","typ":"JWT"}),
                json!({"alg":"RS512","typ":"JWT"}),
                json!({"alg":"PS256","typ":"JWT"}),
                json!({"alg":"ES256","crit":["exp"]}),
                json!({"alg":"ES256","jwk":{"kty":"EC"}}),
                json!({"alg":"ES256","jku":"https://evil.invalid/jwks"}),
                json!({"typ":"JWT"}),
            ] {
                let input = make_signing_input(header, make_payload(ISSUER, json!({})));
                let token = bearer_token(&input, b"signature");
                assert!(claims(&token, ISSUER).is_none());
            }
        }

        #[test]
        fn rejects_private_material_in_jwks() {
            let (_, mut ec_jwk) = p256_fixture("ec-1", 0x11);
            ec_jwk["d"] = json!("secret");
            assert!(
                parse_jwks(
                    json!({"keys":[ec_jwk]}).to_string().as_bytes(),
                    Instant::now()
                )
                .is_err()
            );
            let oct = json!({"kty":"oct","k":"secret","alg":"HS256"});
            assert!(
                parse_jwks(json!({"keys":[oct]}).to_string().as_bytes(), Instant::now()).is_err()
            );
        }

        #[test]
        fn cache_ttl_parsing_and_key_boundaries() {
            assert_eq!(parse_cache_ttl_ms(None), Duration::ZERO);
            assert_eq!(parse_cache_ttl_ms(Some("invalid")), Duration::ZERO);
            assert_eq!(parse_cache_ttl_ms(Some("0")), Duration::ZERO);
            assert_eq!(parse_cache_ttl_ms(Some("250")), Duration::from_millis(250));
            assert_eq!(parse_cache_ttl_ms(Some("99999")), MAX_CACHE_TTL);
            assert_eq!(MAX_CACHE_TTL, Duration::from_secs(30));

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

        #[tokio::test]
        async fn cache_stays_bounded_at_max_entries() {
            let cache = SessionCache::new(Duration::from_secs(10));
            let actor = ID.parse::<UserId>().unwrap();
            for i in 0..(MAX_CACHE_ENTRIES + 64) {
                let mut key = [0u8; 32];
                key[..8].copy_from_slice(&i.to_le_bytes());
                cache
                    .cache
                    .insert(
                        key,
                        CachedIdentity {
                            actor,
                            session_id: ID.to_owned(),
                            assurance: Assurance::Aal2,
                            email: None,
                            ttl: Duration::from_secs(10),
                            roles_epoch: 0,
                        },
                    )
                    .await;
            }
            cache.cache.run_pending_tasks().await;
            assert!(cache.cache.entry_count() <= MAX_CACHE_ENTRIES);
        }

        #[test]
        fn revocation_cache_ttl_parsing_fallback_and_ceiling() {
            assert_eq!(parse_revocation_cache_ttl_ms(None, None), Duration::ZERO);
            assert_eq!(
                parse_revocation_cache_ttl_ms(None, Some("1500")),
                Duration::from_millis(1500)
            );
            assert_eq!(
                parse_revocation_cache_ttl_ms(Some("  "), Some("1500")),
                Duration::from_millis(1500)
            );
            assert_eq!(
                parse_revocation_cache_ttl_ms(Some("250"), Some("1500")),
                Duration::from_millis(250)
            );
            assert_eq!(
                parse_revocation_cache_ttl_ms(Some("0"), Some("1500")),
                Duration::ZERO
            );
            assert_eq!(
                parse_revocation_cache_ttl_ms(Some("999999"), None),
                MAX_CACHE_TTL
            );
            assert_eq!(
                parse_revocation_cache_ttl_ms(None, Some("999999")),
                MAX_CACHE_TTL
            );
            assert_eq!(
                parse_revocation_cache_ttl_ms(Some("invalid"), Some("1500")),
                Duration::ZERO
            );
        }

        #[tokio::test]
        async fn rejects_future_iat_beyond_skew() {
            let now = 1_700_000_000u64;
            let make_claims = |iat: Option<u64>| Claims {
                sub: ID.to_owned(),
                role: "authenticated".to_owned(),
                aud: "authenticated".to_owned(),
                aal: Assurance::Aal2,
                session_id: "sess-1".to_owned(),
                iss: ISSUER.to_owned(),
                exp: now + 3600,
                iat,
                nbf: None,
                is_anonymous: Some(false),
                email: None,
            };
            assert!(validate_claims(&make_claims(None), ISSUER, now));
            assert!(validate_claims(
                &make_claims(Some(now + MAX_FUTURE_IAT_SKEW_SECS)),
                ISSUER,
                now
            ));
            assert!(!validate_claims(
                &make_claims(Some(now + MAX_FUTURE_IAT_SKEW_SECS + 1)),
                ISSUER,
                now
            ));

            let state = MockAuthState::new(200, 0, json!({"keys": []}));
            let (base, stop) = spawn_auth_mock(Arc::clone(&state)).await;
            let client = client().unwrap();
            let key = publishable_key("sb_publishable_test").unwrap();
            let issuer = resource(&base, "/auth/v1");
            let caches = AuthCaches::new(
                Duration::from_secs(5),
                Duration::from_secs(5),
                JWKS_TTL,
                JWKS_REFRESH_COOLDOWN,
            );
            let future_iat = now_unix_secs().unwrap() + MAX_FUTURE_IAT_SKEW_SECS + 30;
            let hs_input = make_signing_input(
                json!({"alg":"HS256","typ":"JWT"}),
                make_payload(issuer.as_str(), json!({"iat": future_iat})),
            );
            assert_eq!(
                authenticate_with_email_inner(
                    &caches,
                    &client,
                    &base,
                    &key,
                    bearer_token(&hs_input, b"hmac-sig"),
                    false,
                )
                .await
                .err(),
                Some(StatusCode::UNAUTHORIZED)
            );
            assert_eq!(state.user_hits.load(Ordering::SeqCst), 0);
            let _ = stop.send(());
        }

        #[tokio::test]
        async fn accepts_nbf_within_skew_and_rejects_beyond_skew() {
            let now = 1_700_000_000u64;
            let make_claims = |exp: u64, nbf: Option<u64>| Claims {
                sub: ID.to_owned(),
                role: "authenticated".to_owned(),
                aud: "authenticated".to_owned(),
                aal: Assurance::Aal2,
                session_id: "sess-nbf".to_owned(),
                iss: ISSUER.to_owned(),
                exp,
                iat: Some(now),
                nbf,
                is_anonymous: Some(false),
                email: None,
            };
            assert!(validate_claims(&make_claims(now + 3600, None), ISSUER, now));
            assert!(validate_claims(
                &make_claims(now + 3600, Some(now.saturating_sub(10))),
                ISSUER,
                now
            ));
            assert!(validate_claims(
                &make_claims(now + 3600, Some(now)),
                ISSUER,
                now
            ));
            assert!(validate_claims(
                &make_claims(now + 3600, Some(now + MAX_NBF_SKEW_SECS)),
                ISSUER,
                now
            ));
            assert!(!validate_claims(
                &make_claims(now + 3600, Some(now + MAX_NBF_SKEW_SECS + 1)),
                ISSUER,
                now
            ));
            assert!(!validate_claims(
                &make_claims(now + 3600, Some(u64::MAX)),
                ISSUER,
                now
            ));
            // `exp` stays strictly enforced with zero leeway.
            assert!(!validate_claims(&make_claims(now, Some(now)), ISSUER, now));
            // Saturating math prevents overflow near u64::MAX.
            assert!(validate_claims(
                &make_claims(u64::MAX, Some(u64::MAX)),
                ISSUER,
                u64::MAX - 10
            ));

            let (ec_key, ec_jwk) = p256_fixture("ec-nbf", 0xaa);
            let state = MockAuthState::new(200, 0, json!({"keys": [ec_jwk]}));
            let (base, stop) = spawn_auth_mock(Arc::clone(&state)).await;
            let client = client().unwrap();
            let key = publishable_key("sb_publishable_test").unwrap();
            let issuer = resource(&base, "/auth/v1");
            let caches = AuthCaches::new(
                Duration::from_secs(5),
                Duration::from_secs(5),
                JWKS_TTL,
                JWKS_REFRESH_COOLDOWN,
            );
            let real_now = now_unix_secs().unwrap();
            let far_nbf = real_now + MAX_NBF_SKEW_SECS + 30;
            let input = make_signing_input(
                json!({"alg":"ES256","typ":"JWT","kid":"ec-nbf"}),
                make_payload(issuer.as_str(), json!({"nbf": far_nbf})),
            );
            let sig: P256Signature = ec_key
                .sign_prehash(&Sha256::digest(input.as_bytes()))
                .unwrap();
            assert_eq!(
                authenticate_with_email_inner(
                    &caches,
                    &client,
                    &base,
                    &key,
                    bearer_token(&input, &sig.to_bytes()),
                    false,
                )
                .await
                .err(),
                Some(StatusCode::UNAUTHORIZED)
            );
            assert_eq!(state.jwks_hits.load(Ordering::SeqCst), 0);
            assert_eq!(state.user_hits.load(Ordering::SeqCst), 0);
            let _ = stop.send(());
        }

        #[tokio::test]
        async fn force_refresh_before_blocks_future_skewed_iat_and_preserves_monotonicity() {
            let fixed = 1_700_000_000u64;
            assert_eq!(
                force_refresh_cutoff(fixed, None),
                Some(fixed + MAX_FUTURE_IAT_SKEW_SECS)
            );
            let higher = WatermarkEntry {
                state: AccountRevocationState::default_active(),
                force_refresh_before: Some(fixed + MAX_FUTURE_IAT_SKEW_SECS + 25),
            };
            assert_eq!(
                force_refresh_cutoff(fixed, Some(&higher)),
                Some(fixed + MAX_FUTURE_IAT_SKEW_SECS + 25)
            );
            assert_eq!(force_refresh_cutoff(u64::MAX - 5, None), Some(u64::MAX));

            let (ec_key, ec_jwk) = p256_fixture("ec-skew", 0xbb);
            let state = MockAuthState::new(200, 0, json!({"keys": [ec_jwk]}));
            let (base, stop) = spawn_auth_mock(Arc::clone(&state)).await;
            let client = client().unwrap();
            let key = publishable_key("sb_publishable_test").unwrap();
            let issuer = resource(&base, "/auth/v1");
            let caches = AuthCaches::new(
                Duration::from_secs(10),
                Duration::from_secs(10),
                JWKS_TTL,
                JWKS_REFRESH_COOLDOWN,
            );
            let now = now_unix_secs().unwrap();
            let skewed_input = make_signing_input(
                json!({"alg":"ES256","typ":"JWT","kid":"ec-skew"}),
                make_payload(
                    issuer.as_str(),
                    json!({"iat": now.saturating_add(MAX_FUTURE_IAT_SKEW_SECS)}),
                ),
            );
            let skewed_sig: P256Signature = ec_key
                .sign_prehash(&Sha256::digest(skewed_input.as_bytes()))
                .unwrap();
            let skewed_tok = bearer_token(&skewed_input, &skewed_sig.to_bytes());

            // Cold start hits GoTrue once and populates revocations.cache; warm call uses JWKS.
            let _ = authenticate_with_email_inner(
                &caches,
                &client,
                &base,
                &key,
                skewed_tok.clone(),
                false,
            )
            .await
            .unwrap();
            assert_eq!(state.user_hits.load(Ordering::SeqCst), 1);
            let _ = authenticate_with_email_inner(
                &caches,
                &client,
                &base,
                &key,
                skewed_tok.clone(),
                false,
            )
            .await
            .unwrap();
            assert_eq!(state.user_hits.load(Ordering::SeqCst), 1);

            // Invalidation sets force_refresh_before >= now + MAX_FUTURE_IAT_SKEW_SECS,
            // so even a maximally future-skewed token must re-verify against GoTrue.
            invalidate_user_in(&caches, ID).await;
            let wm = caches.revocations.watermarks.get(ID).await.unwrap();
            assert!(
                wm.force_refresh_before
                    .is_some_and(|cutoff| cutoff >= now.saturating_add(MAX_FUTURE_IAT_SKEW_SECS))
            );
            let _ = authenticate_with_email_inner(
                &caches,
                &client,
                &base,
                &key,
                skewed_tok.clone(),
                false,
            )
            .await
            .unwrap();
            assert_eq!(state.user_hits.load(Ordering::SeqCst), 2);

            // clear_ban_in enforces the same +60s skew buffer on force_refresh_before.
            clear_ban_in(&caches, ID).await;
            let _ = authenticate_with_email_inner(
                &caches,
                &client,
                &base,
                &key,
                skewed_tok.clone(),
                false,
            )
            .await
            .unwrap();
            assert_eq!(state.user_hits.load(Ordering::SeqCst), 3);

            // A token issued strictly after the watermark cutoff continues to use the JWKS fast path.
            let current = caches.revocations.watermarks.get(ID).await.unwrap();
            caches
                .revocations
                .watermarks
                .insert(
                    ID.to_owned(),
                    WatermarkEntry {
                        state: current.state,
                        force_refresh_before: Some(now.saturating_sub(1)),
                    },
                )
                .await;
            let _ = authenticate_with_email_inner(&caches, &client, &base, &key, skewed_tok, false)
                .await
                .unwrap();
            assert_eq!(state.user_hits.load(Ordering::SeqCst), 3);
            let _ = stop.send(());
        }

        #[tokio::test]
        async fn invalidate_user_clears_session_cache_reactivates_ban_and_forces_jwks_refresh() {
            let (ec_key, ec_jwk) = p256_fixture("ec-rev", 0x44);
            let state = MockAuthState::new(200, 0, json!({"keys": [ec_jwk]}));
            let (base, stop) = spawn_auth_mock(Arc::clone(&state)).await;
            let client = client().unwrap();
            let key = publishable_key("sb_publishable_test").unwrap();
            let issuer = resource(&base, "/auth/v1");
            let caches = AuthCaches::new(
                Duration::from_secs(10),
                Duration::from_secs(10),
                JWKS_TTL,
                JWKS_REFRESH_COOLDOWN,
            );
            let now = now_unix_secs().unwrap();

            let hs_input = make_signing_input(
                json!({"alg":"HS256","typ":"JWT"}),
                make_payload(issuer.as_str(), json!({"iat": now.saturating_sub(10)})),
            );
            let hs_tok = bearer_token(&hs_input, b"hmac-sig");
            let _ =
                authenticate_with_email_inner(&caches, &client, &base, &key, hs_tok.clone(), false)
                    .await
                    .unwrap();
            let _ =
                authenticate_with_email_inner(&caches, &client, &base, &key, hs_tok.clone(), false)
                    .await
                    .unwrap();
            assert_eq!(state.user_hits.load(Ordering::SeqCst), 1);

            let old_input = make_signing_input(
                json!({"alg":"ES256","typ":"JWT","kid":"ec-rev"}),
                make_payload(issuer.as_str(), json!({"iat": now.saturating_sub(10)})),
            );
            let old_sig: P256Signature = ec_key
                .sign_prehash(&Sha256::digest(old_input.as_bytes()))
                .unwrap();
            let old_tok = bearer_token(&old_input, &old_sig.to_bytes());
            let _ = authenticate_with_email_inner(
                &caches,
                &client,
                &base,
                &key,
                old_tok.clone(),
                false,
            )
            .await
            .unwrap();
            assert_eq!(state.user_hits.load(Ordering::SeqCst), 1);

            let new_input = make_signing_input(
                json!({"alg":"ES256","typ":"JWT","kid":"ec-rev"}),
                make_payload(issuer.as_str(), json!({"iat": now.saturating_add(2)})),
            );
            let new_sig: P256Signature = ec_key
                .sign_prehash(&Sha256::digest(new_input.as_bytes()))
                .unwrap();
            let new_tok = bearer_token(&new_input, &new_sig.to_bytes());

            // invalidate_user clears SessionCache and forces both old and future-skewed iat tokens
            // within the +60s clock-skew window to bypass the JWKS fast path.
            invalidate_user_in(&caches, ID).await;
            let _ =
                authenticate_with_email_inner(&caches, &client, &base, &key, hs_tok.clone(), false)
                    .await
                    .unwrap();
            assert_eq!(state.user_hits.load(Ordering::SeqCst), 2);
            let _ = authenticate_with_email_inner(
                &caches,
                &client,
                &base,
                &key,
                old_tok.clone(),
                false,
            )
            .await
            .unwrap();
            assert_eq!(state.user_hits.load(Ordering::SeqCst), 3);
            let _ = authenticate_with_email_inner(
                &caches,
                &client,
                &base,
                &key,
                new_tok.clone(),
                false,
            )
            .await
            .unwrap();
            assert_eq!(state.user_hits.load(Ordering::SeqCst), 4);

            // Banning rejects both JWKS fast-path and cached HS256 tokens immediately with 401.
            revoke_user_in(&caches, ID, true, false).await;
            for tok in [old_tok.clone(), new_tok.clone(), hs_tok.clone()] {
                assert_eq!(
                    authenticate_with_email_inner(&caches, &client, &base, &key, tok, false)
                        .await
                        .err(),
                    Some(StatusCode::UNAUTHORIZED)
                );
            }
            assert_eq!(state.user_hits.load(Ordering::SeqCst), 4);

            // Non-ban invalidate_user (case-insensitive UUID) preserves the ban watermark
            // without hitting GoTrue; explicit clear_ban is required to reactivate.
            invalidate_user_in(&caches, &ID.to_ascii_uppercase()).await;
            for tok in [old_tok.clone(), new_tok.clone(), hs_tok.clone()] {
                assert_eq!(
                    authenticate_with_email_inner(&caches, &client, &base, &key, tok, false)
                        .await
                        .err(),
                    Some(StatusCode::UNAUTHORIZED)
                );
            }
            assert_eq!(state.user_hits.load(Ordering::SeqCst), 4);

            // Explicit clear_ban (case-insensitive UUID) clears the ban watermark
            // and forces tokens inside the +60s iat skew window to verify against GoTrue.
            clear_ban_in(&caches, &ID.to_ascii_uppercase()).await;
            let _ = authenticate_with_email_inner(&caches, &client, &base, &key, new_tok, false)
                .await
                .unwrap();
            assert_eq!(state.user_hits.load(Ordering::SeqCst), 5);
            let _ = authenticate_with_email_inner(&caches, &client, &base, &key, old_tok, false)
                .await
                .unwrap();
            assert_eq!(state.user_hits.load(Ordering::SeqCst), 6);
            let _ = stop.send(());
        }

        #[tokio::test]
        async fn invalidate_user_and_revoke_user_never_downgrade_ban() {
            let caches = AuthCaches::new(
                Duration::from_secs(10),
                Duration::from_secs(10),
                JWKS_TTL,
                JWKS_REFRESH_COOLDOWN,
            );
            revoke_user_in(&caches, ID, true, false).await;
            let initial = caches.revocations.effective(ID).await.state.unwrap();
            assert!(initial.banned && !initial.active && !initial.deleted);

            invalidate_user_in(&caches, &ID.to_ascii_uppercase()).await;
            let after_invalidate = caches.revocations.effective(ID).await.state.unwrap();
            assert!(after_invalidate.banned && !after_invalidate.active);
            assert!(after_invalidate.min_valid_iat.is_some());

            revoke_user_in(&caches, ID, false, false).await;
            let after_non_ban_revoke = caches.revocations.effective(ID).await.state.unwrap();
            assert!(after_non_ban_revoke.banned && !after_non_ban_revoke.active);

            // clear_ban clears ban without clearing deletion.
            revoke_user_in(&caches, ID, true, true).await;
            clear_ban_in(&caches, ID).await;
            let after_clear_deleted = caches.revocations.effective(ID).await.state.unwrap();
            assert!(!after_clear_deleted.banned && after_clear_deleted.deleted);
            assert!(!after_clear_deleted.active);
        }

        #[tokio::test]
        async fn seed_revoked_users_blocks_jwks_tokens_and_skips_invalid_ids() {
            let (ec_key, ec_jwk) = p256_fixture("ec-seed", 0x99);
            let state = MockAuthState::new(200, 0, json!({"keys": [ec_jwk]}));
            let (base, stop) = spawn_auth_mock(Arc::clone(&state)).await;
            let client = client().unwrap();
            let key = publishable_key("sb_publishable_test").unwrap();
            let issuer = resource(&base, "/auth/v1");
            let caches = AuthCaches::new(
                Duration::from_secs(10),
                Duration::from_secs(10),
                JWKS_TTL,
                JWKS_REFRESH_COOLDOWN,
            );
            let other_id = "00000000-0000-4000-8000-000000000002";

            assert_eq!(seed_revoked_users_in(&caches, [ID], false, false).await, 0);
            let seeded = seed_revoked_users_in(
                &caches,
                ["not-a-uuid", ID, &ID.to_ascii_uppercase(), other_id],
                true,
                false,
            )
            .await;
            assert_eq!(seeded, 2);

            let now = now_unix_secs().unwrap();
            let input = make_signing_input(
                json!({"alg":"ES256","typ":"JWT","kid":"ec-seed"}),
                make_payload(issuer.as_str(), json!({"iat": now})),
            );
            let sig: P256Signature = ec_key
                .sign_prehash(&Sha256::digest(input.as_bytes()))
                .unwrap();
            let tok = bearer_token(&input, &sig.to_bytes());

            assert_eq!(
                authenticate_with_email_inner(&caches, &client, &base, &key, tok.clone(), false)
                    .await
                    .err(),
                Some(StatusCode::UNAUTHORIZED)
            );
            assert_eq!(state.user_hits.load(Ordering::SeqCst), 0);

            // Seeded ban survives non-ban invalidate_user.
            invalidate_user_in(&caches, ID).await;
            assert_eq!(
                authenticate_with_email_inner(&caches, &client, &base, &key, tok, false)
                    .await
                    .err(),
                Some(StatusCode::UNAUTHORIZED)
            );
            assert_eq!(state.user_hits.load(Ordering::SeqCst), 0);
            let _ = stop.send(());
        }

        #[tokio::test]
        async fn same_second_invalidation_forces_refresh() {
            let now = 1_700_000_000u64;
            assert!(needs_force_refresh(Some(now), Some(now.saturating_sub(1))));
            assert!(needs_force_refresh(Some(now), Some(now)));
            assert!(needs_force_refresh(Some(now), None));
            assert!(!needs_force_refresh(Some(now), Some(now.saturating_add(1))));
            assert!(!needs_force_refresh(None, Some(now)));

            let (ec_key, ec_jwk) = p256_fixture("ec-same-sec", 0x66);
            let state = MockAuthState::new(200, 0, json!({"keys": [ec_jwk]}));
            let (base, stop) = spawn_auth_mock(Arc::clone(&state)).await;
            let client = client().unwrap();
            let key = publishable_key("sb_publishable_test").unwrap();
            let issuer = resource(&base, "/auth/v1");
            let caches = AuthCaches::new(
                Duration::from_secs(10),
                Duration::from_secs(10),
                JWKS_TTL,
                JWKS_REFRESH_COOLDOWN,
            );
            // Wait until the start of a Unix second so token issuance and invalidation share `now_secs`.
            while std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .subsec_millis()
                > 250
            {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            let same_sec = now_unix_secs().unwrap();
            let input = make_signing_input(
                json!({"alg":"ES256","typ":"JWT","kid":"ec-same-sec"}),
                make_payload(issuer.as_str(), json!({"iat": same_sec})),
            );
            let sig: P256Signature = ec_key
                .sign_prehash(&Sha256::digest(input.as_bytes()))
                .unwrap();
            let tok = bearer_token(&input, &sig.to_bytes());

            // Cold revocation cache validates once against GoTrue and populates cache.
            let _ =
                authenticate_with_email_inner(&caches, &client, &base, &key, tok.clone(), false)
                    .await
                    .unwrap();
            assert_eq!(state.user_hits.load(Ordering::SeqCst), 1);
            // Warm cache serves the ES256 token via JWKS fast path without hitting GoTrue.
            let _ =
                authenticate_with_email_inner(&caches, &client, &base, &key, tok.clone(), false)
                    .await
                    .unwrap();
            assert_eq!(state.user_hits.load(Ordering::SeqCst), 1);

            invalidate_user_in(&caches, ID).await;
            let _ = authenticate_with_email_inner(&caches, &client, &base, &key, tok, false)
                .await
                .unwrap();
            assert_eq!(state.user_hits.load(Ordering::SeqCst), 2);
            let _ = stop.send(());
        }

        #[tokio::test]
        async fn revocation_cache_populates_on_miss_and_enforces_expiry() {
            let (ec_key, ec_jwk) = p256_fixture("ec-miss", 0x77);
            let state = MockAuthState::new(200, 0, json!({"keys": [ec_jwk]}));
            let (base, stop) = spawn_auth_mock(Arc::clone(&state)).await;
            let client = client().unwrap();
            let key = publishable_key("sb_publishable_test").unwrap();
            let issuer = resource(&base, "/auth/v1");
            let caches = AuthCaches::new(
                Duration::from_secs(10),
                Duration::from_millis(80),
                JWKS_TTL,
                JWKS_REFRESH_COOLDOWN,
            );
            let now = now_unix_secs().unwrap();
            let input = make_signing_input(
                json!({"alg":"ES256","typ":"JWT","kid":"ec-miss"}),
                make_payload(issuer.as_str(), json!({"iat": now})),
            );
            let sig: P256Signature = ec_key
                .sign_prehash(&Sha256::digest(input.as_bytes()))
                .unwrap();
            let tok = bearer_token(&input, &sig.to_bytes());

            // Cold start (simulating restart) verifies against GoTrue and populates revocations.cache.
            let _ =
                authenticate_with_email_inner(&caches, &client, &base, &key, tok.clone(), false)
                    .await
                    .unwrap();
            assert_eq!(state.user_hits.load(Ordering::SeqCst), 1);
            assert!(caches.revocations.cache.get(ID).await.is_some());

            // Second call within TTL hits the populated revocation cache and JWKS fast path.
            let _ =
                authenticate_with_email_inner(&caches, &client, &base, &key, tok.clone(), false)
                    .await
                    .unwrap();
            assert_eq!(state.user_hits.load(Ordering::SeqCst), 1);

            // Simulate a direct GoTrue revocation after cache TTL expires; next request must reject
            // even though session_ttl (10s) has not expired.
            state.user_status.store(401, Ordering::SeqCst);
            tokio::time::sleep(Duration::from_millis(120)).await;
            assert_eq!(
                authenticate_with_email_inner(&caches, &client, &base, &key, tok, false)
                    .await
                    .err(),
                Some(StatusCode::UNAUTHORIZED)
            );
            assert_eq!(state.user_hits.load(Ordering::SeqCst), 2);
            let _ = stop.send(());
        }

        #[tokio::test]
        async fn rejects_banned_and_deleted_identities_and_merges_same_epoch_watermark() {
            let fixed_now = "2026-12-25T15:00:00Z".parse::<jiff::Timestamp>().unwrap();
            let make_claims = || {
                let tok = make_token(ISSUER, 4_102_444_800);
                claims(&tok, ISSUER).unwrap()
            };
            let base_user = |extra: Value| {
                let mut user = json!({
                    "id": ID,
                    "role": "authenticated",
                    "aud": "authenticated",
                    "is_anonymous": false,
                    "email": "user@example.invalid",
                    "email_confirmed_at": "2026-01-01T00:00:00Z",
                });
                user.as_object_mut()
                    .unwrap()
                    .extend(extra.as_object().unwrap().clone());
                serde_json::to_vec(&user).unwrap()
            };

            assert!(matches!(
                verify_identity(
                    make_claims(),
                    &base_user(json!({"banned_until": "2026-12-25T15:00:00Z"})),
                    fixed_now
                ),
                Err(RemoteAuthError::Banned)
            ));
            assert!(matches!(
                verify_identity(
                    make_claims(),
                    &base_user(json!({"banned_until": "2099-01-01T00:00:00Z"})),
                    fixed_now
                ),
                Err(RemoteAuthError::Banned)
            ));
            assert!(matches!(
                verify_identity(
                    make_claims(),
                    &base_user(json!({"banned_until": "invalid-timestamp"})),
                    fixed_now
                ),
                Err(RemoteAuthError::Banned)
            ));
            assert!(
                verify_identity(
                    make_claims(),
                    &base_user(json!({"banned_until": "2020-01-01T00:00:00Z"})),
                    fixed_now
                )
                .is_ok()
            );
            assert!(
                verify_identity(
                    make_claims(),
                    &base_user(json!({"banned_until": null, "deleted_at": null})),
                    fixed_now
                )
                .is_ok()
            );
            assert!(matches!(
                verify_identity(
                    make_claims(),
                    &base_user(json!({"deleted_at": "2026-12-25T14:00:00Z"})),
                    fixed_now
                ),
                Err(RemoteAuthError::Deleted)
            ));

            // End-to-end HTTP verification for banned_until caching alongside same-epoch watermark.
            let (ec_key, ec_jwk) = p256_fixture("ec-ban", 0x88);
            let state = MockAuthState::new(200, 0, json!({"keys": [ec_jwk]}));
            *state.user_body.write().unwrap() = Some(
                json!({
                    "id": ID,
                    "role": "authenticated",
                    "aud": "authenticated",
                    "is_anonymous": false,
                    "banned_until": "2099-01-01T00:00:00Z"
                })
                .to_string(),
            );
            let (base, stop) = spawn_auth_mock(Arc::clone(&state)).await;
            let client = client().unwrap();
            let key = publishable_key("sb_publishable_test").unwrap();
            let issuer = resource(&base, "/auth/v1");
            let caches = AuthCaches::new(
                Duration::from_secs(10),
                Duration::from_millis(80),
                JWKS_TTL,
                JWKS_REFRESH_COOLDOWN,
            );
            let now = now_unix_secs().unwrap();
            let input = make_signing_input(
                json!({"alg":"ES256","typ":"JWT","kid":"ec-ban"}),
                make_payload(
                    issuer.as_str(),
                    json!({"session_id": "sess-ok", "iat": now}),
                ),
            );
            let sig: P256Signature = ec_key
                .sign_prehash(&Sha256::digest(input.as_bytes()))
                .unwrap();
            let tok = bearer_token(&input, &sig.to_bytes());

            // Pre-seed a same-epoch session revocation watermark (active: true, roles_epoch: 1).
            revoke_session_in(&caches, ID, "sess-revoked").await;
            caches.revocations.cache.invalidate(ID).await;

            assert_eq!(
                authenticate_with_email_inner(&caches, &client, &base, &key, tok.clone(), false)
                    .await
                    .err(),
                Some(StatusCode::UNAUTHORIZED)
            );
            assert_eq!(state.user_hits.load(Ordering::SeqCst), 1);

            // Cached ban must block immediately even with the active same-epoch watermark present.
            assert_eq!(
                authenticate_with_email_inner(&caches, &client, &base, &key, tok.clone(), false)
                    .await
                    .err(),
                Some(StatusCode::UNAUTHORIZED)
            );
            assert_eq!(state.user_hits.load(Ordering::SeqCst), 1);
            let merged = caches.revocations.effective(ID).await.state.unwrap();
            assert!(merged.banned && !merged.active);
            assert!(merged.revoked_sessions.iter().any(|s| s == "sess-revoked"));

            // Once unbanned in GoTrue and TTL elapses, access resumes.
            *state.user_body.write().unwrap() = Some(
                json!({
                    "id": ID,
                    "role": "authenticated",
                    "aud": "authenticated",
                    "is_anonymous": false,
                    "banned_until": null
                })
                .to_string(),
            );
            tokio::time::sleep(Duration::from_millis(120)).await;
            assert!(
                authenticate_with_email_inner(&caches, &client, &base, &key, tok.clone(), false)
                    .await
                    .is_ok()
            );
            assert_eq!(state.user_hits.load(Ordering::SeqCst), 2);

            // deleted_at sets a permanent watermark that survives invalidate_user.
            *state.user_body.write().unwrap() = Some(
                json!({
                    "id": ID,
                    "role": "authenticated",
                    "aud": "authenticated",
                    "is_anonymous": false,
                    "deleted_at": "2026-12-25T14:00:00Z"
                })
                .to_string(),
            );
            tokio::time::sleep(Duration::from_millis(120)).await;
            assert_eq!(
                authenticate_with_email_inner(&caches, &client, &base, &key, tok.clone(), false)
                    .await
                    .err(),
                Some(StatusCode::UNAUTHORIZED)
            );
            assert_eq!(state.user_hits.load(Ordering::SeqCst), 3);
            invalidate_user_in(&caches, ID).await;
            assert_eq!(
                authenticate_with_email_inner(&caches, &client, &base, &key, tok, false)
                    .await
                    .err(),
                Some(StatusCode::UNAUTHORIZED)
            );
            assert_eq!(state.user_hits.load(Ordering::SeqCst), 3);
            let _ = stop.send(());
        }

        #[tokio::test]
        async fn revoke_user_deleted_persists_even_after_invalidate_user() {
            let (ec_key, ec_jwk) = p256_fixture("ec-del", 0x55);
            let state = MockAuthState::new(200, 0, json!({"keys": [ec_jwk]}));
            let (base, stop) = spawn_auth_mock(Arc::clone(&state)).await;
            let client = client().unwrap();
            let key = publishable_key("sb_publishable_test").unwrap();
            let issuer = resource(&base, "/auth/v1");
            let caches = AuthCaches::new(
                Duration::from_secs(10),
                Duration::from_secs(10),
                JWKS_TTL,
                JWKS_REFRESH_COOLDOWN,
            );
            let now = now_unix_secs().unwrap();

            let hs_input = make_signing_input(
                json!({"alg":"HS256","typ":"JWT"}),
                make_payload(issuer.as_str(), json!({"iat": now})),
            );
            let hs_tok = bearer_token(&hs_input, b"hmac-sig");
            let _ =
                authenticate_with_email_inner(&caches, &client, &base, &key, hs_tok.clone(), false)
                    .await
                    .unwrap();
            assert_eq!(state.user_hits.load(Ordering::SeqCst), 1);

            let ec_input = make_signing_input(
                json!({"alg":"ES256","typ":"JWT","kid":"ec-del"}),
                make_payload(issuer.as_str(), json!({"iat": now.saturating_add(2)})),
            );
            let ec_sig: P256Signature = ec_key
                .sign_prehash(&Sha256::digest(ec_input.as_bytes()))
                .unwrap();
            let ec_tok = bearer_token(&ec_input, &ec_sig.to_bytes());

            revoke_user_in(&caches, ID, false, true).await;
            for tok in [ec_tok.clone(), hs_tok.clone()] {
                assert_eq!(
                    authenticate_with_email_inner(&caches, &client, &base, &key, tok, false)
                        .await
                        .err(),
                    Some(StatusCode::UNAUTHORIZED)
                );
            }
            assert_eq!(
                authenticate_fresh_inner(&caches, &client, &base, &key, hs_tok.clone())
                    .await
                    .err(),
                Some(StatusCode::UNAUTHORIZED)
            );
            assert_eq!(state.user_hits.load(Ordering::SeqCst), 1);

            // Permanent deletion cannot be cleared by invalidate_user.
            invalidate_user_in(&caches, ID).await;
            for tok in [ec_tok, hs_tok.clone()] {
                assert_eq!(
                    authenticate_with_email_inner(&caches, &client, &base, &key, tok, false)
                        .await
                        .err(),
                    Some(StatusCode::UNAUTHORIZED)
                );
            }
            assert_eq!(
                authenticate_fresh_inner(&caches, &client, &base, &key, hs_tok)
                    .await
                    .err(),
                Some(StatusCode::UNAUTHORIZED)
            );
            assert_eq!(state.user_hits.load(Ordering::SeqCst), 1);
            let _ = stop.send(());
        }

        #[tokio::test]
        async fn revoke_session_rejects_only_revoked_session_and_stays_bounded() {
            let (ec_key, ec_jwk) = p256_fixture("ec-sess", 0x66);
            let state = MockAuthState::new(200, 0, json!({"keys": [ec_jwk]}));
            let (base, stop) = spawn_auth_mock(Arc::clone(&state)).await;
            let client = client().unwrap();
            let key = publishable_key("sb_publishable_test").unwrap();
            let issuer = resource(&base, "/auth/v1");
            let caches = AuthCaches::new(
                Duration::from_secs(10),
                Duration::from_secs(10),
                JWKS_TTL,
                JWKS_REFRESH_COOLDOWN,
            );
            let now = now_unix_secs().unwrap();

            let hs1_input = make_signing_input(
                json!({"alg":"HS256","typ":"JWT"}),
                make_payload(issuer.as_str(), json!({"session_id":"sess-1","iat":now})),
            );
            let hs2_input = make_signing_input(
                json!({"alg":"HS256","typ":"JWT"}),
                make_payload(issuer.as_str(), json!({"session_id":"sess-2","iat":now})),
            );
            let hs1 = bearer_token(&hs1_input, b"hmac-1");
            let hs2 = bearer_token(&hs2_input, b"hmac-2");
            let _ =
                authenticate_with_email_inner(&caches, &client, &base, &key, hs1.clone(), false)
                    .await
                    .unwrap();
            let _ =
                authenticate_with_email_inner(&caches, &client, &base, &key, hs2.clone(), false)
                    .await
                    .unwrap();
            assert_eq!(state.user_hits.load(Ordering::SeqCst), 2);

            let ec1_input = make_signing_input(
                json!({"alg":"ES256","typ":"JWT","kid":"ec-sess"}),
                make_payload(issuer.as_str(), json!({"session_id":"sess-1","iat":now})),
            );
            let ec1_sig: P256Signature = ec_key
                .sign_prehash(&Sha256::digest(ec1_input.as_bytes()))
                .unwrap();
            let ec1 = bearer_token(&ec1_input, &ec1_sig.to_bytes());

            let ec2_input = make_signing_input(
                json!({"alg":"ES256","typ":"JWT","kid":"ec-sess"}),
                make_payload(issuer.as_str(), json!({"session_id":"sess-2","iat":now})),
            );
            let ec2_sig: P256Signature = ec_key
                .sign_prehash(&Sha256::digest(ec2_input.as_bytes()))
                .unwrap();
            let ec2 = bearer_token(&ec2_input, &ec2_sig.to_bytes());

            revoke_session_in(&caches, ID, "sess-1").await;
            assert_eq!(
                authenticate_with_email_inner(&caches, &client, &base, &key, ec1, false)
                    .await
                    .err(),
                Some(StatusCode::UNAUTHORIZED)
            );
            assert_eq!(
                authenticate_with_email_inner(&caches, &client, &base, &key, hs1.clone(), false)
                    .await
                    .err(),
                Some(StatusCode::UNAUTHORIZED)
            );
            assert_eq!(
                authenticate_fresh_inner(&caches, &client, &base, &key, hs1)
                    .await
                    .err(),
                Some(StatusCode::UNAUTHORIZED)
            );
            assert_eq!(state.user_hits.load(Ordering::SeqCst), 2);

            let (ec2_session, _) =
                authenticate_with_email_inner(&caches, &client, &base, &key, ec2, false)
                    .await
                    .unwrap();
            assert_eq!(ec2_session.session_id, "sess-2");
            assert_eq!(state.user_hits.load(Ordering::SeqCst), 2);

            let (hs2_session, _) =
                authenticate_with_email_inner(&caches, &client, &base, &key, hs2, false)
                    .await
                    .unwrap();
            assert_eq!(hs2_session.session_id, "sess-2");
            assert_eq!(state.user_hits.load(Ordering::SeqCst), 3);

            for idx in 0..70 {
                revoke_session_in(&caches, ID, &format!("sess-extra-{idx}")).await;
            }
            let entry = caches.revocations.watermarks.get(ID).await.unwrap();
            assert_eq!(
                entry.state.revoked_sessions.len(),
                MAX_REVOKED_SESSIONS_PER_USER
            );
            let _ = stop.send(());
        }

        #[tokio::test]
        async fn verifies_es256_eddsa_and_rs256_locally_and_rejects_bad_tokens() {
            let (ec_key, ec_jwk) = p256_fixture("ec-1", 0x11);
            let (ed_key, ed_jwk) = ed25519_fixture("ed-1", 0x22);
            let (rsa_key, rsa_jwk) = rsa_fixture("rsa-1");
            let state = MockAuthState::new(200, 0, json!({"keys": [ec_jwk, ed_jwk, rsa_jwk]}));
            let (base, stop) = spawn_auth_mock(Arc::clone(&state)).await;
            let client = client().unwrap();
            let key = publishable_key("sb_publishable_test").unwrap();
            let issuer = resource(&base, "/auth/v1");
            let caches = AuthCaches::new(
                Duration::ZERO,
                Duration::ZERO,
                JWKS_TTL,
                JWKS_REFRESH_COOLDOWN,
            );

            // ES256 (IEEE P1363 64-byte raw r||s)
            let ec_input = make_signing_input(
                json!({"alg":"ES256","typ":"JWT","kid":"ec-1"}),
                make_payload(issuer.as_str(), json!({"email":"ec@example.invalid"})),
            );
            let ec_sig: P256Signature = ec_key
                .sign_prehash(&Sha256::digest(ec_input.as_bytes()))
                .unwrap();
            let ec_tok = bearer_token(&ec_input, &ec_sig.to_bytes());
            let (session, email) =
                authenticate_with_email_inner(&caches, &client, &base, &key, ec_tok, true)
                    .await
                    .unwrap();
            assert_eq!(session.actor.to_string(), ID);
            assert_eq!(email.as_deref(), Some("ec@example.invalid"));

            // ES256 rejects non-P1363 (DER-shaped 70-byte) signature without remote fallback.
            let mut der_shaped = vec![0x30u8, 0x44, 0x02, 0x20];
            der_shaped.extend_from_slice(&ec_sig.to_bytes()[..32]);
            der_shaped.extend_from_slice(&[0x02, 0x20]);
            der_shaped.extend_from_slice(&ec_sig.to_bytes()[32..]);
            assert_eq!(
                authenticate_with_email_inner(
                    &caches,
                    &client,
                    &base,
                    &key,
                    bearer_token(&ec_input, &der_shaped),
                    false,
                )
                .await
                .err(),
                Some(StatusCode::UNAUTHORIZED)
            );

            // EdDSA (Ed25519 64-byte signature)
            let ed_input = make_signing_input(
                json!({"alg":"EdDSA","typ":"JWT","kid":"ed-1"}),
                make_payload(issuer.as_str(), json!({})),
            );
            let ed_sig: Ed25519Signature = ed_key.sign(ed_input.as_bytes());
            let (ed_session, _) = authenticate_with_email_inner(
                &caches,
                &client,
                &base,
                &key,
                bearer_token(&ed_input, &ed_sig.to_bytes()),
                false,
            )
            .await
            .unwrap();
            assert_eq!(ed_session.actor.to_string(), ID);

            // RS256 (PKCS1v15 SHA-256)
            let rsa_input = make_signing_input(
                json!({"alg":"RS256","typ":"JWT","kid":"rsa-1"}),
                make_payload(issuer.as_str(), json!({})),
            );
            let mut rsa_sig = vec![0u8; rsa_key.public_modulus_len()];
            rsa_key
                .sign(
                    &RSA_PKCS1_SHA256,
                    &SystemRandom::new(),
                    rsa_input.as_bytes(),
                    &mut rsa_sig,
                )
                .unwrap();
            let (rsa_session, _) = authenticate_with_email_inner(
                &caches,
                &client,
                &base,
                &key,
                bearer_token(&rsa_input, &rsa_sig),
                false,
            )
            .await
            .unwrap();
            assert_eq!(rsa_session.actor.to_string(), ID);

            // Algorithm mismatch against JWKS kid is rejected without remote fallback.
            let mismatch_input = make_signing_input(
                json!({"alg":"ES256","typ":"JWT","kid":"ed-1"}),
                make_payload(issuer.as_str(), json!({})),
            );
            assert_eq!(
                authenticate_with_email_inner(
                    &caches,
                    &client,
                    &base,
                    &key,
                    bearer_token(&mismatch_input, &ec_sig.to_bytes()),
                    false,
                )
                .await
                .err(),
                Some(StatusCode::UNAUTHORIZED)
            );

            // Expired ES256 token rejected.
            let expired_input = make_signing_input(
                json!({"alg":"ES256","typ":"JWT","kid":"ec-1"}),
                make_payload(issuer.as_str(), json!({"exp": 1u64})),
            );
            let expired_sig: P256Signature = ec_key
                .sign_prehash(&Sha256::digest(expired_input.as_bytes()))
                .unwrap();
            assert_eq!(
                authenticate_with_email_inner(
                    &caches,
                    &client,
                    &base,
                    &key,
                    bearer_token(&expired_input, &expired_sig.to_bytes()),
                    false,
                )
                .await
                .err(),
                Some(StatusCode::UNAUTHORIZED)
            );

            assert_eq!(state.jwks_hits.load(Ordering::SeqCst), 1);
            assert_eq!(state.user_hits.load(Ordering::SeqCst), 0);

            // Missing email claim on authenticate_with_email falls back to verify_remote.
            let no_email_input = make_signing_input(
                json!({"alg":"ES256","typ":"JWT","kid":"ec-1"}),
                make_payload(issuer.as_str(), json!({})),
            );
            let no_email_sig: P256Signature = ec_key
                .sign_prehash(&Sha256::digest(no_email_input.as_bytes()))
                .unwrap();
            let (_, fallback_email) = authenticate_with_email_inner(
                &caches,
                &client,
                &base,
                &key,
                bearer_token(&no_email_input, &no_email_sig.to_bytes()),
                true,
            )
            .await
            .unwrap();
            assert_eq!(fallback_email.as_deref(), Some("user@example.invalid"));
            assert_eq!(state.user_hits.load(Ordering::SeqCst), 1);

            let _ = stop.send(());
        }

        #[tokio::test]
        async fn jwks_refreshes_once_on_key_rotation_and_hs256_falls_back() {
            let (_old_key, old_jwk) = p256_fixture("k1", 0x11);
            let (new_key, new_jwk) = p256_fixture("k2", 0x33);
            let state = MockAuthState::new(200, 0, json!({"keys": [old_jwk]}));
            let (base, stop) = spawn_auth_mock(Arc::clone(&state)).await;
            let client = client().unwrap();
            let key = publishable_key("sb_publishable_test").unwrap();
            let issuer = resource(&base, "/auth/v1");
            let caches = AuthCaches::new(
                Duration::from_secs(5),
                Duration::ZERO,
                JWKS_TTL,
                Duration::ZERO,
            );

            // HS256 tokens bypass JWKS and fall back to /auth/v1/user.
            let hs_input = make_signing_input(
                json!({"alg":"HS256","typ":"JWT"}),
                make_payload(issuer.as_str(), json!({})),
            );
            let hs_tok = bearer_token(&hs_input, b"hmac-sig");
            let _ = authenticate_with_email_inner(&caches, &client, &base, &key, hs_tok, false)
                .await
                .unwrap();
            assert_eq!(state.user_hits.load(Ordering::SeqCst), 1);
            assert_eq!(state.jwks_hits.load(Ordering::SeqCst), 0);

            // Rotate server JWKS to k2 and verify k2 triggers exactly one refresh.
            let old_input = make_signing_input(
                json!({"alg":"ES256","typ":"JWT","kid":"k1"}),
                make_payload(issuer.as_str(), json!({})),
            );
            let _ = authenticate_with_email_inner(
                &caches,
                &client,
                &base,
                &key,
                bearer_token(&old_input, &[1u8; 64]),
                false,
            )
            .await;
            assert_eq!(state.jwks_hits.load(Ordering::SeqCst), 1);

            *state.jwks_body.write().unwrap() = json!({"keys": [new_jwk]}).to_string();
            let new_input = make_signing_input(
                json!({"alg":"ES256","typ":"JWT","kid":"k2"}),
                make_payload(issuer.as_str(), json!({})),
            );
            let new_sig: P256Signature = new_key
                .sign_prehash(&Sha256::digest(new_input.as_bytes()))
                .unwrap();
            let (session, _) = authenticate_with_email_inner(
                &caches,
                &client,
                &base,
                &key,
                bearer_token(&new_input, &new_sig.to_bytes()),
                false,
            )
            .await
            .unwrap();
            assert_eq!(session.actor.to_string(), ID);
            assert_eq!(state.jwks_hits.load(Ordering::SeqCst), 2);
            assert_eq!(state.user_hits.load(Ordering::SeqCst), 1);
            let _ = stop.send(());
        }

        #[tokio::test]
        async fn cache_hits_expires_and_fresh_bypasses_and_invalidates() {
            let state = MockAuthState::new(200, 0, json!({"keys": []}));
            let (base, stop) = spawn_auth_mock(Arc::clone(&state)).await;
            let client = client().unwrap();
            let key = publishable_key("sb_publishable_test").unwrap();
            let issuer = resource(&base, "/auth/v1");
            let token = make_token(issuer.as_str(), 4_102_444_800);
            let caches = AuthCaches::new(
                Duration::from_millis(60),
                Duration::ZERO,
                JWKS_TTL,
                JWKS_REFRESH_COOLDOWN,
            );

            let (first, first_email) =
                authenticate_with_email_inner(&caches, &client, &base, &key, token.clone(), true)
                    .await
                    .unwrap();
            let (second, second_email) =
                authenticate_with_email_inner(&caches, &client, &base, &key, token.clone(), true)
                    .await
                    .unwrap();
            assert_eq!(state.user_hits.load(Ordering::SeqCst), 1);
            assert_eq!(first.actor.to_string(), ID);
            assert_eq!(second.actor.to_string(), ID);
            assert_eq!(first.session_id, second.session_id);
            assert_eq!(first_email.as_deref(), Some("user@example.invalid"));
            assert_eq!(second_email, first_email);

            // authenticate_fresh bypasses cache even while entry is warm.
            let _ = authenticate_fresh_inner(&caches, &client, &base, &key, token.clone())
                .await
                .unwrap();
            assert_eq!(state.user_hits.load(Ordering::SeqCst), 2);

            // Revocation observed by authenticate_fresh invalidates cached entry.
            state.user_status.store(401, Ordering::SeqCst);
            assert_eq!(
                authenticate_fresh_inner(&caches, &client, &base, &key, token.clone())
                    .await
                    .err(),
                Some(StatusCode::UNAUTHORIZED)
            );
            assert_eq!(state.user_hits.load(Ordering::SeqCst), 3);
            assert_eq!(
                authenticate_with_email_inner(&caches, &client, &base, &key, token.clone(), true)
                    .await
                    .err(),
                Some(StatusCode::UNAUTHORIZED)
            );
            assert_eq!(state.user_hits.load(Ordering::SeqCst), 4);

            // TTL expiry triggers fresh fetch.
            state.user_status.store(200, Ordering::SeqCst);
            let _ =
                authenticate_with_email_inner(&caches, &client, &base, &key, token.clone(), true)
                    .await
                    .unwrap();
            assert_eq!(state.user_hits.load(Ordering::SeqCst), 5);
            tokio::time::sleep(Duration::from_millis(90)).await;
            let _ = authenticate_with_email_inner(&caches, &client, &base, &key, token, true)
                .await
                .unwrap();
            assert_eq!(state.user_hits.load(Ordering::SeqCst), 6);
            let _ = stop.send(());
        }

        #[tokio::test]
        async fn cache_never_stores_401_and_deduplicates_in_flight() {
            let state = MockAuthState::new(401, 0, json!({"keys": []}));
            let (base, stop) = spawn_auth_mock(Arc::clone(&state)).await;
            let client = client().unwrap();
            let key = publishable_key("sb_publishable_test").unwrap();
            let issuer = resource(&base, "/auth/v1");
            let token = make_token(issuer.as_str(), 4_102_444_800);
            let caches = AuthCaches::new(
                Duration::from_secs(5),
                Duration::ZERO,
                JWKS_TTL,
                JWKS_REFRESH_COOLDOWN,
            );

            assert_eq!(
                authenticate_with_email_inner(&caches, &client, &base, &key, token.clone(), true)
                    .await
                    .err(),
                Some(StatusCode::UNAUTHORIZED)
            );
            assert_eq!(
                authenticate_with_email_inner(&caches, &client, &base, &key, token, true)
                    .await
                    .err(),
                Some(StatusCode::UNAUTHORIZED)
            );
            assert_eq!(state.user_hits.load(Ordering::SeqCst), 2);
            let _ = stop.send(());

            let slow_state = MockAuthState::new(200, 60, json!({"keys": []}));
            let (slow_base, slow_stop) = spawn_auth_mock(Arc::clone(&slow_state)).await;
            let slow_issuer = resource(&slow_base, "/auth/v1");
            let slow_token = make_token(slow_issuer.as_str(), 4_102_444_800);
            let slow_caches = AuthCaches::new(
                Duration::from_secs(5),
                Duration::ZERO,
                JWKS_TTL,
                JWKS_REFRESH_COOLDOWN,
            );
            let (r1, r2) = tokio::join!(
                authenticate_with_email_inner(
                    &slow_caches,
                    &client,
                    &slow_base,
                    &key,
                    slow_token.clone(),
                    true,
                ),
                authenticate_with_email_inner(
                    &slow_caches,
                    &client,
                    &slow_base,
                    &key,
                    slow_token,
                    true,
                ),
            );
            assert!(r1.is_ok() && r2.is_ok());
            assert_eq!(slow_state.user_hits.load(Ordering::SeqCst), 1);
            let _ = slow_stop.send(());
        }
    }
}

pub use session::{
    AccountRevocationState, authenticate, clear_ban, invalidate_user, revoke_session, revoke_user,
    seed_revoked_users,
};
