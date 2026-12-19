//! Ports of `academy-licence.mjs` and `academy-runtime-handoff.mjs`.

use super::tools::{decide_registry, resolve_academy_operator, validate_expected_binding};
use super::{CliError, read_bounded_stdin, read_runtime_handoff_file, run_clean_cmd};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use ed25519_dalek::{
    Signer, SigningKey, VerifyingKey,
    pkcs8::{DecodePrivateKey, DecodePublicKey, EncodePublicKey, spki::der::pem::LineEnding},
};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::fs;
use std::path::Path;
use std::process::ExitCode;

const LICENCE_DOMAIN: &str = "Luminovia Academy Licence v1\n";
const HANDOFF_DOMAIN: &str = "Luminovia Academy Runtime Handoff v1\n";
const PROFILE_DOMAIN: &str = "Luminovia Academy Native Runtime v1\n";
const MAX_WIRE_BYTES: usize = 12_222;
const MAX_ENVELOPE_LEN: usize = 16_384;

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ExpectedBinding {
    pub installation_id: String,
    pub edition: String,
    pub release_commit: String,
}

/// Normalize and validate an Ed25519 SPKI PEM public key.
pub fn parse_public_key_pem(pem: &str) -> Result<String, CliError> {
    let vk = VerifyingKey::from_public_key_pem(pem.trim())
        .map_err(|_| CliError::new("academy_licence_key"))?;
    vk.to_public_key_pem(LineEnding::LF)
        .map_err(|_| CliError::new("academy_licence_key"))
}

/// Encode an Ed25519 SPKI PEM public key's DER bytes as unpadded base64url.
pub fn public_key_spki_der_b64url(pem: &str) -> Result<String, CliError> {
    let vk = VerifyingKey::from_public_key_pem(pem.trim())
        .map_err(|_| CliError::new("academy_runtime_handoff_signature"))?;
    let der = vk
        .to_public_key_der()
        .map_err(|_| CliError::new("academy_runtime_handoff_signature"))?;
    Ok(URL_SAFE_NO_PAD.encode(der.as_bytes()))
}

fn parse_private_key(pem: &str, err_code: &str) -> Result<SigningKey, CliError> {
    SigningKey::from_pkcs8_pem(pem.trim()).map_err(|_| CliError::new(err_code))
}

