//! Standalone characterization of the upstream Supabase Functions JWT ingress gate.
//!
//! This module is deliberately not wired into a route. Callers must inject a
//! real, audited verifier before use. In particular HS256 verification needs a
//! key-provider kept outside the website process; ES256/RS256 verification
//! needs a trusted local key set. Do not fetch JWKS from this boundary.
//!
//! `sb-api-key` is only safe when a trusted proxy strips client-supplied values
//! and writes its own compatibility token. A direct caller can spoof this
//! header. It is not a substitute for the native integration-token guard.
//! Unsupported algorithm labels longer than 32 bytes or containing characters
//! outside ASCII alphanumerics, `_`, and `-` deliberately receive the generic
//! invalid-format response to prevent attacker-controlled token content echo.
//! The caller crate must enable the existing `finance-db` feature, which gates
//! the optional base64 and serde_json dependencies used for bounded decoding.
//! Rejecting duplicate and overlong auth fields before fallback is a deliberate
//! fail-closed hardening; upstream `Headers.get()` may combine duplicate lines.
//! Protected-header duplicate `alg` members are also rejected; JSON/Jose
//! implementations may otherwise resolve duplicates differently. Bearer
//! parsing accepts ASCII whitespace only (the upstream JS regex accepts a
//! wider Unicode whitespace set), and compact segments must be unpadded
//! base64url as required by compact JOSE serialization.
//! This boundary decodes only the protected header; payload and signature
//! segments need only be nonempty here. The injected verifier validates their
//! complete syntax, signature, and claims.

