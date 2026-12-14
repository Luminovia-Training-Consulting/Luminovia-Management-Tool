use super::{Result, WorkerError, reserve_login_attempt};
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
    if !(1..=128).contains(&login.password_length) {
        return Err(WorkerError::Invalid);
    }

    // JavaScript String.trim() treats BOM as whitespace; Rust's trim does not.
    let identifier = login
        .identifier
        .trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
        .to_lowercase();
    if identifier.encode_utf16().count() > 254 || !valid_email(&identifier) {
        return Ok(json!({"status": "invalid_credentials"}));
    }

    let digest = format!("{:x}", Sha256::digest(identifier.as_bytes()));
    let reserve_body = serde_json::to_vec(&json!({"p_identifier_hash": digest}))
        .map_err(|_| WorkerError::Unavailable)?;
    let reserved = reserve_login_attempt(tx, installation, &reserve_body).await?;
    if reserved.as_bool() != Some(true) {
        return Ok(json!({"status": "rate_limited"}));
    }
    Ok(json!({"status": "ok", "identifier": identifier}))
}
