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
            .any(|c| c.is_whitespace() || c == '\u{feff}')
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
    reserve_human_login_fields(tx, installation, login.identifier, login.password_length).await
}

/// Typed entry point for the native HTTP adapter. The password itself never
/// crosses the worker transaction boundary.
pub async fn reserve_human_login_fields(
    tx: &mut Transaction<'_, Postgres>,
    installation: &str,
    identifier: String,
    password_length: usize,
) -> Result<Value> {
    if !(1..=128).contains(&password_length) {
        return Err(WorkerError::Invalid);
    }

    // JavaScript String.trim() treats BOM as whitespace; Rust's trim does not.
    let identifier = identifier
        .trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
        .to_lowercase();
    if identifier.encode_utf16().count() > 254 || !valid_email(&identifier) {
        return Ok(json!({"status": "invalid_credentials"}));
    }

    let digest = format!("{:x}", Sha256::digest(identifier.as_bytes()));
    let reserved = super::reserve_login_attempt_hash(tx, installation, Some(&digest)).await?;
    if reserved.as_bool() != Some(true) {
        return Ok(json!({"status": "rate_limited"}));
    }
    Ok(json!({"status": "ok", "identifier": identifier}))
}
