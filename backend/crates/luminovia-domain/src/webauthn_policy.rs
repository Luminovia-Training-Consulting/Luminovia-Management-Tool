//! Pure WebAuthn passkey registration policy, challenge generation, and
//! client/authenticator payload validation.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use crate::hex::encode_lower;

/// Default lifetime for newly issued WebAuthn registration challenges (5 minutes).
pub const CHALLENGE_TTL_SECS: u64 = 300;

const CHALLENGE_BYTES: usize = 32;
const TIMEOUT_MS: u64 = CHALLENGE_TTL_SECS * 1000;
const MAX_PAYLOAD_BYTES: usize = 4096;
const MAX_PAYLOAD_B64_LEN: usize = MAX_PAYLOAD_BYTES.div_ceil(3) * 4;
const MIN_AUTH_DATA_BYTES: usize = 37;
const ATTESTED_CREDENTIAL_HEADER_END: usize = 55;
const MAX_LABEL_CHARS: usize = 80;
const MAX_RP_ID_CHARS: usize = 253;
const MAX_RP_NAME_CHARS: usize = 200;
const MAX_ORIGIN_CHARS: usize = 512;
const MAX_USER_ID_CHARS: usize = 256;
const MAX_USER_NAME_CHARS: usize = 320;
const MAX_DISPLAY_NAME_CHARS: usize = 200;

const COSE_ALG_ES256: i32 = -7;
const COSE_ALG_RS256: i32 = -257;

const FLAG_USER_PRESENT: u8 = 0x01;
const FLAG_USER_VERIFIED: u8 = 0x04;
const FLAG_BACKUP_ELIGIBLE: u8 = 0x08;
const FLAG_BACKUP_STATE: u8 = 0x10;
const FLAG_ATTESTED_CREDENTIAL_DATA: u8 = 0x40;

/// Relying party metadata required to generate a WebAuthn registration challenge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WebAuthnRelyingParty<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub origin: &'a str,
}

/// User metadata required to generate a WebAuthn registration challenge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WebAuthnUser<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub display_name: &'a str,
}

/// Supported public-key credential algorithm descriptor (`PublicKeyCredentialParameters`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebAuthnPubKeyCredParam {
    pub alg: i32,
    #[serde(rename = "type")]
    pub cred_type: String,
}

/// Server-issued WebAuthn registration challenge and ceremony policy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebAuthnRegistrationChallenge {
    pub challenge: String,
    pub rp_id: String,
    pub rp_name: String,
    pub origin: String,
    pub user_id: String,
    pub user_name: String,
    pub display_name: String,
    pub exclude_credential_ids: Vec<String>,
    pub pub_key_cred_params: Vec<WebAuthnPubKeyCredParam>,
    pub attestation: String,
    pub timeout_ms: u64,
    pub created_at_epoch_secs: u64,
    pub expires_at_epoch_secs: u64,
}

/// Client-submitted WebAuthn registration assertion payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebAuthnRegistrationAssertion {
    pub credential_id: String,
    pub client_data_json: String,
    pub authenticator_data: String,
    pub label: String,
}

/// Validated passkey registration metadata extracted from client and authenticator data.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerifiedPasskeyRegistration {
    pub credential_id: String,
    pub label: String,
    pub rp_id_hash_hex: String,
    pub user_present: bool,
    pub user_verified: bool,
    pub backup_eligible: bool,
    pub backup_state: bool,
    pub sign_count: u32,
}

/// Safe summary view of a registered passkey for API responses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PasskeySummary {
    pub id: String,
    pub label: String,
    pub credential_id: String,
    pub backup_eligible: bool,
    pub backup_state: bool,
    pub created_at: String,
    pub last_used_at: Option<String>,
}