use axum::{
    http::{HeaderMap, Method, StatusCode, header},
    response::Response,
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{
    Deserializer,
    de::{MapAccess, Visitor},
};
use serde_json::Value;

const MAX_TOKEN_BYTES: usize = 16 * 1024;
const MAX_PROTECTED_HEADER_BYTES: usize = 4 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Algorithm {
    Hs256,
    Es256,
    Rs256,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Denial {
    code: &'static str,
    message: String,
    cors_allow_origin: &'static str,
    cors_allow_headers: &'static str,
    cors_expose_headers: &'static str,
    sb_error_code: &'static str,
    status: u16,
    deprecated_msg: String,
}

impl Denial {
    /// Materialize the upstream Functions-router 401 JSON response.
    pub fn into_response(self) -> Response {
        let body = serde_json::json!({"code": self.code, "message": self.message, "msg": self.deprecated_msg}).to_string();
        Response::builder()
            .status(StatusCode::UNAUTHORIZED)
            .header(header::CONTENT_TYPE, "application/json")
            .header("access-control-allow-origin", self.cors_allow_origin)
            .header("access-control-allow-headers", self.cors_allow_headers)
            .header("access-control-expose-headers", self.cors_expose_headers)
            .header("sb-error-code", self.sb_error_code)
            .body(axum::body::Body::from(body))
            .unwrap_or_else(|_| {
                axum::response::IntoResponse::into_response(StatusCode::UNAUTHORIZED)
            })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Decision {
    BypassOptions,
    Authorized,
    Denied(Denial),
}

pub trait VerifiedJwt {
    /// Return true only after cryptographic signature and claim verification.
    fn verify(&mut self, algorithm: Algorithm, compact_jwt: &str) -> bool;
}

/// Apply upstream `VERIFY_JWT` header selection and algorithm dispatch.
/// Unsupported/malformed requests fail closed and never call the verifier.
pub fn authorize<V: VerifiedJwt>(
    method: &Method,
    headers: &HeaderMap,
    verifier: &mut V,
) -> Decision {
    if *method == Method::OPTIONS {
        return Decision::BypassOptions;
    }
    let auth = match bounded_header(headers, header::AUTHORIZATION) {
        Header::Invalid => return invalid_format(),
        Header::Value(value) => Some(value),
        Header::Absent => None,
    };
    let compat = match bounded_header(headers, "sb-api-key") {
        Header::Invalid => return invalid_format(),
        Header::Value(value) => Some(value),
        Header::Absent => None,
    };
    let auth = auth.filter(|value| !value.is_empty());
    let compat = compat.filter(|value| !value.is_empty());
    if auth.is_none() && compat.is_none() {
        return denied(
            "UNAUTHORIZED_NO_AUTH_HEADER",
            "Missing authorization header",
        );
    }
    let bearer = auth.and_then(extract_bearer);
    let token = if bearer.is_none_or(|t| t.starts_with("sb_")) {
        compat
    } else {
        bearer
    };
    let Some(token) = token.filter(|t| !t.is_empty()) else {
        return denied("UNAUTHORIZED_INVALID_JWT_FORMAT", "Invalid JWT format");
    };
    let supported = match classify(token) {
        Classification::Supported(algorithm) => algorithm,
        Classification::Unsupported(algorithm) => {
            // Avoid reflecting control/non-ASCII characters into a response.
            if algorithm.len() > 32
                || !algorithm
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            {
                return invalid_format();
            }
            return denied(
                "UNAUTHORIZED_UNSUPPORTED_TOKEN_ALGORITHM",
                format!("Unsupported JWT algorithm {algorithm}"),
            );
        }
        Classification::Malformed | Classification::MissingAlgorithm => return invalid_format(),
    };
    if verifier.verify(supported, token) {
        Decision::Authorized
    } else {
        match supported {
            Algorithm::Hs256 => denied("UNAUTHORIZED_LEGACY_JWT", "Invalid JWT"),
            _ => denied("UNAUTHORIZED_ASYMMETRIC_JWT", "Invalid JWT"),
        }
    }
}

enum Header<'a> {
    Absent,
    Value(&'a str),
    Invalid,
}
fn bounded_header<'a>(
    headers: &'a HeaderMap,
    name: impl axum::http::header::AsHeaderName,
) -> Header<'a> {
    let mut values = headers.get_all(name).iter();
    let Some(first) = values.next() else {
        return Header::Absent;
    };
    if values.next().is_some() || first.as_bytes().len() > MAX_TOKEN_BYTES {
        return Header::Invalid;
    }
    match first.to_str() {
        Ok(value) => Header::Value(value),
        Err(_) => Header::Invalid,
    }
}

fn invalid_format() -> Decision {
    denied("UNAUTHORIZED_INVALID_JWT_FORMAT", "Invalid JWT format")
}

fn extract_bearer(value: &str) -> Option<&str> {
    let mut parts = value.split_ascii_whitespace();
    let scheme = parts.next()?;
    let token = parts.next()?;
    if parts.next().is_some() || !scheme.eq_ignore_ascii_case("bearer") {
        return None;
    }
    Some(token)
}

// Missing or malformed protected-header metadata is rejected as invalid token format.
enum Classification {
    Malformed,
    MissingAlgorithm,
    Supported(Algorithm),
    Unsupported(String),
}
fn classify(token: &str) -> Classification {
    if token.len() > MAX_TOKEN_BYTES {
        return Classification::Malformed;
    }
    let mut parts = token.split('.');
    let (Some(protected), Some(payload), Some(signature), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Classification::Malformed;
    };
    if protected.is_empty() || payload.is_empty() || signature.is_empty() {
        return Classification::Malformed;
    }
    let Ok(decoded) = URL_SAFE_NO_PAD.decode(protected) else {
        return Classification::Malformed;
    };
    if decoded.len() > MAX_PROTECTED_HEADER_BYTES {
        return Classification::Malformed;
    }
    let mut deserializer = serde_json::Deserializer::from_slice(&decoded);
    let alg = match deserializer.deserialize_map(ProtectedHeaderVisitor) {
        Ok(alg) => alg,
        Err(_) => return Classification::Malformed,
    };
    if deserializer.end().is_err() {
        return Classification::Malformed;
    }
    let Some(alg) = alg.filter(|s| !s.is_empty()) else {
        return Classification::MissingAlgorithm;
    };
    match alg.as_str() {
        "HS256" => Classification::Supported(Algorithm::Hs256),
        "ES256" => Classification::Supported(Algorithm::Es256),
        "RS256" => Classification::Supported(Algorithm::Rs256),
        _ => Classification::Unsupported(alg.to_owned()),
    }
}

struct ProtectedHeaderVisitor;
impl<'de> Visitor<'de> for ProtectedHeaderVisitor {
    type Value = Option<String>;
    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("a protected JWT header object with at most one alg member")
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut algorithm = None;
        let mut saw_algorithm = false;
        while let Some(key) = map.next_key::<String>()? {
            let value = map.next_value::<Value>()?;
            if key == "alg" {
                if saw_algorithm {
                    return Err(serde::de::Error::custom("duplicate alg member"));
                }
                saw_algorithm = true;
                algorithm = value.as_str().map(str::to_owned);
            }
        }
        Ok(algorithm)
    }
}

fn denied(code: &'static str, message: impl Into<String>) -> Decision {
    let message = message.into();
    Decision::Denied(Denial {
        code,
        deprecated_msg: message.clone(),
        message,
        cors_allow_origin: "*",
        cors_allow_headers: "authorization, x-client-info, apikey",
        cors_expose_headers: "sb-error-code",
        sb_error_code: code,
        status: 401,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::to_bytes, http::HeaderValue};

    #[derive(Default)]
    struct Mock {
        result: bool,
        calls: Vec<(Algorithm, String)>,
    }
    impl VerifiedJwt for Mock {
        fn verify(&mut self, alg: Algorithm, token: &str) -> bool {
            self.calls.push((alg, token.to_owned()));
            self.result
        }
    }
    fn jwt(alg: &str) -> String {
        format!(
            "{}.e30.c2ln",
            URL_SAFE_NO_PAD.encode(format!(r#"{{"alg":"{alg}"}}"#))
        )
    }
    fn token_with_header_json(json: &str) -> String {
        format!("{}.e30.c2ln", URL_SAFE_NO_PAD.encode(json))
    }
    fn headers(auth: Option<&str>, compat: Option<&str>) -> HeaderMap {
        let mut h = HeaderMap::new();
        if let Some(v) = auth {
            h.insert(header::AUTHORIZATION, HeaderValue::from_str(v).unwrap());
        }
        if let Some(v) = compat {
            h.insert("sb-api-key", HeaderValue::from_str(v).unwrap());
        }
        h
    }
    fn assert_denial(decision: Decision, code: &str, message: &str) {
        let Decision::Denied(d) = decision else {
            panic!("expected denial")
        };
        assert_eq!(d.status, 401);
        assert_eq!(d.code, code);
        assert_eq!(d.message, message);
        assert_eq!(d.deprecated_msg, message);
        assert_eq!(d.sb_error_code, code);
        assert_eq!(d.cors_allow_origin, "*");
        assert_eq!(d.cors_allow_headers, "authorization, x-client-info, apikey");
        assert_eq!(d.cors_expose_headers, "sb-error-code");
    }
    #[test]
    fn exact_denials_skip_verifier() {
        for (h, code, message) in [
            (
                headers(None, None),
                "UNAUTHORIZED_NO_AUTH_HEADER",
                "Missing authorization header",
            ),
            (
                headers(Some("Basic foo"), None),
                "UNAUTHORIZED_INVALID_JWT_FORMAT",
                "Invalid JWT format",
            ),
            (
                headers(Some("Bearer abc.def.ghi"), None),
                "UNAUTHORIZED_INVALID_JWT_FORMAT",
                "Invalid JWT format",
            ),
            (
                headers(Some(&format!("Bearer {}", jwt("none"))), None),
                "UNAUTHORIZED_UNSUPPORTED_TOKEN_ALGORITHM",
                "Unsupported JWT algorithm none",
            ),
        ] {
            let mut v = Mock::default();
            assert_denial(authorize(&Method::POST, &h, &mut v), code, message);
            assert!(v.calls.is_empty());
        }
        for (alg, code, expected_alg) in [
            ("HS256", "UNAUTHORIZED_LEGACY_JWT", Algorithm::Hs256),
            ("ES256", "UNAUTHORIZED_ASYMMETRIC_JWT", Algorithm::Es256),
            ("RS256", "UNAUTHORIZED_ASYMMETRIC_JWT", Algorithm::Rs256),
        ] {
            let h = headers(Some(&format!("Bearer {}", jwt(alg))), None);
            let mut v = Mock::default();
            assert_denial(authorize(&Method::POST, &h, &mut v), code, "Invalid JWT");
            assert_eq!(v.calls, vec![(expected_alg, jwt(alg))]);
        }
    }
    #[test]
    fn supported_algorithms_and_legacy_selection() {
        for (name, alg) in [
            ("HS256", Algorithm::Hs256),
            ("ES256", Algorithm::Es256),
            ("RS256", Algorithm::Rs256),
        ] {
            let h = headers(Some(&format!("bEaReR {}", jwt(name))), None);
            let mut v = Mock {
                result: true,
                ..Default::default()
            };
            assert_eq!(authorize(&Method::POST, &h, &mut v), Decision::Authorized);
            assert_eq!(v.calls, vec![(alg, jwt(name))]);
        }
        let compat = jwt("RS256");
        let h = headers(Some("Bearer sb_publishable_legacy"), Some(&compat));
        let mut v = Mock {
            result: true,
            ..Default::default()
        };
        assert_eq!(authorize(&Method::GET, &h, &mut v), Decision::Authorized);
        assert_eq!(v.calls, vec![(Algorithm::Rs256, compat)]);
    }
    #[test]
    fn bearer_precedence_fallback_and_case_sensitive_legacy_prefix() {
        let bearer = jwt("HS256");
        let fallback = jwt("RS256");
        let h = headers(Some(&format!("Bearer {bearer}")), Some(&fallback));
        let mut v = Mock {
            result: true,
            ..Default::default()
        };
        assert_eq!(authorize(&Method::POST, &h, &mut v), Decision::Authorized);
        assert_eq!(v.calls, vec![(Algorithm::Hs256, bearer)]);
        let h = headers(Some("Basic malformed"), Some(&fallback));
        let mut v = Mock {
            result: true,
            ..Default::default()
        };
        assert_eq!(authorize(&Method::POST, &h, &mut v), Decision::Authorized);
        assert_eq!(v.calls, vec![(Algorithm::Rs256, fallback.clone())]);
        let h = headers(None, Some(&fallback));
        let mut v = Mock {
            result: true,
            ..Default::default()
        };
        assert_eq!(authorize(&Method::POST, &h, &mut v), Decision::Authorized);
        assert_eq!(v.calls, vec![(Algorithm::Rs256, fallback)]);
        let h = headers(Some("Bearer SB_publishable_case"), Some(&jwt("RS256")));
        let mut v = Mock {
            result: true,
            ..Default::default()
        };
        assert_denial(
            authorize(&Method::POST, &h, &mut v),
            "UNAUTHORIZED_INVALID_JWT_FORMAT",
            "Invalid JWT format",
        );
        assert!(v.calls.is_empty());
        let h = headers(
            Some(&format!("Bearer {}", jwt("none"))),
            Some(&jwt("RS256")),
        );
        let mut v = Mock {
            result: true,
            ..Default::default()
        };
        assert_denial(
            authorize(&Method::POST, &h, &mut v),
            "UNAUTHORIZED_UNSUPPORTED_TOKEN_ALGORITHM",
            "Unsupported JWT algorithm none",
        );
        assert!(v.calls.is_empty());
    }

    #[test]
    fn invalid_bearer_after_verification_does_not_fall_back() {
        let bearer = jwt("HS256");
        let fallback = jwt("RS256");
        let h = headers(Some(&format!("Bearer {bearer}")), Some(&fallback));
        let mut v = Mock::default();
        assert_denial(
            authorize(&Method::POST, &h, &mut v),
            "UNAUTHORIZED_LEGACY_JWT",
            "Invalid JWT",
        );
        assert_eq!(v.calls, vec![(Algorithm::Hs256, bearer)]);
    }
    #[test]
    fn options_bypasses_and_duplicate_headers_fail_closed() {
        let mut v = Mock::default();
        let mut bad = headers(Some("invalid"), Some("invalid"));
        bad.append(header::AUTHORIZATION, HeaderValue::from_static("duplicate"));
        assert_eq!(
            authorize(&Method::OPTIONS, &bad, &mut v),
            Decision::BypassOptions
        );
        assert_eq!(
            authorize(&Method::OPTIONS, &HeaderMap::new(), &mut v),
            Decision::BypassOptions
        );
        let mut h = headers(None, Some("a"));
        h.append("sb-api-key", HeaderValue::from_static("b"));
        assert_denial(
            authorize(&Method::POST, &h, &mut v),
            "UNAUTHORIZED_INVALID_JWT_FORMAT",
            "Invalid JWT format",
        );
        assert!(v.calls.is_empty());
    }
    #[test]
    fn duplicate_or_oversized_headers_never_fall_back() {
        let valid = jwt("HS256");
        let mut h = headers(Some(&format!("Bearer {valid}")), Some(&valid));
        h.append(
            header::AUTHORIZATION,
            HeaderValue::from_static("Bearer other"),
        );
        let mut v = Mock {
            result: true,
            ..Default::default()
        };
        assert_denial(
            authorize(&Method::POST, &h, &mut v),
            "UNAUTHORIZED_INVALID_JWT_FORMAT",
            "Invalid JWT format",
        );
        assert!(v.calls.is_empty());
        let mut h = headers(Some(&format!("Bearer {valid}")), Some(&valid));
        h.append("sb-api-key", HeaderValue::from_static("other"));
        assert_denial(
            authorize(&Method::POST, &h, &mut v),
            "UNAUTHORIZED_INVALID_JWT_FORMAT",
            "Invalid JWT format",
        );
        assert!(v.calls.is_empty());
        let h = headers(Some(""), Some(""));
        assert_denial(
            authorize(&Method::POST, &h, &mut v),
            "UNAUTHORIZED_NO_AUTH_HEADER",
            "Missing authorization header",
        );
        let h = headers(Some(&"x".repeat(MAX_TOKEN_BYTES + 1)), Some(&valid));
        assert_denial(
            authorize(&Method::POST, &h, &mut v),
            "UNAUTHORIZED_INVALID_JWT_FORMAT",
            "Invalid JWT format",
        );
        assert!(v.calls.is_empty());
    }
    #[test]
    fn long_unsupported_algorithm_is_not_reflected() {
        let token = jwt(&"A".repeat(33));
        let h = headers(Some(&format!("Bearer {token}")), None);
        let mut v = Mock::default();
        assert_denial(
            authorize(&Method::POST, &h, &mut v),
            "UNAUTHORIZED_INVALID_JWT_FORMAT",
            "Invalid JWT format",
        );
        assert!(v.calls.is_empty());
    }
    #[test]
    fn duplicate_protected_alg_is_rejected() {
        let token = token_with_header_json(r#"{"alg":"HS256","alg":"RS256"}"#);
        let h = headers(Some(&format!("Bearer {token}")), None);
        let mut v = Mock::default();
        assert_denial(
            authorize(&Method::POST, &h, &mut v),
            "UNAUTHORIZED_INVALID_JWT_FORMAT",
            "Invalid JWT format",
        );
        assert!(v.calls.is_empty());
    }
    #[tokio::test]
    async fn denial_materializes_exact_upstream_response() {
        let denial = match denied(
            "UNAUTHORIZED_NO_AUTH_HEADER",
            "Missing authorization header",
        ) {
            Decision::Denied(d) => d,
            _ => unreachable!(),
        };
        let response = denial.into_response();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(response.headers()[header::CONTENT_TYPE], "application/json");
        assert_eq!(response.headers()["access-control-allow-origin"], "*");
        assert_eq!(
            response.headers()["access-control-allow-headers"],
            "authorization, x-client-info, apikey"
        );
        assert_eq!(
            response.headers()["access-control-expose-headers"],
            "sb-error-code"
        );
        assert_eq!(
            response.headers()["sb-error-code"],
            "UNAUTHORIZED_NO_AUTH_HEADER"
        );
        let bytes = to_bytes(response.into_body(), 1024).await.unwrap();
        let body: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            body,
            serde_json::json!({"code":"UNAUTHORIZED_NO_AUTH_HEADER","message":"Missing authorization header","msg":"Missing authorization header"})
        );
    }
}