fn is_b64url_str(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

pub fn require_envelope(envelope: &str) -> Result<(), CliError> {
    if envelope.len() > MAX_ENVELOPE_LEN {
        return Err(CliError::new("academy_licence_encoding"));
    }
    let Some((msg, sig)) = envelope.split_once('.') else {
        return Err(CliError::new("academy_licence_encoding"));
    };
    if !is_b64url_str(msg) || sig.len() != 86 || !is_b64url_str(sig) {
        return Err(CliError::new("academy_licence_encoding"));
    }
    Ok(())
}

/// Validate licence terms JSON against the offline Rust operator (`--validate-terms`).
pub async fn validate_wire(wire: &str) -> Result<Value, CliError> {
    if wire.len() > MAX_WIRE_BYTES {
        return Err(CliError::new("academy_licence_terms"));
    }
    let binary = resolve_academy_operator()
        .await
        .map_err(|_| CliError::new("academy_licence_terms"))?;
    let (status, stdout, _stderr) = run_clean_cmd(
        &binary,
        &["--validate-terms"],
        None,
        &[],
        Some(wire.as_bytes()),
        15_000,
    )
    .await
    .map_err(|_| CliError::new("academy_licence_terms"))?;
    if status != 0 {
        return Err(CliError::new("academy_licence_terms"));
    }
    let window: Value =
        serde_json::from_slice(&stdout).map_err(|_| CliError::new("academy_licence_terms"))?;
    if !["starts", "expires", "grace"]
        .iter()
        .all(|k| window.get(*k).and_then(Value::as_i64).is_some())
    {
        return Err(CliError::new("academy_licence_terms"));
    }
    Ok(window)
}

/// Validate terms value and return `[starts, expires, grace]` window JSON.
pub async fn validate_academy_licence_terms(terms: &Value) -> Result<Value, CliError> {
    let wire = serde_json::to_string(terms).map_err(|_| CliError::new("academy_licence_terms"))?;
    validate_wire(&wire).await
}

/// Sign validated Academy licence terms with an Ed25519 PKCS#8 private key PEM.
pub async fn sign_academy_licence(
    terms: &Value,
    private_key_pem: &str,
) -> Result<String, CliError> {
    let wire = serde_json::to_string(terms).map_err(|_| CliError::new("academy_licence_terms"))?;
    validate_wire(&wire).await?;
    let key = parse_private_key(private_key_pem, "academy_licence_key")?;
    let message = URL_SAFE_NO_PAD.encode(wire.as_bytes());
    let payload = format!("{LICENCE_DOMAIN}{message}");
    let sig = key.sign(payload.as_bytes());
    Ok(format!(
        "{message}.{}",
        URL_SAFE_NO_PAD.encode(sig.to_bytes())
    ))
}

/// Verify an Academy licence (or renewal pair) via `luminovia-academy`.
pub async fn verify_academy_licence(
    envelope: &str,
    public_key_pem: &str,
    expected: &ExpectedBinding,
    observed_ms: Option<i64>,
    previous_envelope: Option<&str>,
) -> Result<Value, CliError> {
    if let Some(prev) = previous_envelope {
        require_envelope(prev)?;
    }
    require_envelope(envelope)?;
    validate_expected_binding(
        &expected.installation_id,
        &expected.edition,
        &expected.release_commit,
    )?;
    let binary = resolve_academy_operator().await?;
    let pem = parse_public_key_pem(public_key_pem)?;
    let now_ms = observed_ms.unwrap_or_else(|| Timestamp::now().as_millisecond());
    let renewal = previous_envelope.is_some();
    let mode = if renewal {
        "--verify-renewal"
    } else {
        "--verify-licence"
    };
    let mut req = json!({
        "installation_id": expected.installation_id,
        "edition": expected.edition,
        "release_commit": expected.release_commit,
        "envelope": envelope,
        "observed_ms": now_ms,
    });
    if let Some(prev) = previous_envelope {
        req["previous_envelope"] = Value::String(prev.to_owned());
    }
    let input = serde_json::to_vec(&req).map_err(|_| CliError::new("academy_licence_rejected"))?;
    let (status, stdout, stderr) = run_clean_cmd(
        &binary,
        &[mode],
        None,
        &[("PORTAL_ACADEMY_VERIFY_KEY", &pem)],
        Some(&input),
        15_000,
    )
    .await
    .map_err(|_| CliError::new("academy_licence_rejected"))?;
    if status != 0 {
        let code = String::from_utf8_lossy(&stderr).trim().to_owned();
        if renewal
            && matches!(
                code.as_str(),
                "academy_install_renewal_inactive" | "academy_install_renewal_issue_time"
            )
        {
            return Err(CliError::new(code));
        }
        return Err(CliError::new("academy_licence_rejected"));
    }
    let out: Value =
        serde_json::from_slice(&stdout).map_err(|_| CliError::new("academy_licence_rejected"))?;
    let state = out.get("state").and_then(Value::as_str).unwrap_or("");
    let bound = |val: Option<&Value>| -> bool {
        val.is_some_and(|v| {
            v.get("installation_id").and_then(Value::as_str) == Some(&expected.installation_id)
                && v.get("edition").and_then(Value::as_str) == Some(&expected.edition)
                && v.get("release_commit").and_then(Value::as_str) == Some(&expected.release_commit)
        })
    };
    if !matches!(state, "not-yet-valid" | "active" | "grace" | "expired")
        || !bound(out.get("terms"))
        || (renewal && (!bound(out.get("previous")) || state == "not-yet-valid"))
    {
        return Err(CliError::new("academy_licence_binding"));
    }
    if renewal {
        Ok(json!({
            "previous": out["previous"],
            "state": state,
            "terms": out["terms"],
        }))
    } else {
        Ok(json!({
            "state": state,
            "terms": out["terms"],
        }))
    }
}

// ---------------------------------------------------------------------------
// Runtime handoff signing & verification
// ---------------------------------------------------------------------------

#[derive(serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct RuntimeHandoffTarget {
    installation_id: String,
    edition: String,
    portal_origin: String,
    runtime_directory: String,
    source_revision: String,
}

#[derive(serde::Serialize)]
struct RuntimeHandoffEnvelope {
    version: u8,
    target: RuntimeHandoffTarget,
    signature: String,
}

