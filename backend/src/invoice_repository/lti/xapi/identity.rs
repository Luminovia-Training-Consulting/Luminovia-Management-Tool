//! The xAPI pool is never used by authenticated sessions. The only query
//! returns the site's existing pseudonym key, never a fallback or new identity.
use super::*;
use hmac::{Hmac, Mac};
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
        let pool=PgPoolOptions::new().max_connections(2).acquire_timeout(Duration::from_secs(2)).after_connect(|db,_|Box::pin(async move{
        let valid=sqlx::query("select 1 from pg_catalog.pg_roles r where r.rolname=session_user and current_user=session_user and r.rolcanlogin
          and not(r.rolsuper or r.rolcreatedb or r.rolcreaterole or r.rolreplication or r.rolbypassrls or r.rolinherit)
          and not exists(select from pg_catalog.pg_auth_members m where r.oid in(m.member,m.roleid))
          and has_table_privilege('private.xapi_backend_identity','SELECT')
          and not has_any_column_privilege('private.xapi_export_identity','SELECT')
          and not exists(select from pg_class c join pg_namespace n on c.relnamespace=n.oid
             where ((n.nspname='vault' and c.relname='decrypted_secrets')
              or (n.nspname='private' and c.relname='chat_backend_keys'))
             and has_any_column_privilege(c.oid,'SELECT'))").fetch_optional(&mut *db).await?;
        if valid.is_none() {return Err(sqlx::Error::Protocol("invalid xAPI key login".into()));}
        sqlx::query("set default_transaction_read_only=on").execute(&mut *db).await?;
        sqlx::query("set statement_timeout='2s'").execute(&mut *db).await?;
        let available=sqlx::query("select 1 from private.xapi_backend_identity limit 2").fetch_all(db).await?;
        if available.len()!=1 {return Err(sqlx::Error::Protocol("xAPI key unavailable".into()));}
        Ok(())
    })).connect_with(options).await?;
        self.xapi_key = Some(pool);
        Ok(self)
    }

    pub async fn lti(&self, session: InvoiceSession, request: LtiRequest) -> Result<Vec<u8>> {
        if matches!(&request.0, Action::Statements(_)) {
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
        let key = Zeroizing::new(
            sqlx::query_scalar::<_, Vec<u8>>(
                "select pseudonym_key from private.xapi_backend_identity",
            )
            .fetch_one(&pool)
            .await?,
        );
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
        Ok(format!("{:x}", mac.finalize().into_bytes()))
    }
}
