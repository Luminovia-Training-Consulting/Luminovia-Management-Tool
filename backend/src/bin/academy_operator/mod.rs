use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection, Row, postgres::PgConnectOptions};
use std::io::Read;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
mod access;
mod access_dao;
mod administrator;
mod contract;
mod first_profile;
mod ledger;
mod ledger_dao;
use contract::{Result, Terms, require, validate_terms};
mod licence;
mod licence_dao;
mod profile_dao;
#[cfg(target_os = "linux")]
pub(crate) mod recovery;
/// Recovery drives the Linux installation's Docker runtime as root; other
/// hosts only report the rejection instead of compiling unused helpers.
#[cfg(not(target_os = "linux"))]
pub(crate) mod recovery {
    pub(crate) fn run(_args: &[std::ffi::OsString]) -> std::result::Result<String, String> {
        Err(
            "Academy recovery rejected: run recovery as the Linux installation administrator with sudo"
                .to_owned(),
        )
    }
}
mod session_dao;
mod status;
mod status_dao;
mod verify {
    use super::*;
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    use ed25519_dalek::{Signature, VerifyingKey, pkcs8::DecodePublicKey};

    const DOMAIN: &str = "Luminovia Academy Licence v1\n";

    /// Verify the original encoded message before interpreting its signed terms.
    /// The vendor key is supplied independently of the request and its envelopes.
    fn open(key: &VerifyingKey, envelope: &str) -> Result<String> {
        require(envelope.len() <= 16384)?;
        let (message, encoded) = envelope.split_once('.').ok_or("licence")?;
        require(!message.is_empty() && encoded.len() == 86)?;
        // The no-padding engine also rejects nonzero unused trailing bits.
        let signature = Signature::from_slice(&URL_SAFE_NO_PAD.decode(encoded)?)?;
        key.verify_strict(format!("{DOMAIN}{message}").as_bytes(), &signature)?;
        let data = URL_SAFE_NO_PAD.decode(message)?;
        Ok(String::from_utf8(data)?)
    }

    fn terms(cmd: &Command, raw: &str) -> Result<Terms> {
        require(raw.trim_start().starts_with('{'))?;
        // Require nested objects too; serde struct deserializers also accept arrays.
        let value: Value = serde_json::from_str(raw)?;
        require(value["limits"].is_object())?;
        let t: Terms = serde_json::from_str(raw)?;
        require(
            t.installation_id == cmd.installation_id
                && t.edition == cmd.edition
                && t.release_commit == cmd.release_commit,
        )?;
        validate_terms(&t)?;
        Ok(t)
    }

