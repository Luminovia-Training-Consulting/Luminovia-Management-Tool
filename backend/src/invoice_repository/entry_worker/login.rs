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
        let digest = crate::hex::encode_lower(&Sha256::digest(identifier.as_bytes()));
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
