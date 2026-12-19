//! Offline Ed25519 key parsing, licence validation/signing, and runtime handoff crypto.

use super::AcademyError;
use super::common::{academy_operator_bin, decide_registry, run_binary_clean};
use crate::ops::local_ops::{is_valid_uuid, spki_pem_and_der_b64, verify_academy_licence_offline};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ed25519_dalek::pkcs8::{DecodePrivateKey, DecodePublicKey};
use ed25519_dalek::{Signer, SigningKey, VerifyingKey};
use jiff::Timestamp;
use luminovia_backend::hex::is_lower_hex;
use serde_json::{Value, json};

/// Parse an Ed25519 PKCS#8 PEM private key.
pub fn ed25519_signing_key_from_pem(bytes: &[u8]) -> Result<SigningKey, AcademyError> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| AcademyError::new("academy_licence_key", "academy_licence_key"))?;
    SigningKey::from_pkcs8_pem(text)
        .map_err(|_| AcademyError::new("academy_licence_key", "academy_licence_key"))
}

/// Parse an Ed25519 SPKI PEM public key and return `(key, pem, der_b64url)`.
pub fn ed25519_verifying_key(bytes: &[u8]) -> Result<(VerifyingKey, String, String), AcademyError> {
    let (pem, der_b64) = spki_pem_and_der_b64(bytes)
        .map_err(|_| AcademyError::new("academy_licence_key", "academy_licence_key"))?;
    let key = VerifyingKey::from_public_key_pem(&pem)
        .map_err(|_| AcademyError::new("academy_licence_key", "academy_licence_key"))?;
    Ok((key, pem, der_b64))
}

/// Verify licence terms wire JSON via `luminovia-academy --validate-terms`.
pub fn validate_terms_offline(terms_wire: &str) -> Result<Value, AcademyError> {
    if terms_wire.len() > 12222 {
        return Err(AcademyError::new(
            "academy_licence_terms",
            "academy_licence_terms",
        ));
    }
    let bin = academy_operator_bin()?;
    let (status, stdout, _) = run_binary_clean(
        &bin,
        &["--validate-terms"],
        &[],
        Some(terms_wire.as_bytes()),
    )?;
    if status != 0 {
        return Err(AcademyError::new(
            "academy_licence_terms",
            "academy_licence_terms",
        ));
    }
    let win: Value = serde_json::from_slice(&stdout)
        .map_err(|_| AcademyError::new("academy_licence_terms", "academy_licence_terms"))?;
    if win.get("starts").and_then(Value::as_i64).is_none()
        || win.get("expires").and_then(Value::as_i64).is_none()
        || win.get("grace").and_then(Value::as_i64).is_none()
    {
        return Err(AcademyError::new(
            "academy_licence_terms",
            "academy_licence_terms",
        ));
    }
    Ok(win)
}

/// Vendor-only offline licence signing.
pub fn sign_academy_licence(
    terms_wire: &str,
    signing_key: &SigningKey,
) -> Result<String, AcademyError> {
    validate_terms_offline(terms_wire)?;
    let message = URL_SAFE_NO_PAD.encode(terms_wire.as_bytes());
    let payload = format!("Luminovia Academy Licence v1\n{message}");
    let sig = signing_key.sign(payload.as_bytes());
    Ok(format!(
        "{message}.{}",
        URL_SAFE_NO_PAD.encode(sig.to_bytes())
    ))
}

/// Verify a single Academy licence offline via `luminovia-academy --verify-licence`.
pub fn verify_licence_offline(
    envelope: &str,
    public_key_bytes: &[u8],
    installation_id: &str,
    edition: &str,
    release_commit: &str,
    now_ms: Option<i64>,
) -> Result<Value, AcademyError> {
    let bin = academy_operator_bin()?;
    let (_, pem, _) = ed25519_verifying_key(public_key_bytes)?;
    let ts = now_ms.unwrap_or_else(|| Timestamp::now().as_millisecond());
    verify_academy_licence_offline(
        &bin,
        envelope,
        &pem,
        installation_id,
        edition,
        release_commit,
        ts,
    )
    .map_err(|e| AcademyError::new("academy_licence_rejected", e))
}

