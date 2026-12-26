//! Signed offline verification tokens for Luminovia completion certificates.
//!
//! Token format: `lv1.<base64url-json-claims>.<base64url-hmac-sha256>`, where
//! the HMAC-SHA256 tag covers the ASCII bytes of `"lv1.<base64url-json-claims>"`.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hmac::{Hmac, KeyInit, Mac};
use jiff::civil::Date;
use serde::{Deserialize, Serialize};
use sha2::Sha256;

/// Maximum accepted length of an encoded certificate verification token.
pub const MAX_TOKEN_LEN: usize = 1024;

/// Version prefix for v1 certificate verification tokens.
pub const TOKEN_PREFIX: &str = "lv1";

const KEY_DERIVATION_DOMAIN: &[u8] = b"luminovia.certificate-verify.v1";
const SUPPORTED_VERSION: u8 = 1;
const SIGNATURE_LEN: usize = 32;
const MAX_CID_LEN: usize = 80;
const MAX_SUB_CHARS: usize = 160;
const MAX_CRS_CHARS: usize = 200;
const MAX_ISS_CHARS: usize = 160;

/// Verification outcome for an authentically signed certificate token.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VerificationStatus {
    Valid,
    Expired,
}

/// Compact claims embedded in a v1 certificate verification token.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CertificateClaims {
    pub v: u8,
    pub cid: String,
    pub sub: String,
    pub crs: String,
    pub iss: String,
    pub dt: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exp: Option<String>,
}

/// Verified public certificate payload returned after MAC and claim checks pass.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerifiedCertificate {
    pub certificate_id: String,
    pub holder_name: String,
    pub course_title: String,
    pub issuer_name: String,
    pub issued_on: String,
    pub expires_on: Option<String>,
    pub status: VerificationStatus,
}

