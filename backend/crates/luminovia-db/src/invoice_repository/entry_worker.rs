//! Dedicated trusted service transactions, outside user RPC dispatch.
//! The caller authenticates the service, accepts only POST with the public
//! schema, and supplies its configured installation independently of the body.
//! Commit successful results (including false). Roll back every error.
use super::{arguments, parse_uuid_bytes, period::stamp};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Postgres, Row, Transaction};
mod dao;
mod enquiry;
mod login {
    use super::{Result, WorkerError};
    use serde::Deserialize;
    use serde_json::{Value, json};
    use sha2::{Digest, Sha256};
    use sqlx::{Postgres, Transaction};

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Login {
        identifier: String,
        password_length: usize,
    }

    fn valid_email(identifier: &str) -> bool {
        if identifier.is_empty()
            || identifier
                .chars()
                .any(|c| c.is_control() || c.is_whitespace() || c == '\u{feff}')
        {
            return false;
        }
        let Some((local, domain)) = identifier.split_once('@') else {
            return false;
        };
        !local.is_empty()
            && !domain.is_empty()
            && !domain.contains('@')
            && domain
                .split_once('.')
                .is_some_and(|(first, rest)| !first.is_empty() && !rest.is_empty())
    }

    /// Validate the public login shape and reserve the normalized identifier's
    /// attempt budget. The reservation receives only the password length, never the password.
    pub async fn reserve_human_login(
        tx: &mut Transaction<'_, Postgres>,
        installation: &str,
        body: &[u8],
    ) -> Result<Value> {
        let login: Login = super::arguments(body).ok_or(WorkerError::Invalid)?;
        if !(1..=128).contains(&login.password_length) {
            return Err(WorkerError::Invalid);
        }
        let Some(login) = LoginAttempt::prepare(&login.identifier) else {
            return Ok(json!({"status":"invalid_credentials"}));
        };
        login.reserve(tx, installation).await
    }

    /// Validate and hash before acquiring a pool slot. Only the digest reaches storage.
    /// Keep the identifier private and deliberately avoid deriving Debug.
    pub struct LoginAttempt {
        identifier: String,
        digest: String,
    }

    impl LoginAttempt {
        pub fn prepare(raw: &str) -> Option<Self> {
            let identifier = raw
                .trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
                .to_lowercase();
            if identifier.encode_utf16().count() > 254 || !valid_email(&identifier) {
                return None;
            }
            let digest =
                luminovia_domain::hex::encode_lower(&Sha256::digest(identifier.as_bytes()));
            Some(Self { identifier, digest })
        }

        /// Consumes the validated attempt into its normalized email and SHA-256 hex digest.
        pub fn into_parts(self) -> (String, String) {
            (self.identifier, self.digest)
        }