fn read_handoff_target_wire(wire: &str) -> Result<RuntimeHandoffTarget, CliError> {
    if wire.len() > MAX_ENVELOPE_LEN {
        return Err(CliError::new("academy_runtime_handoff_signature"));
    }
    let target: RuntimeHandoffTarget = serde_json::from_str(wire)
        .map_err(|_| CliError::new("academy_runtime_handoff_signature"))?;
    if serde_json::to_string(&target).ok().as_deref() != Some(wire) {
        return Err(CliError::new("academy_runtime_handoff_signature"));
    }
    Ok(target)
}

fn read_target_wire(wire: &str) -> Result<Value, CliError> {
    if wire.len() > MAX_ENVELOPE_LEN {
        return Err(CliError::new("academy_runtime_handoff_signature"));
    }
    let target: Value = serde_json::from_str(wire)
        .map_err(|_| CliError::new("academy_runtime_handoff_signature"))?;
    if !target.is_object() || serde_json::to_string(&target).ok().as_deref() != Some(wire) {
        return Err(CliError::new("academy_runtime_handoff_signature"));
    }
    Ok(target)
}

pub async fn sign_academy_runtime_handoff(
    input: &Value,
    private_key_pem: &str,
) -> Result<String, CliError> {
    let key = parse_private_key(
        private_key_pem,
        "Use an Ed25519 private key to sign the runtime handoff.",
    )?;
    let mut fields = Map::new();
    fields.insert("target".to_owned(), input.clone());
    let result = decide_registry("runtime-target", &fields, None).await?;
    let wire = result
        .get("wire")
        .and_then(Value::as_str)
        .ok_or_else(|| CliError::new("academy_runtime_handoff_signature"))?;
    let target = read_handoff_target_wire(wire)?;
    let target_val = serde_json::to_value(&target)
        .map_err(|_| CliError::new("academy_runtime_handoff_signature"))?;
    let Some(in_obj) = input.as_object() else {
        return Err(CliError::new("academy_runtime_handoff_signature"));
    };
    let Some(t_obj) = target_val.as_object() else {
        return Err(CliError::new("academy_runtime_handoff_signature"));
    };
    if in_obj.len() != t_obj.len() || !t_obj.iter().all(|(k, v)| in_obj.get(k) == Some(v)) {
        return Err(CliError::new("academy_runtime_handoff_signature"));
    }
    let payload = format!("{HANDOFF_DOMAIN}{wire}");
    let sig = URL_SAFE_NO_PAD.encode(key.sign(payload.as_bytes()).to_bytes());
    let envelope = RuntimeHandoffEnvelope {
        version: 1,
        target,
        signature: sig,
    };
    let out = serde_json::to_string(&envelope)
        .map_err(|_| CliError::new("academy_runtime_handoff_signature"))?;
    Ok(format!("{out}\n"))
}

pub async fn sign_academy_runtime_profile(
    profile: &Value,
    private_key_pem: &str,
) -> Result<String, CliError> {
    let key = parse_private_key(private_key_pem, "academy_runtime_profile_key")?;
    let mut fields = Map::new();
    fields.insert("profile".to_owned(), profile.clone());
    let result = decide_registry("runtime-profile-target", &fields, None).await?;
    let wire = result
        .get("wire")
        .and_then(Value::as_str)
        .ok_or_else(|| CliError::new("academy_runtime_handoff_signature"))?;
    read_target_wire(wire)?;
    let payload = format!("{PROFILE_DOMAIN}{wire}");
    let sig = URL_SAFE_NO_PAD.encode(key.sign(payload.as_bytes()).to_bytes());
    let out = json!({
        "wire": wire,
        "signature": sig,
    });
    Ok(format!("{out}\n"))
}

pub async fn verify_academy_runtime_handoff(
    bytes: &[u8],
    public_key_pem: &str,
) -> Result<(Value, String), CliError> {
    let source = std::str::from_utf8(bytes)
        .map_err(|_| CliError::new("academy_runtime_handoff_signature"))?;
    let der_b64 = public_key_spki_der_b64url(public_key_pem)?;
    let mut fields = Map::new();
    fields.insert("wire".to_owned(), Value::String(source.to_owned()));
    fields.insert("public_key".to_owned(), Value::String(der_b64));
    let result = decide_registry("runtime", &fields, None).await?;
    let sha = result
        .get("sha256")
        .and_then(Value::as_str)
        .filter(|s| luminovia_backend::hex::is_lower_hex(s, 64))
        .ok_or_else(|| CliError::new("academy_runtime_handoff_signature"))?
        .to_owned();
    let wire = result
        .get("wire")
        .and_then(Value::as_str)
        .ok_or_else(|| CliError::new("academy_runtime_handoff_signature"))?;
    let target = read_handoff_target_wire(wire)?;
    let target_val = serde_json::to_value(&target)
        .map_err(|_| CliError::new("academy_runtime_handoff_signature"))?;
    Ok((target_val, sha))
}