/// Errors returned during certificate token validation, signing, or verification.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum VerifyTokenError {
    #[error("certificate token is empty")]
    EmptyToken,
    #[error("certificate token length {len} exceeds limit {max}")]
    TokenTooLong { len: usize, max: usize },
    #[error("certificate token format is malformed")]
    MalformedFormat,
    #[error("certificate token prefix is invalid")]
    InvalidPrefix,
    #[error("certificate token base64url encoding is invalid")]
    InvalidEncoding,
    #[error("certificate token signature length is invalid")]
    InvalidSignatureLength,
    #[error("certificate token signature verification failed")]
    SignatureMismatch,
    #[error("certificate token claims JSON is invalid")]
    InvalidClaimsJson,
    #[error("unsupported certificate token version: {0}")]
    UnsupportedVersion(u8),
    #[error("invalid certificate claim field: {0}")]
    InvalidField(&'static str),
    #[error("invalid ISO calendar date in field: {0}")]
    InvalidDate(&'static str),
    #[error("certificate expiry date precedes issue date")]
    ExpiryBeforeIssue,
    #[error("failed to serialize certificate claims")]
    SerializationFailed,
}

/// Derives a domain-separated 32-byte HMAC signing key from `master_secret`
/// using `HMAC-SHA256(master_secret, "luminovia.certificate-verify.v1")`.
pub fn derive_signing_key(master_secret: &[u8]) -> [u8; 32] {
    let tag = hmac_sha256(master_secret, KEY_DERIVATION_DOMAIN)
        .finalize()
        .into_bytes();
    let mut key = [0u8; SIGNATURE_LEN];
    key.copy_from_slice(&tag);
    key
}

/// Validates version, field bounds/character rules, and date invariants on `claims`.
pub fn validate_claims(claims: &CertificateClaims) -> Result<(), VerifyTokenError> {
    if claims.v != SUPPORTED_VERSION {
        return Err(VerifyTokenError::UnsupportedVersion(claims.v));
    }
    validate_certificate_id(&claims.cid)?;
    validate_text_field(&claims.sub, MAX_SUB_CHARS, "sub")?;
    validate_text_field(&claims.crs, MAX_CRS_CHARS, "crs")?;
    validate_text_field(&claims.iss, MAX_ISS_CHARS, "iss")?;

    let issued_on = parse_iso_date(&claims.dt).ok_or(VerifyTokenError::InvalidDate("dt"))?;
    if let Some(ref exp_str) = claims.exp {
        let expires_on = parse_iso_date(exp_str).ok_or(VerifyTokenError::InvalidDate("exp"))?;
        if expires_on < issued_on {
            return Err(VerifyTokenError::ExpiryBeforeIssue);
        }
    }
    Ok(())
}

/// Validates, encodes, and HMAC-SHA256 signs `claims` into an `lv1` verification token.
pub fn sign_token(claims: &CertificateClaims, key: &[u8; 32]) -> Result<String, VerifyTokenError> {
    validate_claims(claims)?;

    let payload_json =
        serde_json::to_vec(claims).map_err(|_| VerifyTokenError::SerializationFailed)?;
    let payload_b64 = URL_SAFE_NO_PAD.encode(payload_json);
    let signing_input = format!("{TOKEN_PREFIX}.{payload_b64}");
    let tag = hmac_sha256(key, signing_input.as_bytes())
        .finalize()
        .into_bytes();
    let sig_b64 = URL_SAFE_NO_PAD.encode(tag);
    let token = format!("{signing_input}.{sig_b64}");

    if token.len() > MAX_TOKEN_LEN {
        return Err(VerifyTokenError::TokenTooLong {
            len: token.len(),
            max: MAX_TOKEN_LEN,
        });
    }
    Ok(token)
}

/// Verifies an `lv1` certificate token against `key` and evaluates expiry as of `today`.
pub fn verify_token(
    token: &str,
    key: &[u8; 32],
    today: &str,
) -> Result<VerifiedCertificate, VerifyTokenError> {
    if token.is_empty() {
        return Err(VerifyTokenError::EmptyToken);
    }
    if token.len() > MAX_TOKEN_LEN {
        return Err(VerifyTokenError::TokenTooLong {
            len: token.len(),
            max: MAX_TOKEN_LEN,
        });
    }

    let mut parts = token.split('.');
    let (Some(prefix), Some(payload_b64), Some(sig_b64), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(VerifyTokenError::MalformedFormat);
    };

    if prefix != TOKEN_PREFIX {
        return Err(VerifyTokenError::InvalidPrefix);
    }
    if payload_b64.is_empty() || sig_b64.is_empty() {
        return Err(VerifyTokenError::MalformedFormat);
    }

    let sig_bytes = URL_SAFE_NO_PAD
        .decode(sig_b64)
        .map_err(|_| VerifyTokenError::InvalidEncoding)?;
    if sig_bytes.len() != SIGNATURE_LEN {
        return Err(VerifyTokenError::InvalidSignatureLength);
    }

    let signing_input = &token[..prefix.len() + 1 + payload_b64.len()];
    hmac_sha256(key, signing_input.as_bytes())
        .verify_slice(&sig_bytes)
        .map_err(|_| VerifyTokenError::SignatureMismatch)?;

    let payload_bytes = URL_SAFE_NO_PAD
        .decode(payload_b64)
        .map_err(|_| VerifyTokenError::InvalidEncoding)?;
    let claims: CertificateClaims =
        serde_json::from_slice(&payload_bytes).map_err(|_| VerifyTokenError::InvalidClaimsJson)?;
    validate_claims(&claims)?;

    let today_date = parse_iso_date(today).ok_or(VerifyTokenError::InvalidDate("today"))?;
    let status = match claims.exp.as_deref().and_then(parse_iso_date) {
        Some(expires_on) if expires_on < today_date => VerificationStatus::Expired,
        _ => VerificationStatus::Valid,
    };

    Ok(VerifiedCertificate {
        certificate_id: claims.cid,
        holder_name: claims.sub,
        course_title: claims.crs,
        issuer_name: claims.iss,
        issued_on: claims.dt,
        expires_on: claims.exp,
        status,
    })
}

fn hmac_sha256(key: &[u8], message: &[u8]) -> Hmac<Sha256> {
    let Ok(mut mac) = Hmac::<Sha256>::new_from_slice(key) else {
        unreachable!("HMAC-SHA256 accepts keys of any length");
    };
    mac.update(message);
    mac
}

fn validate_certificate_id(cid: &str) -> Result<(), VerifyTokenError> {
    if cid.is_empty() || cid.len() > MAX_CID_LEN {
        return Err(VerifyTokenError::InvalidField("cid"));
    }
    if !cid
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    {
        return Err(VerifyTokenError::InvalidField("cid"));
    }
    Ok(())
}

fn validate_text_field(
    value: &str,
    max_chars: usize,
    field: &'static str,
) -> Result<(), VerifyTokenError> {
    if value.trim().is_empty() || value.chars().any(char::is_control) {
        return Err(VerifyTokenError::InvalidField(field));
    }
    if value.chars().count() > max_chars {
        return Err(VerifyTokenError::InvalidField(field));
    }
    Ok(())
}

fn parse_iso_date(value: &str) -> Option<Date> {
    let bytes = value.as_bytes();
    if bytes.len() != 10
        || !bytes.iter().enumerate().all(|(idx, byte)| match idx {
            4 | 7 => *byte == b'-',
            _ => byte.is_ascii_digit(),
        })
    {
        return None;
    }
    let year: i16 = value[..4].parse().ok()?;
    if year < 1 {
        return None;
    }
    let month: i8 = value[5..7].parse().ok()?;
    let day: i8 = value[8..].parse().ok()?;
    Date::new(year, month, day).ok()
}

#[cfg(test)]
mod tests {
    use sha2::Digest as _;

    use super::*;

    fn sample_claims(exp: Option<&str>) -> CertificateClaims {
        CertificateClaims {
            v: 1,
            cid: "LUM-2026-00042.v1".to_owned(),
            sub: "Dr. Jürgen Müller".to_owned(),
            crs: "Führungstraining & Kommunikation (B2)".to_owned(),
            iss: "Luminovia Training & Consulting GmbH".to_owned(),
            dt: "2026-01-15".to_owned(),
            exp: exp.map(str::to_owned),
        }
    }

    fn sign_raw(payload_json: &[u8], key: &[u8; 32]) -> String {
        let payload_b64 = URL_SAFE_NO_PAD.encode(payload_json);
        let signing_input = format!("{TOKEN_PREFIX}.{payload_b64}");
        let tag = hmac_sha256(key, signing_input.as_bytes())
            .finalize()
            .into_bytes();
        format!("{signing_input}.{}", URL_SAFE_NO_PAD.encode(tag))
    }

    #[test]
    fn round_trip_valid_expired_and_exact_expiry_day() -> Result<(), VerifyTokenError> {
        let key = derive_signing_key(b"test-master-secret");
        let claims = sample_claims(Some("2026-12-25"));
        let token = sign_token(&claims, &key)?;
        assert!(token.starts_with("lv1."));
        assert!(token.len() <= MAX_TOKEN_LEN);

        let valid = verify_token(&token, &key, "2026-12-24")?;
        assert_eq!(valid.certificate_id, claims.cid);
        assert_eq!(valid.holder_name, claims.sub);
        assert_eq!(valid.course_title, claims.crs);
        assert_eq!(valid.issuer_name, claims.iss);
        assert_eq!(valid.issued_on, "2026-01-15");
        assert_eq!(valid.expires_on.as_deref(), Some("2026-12-25"));
        assert_eq!(valid.status, VerificationStatus::Valid);

        let exact_day = verify_token(&token, &key, "2026-12-25")?;
        assert_eq!(exact_day.status, VerificationStatus::Valid);

        let expired = verify_token(&token, &key, "2026-12-26")?;
        assert_eq!(expired.status, VerificationStatus::Expired);

        let no_expiry = sign_token(&sample_claims(None), &key)?;
        let verified_no_expiry = verify_token(&no_expiry, &key, "2099-12-31")?;
        assert_eq!(verified_no_expiry.expires_on, None);
        assert_eq!(verified_no_expiry.status, VerificationStatus::Valid);
        Ok(())
    }

    #[test]
    fn rejects_single_bit_tamper_in_payload_and_signature() {
        let key = derive_signing_key(b"tamper-secret");
        let token = sign_token(&sample_claims(Some("2027-01-01")), &key).ok();
        let Some(token) = token else {
            panic!("sample token should sign");
        };
        let parts: Vec<&str> = token.split('.').collect();
        assert_eq!(parts.len(), 3);

        let Ok(mut payload_bytes) = URL_SAFE_NO_PAD.decode(parts[1]) else {
            panic!("payload should decode");
        };
        payload_bytes[0] ^= 0x01;
        let tampered_payload = format!(
            "{}.{}.{}",
            parts[0],
            URL_SAFE_NO_PAD.encode(payload_bytes),
            parts[2]
        );
        assert_eq!(
            verify_token(&tampered_payload, &key, "2026-06-01"),
            Err(VerifyTokenError::SignatureMismatch)
        );

        let Ok(mut sig_bytes) = URL_SAFE_NO_PAD.decode(parts[2]) else {
            panic!("signature should decode");
        };
        sig_bytes[15] ^= 0x01;
        let tampered_sig = format!(
            "{}.{}.{}",
            parts[0],
            parts[1],
            URL_SAFE_NO_PAD.encode(sig_bytes)
        );
        assert_eq!(
            verify_token(&tampered_sig, &key, "2026-06-01"),
            Err(VerifyTokenError::SignatureMismatch)
        );
    }

    #[test]
    fn rejects_wrong_key_oversized_and_malformed_tokens() {
        let key = derive_signing_key(b"right-key");
        let wrong_key = derive_signing_key(b"wrong-key");
        let Ok(token) = sign_token(&sample_claims(None), &key) else {
            panic!("sample token should sign");
        };

        assert_eq!(
            verify_token(&token, &wrong_key, "2026-06-01"),
            Err(VerifyTokenError::SignatureMismatch)
        );
        assert_eq!(
            verify_token("", &key, "2026-06-01"),
            Err(VerifyTokenError::EmptyToken)
        );

        let oversized = format!("lv1.{}.{}", "a".repeat(MAX_TOKEN_LEN), "b".repeat(43));
        assert!(matches!(
            verify_token(&oversized, &key, "2026-06-01"),
            Err(VerifyTokenError::TokenTooLong { .. })
        ));

        let invalid_prefix = token.replacen("lv1.", "lv2.", 1);
        assert_eq!(
            verify_token(&invalid_prefix, &key, "2026-06-01"),
            Err(VerifyTokenError::InvalidPrefix)
        );
        assert_eq!(
            verify_token("lv1.onlytwo", &key, "2026-06-01"),
            Err(VerifyTokenError::MalformedFormat)
        );
        assert_eq!(
            verify_token("lv1.a.b.c", &key, "2026-06-01"),
            Err(VerifyTokenError::MalformedFormat)
        );
        assert_eq!(
            verify_token("lv1..AAAA", &key, "2026-06-01"),
            Err(VerifyTokenError::MalformedFormat)
        );

        let short_sig = format!("lv1.e30.{}", URL_SAFE_NO_PAD.encode([0u8; 31]));
        assert_eq!(
            verify_token(&short_sig, &key, "2026-06-01"),
            Err(VerifyTokenError::InvalidSignatureLength)
        );

        let wrong_version = sign_raw(
            br#"{"v":2,"cid":"A1","sub":"Alice","crs":"Course","iss":"Issuer","dt":"2026-01-01"}"#,
            &key,
        );
        assert_eq!(
            verify_token(&wrong_version, &key, "2026-06-01"),
            Err(VerifyTokenError::UnsupportedVersion(2))
        );

        assert_eq!(
            verify_token(&token, &key, "2026-02-29"),
            Err(VerifyTokenError::InvalidDate("today"))
        );

        let extra_field = sign_raw(
            br#"{"v":1,"cid":"A1","sub":"Alice","crs":"Course","iss":"Issuer","dt":"2026-01-01","extra":true}"#,
            &key,
        );
        assert_eq!(
            verify_token(&extra_field, &key, "2026-06-01"),
            Err(VerifyTokenError::InvalidClaimsJson)
        );
    }

    #[test]
    fn validates_claim_bounds_and_dates() {
        let key = derive_signing_key(b"bounds-key");

        let mut bad_version = sample_claims(None);
        bad_version.v = 0;
        assert_eq!(
            validate_claims(&bad_version),
            Err(VerifyTokenError::UnsupportedVersion(0))
        );

        let mut bad_cid = sample_claims(None);
        bad_cid.cid = "bad id/1".to_owned();
        assert_eq!(
            validate_claims(&bad_cid),
            Err(VerifyTokenError::InvalidField("cid"))
        );

        let mut long_cid = sample_claims(None);
        long_cid.cid = "A".repeat(MAX_CID_LEN + 1);
        assert_eq!(
            validate_claims(&long_cid),
            Err(VerifyTokenError::InvalidField("cid"))
        );

        let mut control_sub = sample_claims(None);
        control_sub.sub = "Alice\nBob".to_owned();
        assert_eq!(
            validate_claims(&control_sub),
            Err(VerifyTokenError::InvalidField("sub"))
        );

        let mut blank_crs = sample_claims(None);
        blank_crs.crs = "   ".to_owned();
        assert_eq!(
            validate_claims(&blank_crs),
            Err(VerifyTokenError::InvalidField("crs"))
        );

        let mut long_iss = sample_claims(None);
        long_iss.iss = "I".repeat(MAX_ISS_CHARS + 1);
        assert_eq!(
            validate_claims(&long_iss),
            Err(VerifyTokenError::InvalidField("iss"))
        );

        let mut bad_dt = sample_claims(None);
        bad_dt.dt = "2026-13-01".to_owned();
        assert_eq!(
            validate_claims(&bad_dt),
            Err(VerifyTokenError::InvalidDate("dt"))
        );

        let mut bad_exp = sample_claims(Some("2026-02-29"));
        bad_exp.dt = "2026-01-01".to_owned();
        assert_eq!(
            validate_claims(&bad_exp),
            Err(VerifyTokenError::InvalidDate("exp"))
        );

        let exp_before_dt = sample_claims(Some("2026-01-14"));
        assert_eq!(
            validate_claims(&exp_before_dt),
            Err(VerifyTokenError::ExpiryBeforeIssue)
        );

        let huge_multibyte = CertificateClaims {
            v: 1,
            cid: "LUM-1".to_owned(),
            sub: "日".repeat(MAX_SUB_CHARS),
            crs: "語".repeat(MAX_CRS_CHARS),
            iss: "学".repeat(MAX_ISS_CHARS),
            dt: "2026-01-01".to_owned(),
            exp: None,
        };
        assert!(matches!(
            sign_token(&huge_multibyte, &key),
            Err(VerifyTokenError::TokenTooLong { .. })
        ));
    }

    #[test]
    fn derives_domain_separated_keys_for_any_secret_length() {
        let empty = derive_signing_key(b"");
        let short = derive_signing_key(b"k");
        let long_secret = vec![0x42u8; 200];
        let long = derive_signing_key(&long_secret);

        assert_ne!(empty, short);
        assert_ne!(short, long);

        let raw_hash = Sha256::digest(b"k");
        assert_ne!(short.as_slice(), raw_hash.as_slice());

        let other_domain = hmac_sha256(b"k", b"luminovia.other-purpose.v1")
            .finalize()
            .into_bytes();
        assert_ne!(short.as_slice(), other_domain.as_slice());
    }

    #[test]
    fn verification_status_serializes_snake_case() -> Result<(), serde_json::Error> {
        assert_eq!(
            serde_json::to_string(&VerificationStatus::Valid)?,
            "\"valid\""
        );
        assert_eq!(
            serde_json::to_string(&VerificationStatus::Expired)?,
            "\"expired\""
        );
        Ok(())
    }
}