        pub async fn reserve(
            self,
            tx: &mut Transaction<'_, Postgres>,
            installation: &str,
        ) -> Result<Value> {
            let reserved =
                super::reserve_login_attempt_hash(tx, installation, Some(&self.digest)).await?;
            if reserved.as_bool() != Some(true) {
                return Ok(json!({"status":"rate_limited"}));
            }
            Ok(json!({"status":"ok","identifier":self.identifier}))
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn aliases_share_one_attempt_budget() {
            let expected = LoginAttempt::prepare("lead@example.invalid").unwrap();
            let other = LoginAttempt::prepare("\u{feff} LEAD@EXAMPLE.INVALID \n").unwrap();
            assert_eq!(other.identifier, expected.identifier);
            assert_eq!(other.digest, expected.digest);
            for invalid in [
                "missing.alias",
                "@example.invalid",
                "a@b@c.de",
                "a@b",
                "a\0@b.de",
                "a b@c.de",
            ] {
                assert!(LoginAttempt::prepare(invalid).is_none());
            }
            assert!(LoginAttempt::prepare(&format!("{}@b.de", "a".repeat(249))).is_some());
            assert!(LoginAttempt::prepare(&format!("{}@b.de", "a".repeat(250))).is_none());
        }
    }
}
pub use enquiry::{receive_website_enquiry, receive_website_form};
pub use login::{LoginAttempt, reserve_human_login};
#[derive(Debug)]
pub enum WorkerError {
    Denied,
    Invalid,
    RateLimit,
    Missing,
    Conflict,
    Unavailable,
}
impl WorkerError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Denied => "42501",
            Self::Invalid => "22023",
            Self::RateLimit => "54000",
            Self::Missing => "P0002",
            Self::Conflict => "40001",
            Self::Unavailable => "08006",
        }
    }
}
fn map_sqlstate(code: Option<&str>) -> WorkerError {
    match code {
        Some("42501") => WorkerError::Denied,
        Some("22023" | "23514" | "23503") => WorkerError::Invalid,
        Some("40001" | "40P01" | "23505") => WorkerError::Conflict,
        _ => WorkerError::Unavailable,
    }
}
impl From<sqlx::Error> for WorkerError {
    fn from(error: sqlx::Error) -> Self {
        map_sqlstate(error.as_database_error().and_then(|e| e.code()).as_deref())
    }
}
type Result<T> = std::result::Result<T, WorkerError>;
use WorkerError::{Denied, Invalid, Unavailable};
fn hash(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}
async fn scope(
    db: &mut PgConnection,
    installation: &str,
    op: &'static str,
    target: Option<&str>,
    digest: Option<&str>,
) -> Result<bool> {
    parse_uuid_bytes(installation).map_err(|_| Denied)?;
    if let Some(id) = target {
        parse_uuid_bytes(id).map_err(|_| Invalid)?;
    }
    worker_context!(&mut *db,
        "entry_installation" => installation,
        "entry_op" => op,
        "entry_target" => target.unwrap_or_default(),
        "entry_hash" => digest.unwrap_or_default(),
        "TimeZone" => @fixed: "UTC",
        "DateStyle" => @fixed: "ISO, YMD",
    )
    .await?
    .ok_or(Denied)?;
    dao::edition(db, op)
        .await?
        .map(|edition| edition == "internal")
        .ok_or(Denied)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    p_user_id: String,
}
pub async fn human_login_profile_active(
    tx: &mut Transaction<'_, Postgres>,
    installation: &str,
    body: &[u8],
) -> Result<Value> {
    let p: Profile = arguments(body).ok_or(Invalid)?;
    Ok(Value::Bool(
        human_login_profile_active_user(tx, installation, &p.p_user_id).await?,
    ))
}