// ---------------------------------------------------------------------------
// CLI dispatchers
// ---------------------------------------------------------------------------

pub async fn run_academy_licence_cli(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!(
            "Usage: luminovia-ops --academy-licence <sign INPUT KEY | verify INPUT KEY ID EDITION COMMIT | sign-stdin | validate-terms | verify-stdin>"
        );
        return ExitCode::SUCCESS;
    }
    match academy_licence_cli_impl(args).await {
        Ok((output, code)) => {
            print!("{output}");
            ExitCode::from(code)
        }
        Err(_) => {
            eprintln!(
                "Academy licence rejected. Check the command, trusted key, installation and release binding."
            );
            ExitCode::FAILURE
        }
    }
}

async fn academy_licence_cli_impl(args: &[String]) -> Result<(String, u8), CliError> {
    match args {
        [cmd] if cmd == "validate-terms" => {
            let bytes = read_bounded_stdin(MAX_WIRE_BYTES)?;
            let wire =
                std::str::from_utf8(&bytes).map_err(|_| CliError::new("academy_licence_terms"))?;
            let window = validate_wire(wire).await?;
            Ok((format!("{window}\n"), 0))
        }
        [cmd] if cmd == "sign-stdin" => {
            let bytes = read_bounded_stdin(65_536)?;
            let req: Value = serde_json::from_slice(&bytes)
                .map_err(|_| CliError::new("academy_licence_terms"))?;
            let terms = req
                .get("terms")
                .ok_or_else(|| CliError::new("academy_licence_terms"))?;
            let key = req
                .get("private_key_pem")
                .and_then(Value::as_str)
                .ok_or_else(|| CliError::new("academy_licence_key"))?;
            let env = sign_academy_licence(terms, key).await?;
            Ok((format!("{env}\n"), 0))
        }
        [cmd] if cmd == "verify-stdin" => {
            let bytes = read_bounded_stdin(65_536)?;
            #[derive(Deserialize)]
            struct VerifyStdin {
                envelope: String,
                previous_envelope: Option<String>,
                public_key_pem: String,
                expected: ExpectedBinding,
                observed_ms: Option<i64>,
            }
            let req: VerifyStdin = serde_json::from_slice(&bytes)
                .map_err(|_| CliError::new("academy_licence_rejected"))?;
            let result = verify_academy_licence(
                &req.envelope,
                &req.public_key_pem,
                &req.expected,
                req.observed_ms,
                req.previous_envelope.as_deref(),
            )
            .await?;
            Ok((format!("{result}\n"), 0))
        }
        [cmd, input_file, key_file] if cmd == "sign" => {
            let input = fs::read_to_string(input_file)
                .map_err(|_| CliError::new("academy_licence_usage"))?;
            let key =
                fs::read_to_string(key_file).map_err(|_| CliError::new("academy_licence_key"))?;
            let terms: Value =
                serde_json::from_str(&input).map_err(|_| CliError::new("academy_licence_terms"))?;
            let env = sign_academy_licence(&terms, &key).await?;
            Ok((format!("{env}\n"), 0))
        }
        [cmd, input_file, key_file, id, edition, commit] if cmd == "verify" => {
            let input = fs::read_to_string(input_file)
                .map_err(|_| CliError::new("academy_licence_usage"))?;
            let key =
                fs::read_to_string(key_file).map_err(|_| CliError::new("academy_licence_key"))?;
            let expected = ExpectedBinding {
                installation_id: id.clone(),
                edition: edition.clone(),
                release_commit: commit.clone(),
            };
            let result = verify_academy_licence(input.trim(), &key, &expected, None, None).await?;
            let code = match result.get("state").and_then(Value::as_str) {
                Some("expired" | "not-yet-valid") => 2,
                _ => 0,
            };
            Ok((format!("{result}\n"), code))
        }
        _ => Err(CliError::new("academy_licence_usage")),
    }
}