/// Verify a renewal pair of licences via `luminovia-academy --verify-renewal`.
pub fn verify_licence_renewal_offline(
    previous_envelope: &str,
    envelope: &str,
    public_key_bytes: &[u8],
    installation_id: &str,
    edition: &str,
    release_commit: &str,
    now_ms: Option<i64>,
) -> Result<Value, AcademyError> {
    if previous_envelope.len() > 16384 || envelope.len() > 16384 {
        return Err(AcademyError::new(
            "academy_licence_encoding",
            "academy_licence_encoding",
        ));
    }
    if !is_valid_uuid(installation_id)
        || !matches!(edition, "customer-self-hosted" | "customer-managed")
        || !is_lower_hex(release_commit, 40)
    {
        return Err(AcademyError::new(
            "academy_licence_binding",
            "academy_licence_binding",
        ));
    }
    let bin = academy_operator_bin()?;
    let (_, pem, _) = ed25519_verifying_key(public_key_bytes)?;
    let ts = now_ms.unwrap_or_else(|| Timestamp::now().as_millisecond());
    let payload = json!({
        "installation_id": installation_id,
        "edition": edition,
        "release_commit": release_commit,
        "envelope": envelope,
        "previous_envelope": previous_envelope,
        "observed_ms": ts,
    })
    .to_string();
    let (status, stdout, stderr) = run_binary_clean(
        &bin,
        &["--verify-renewal"],
        &[("PORTAL_ACADEMY_VERIFY_KEY", &pem)],
        Some(payload.as_bytes()),
    )?;
    if status != 0 {
        let code_str = String::from_utf8_lossy(&stderr);
        let code = code_str.trim();
        if matches!(
            code,
            "academy_install_renewal_inactive" | "academy_install_renewal_issue_time"
        ) {
            let static_code = if code == "academy_install_renewal_inactive" {
                "academy_install_renewal_inactive"
            } else {
                "academy_install_renewal_issue_time"
            };
            return Err(AcademyError::new(static_code, static_code));
        }
        return Err(AcademyError::new(
            "academy_licence_rejected",
            "academy_licence_rejected",
        ));
    }
    let parsed: Value = serde_json::from_slice(&stdout)
        .map_err(|_| AcademyError::new("academy_licence_rejected", "academy_licence_rejected"))?;
    let state = parsed.get("state").and_then(Value::as_str).unwrap_or("");
    let bound = |v: Option<&Value>| {
        v.is_some_and(|t| {
            t.get("installation_id").and_then(Value::as_str) == Some(installation_id)
                && t.get("edition").and_then(Value::as_str) == Some(edition)
                && t.get("release_commit").and_then(Value::as_str) == Some(release_commit)
        })
    };
    if !matches!(state, "active" | "grace" | "expired")
        || !bound(parsed.get("terms"))
        || !bound(parsed.get("previous"))
    {
        return Err(AcademyError::new(
            "academy_licence_binding",
            "academy_licence_binding",
        ));
    }
    Ok(parsed)
}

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

/// Sign an approved runtime target into a handoff JSON envelope.
pub fn sign_academy_runtime_handoff(
    target: &Value,
    signing_key: &SigningKey,
) -> Result<String, AcademyError> {
    let decided = decide_registry("runtime-target", json!({ "target": target }), None)?;
    let wire = decided.get("wire").and_then(Value::as_str).ok_or_else(|| {
        AcademyError::new(
            "academy_runtime_handoff_signature",
            "academy_runtime_handoff_signature",
        )
    })?;
    let parsed_target: RuntimeHandoffTarget = serde_json::from_str(wire).map_err(|_| {
        AcademyError::new(
            "academy_runtime_handoff_signature",
            "academy_runtime_handoff_signature",
        )
    })?;
    let payload = format!("Luminovia Academy Runtime Handoff v1\n{wire}");
    let sig = URL_SAFE_NO_PAD.encode(signing_key.sign(payload.as_bytes()).to_bytes());
    let envelope = RuntimeHandoffEnvelope {
        version: 1,
        target: parsed_target,
        signature: sig,
    };
    let out = serde_json::to_string(&envelope).map_err(|_| {
        AcademyError::new(
            "academy_runtime_handoff_signature",
            "academy_runtime_handoff_signature",
        )
    })?;
    Ok(format!("{out}\n"))
}

/// Verify a signed runtime handoff and return `(target, sha256)`.
pub fn verify_academy_runtime_handoff(
    bytes: &[u8],
    public_key_bytes: &[u8],
) -> Result<(Value, String), AcademyError> {
    let source = std::str::from_utf8(bytes).map_err(|_| {
        AcademyError::new(
            "academy_runtime_handoff_signature",
            "academy_runtime_handoff_signature",
        )
    })?;
    let (_, _, der_b64) = ed25519_verifying_key(public_key_bytes).map_err(|_| {
        AcademyError::new(
            "academy_runtime_handoff_signature",
            "academy_runtime_handoff_signature",
        )
    })?;
    let result = decide_registry(
        "runtime",
        json!({
            "wire": source,
            "public_key": der_b64,
        }),
        None,
    )
    .map_err(|_| {
        AcademyError::new(
            "academy_runtime_handoff_signature",
            "academy_runtime_handoff_signature",
        )
    })?;
    let sha = result
        .get("sha256")
        .and_then(Value::as_str)
        .filter(|s| is_lower_hex(s, 64))
        .ok_or_else(|| {
            AcademyError::new(
                "academy_runtime_handoff_signature",
                "academy_runtime_handoff_signature",
            )
        })?
        .to_owned();
    let wire = result.get("wire").and_then(Value::as_str).ok_or_else(|| {
        AcademyError::new(
            "academy_runtime_handoff_signature",
            "academy_runtime_handoff_signature",
        )
    })?;
    let target: Value = serde_json::from_str(wire).map_err(|_| {
        AcademyError::new(
            "academy_runtime_handoff_signature",
            "academy_runtime_handoff_signature",
        )
    })?;
    Ok((target, sha))
}