/// Errors returned during WebAuthn registration challenge generation or verification.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WebAuthnError {
    #[error("WebAuthn field {0} must not be empty")]
    EmptyField(&'static str),
    #[error("WebAuthn field {field} length {len} exceeds limit {max}")]
    FieldTooLong {
        field: &'static str,
        len: usize,
        max: usize,
    },
    #[error("WebAuthn field {0} contains control characters")]
    InvalidControlChar(&'static str),
    #[error("WebAuthn rp_id must not contain whitespace")]
    InvalidRpId,
    #[error("WebAuthn origin must use https:// or http://localhost / http://127.0.0.1")]
    InvalidOrigin,
    #[error("passkey label must be 1 to 80 characters without control characters")]
    InvalidLabel,
    #[error("failed to generate WebAuthn challenge entropy")]
    RandomnessUnavailable,
    #[error("WebAuthn {0} base64url encoding is invalid")]
    InvalidEncoding(&'static str),
    #[error("WebAuthn {field} payload size {len} exceeds limit {max}")]
    PayloadTooLarge {
        field: &'static str,
        len: usize,
        max: usize,
    },
    #[error("WebAuthn clientDataJSON is not valid JSON")]
    InvalidClientDataJson,
    #[error("WebAuthn clientDataJSON type must be webauthn.create")]
    InvalidCeremonyType,
    #[error("WebAuthn challenge does not match expected value")]
    ChallengeMismatch,
    #[error("WebAuthn origin does not match expected value")]
    OriginMismatch,
    #[error("WebAuthn cross-origin registration is not allowed")]
    CrossOriginNotAllowed,
    #[error("WebAuthn authenticatorData length {len} is shorter than minimum {min} bytes")]
    AuthenticatorDataTooShort { len: usize, min: usize },
    #[error("WebAuthn authenticatorData rpIdHash does not match expected RP ID")]
    RpIdHashMismatch,
    #[error("WebAuthn user-present (UP) flag is not set")]
    UserNotPresent,
    #[error("WebAuthn challenge expiration timestamp overflowed")]
    TimestampOverflow,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CollectedClientData {
    #[serde(rename = "type")]
    ceremony_type: String,
    challenge: String,
    origin: String,
    #[serde(default)]
    cross_origin: Option<bool>,
}

/// Generate a fresh WebAuthn passkey registration challenge with ES256 and RS256 parameters.
///
/// Relying party and user inputs are grouped into [`WebAuthnRelyingParty`] and
/// [`WebAuthnUser`] to keep the function signature readable and satisfy
/// `clippy::too_many_arguments` (`too-many-arguments-threshold = 7`).
pub fn generate_registration_options(
    rp: &WebAuthnRelyingParty<'_>,
    user: &WebAuthnUser<'_>,
    exclude_ids: &[String],
    now_epoch_secs: u64,
) -> Result<WebAuthnRegistrationChallenge, WebAuthnError> {
    let rp_id = validate_required_field(rp.id, MAX_RP_ID_CHARS, "rp_id")?;
    if rp_id.chars().any(char::is_whitespace) {
        return Err(WebAuthnError::InvalidRpId);
    }
    let rp_name = validate_required_field(rp.name, MAX_RP_NAME_CHARS, "rp_name")?;
    let origin = validate_required_field(rp.origin, MAX_ORIGIN_CHARS, "origin")?;
    if !is_valid_origin(&origin) {
        return Err(WebAuthnError::InvalidOrigin);
    }
    let user_id = validate_required_field(user.id, MAX_USER_ID_CHARS, "user_id")?;
    let user_name = validate_required_field(user.name, MAX_USER_NAME_CHARS, "user_name")?;
    let display_name = validate_display_name(user.display_name, &user_name)?;

    let expires_at_epoch_secs = now_epoch_secs
        .checked_add(CHALLENGE_TTL_SECS)
        .ok_or(WebAuthnError::TimestampOverflow)?;

    let mut challenge_bytes = [0u8; CHALLENGE_BYTES];
    getrandom::fill(&mut challenge_bytes).map_err(|_| WebAuthnError::RandomnessUnavailable)?;
    let challenge = URL_SAFE_NO_PAD.encode(challenge_bytes);

    Ok(WebAuthnRegistrationChallenge {
        challenge,
        rp_id,
        rp_name,
        origin,
        user_id,
        user_name,
        display_name,
        exclude_credential_ids: exclude_ids.to_vec(),
        pub_key_cred_params: vec![
            WebAuthnPubKeyCredParam {
                alg: COSE_ALG_ES256,
                cred_type: "public-key".to_owned(),
            },
            WebAuthnPubKeyCredParam {
                alg: COSE_ALG_RS256,
                cred_type: "public-key".to_owned(),
            },
        ],
        attestation: "none".to_owned(),
        timeout_ms: TIMEOUT_MS,
        created_at_epoch_secs: now_epoch_secs,
        expires_at_epoch_secs,
    })
}

/// Verify WebAuthn `clientDataJSON` and `authenticatorData` for a passkey registration ceremony.
pub fn verify_registration_response(
    client_data_json_b64url: &str,
    auth_data_b64url: &str,
    expected_challenge: &str,
    expected_origin: &str,
    expected_rp_id: &str,
    label: &str,
) -> Result<VerifiedPasskeyRegistration, WebAuthnError> {
    let validated_label = validate_label(label)?;
    if expected_challenge.is_empty() {
        return Err(WebAuthnError::EmptyField("expected_challenge"));
    }
    if expected_origin.is_empty() {
        return Err(WebAuthnError::EmptyField("expected_origin"));
    }
    if expected_rp_id.is_empty() {
        return Err(WebAuthnError::EmptyField("expected_rp_id"));
    }

    let client_data_bytes = decode_bounded_b64url(client_data_json_b64url, "client_data_json")?;
    let client_data: CollectedClientData = serde_json::from_slice(&client_data_bytes)
        .map_err(|_| WebAuthnError::InvalidClientDataJson)?;

    if client_data.ceremony_type != "webauthn.create" {
        return Err(WebAuthnError::InvalidCeremonyType);
    }
    if !ct_eq(
        client_data.challenge.as_bytes(),
        expected_challenge.as_bytes(),
    ) {
        return Err(WebAuthnError::ChallengeMismatch);
    }
    if client_data.origin != expected_origin {
        return Err(WebAuthnError::OriginMismatch);
    }
    if client_data.cross_origin == Some(true) {
        return Err(WebAuthnError::CrossOriginNotAllowed);
    }

    let auth_data = decode_bounded_b64url(auth_data_b64url, "authenticator_data")?;
    let (Some(rp_id_hash), Some(&flags), Some(sign_count_slice)) = (
        auth_data.get(..32),
        auth_data.get(32),
        auth_data.get(33..MIN_AUTH_DATA_BYTES),
    ) else {
        return Err(WebAuthnError::AuthenticatorDataTooShort {
            len: auth_data.len(),
            min: MIN_AUTH_DATA_BYTES,
        });
    };

    let expected_rp_id_hash = Sha256::digest(expected_rp_id.as_bytes());
    if !ct_eq(rp_id_hash, expected_rp_id_hash.as_slice()) {
        return Err(WebAuthnError::RpIdHashMismatch);
    }

    let user_present = (flags & FLAG_USER_PRESENT) != 0;
    if !user_present {
        return Err(WebAuthnError::UserNotPresent);
    }
    let user_verified = (flags & FLAG_USER_VERIFIED) != 0;
    let backup_eligible = (flags & FLAG_BACKUP_ELIGIBLE) != 0;
    let backup_state = (flags & FLAG_BACKUP_STATE) != 0;

    let sign_count_bytes: [u8; 4] =
        sign_count_slice
            .try_into()
            .map_err(|_| WebAuthnError::AuthenticatorDataTooShort {
                len: auth_data.len(),
                min: MIN_AUTH_DATA_BYTES,
            })?;
    let sign_count = u32::from_be_bytes(sign_count_bytes);

    let credential_id = if (flags & FLAG_ATTESTED_CREDENTIAL_DATA) != 0 {
        extract_attested_credential_id(&auth_data)?
    } else {
        String::new()
    };

    Ok(VerifiedPasskeyRegistration {
        credential_id,
        label: validated_label,
        rp_id_hash_hex: encode_lower(rp_id_hash),
        user_present,
        user_verified,
        backup_eligible,
        backup_state,
        sign_count,
    })
}

fn extract_attested_credential_id(auth_data: &[u8]) -> Result<String, WebAuthnError> {
    let Some(len_slice) = auth_data.get(53..ATTESTED_CREDENTIAL_HEADER_END) else {
        return Err(WebAuthnError::AuthenticatorDataTooShort {
            len: auth_data.len(),
            min: ATTESTED_CREDENTIAL_HEADER_END,
        });
    };
    let len_bytes: [u8; 2] =
        len_slice
            .try_into()
            .map_err(|_| WebAuthnError::AuthenticatorDataTooShort {
                len: auth_data.len(),
                min: ATTESTED_CREDENTIAL_HEADER_END,
            })?;
    let cred_id_len = usize::from(u16::from_be_bytes(len_bytes));
    let cred_end = ATTESTED_CREDENTIAL_HEADER_END
        .checked_add(cred_id_len)
        .ok_or(WebAuthnError::PayloadTooLarge {
            field: "authenticator_data",
            len: usize::MAX,
            max: MAX_PAYLOAD_BYTES,
        })?;
    let Some(cred_id_bytes) = auth_data.get(ATTESTED_CREDENTIAL_HEADER_END..cred_end) else {
        return Err(WebAuthnError::AuthenticatorDataTooShort {
            len: auth_data.len(),
            min: cred_end,
        });
    };
    Ok(URL_SAFE_NO_PAD.encode(cred_id_bytes))
}

fn decode_bounded_b64url(encoded: &str, field: &'static str) -> Result<Vec<u8>, WebAuthnError> {
    if encoded.is_empty() {
        return Err(WebAuthnError::InvalidEncoding(field));
    }
    if encoded.len() > MAX_PAYLOAD_B64_LEN {
        return Err(WebAuthnError::PayloadTooLarge {
            field,
            len: encoded.len(),
            max: MAX_PAYLOAD_B64_LEN,
        });
    }
    let decoded = URL_SAFE_NO_PAD
        .decode(encoded)
        .map_err(|_| WebAuthnError::InvalidEncoding(field))?;
    if decoded.len() > MAX_PAYLOAD_BYTES {
        return Err(WebAuthnError::PayloadTooLarge {
            field,
            len: decoded.len(),
            max: MAX_PAYLOAD_BYTES,
        });
    }
    Ok(decoded)
}

fn validate_required_field(
    raw: &str,
    max_chars: usize,
    field: &'static str,
) -> Result<String, WebAuthnError> {
    if raw.chars().any(char::is_control) {
        return Err(WebAuthnError::InvalidControlChar(field));
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(WebAuthnError::EmptyField(field));
    }
    let len = trimmed.chars().count();
    if len > max_chars {
        return Err(WebAuthnError::FieldTooLong {
            field,
            len,
            max: max_chars,
        });
    }
    Ok(trimmed.to_owned())
}

fn validate_display_name(raw: &str, fallback_user_name: &str) -> Result<String, WebAuthnError> {
    if raw.chars().any(char::is_control) {
        return Err(WebAuthnError::InvalidControlChar("display_name"));
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        let len = fallback_user_name.chars().count();
        if len > MAX_DISPLAY_NAME_CHARS {
            return Ok(fallback_user_name
                .chars()
                .take(MAX_DISPLAY_NAME_CHARS)
                .collect());
        }
        return Ok(fallback_user_name.to_owned());
    }
    let len = trimmed.chars().count();
    if len > MAX_DISPLAY_NAME_CHARS {
        return Err(WebAuthnError::FieldTooLong {
            field: "display_name",
            len,
            max: MAX_DISPLAY_NAME_CHARS,
        });
    }
    Ok(trimmed.to_owned())
}

fn validate_label(label: &str) -> Result<String, WebAuthnError> {
    if label.chars().any(char::is_control) {
        return Err(WebAuthnError::InvalidLabel);
    }
    let trimmed = label.trim();
    let len = trimmed.chars().count();
    if len == 0 || len > MAX_LABEL_CHARS {
        return Err(WebAuthnError::InvalidLabel);
    }
    Ok(trimmed.to_owned())
}

fn is_valid_origin(origin: &str) -> bool {
    if origin.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return false;
    }
    if let Some(rest) = origin.strip_prefix("https://") {
        return is_valid_https_authority(rest);
    }
    if let Some(rest) = origin.strip_prefix("http://localhost") {
        return is_valid_loopback_suffix(rest);
    }
    if let Some(rest) = origin.strip_prefix("http://127.0.0.1") {
        return is_valid_loopback_suffix(rest);
    }
    false
}

fn is_valid_https_authority(authority: &str) -> bool {
    if authority.is_empty() || authority.contains(['/', '?', '#', '@']) {
        return false;
    }
    if let Some(after_open) = authority.strip_prefix('[') {
        let Some((host, tail)) = after_open.split_once(']') else {
            return false;
        };
        if host.is_empty() {
            return false;
        }
        return is_valid_loopback_suffix(tail);
    }
    match authority.split_once(':') {
        Some((host, port)) => !host.is_empty() && !port.contains(':') && is_valid_port(port),
        None => true,
    }
}

fn is_valid_loopback_suffix(suffix: &str) -> bool {
    if suffix.is_empty() {
        return true;
    }
    match suffix.strip_prefix(':') {
        Some(port) => is_valid_port(port),
        None => false,
    }
}

fn is_valid_port(port: &str) -> bool {
    !port.is_empty()
        && port.len() <= 5
        && port.bytes().all(|b| b.is_ascii_digit())
        && port.parse::<u16>().is_ok_and(|value| value >= 1)
}

/// Constant-time byte slice equality using bitwise XOR folding without early exit on mismatch.
fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&lhs, &rhs) in a.iter().zip(b.iter()) {
        diff |= lhs ^ rhs;
    }
    diff == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST_RP_ID: &str = "portal.luminovia.example";
    const TEST_RP_NAME: &str = "Luminovia Portal";
    const TEST_ORIGIN: &str = "https://portal.luminovia.example";
    const TEST_CHALLENGE: &str = "dGVzdC1jaGFsbGVuZ2UtMzItYnl0ZXMtMTIzNDU2Nzg";

    fn sample_rp() -> WebAuthnRelyingParty<'static> {
        WebAuthnRelyingParty {
            id: TEST_RP_ID,
            name: TEST_RP_NAME,
            origin: TEST_ORIGIN,
        }
    }

    fn sample_user() -> WebAuthnUser<'static> {
        WebAuthnUser {
            id: "usr-01928374",
            name: "anna.meier@luminovia.example",
            display_name: "Anna Meier",
        }
    }

    fn build_client_data_b64(
        ceremony_type: &str,
        challenge: &str,
        origin: &str,
        cross_origin: Option<bool>,
    ) -> Result<String, serde_json::Error> {
        let mut obj = serde_json::Map::new();
        obj.insert(
            "type".to_owned(),
            serde_json::Value::String(ceremony_type.to_owned()),
        );
        obj.insert(
            "challenge".to_owned(),
            serde_json::Value::String(challenge.to_owned()),
        );
        obj.insert(
            "origin".to_owned(),
            serde_json::Value::String(origin.to_owned()),
        );
        if let Some(cross) = cross_origin {
            obj.insert("crossOrigin".to_owned(), serde_json::Value::Bool(cross));
        }
        let raw = serde_json::to_vec(&serde_json::Value::Object(obj))?;
        Ok(URL_SAFE_NO_PAD.encode(raw))
    }

    fn build_auth_data(rp_id: &str, flags: u8, sign_count: u32, cred_id: Option<&[u8]>) -> Vec<u8> {
        let hash = Sha256::digest(rp_id.as_bytes());
        let mut buf = Vec::with_capacity(MIN_AUTH_DATA_BYTES + 64);
        buf.extend_from_slice(&hash);
        buf.push(flags);
        buf.extend_from_slice(&sign_count.to_be_bytes());
        if let Some(id) = cred_id {
            buf.extend_from_slice(&[0xaa; 16]);
            buf.extend_from_slice(&(id.len() as u16).to_be_bytes());
            buf.extend_from_slice(id);
        }
        buf
    }

    #[test]
    fn generates_es256_and_rs256_registration_options() -> Result<(), Box<dyn std::error::Error>> {
        let excludes = vec!["cred-1".to_owned(), "cred-2".to_owned()];
        let first = generate_registration_options(&sample_rp(), &sample_user(), &excludes, 1_000)?;
        let second = generate_registration_options(&sample_rp(), &sample_user(), &excludes, 1_000)?;

        assert_ne!(first.challenge, second.challenge);
        assert_eq!(URL_SAFE_NO_PAD.decode(&first.challenge)?.len(), 32);
        assert_eq!(first.rp_id, TEST_RP_ID);
        assert_eq!(first.rp_name, TEST_RP_NAME);
        assert_eq!(first.origin, TEST_ORIGIN);
        assert_eq!(first.user_id, "usr-01928374");
        assert_eq!(first.user_name, "anna.meier@luminovia.example");
        assert_eq!(first.display_name, "Anna Meier");
        assert_eq!(first.exclude_credential_ids, excludes);
        assert_eq!(first.attestation, "none");
        assert_eq!(first.timeout_ms, 300_000);
        assert_eq!(first.created_at_epoch_secs, 1_000);
        assert_eq!(first.expires_at_epoch_secs, 1_300);
        assert_eq!(
            first.pub_key_cred_params,
            vec![
                WebAuthnPubKeyCredParam {
                    alg: -7,
                    cred_type: "public-key".to_owned(),
                },
                WebAuthnPubKeyCredParam {
                    alg: -257,
                    cred_type: "public-key".to_owned(),
                },
            ]
        );

        let serialized = serde_json::to_value(&first.pub_key_cred_params[0])?;
        assert_eq!(
            serialized.get("type").and_then(serde_json::Value::as_str),
            Some("public-key")
        );
        assert_eq!(
            serialized.get("alg").and_then(serde_json::Value::as_i64),
            Some(-7)
        );
        Ok(())
    }

    #[test]
    fn validates_origins_and_timestamp_overflow() -> Result<(), Box<dyn std::error::Error>> {
        for origin in [
            "https://portal.luminovia.example",
            "https://portal.luminovia.example:8443",
            "http://localhost",
            "http://localhost:3000",
            "http://127.0.0.1",
            "http://127.0.0.1:8080",
        ] {
            let rp = WebAuthnRelyingParty {
                id: "localhost",
                name: "Luminovia",
                origin,
            };
            let challenge = generate_registration_options(&rp, &sample_user(), &[], 50)?;
            assert_eq!(challenge.origin, origin);
        }

        for origin in [
            "http://portal.luminovia.example",
            "http://localhost.evil.example",
            "http://127.0.0.1.evil.example",
            "http://localhost/path",
            "https://",
            "https://user@portal.luminovia.example",
            "ftp://portal.luminovia.example",
        ] {
            let rp = WebAuthnRelyingParty {
                id: "portal.luminovia.example",
                name: "Luminovia",
                origin,
            };
            assert_eq!(
                generate_registration_options(&rp, &sample_user(), &[], 50),
                Err(WebAuthnError::InvalidOrigin)
            );
        }

        assert_eq!(
            generate_registration_options(&sample_rp(), &sample_user(), &[], u64::MAX),
            Err(WebAuthnError::TimestampOverflow)
        );
        Ok(())
    }

    #[test]
    fn verifies_valid_registration_with_flags_and_attested_credential()
    -> Result<(), Box<dyn std::error::Error>> {
        let client_data =
            build_client_data_b64("webauthn.create", TEST_CHALLENGE, TEST_ORIGIN, Some(false))?;
        let cred_id = b"credential-id-bytes-42";
        let flags = FLAG_USER_PRESENT
            | FLAG_USER_VERIFIED
            | FLAG_BACKUP_ELIGIBLE
            | FLAG_BACKUP_STATE
            | FLAG_ATTESTED_CREDENTIAL_DATA;
        let auth_data = URL_SAFE_NO_PAD.encode(build_auth_data(
            TEST_RP_ID,
            flags,
            0x0102_0304,
            Some(cred_id),
        ));

        let verified = verify_registration_response(
            &client_data,
            &auth_data,
            TEST_CHALLENGE,
            TEST_ORIGIN,
            TEST_RP_ID,
            "  MacBook Touch ID  ",
        )?;

        assert_eq!(verified.credential_id, URL_SAFE_NO_PAD.encode(cred_id));
        assert_eq!(verified.label, "MacBook Touch ID");
        assert_eq!(
            verified.rp_id_hash_hex,
            encode_lower(&Sha256::digest(TEST_RP_ID.as_bytes()))
        );
        assert!(verified.user_present);
        assert!(verified.user_verified);
        assert!(verified.backup_eligible);
        assert!(verified.backup_state);
        assert_eq!(verified.sign_count, 0x0102_0304);
        Ok(())
    }

    #[test]
    fn rejects_invalid_challenge_origin_cross_origin_and_ceremony_type()
    -> Result<(), Box<dyn std::error::Error>> {
        let auth_data =
            URL_SAFE_NO_PAD.encode(build_auth_data(TEST_RP_ID, FLAG_USER_PRESENT, 1, None));

        let wrong_challenge =
            build_client_data_b64("webauthn.create", "different-challenge", TEST_ORIGIN, None)?;
        assert_eq!(
            verify_registration_response(
                &wrong_challenge,
                &auth_data,
                TEST_CHALLENGE,
                TEST_ORIGIN,
                TEST_RP_ID,
                "YubiKey",
            ),
            Err(WebAuthnError::ChallengeMismatch)
        );

        let wrong_origin = build_client_data_b64(
            "webauthn.create",
            TEST_CHALLENGE,
            "https://evil.example",
            None,
        )?;
        assert_eq!(
            verify_registration_response(
                &wrong_origin,
                &auth_data,
                TEST_CHALLENGE,
                TEST_ORIGIN,
                TEST_RP_ID,
                "YubiKey",
            ),
            Err(WebAuthnError::OriginMismatch)
        );

        let cross_origin =
            build_client_data_b64("webauthn.create", TEST_CHALLENGE, TEST_ORIGIN, Some(true))?;
        assert_eq!(
            verify_registration_response(
                &cross_origin,
                &auth_data,
                TEST_CHALLENGE,
                TEST_ORIGIN,
                TEST_RP_ID,
                "YubiKey",
            ),
            Err(WebAuthnError::CrossOriginNotAllowed)
        );

        let wrong_type = build_client_data_b64("webauthn.get", TEST_CHALLENGE, TEST_ORIGIN, None)?;
        assert_eq!(
            verify_registration_response(
                &wrong_type,
                &auth_data,
                TEST_CHALLENGE,
                TEST_ORIGIN,
                TEST_RP_ID,
                "YubiKey",
            ),
            Err(WebAuthnError::InvalidCeremonyType)
        );
        Ok(())
    }

    #[test]
    fn rejects_wrong_rp_hash_missing_up_truncated_auth_data_and_bad_label()
    -> Result<(), Box<dyn std::error::Error>> {
        let client_data =
            build_client_data_b64("webauthn.create", TEST_CHALLENGE, TEST_ORIGIN, None)?;

        let wrong_rp_auth =
            URL_SAFE_NO_PAD.encode(build_auth_data("other.example", FLAG_USER_PRESENT, 0, None));
        assert_eq!(
            verify_registration_response(
                &client_data,
                &wrong_rp_auth,
                TEST_CHALLENGE,
                TEST_ORIGIN,
                TEST_RP_ID,
                "Passkey",
            ),
            Err(WebAuthnError::RpIdHashMismatch)
        );

        let no_up_auth =
            URL_SAFE_NO_PAD.encode(build_auth_data(TEST_RP_ID, FLAG_USER_VERIFIED, 0, None));
        assert_eq!(
            verify_registration_response(
                &client_data,
                &no_up_auth,
                TEST_CHALLENGE,
                TEST_ORIGIN,
                TEST_RP_ID,
                "Passkey",
            ),
            Err(WebAuthnError::UserNotPresent)
        );

        let truncated_auth = URL_SAFE_NO_PAD.encode([0u8; 36]);
        assert_eq!(
            verify_registration_response(
                &client_data,
                &truncated_auth,
                TEST_CHALLENGE,
                TEST_ORIGIN,
                TEST_RP_ID,
                "Passkey",
            ),
            Err(WebAuthnError::AuthenticatorDataTooShort { len: 36, min: 37 })
        );

        let mut truncated_at = build_auth_data(
            TEST_RP_ID,
            FLAG_USER_PRESENT | FLAG_ATTESTED_CREDENTIAL_DATA,
            0,
            None,
        );
        truncated_at.extend_from_slice(&[0u8; 16]);
        truncated_at.extend_from_slice(&10u16.to_be_bytes());
        truncated_at.extend_from_slice(&[1u8; 4]);
        let truncated_at_b64 = URL_SAFE_NO_PAD.encode(&truncated_at);
        assert_eq!(
            verify_registration_response(
                &client_data,
                &truncated_at_b64,
                TEST_CHALLENGE,
                TEST_ORIGIN,
                TEST_RP_ID,
                "Passkey",
            ),
            Err(WebAuthnError::AuthenticatorDataTooShort { len: 59, min: 65 })
        );

        let valid_auth =
            URL_SAFE_NO_PAD.encode(build_auth_data(TEST_RP_ID, FLAG_USER_PRESENT, 0, None));
        let too_long_label = "x".repeat(81);
        for bad_label in ["", "   ", "Key\n1", "Key\0", too_long_label.as_str()] {
            assert_eq!(
                verify_registration_response(
                    &client_data,
                    &valid_auth,
                    TEST_CHALLENGE,
                    TEST_ORIGIN,
                    TEST_RP_ID,
                    bad_label,
                ),
                Err(WebAuthnError::InvalidLabel)
            );
        }

        let max_label = "ä".repeat(80);
        let ok = verify_registration_response(
            &client_data,
            &valid_auth,
            TEST_CHALLENGE,
            TEST_ORIGIN,
            TEST_RP_ID,
            &max_label,
        )?;
        assert_eq!(ok.label, max_label);
        assert!(ok.credential_id.is_empty());
        assert!(!ok.user_verified);
        assert!(!ok.backup_eligible);
        assert!(!ok.backup_state);
        assert_eq!(ok.sign_count, 0);
        Ok(())
    }

    #[test]
    fn rejects_oversized_payloads_and_checks_ct_eq() {
        let oversized = URL_SAFE_NO_PAD.encode(vec![b'a'; MAX_PAYLOAD_BYTES + 1]);
        let auth_data =
            URL_SAFE_NO_PAD.encode(build_auth_data(TEST_RP_ID, FLAG_USER_PRESENT, 0, None));
        assert!(matches!(
            verify_registration_response(
                &oversized,
                &auth_data,
                TEST_CHALLENGE,
                TEST_ORIGIN,
                TEST_RP_ID,
                "Key",
            ),
            Err(WebAuthnError::PayloadTooLarge { .. })
        ));

        assert!(ct_eq(b"same-bytes", b"same-bytes"));
        assert!(!ct_eq(b"same-bytes", b"same-byteS"));
        assert!(!ct_eq(b"short", b"longer"));
    }

    #[test]
    fn round_trips_assertion_and_summary_json() -> Result<(), serde_json::Error> {
        let assertion = WebAuthnRegistrationAssertion {
            credential_id: "cred-abc".to_owned(),
            client_data_json: "eyJ0eXBlIjoid2ViYXV0aG4uY3JlYXRlIn0".to_owned(),
            authenticator_data: "AAAA".to_owned(),
            label: "Office Key".to_owned(),
        };
        let decoded_assertion: WebAuthnRegistrationAssertion =
            serde_json::from_str(&serde_json::to_string(&assertion)?)?;
        assert_eq!(decoded_assertion, assertion);

        let summary = PasskeySummary {
            id: "pk-1".to_owned(),
            label: "Office Key".to_owned(),
            credential_id: "cred-abc".to_owned(),
            backup_eligible: true,
            backup_state: false,
            created_at: "2026-12-26T00:00:00Z".to_owned(),
            last_used_at: None,
        };
        let decoded_summary: PasskeySummary =
            serde_json::from_str(&serde_json::to_string(&summary)?)?;
        assert_eq!(decoded_summary, summary);
        Ok(())
    }
}