pub async fn run_academy_runtime_handoff_cli(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!(
            "Usage: luminovia-ops --academy-runtime-handoff <sign | sign-profile | verify HANDOFF KEY | verify-stdin>"
        );
        return ExitCode::SUCCESS;
    }
    match academy_runtime_handoff_cli_impl(args).await {
        Ok(out) => {
            print!("{out}");
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}

async fn academy_runtime_handoff_cli_impl(args: &[String]) -> Result<String, CliError> {
    match args {
        [cmd] if cmd == "sign" => {
            let bytes = read_bounded_stdin(65_536)?;
            let req: Value = serde_json::from_slice(&bytes)
                .map_err(|_| CliError::new("academy_runtime_handoff_signature"))?;
            let target = req
                .get("target")
                .ok_or_else(|| CliError::new("academy_runtime_handoff_signature"))?;
            let key = req
                .get("private_key_pem")
                .and_then(Value::as_str)
                .ok_or_else(|| CliError::new("academy_runtime_handoff_signature"))?;
            sign_academy_runtime_handoff(target, key).await
        }
        [cmd] if cmd == "sign-profile" => {
            let bytes = read_bounded_stdin(65_536)?;
            let req: Value = serde_json::from_slice(&bytes)
                .map_err(|_| CliError::new("academy_runtime_handoff_signature"))?;
            let profile = req
                .get("profile")
                .ok_or_else(|| CliError::new("academy_runtime_handoff_signature"))?;
            let key = req
                .get("private_key_pem")
                .and_then(Value::as_str)
                .ok_or_else(|| CliError::new("academy_runtime_profile_key"))?;
            sign_academy_runtime_profile(profile, key).await
        }
        [cmd, handoff_path, key_path] if cmd == "verify" => {
            let handoff_bytes = read_runtime_handoff_file(Path::new(handoff_path), true)?;
            let key_bytes = read_runtime_handoff_file(Path::new(key_path), false)?;
            let key_pem = std::str::from_utf8(&key_bytes)
                .map_err(|_| CliError::new("academy_runtime_handoff_signature"))?;
            let (target, sha256) = verify_academy_runtime_handoff(&handoff_bytes, key_pem).await?;
            Ok(format!(
                "{}\n",
                json!({ "target": target, "sha256": sha256 })
            ))
        }
        [cmd] if cmd == "verify-stdin" => {
            let bytes = read_bounded_stdin(65_536)?;
            #[derive(Deserialize)]
            struct VerifyHandoffStdin {
                handoff_b64: String,
                public_key_pem: String,
            }
            let req: VerifyHandoffStdin = serde_json::from_slice(&bytes)
                .map_err(|_| CliError::new("academy_runtime_handoff_signature"))?;
            let raw = URL_SAFE_NO_PAD
                .decode(req.handoff_b64.as_bytes())
                .map_err(|_| CliError::new("academy_runtime_handoff_signature"))?;
            let (target, sha256) =
                verify_academy_runtime_handoff(&raw, &req.public_key_pem).await?;
            Ok(format!(
                "{}\n",
                json!({ "target": target, "sha256": sha256 })
            ))
        }
        _ => Err(CliError::new("academy_runtime_handoff_usage")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn envelope_and_key_validation_rejects_malformed_inputs() {
        assert!(require_envelope("not-an-envelope").is_err());
        assert!(require_envelope(".aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa").is_err());
        assert!(require_envelope(&format!("abc.{}", "a".repeat(85))).is_err());
        assert!(require_envelope(&format!("abc.{}", "a".repeat(87))).is_err());
        assert!(require_envelope(&format!("{}.{}", "a".repeat(16_385), "b".repeat(86))).is_err());
        assert!(require_envelope(&format!("eyJhIjoxfQ.{}", "b".repeat(86))).is_ok());

        assert!(parse_public_key_pem("not-pem").is_err());
        let mut secret = [7u8; 32];
        let sk = SigningKey::from_bytes(&secret);
        secret.fill(0);
        let pub_pem = sk
            .verifying_key()
            .to_public_key_pem(LineEnding::LF)
            .unwrap();
        assert!(parse_public_key_pem(&pub_pem).is_ok());
        assert!(!public_key_spki_der_b64url(&pub_pem).unwrap().is_empty());
    }
}