/// Typed profile activity query for the native login HTTP adapter.
pub async fn human_login_profile_active_user(
    tx: &mut Transaction<'_, Postgres>,
    installation: &str,
    user_id: &str,
) -> Result<bool> {
    let internal = scope(
        tx,
        installation,
        "human_login_profile_active",
        Some(user_id),
        None,
    )
    .await?;
    let Some(row) = crate::invoice_repository::projection_dao::entry_worker_active()
        .row_optional(tx)
        .await?
    else {
        return Ok(false);
    };
    Ok(row.try_get("active")?
        && (internal
            || row.try_get::<bool, _>("confirmed")? && row.try_get::<bool, _>("has_email")?))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Attempt {
    #[serde(deserialize_with = "Option::deserialize")]
    p_identifier_hash: Option<String>,
}
pub async fn reserve_login_attempt(
    tx: &mut Transaction<'_, Postgres>,
    installation: &str,
    body: &[u8],
) -> Result<Value> {
    let p: Attempt = arguments(body).ok_or(Invalid)?;
    let digest = p.p_identifier_hash.as_deref().filter(|s| hash(s));
    reserve_login_attempt_hash(tx, installation, digest).await
}

async fn reserve_login_attempt_hash(
    tx: &mut Transaction<'_, Postgres>,
    installation: &str,
    digest: Option<&str>,
) -> Result<Value> {
    scope(tx, installation, "reserve_login_attempt", None, digest).await?;
    let Some(digest) = digest else {
        return Ok(Value::Bool(false));
    };
    let db = &mut **tx;
    // The unique key serializes concurrent first attempts. Existing windows
    // are read under a row lock, shared with the legacy atomic upsert.
    let observed =
        super::period::calendar_precision(jiff::Timestamp::now()).map_err(|_| Unavailable)?;
    let now = super::period::utc(observed);
    if dao::start_window(db, digest, &now).await? {
        return Ok(Value::Bool(true));
    }
    let (start, attempts) = dao::lock_window(db, digest)
        .await?
        .ok_or(WorkerError::Conflict)?;
    let elapsed =
        observed.as_nanosecond() - stamp(&start).map_err(|_| Unavailable)?.as_nanosecond();
    let reset = elapsed > 600_000_000_000;
    let next = if reset {
        1
    } else {
        attempts.saturating_add(1).min(11)
    };
    let updated = crate::invoice_repository::mutation_dao::update_entry_worker_budget(
        db,
        if reset { now } else { start },
        next,
        digest,
    )
    .await?;
    if updated.rows_affected() != 1 {
        return Err(WorkerError::Conflict);
    }
    Ok(Value::Bool(next <= 10))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AccessMail {
    p_creation_id: String,
    p_requested: bool,
}
pub async fn _record_account_access_mail(
    tx: &mut Transaction<'_, Postgres>,
    installation: &str,
    body: &[u8],
) -> Result<Value> {
    let p: AccessMail = arguments(body).ok_or(Invalid)?;
    scope(
        tx,
        installation,
        "_record_account_access_mail",
        Some(&p.p_creation_id),
        None,
    )
    .await?;
    let event = if p.p_requested {
        "account.access_mail_requested"
    } else {
        "account.access_mail_failed"
    };
    let key =
        crate::invoice_repository::request_keys::fresh().map_err(|_| WorkerError::Unavailable)?;
    if !dao::record_mail(
        tx,
        &key,
        &p.p_creation_id,
        event,
        jiff::Timestamp::now().to_string(),
    )
    .await?
    {
        return Err(WorkerError::Missing);
    }
    Ok(Value::Null)
}

/// Record account-access email delivery through the fixed private entry socket.
/// The caller controls only the creation ID and outcome; family, operation and
/// socket location are fixed here.
#[cfg(target_os = "linux")]
pub async fn record_creation_mail(
    key: &zeroize::Zeroizing<String>,
    creation_id: &str,
    requested: bool,
) -> std::result::Result<(), &'static str> {
    use crate::worker_ipc::{Client, Error, Family};
    use std::{os::unix::fs::MetadataExt, path::Path, time::Duration};
    use tokio::time::Instant;
    const ERROR: &str = "unavailable account mail receipt";
    parse_uuid_bytes(creation_id).map_err(|_| ERROR)?;
    let dir = Path::new("/run/luminovia-edge/entry");
    let metadata = tokio::fs::symlink_metadata(dir).await.map_err(|_| ERROR)?;
    if !metadata.is_dir() || metadata.mode() & 0o027 != 0 {
        return Err(ERROR);
    }
    let path = dir.join("entry.sock");
    let client = Client::new(key, &path, metadata.uid(), Family::Entry).map_err(|_| ERROR)?;
    let args = json!({
        "p_creation_id":creation_id,
        "p_requested":requested
    });
    let started = Instant::now();
    let wait = Duration::from_secs(12);
    client
        .call(
            "_record_account_access_mail",
            &args,
            started,
            started + wait,
            wait,
            |result| result.is_null().then_some(()).ok_or(Error::Reply),
        )
        .await
        .map_err(|_| ERROR)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sqlstate_mapping_classifies_constraints_and_conflicts() {
        assert_eq!(map_sqlstate(Some("42501")).code(), "42501");
        assert_eq!(map_sqlstate(Some("22023")).code(), "22023");
        assert_eq!(map_sqlstate(Some("23514")).code(), "22023");
        assert_eq!(map_sqlstate(Some("23503")).code(), "22023");
        assert_eq!(map_sqlstate(Some("40001")).code(), "40001");
        assert_eq!(map_sqlstate(Some("40P01")).code(), "40001");
        assert_eq!(map_sqlstate(Some("23505")).code(), "40001");
        assert_eq!(map_sqlstate(Some("XX000")).code(), "08006");
        assert_eq!(map_sqlstate(None).code(), "08006");
    }
}