    pub(super) fn signed(cmd: &Command) -> Result<(Terms, String, Option<String>)> {
        require(match cmd.action.as_str() {
            "status" | "exact_status" | "inventory" => {
                cmd.enabled.is_none()
                    && cmd.first_administrator.is_none()
                    && cmd.brand.is_none()
                    && cmd.previous_envelope.is_none()
            }
            "prepare" => cmd.previous_envelope.is_none() && cmd.enabled.is_none(),
            "access" => {
                cmd.previous_envelope.is_none()
                    && cmd.first_administrator.is_none()
                    && cmd.enabled.is_some()
                    && (cmd.brand.is_none() || cmd.enabled == Some(true))
            }
            "renew" | "renew_check" => {
                cmd.previous_envelope.is_some()
                    && cmd.enabled.is_none()
                    && cmd.first_administrator.is_none()
                    && cmd.brand.is_none()
            }
            _ => false,
        })?;
        let anchor = std::env::var("PORTAL_ACADEMY_VERIFY_KEY")?;
        require(anchor.len() <= 4096 && anchor.starts_with("-----BEGIN PUBLIC KEY-----"))?;
        let key = VerifyingKey::from_public_key_pem(&anchor)?;
        let current = open(&key, &cmd.envelope)?;
        let t = terms(cmd, &current)?;
        let previous = cmd
            .previous_envelope
            .as_deref()
            .map(|value| open(&key, value))
            .transpose()?;
        if let Some(old) = previous.as_deref()
            && terms(cmd, old)?.issued_at >= t.issued_at
        {
            return Err("academy_install_renewal_issue_time".into());
        }
        Ok((t, current, previous))
    }
}
// Only a successful read of a different (or absent) target may produce this
// error. It intentionally carries no installation identifiers or terms.
#[derive(Debug)]
pub(super) struct StatusTargetMismatch;
impl std::fmt::Display for StatusTargetMismatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("academy_status_target_mismatch")
    }
}
impl std::error::Error for StatusTargetMismatch {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Command {
    action: String,
    installation_id: String,
    edition: String,
    release_commit: String,
    envelope: String,
    previous_envelope: Option<String>,
    first_administrator: Option<String>,
    first_profile: Option<String>,
    brand: Option<Brand>,
    enabled: Option<bool>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Brand {
    name: String,
    short_name: String,
    theme_color: String,
}
// Field order is part of the vendor's v1 signed JSON wire format.
pub(super) fn planned_terms(value: Value) -> Option<String> {
    let terms: Terms = serde_json::from_value(value).ok()?;
    validate_terms(&terms).ok()?;
    serde_json::to_string(&terms).ok()
}

pub(super) fn quota_state(used: i64, limit: i64) -> &'static str {
    if used < limit {
        "available"
    } else if used == limit {
        "at_capacity"
    } else {
        "over_capacity"
    }
}

fn input() -> Result<Vec<u8>> {
    let mut buf = Vec::new();
    std::io::stdin().take(65537).read_to_end(&mut buf)?;
    require(buf.len() <= 65536 && buf.iter().find(|c| !c.is_ascii_whitespace()) == Some(&b'{'))?;
    Ok(buf)
}

/// Validate the exact JSON that the vendor will sign. No private key,
/// access to the registry or database connection is required.
pub(super) fn inspect_terms() -> Result<Value> {
    let bytes = input()?;
    require(bytes.len() <= 12222)?;
    let value: Value = serde_json::from_slice(&bytes)?;
    require(value["limits"].is_object())?;
    let terms: Terms = serde_json::from_slice(&bytes)?;
    let [starts, expires, grace] = validate_terms(&terms)?;
    Ok(json!({"starts":starts,"expires":expires,"grace":grace}))
}

// Offline verification has no database connection or mutation path. The
// supplied observation time is never used for admission to a write.
pub(super) fn offline(renewal: bool) -> Result<Value> {
    offline_request(renewal, &input()?)
}

pub(super) fn offline_request(renewal: bool, bytes: &[u8]) -> Result<Value> {
    require(bytes.len() <= 65536)?;
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Request {
        installation_id: String,
        edition: String,
        release_commit: String,
        envelope: String,
        previous_envelope: Option<String>,
        observed_ms: i64,
    }
    let req: Request = serde_json::from_slice(bytes)?;
    require(renewal == req.previous_envelope.is_some())?;
    let observed =
        OffsetDateTime::from_unix_timestamp_nanos(i128::from(req.observed_ms) * 1_000_000)?;
    let (t, raw, previous) = verify::signed(&Command {
        action: if renewal { "renew_check" } else { "status" }.into(),
        installation_id: req.installation_id,
        edition: req.edition,
        release_commit: req.release_commit,
        envelope: req.envelope,
        previous_envelope: req.previous_envelope,
        first_administrator: None,
        first_profile: None,
        brand: None,
        enabled: None,
    })?;
    let state = match licence::signed_state(&t, observed)? {
        "scheduled" if renewal => return Err("academy_install_renewal_inactive".into()),
        "scheduled" => "not-yet-valid",
        other => other,
    };
    let terms: Value = serde_json::from_str(&raw)?;
    let mut result = json!({"state":state,"terms":terms});
    if let Some(old) = previous {
        result["previous"] = serde_json::from_str(&old)?;
    }
    Ok(result)
}

pub(super) async fn run() -> Result<Value> {
    require(std::env::args_os().len() == 1)?;
    let buf = input()?;
    let shape: Value = serde_json::from_slice(&buf)?;
    require(shape.get("brand").is_none_or(Value::is_object))?;
    let cmd: Command = serde_json::from_slice(&buf)?;
    if shape.get("first_profile").is_some() {
        require(
            cmd.action == "prepare"
                && cmd.first_administrator.is_some()
                && cmd.first_profile.is_some(),
        )?;
    }
    let (terms, raw, previous) = verify::signed(&cmd)?;
    let socket = std::env::var("PGHOST")?;
    let name = std::env::var("PGDATABASE")?;
    let user = std::env::var("PGUSER")?;
    require(
        socket.starts_with('/') && !socket.contains(',') && !name.is_empty() && !user.is_empty(),
    )?;
    for key in ["PGHOSTADDR", "PGOPTIONS", "PGSERVICE"] {
        require(std::env::var_os(key).is_none())?;
    }
    let port = match std::env::var("PGPORT") {
        Ok(value) => value.parse::<u16>()?,
        Err(std::env::VarError::NotPresent) => 5432,
        Err(e) => return Err(e.into()),
    };
    require(port > 0)?;
    let options = PgConnectOptions::new()
        .socket(socket)
        .port(port)
        .database(&name)
        .username(&user)
        .application_name("luminovia-academy");
    let mut connection = PgConnection::connect_with(&options).await?;
    let read_only = matches!(cmd.action.as_str(), "status" | "exact_status" | "inventory");
    let mut tx = session_dao::begin(&mut connection, read_only, &name, &user).await?;
    let db = &mut *tx;
    if read_only {
        let exact = (cmd.action != "status").then_some(raw.as_str());
        let receipt = status::read(db, &terms, exact, cmd.action == "inventory").await?;
        tx.commit().await?;
        return Ok(receipt);
    }
    let pin = session_dao::identity(db).await?;
    if pin.try_get::<&str, _>("edition")? == "internal" {
        require(cmd.action == "prepare")?;
        licence::pin(db, &terms).await?;
    } else {
        require(
            pin.try_get::<&str, _>("installation_id")? == terms.installation_id
                && pin.try_get::<&str, _>("edition")? == terms.edition,
        )?;
    }
    let out = match cmd.action.as_str() {
        "prepare" => {
            licence::active(&terms)?;
            licence::apply(db, &terms, &raw, None, false).await?;
            if let Some(brand) = cmd.brand.as_ref() {
                access::pin_brand(db, &terms, brand).await?;
            }
            if let Some(id) = cmd.first_administrator.as_deref() {
                administrator::bootstrap(db, &terms, id, cmd.first_profile.as_deref()).await?;
            }
            licence::prepared(db, &terms, cmd.first_administrator.as_deref()).await?
        }
        "renew" | "renew_check" => {
            licence::apply(
                db,
                &terms,
                &raw,
                Some(previous.as_deref().ok_or("previous")?),
                cmd.action == "renew_check",
            )
            .await?;
            json!({"installation_id":terms.installation_id,"edition":terms.edition,"release_commit":terms.release_commit,"renewed":true})
        }
        "access" => {
            access::configure(
                db,
                &terms,
                cmd.enabled.ok_or("enabled")?,
                cmd.brand.as_ref(),
            )
            .await?
        }
        _ => return Err("operation".into()),
    };
    // Leave deactivation and idempotent renewal receipts available after expiry.
    if cmd.action == "prepare" || (cmd.action == "access" && cmd.enabled == Some(true)) {
        licence::active(&terms)?;
    }
    tx.commit().await?;
    Ok(out)
}
