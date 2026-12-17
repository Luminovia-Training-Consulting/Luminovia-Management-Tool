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
