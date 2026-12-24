//! The xAPI pool is never used by authenticated sessions. The only query
//! returns the site's existing pseudonym key, never a fallback or new identity.
use super::*;
use hmac::{Hmac, KeyInit, Mac};
use sha1::{Digest, Sha1};
use sha2::Sha256;
use sqlx::{
    PgPool,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use std::time::Duration;
use zeroize::Zeroizing;
const UNAVAILABLE: ReadError = ReadError::Unavailable;
tokio::task_local! {static POOL: PgPool;}

impl InvoiceRepository {
    pub async fn with_xapi_key(mut self, options: PgConnectOptions) -> Result<Self> {
        let pool = PgPoolOptions::new()
            .max_connections(1)
            .acquire_timeout(Duration::from_secs(2))
            .idle_timeout(Some(Duration::from_secs(60)))
            .max_lifetime(Some(Duration::from_secs(900)))
            .test_before_acquire(false)
            .after_connect(|db, _| Box::pin(super::connection_dao::configure(db)))
            .connect_with(options)
            .await?;
        self.xapi_key = Some(pool);
        Ok(self)
    }

    pub async fn lti(&self, session: InvoiceSession, request: LtiRequest) -> Result<Vec<u8>> {
        if matches!(&request.0, Endpoint::Statements(_)) {
            let pool = self.xapi_key.as_ref().ok_or(UNAVAILABLE)?;
            POOL.scope(pool.clone(), self.invoke_lti(session, request))
                .await
        } else {
            self.invoke_lti(session, request).await
        }
    }
}

pub(super) struct Key {
    key: Zeroizing<Vec<u8>>,
    hex: Zeroizing<String>,
}
impl Key {
    pub(super) async fn load() -> Result<Self> {
        let pool = POOL.try_with(Clone::clone).map_err(|_| UNAVAILABLE)?;
        let key = Zeroizing::new(super::super::dao::xapi_key(&pool).await?);
        if key.len() != 32 {
            return Err(UNAVAILABLE);
        }
        let mut hex = Zeroizing::new(String::with_capacity(64));
        const DIGITS: &[u8] = b"0123456789abcdef";
        for &byte in key.iter() {
            hex.push(char::from(DIGITS[(byte >> 4) as usize]));
            hex.push(char::from(DIGITS[(byte & 15) as usize]));
        }
        Ok(Self { key, hex })
    }

    // UUIDv5 uses SHA-1 as defined by RFC 9562. Do not use this
    // construction for authentication or pseudonymous actor names.
    pub(super) fn statement_id(&self, kind: &str, suffix: &str, id: &str) -> Result<String> {
        let mut digest = Sha1::new();
        digest.update(0x6ba7b8109dad11d180b400c04fd430c8_u128.to_be_bytes());
        digest.update(self.hex.as_bytes());
        digest.update(b":");
        digest.update(kind.as_bytes());
        digest.update(suffix.as_bytes());
        digest.update(b":");
        digest.update(id.as_bytes());
        uuid(digest.finalize().into())
    }
    pub(super) fn pseudonym(&self, clear: &str) -> Result<String> {
        let mut mac = Hmac::<Sha256>::new_from_slice(self.key.as_slice()).map_err(|_| INVALID)?;
        mac.update(clear.as_bytes());
        Ok(luminovia_domain::hex::encode_lower(
            &mac.finalize().into_bytes(),
        ))
    }
}
